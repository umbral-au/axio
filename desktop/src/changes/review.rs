// A confirmation is for one project and one view of its changes. Compare
// that view with a fresh read before asking, then recheck the Git plan on
// the worker immediately before writing.
use super::{Change, Kind, Scope, Snapshot, commit, stage};
use crate::{Axio, Dock, Project, drafts, project};
use gpui::{Context, PromptButton, PromptLevel, Window};
use std::path::PathBuf;
use std::sync::Arc;

const STALE: &str = "The comparison changed. Refresh Changes and review it again.";

#[derive(Clone, PartialEq, Eq)]
struct File {
    path: String,
    patch: String,
    stamp: Option<String>,
}

impl From<&Change> for File {
    fn from(change: &Change) -> Self {
        Self {
            path: change.path.clone(),
            patch: drafts::fingerprint(change.patch.as_bytes()),
            stamp: change.stamp.clone(),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Target {
    owner: usize,
    root: PathBuf,
    scope: Scope,
    branch: String,
    base: String,
    files: Vec<File>,
}

impl Target {
    pub(super) fn matches(&self, snapshot: &Snapshot) -> bool {
        !snapshot.truncated
            && self.branch == snapshot.branch
            && self.base == snapshot.base
            && snapshot
                .files
                .iter()
                .map(File::from)
                .eq(self.files.iter().cloned())
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct IndexTarget {
    target: Target,
    pub action: stage::Action,
}

impl IndexTarget {
    pub fn label(&self) -> &'static str {
        match self.action {
            stage::Action::Stage => "Stage file…",
            stage::Action::Unstage => "Unstage file…",
        }
    }
}

impl Project {
    fn current_changes(&self) -> Option<&Snapshot> {
        if self.dock != Some(Dock::Changes)
            || self.reference.is_some()
            || self.stale
            || self.comparing
            || self.inspecting
            || self.git_writing
            || self.work.running()
        {
            return None;
        }
        self.snapshot
            .as_ref()?
            .as_ref()
            .ok()
            .filter(|s| !s.truncated && !s.files.is_empty())
    }

    fn can_review_file(&self, file: &Change) -> bool {
        !self
            .buffers
            .get(&file.path)
            .is_some_and(project::Buffer::dirty)
            && file
                .patch
                .lines()
                .enumerate()
                .all(|(i, s)| i < super::PREVIEW_LINES && s.len() <= super::PREVIEW_WIDTH)
            && (file.patch.is_empty() || file.patch.starts_with("@@ "))
    }

    fn git_target(&self, owner: usize, snapshot: &Snapshot, files: &[Change]) -> Target {
        Target {
            owner,
            root: self.root.clone(),
            scope: self.change_scope,
            branch: snapshot.branch.clone(),
            base: snapshot.base.clone(),
            files: files.iter().map(File::from).collect(),
        }
    }

    pub fn index_target(&self, owner: usize) -> Option<IndexTarget> {
        let snapshot = self.current_changes()?;
        let file = snapshot.files.get(self.patch?)?;
        let action = match self.change_scope {
            Scope::Staged => stage::Action::Unstage,
            Scope::Unstaged | Scope::Untracked => stage::Action::Stage,
            // Other files here may be staged in part already. Unstaged shows
            // what staging one of those would add.
            Scope::All if file.kind == Kind::Untracked => stage::Action::Stage,
            Scope::All | Scope::Tracked => return None,
        };
        self.can_review_file(file).then(|| IndexTarget {
            target: self.git_target(owner, snapshot, std::slice::from_ref(file)),
            action,
        })
    }

    pub fn accepts_index(&self, owner: usize, target: &IndexTarget) -> bool {
        self.index_target(owner).as_ref() == Some(target)
    }

    pub fn can_commit(&self) -> bool {
        self.change_scope == Scope::Staged && self.current_changes().is_some()
    }

    pub fn commit_target(&self, owner: usize) -> Option<Target> {
        let snapshot = self.current_changes()?;
        (self.change_scope == Scope::Staged
            && snapshot.files.iter().all(|f| self.can_review_file(f)))
        .then(|| self.git_target(owner, snapshot, &snapshot.files))
    }
}

enum Request {
    File(IndexTarget),
    Commit(Target, String),
}
enum Plan {
    File(stage::Plan),
    Commit(commit::Plan),
}

impl Request {
    fn target(&self) -> &Target {
        match self {
            Self::File(file) => &file.target,
            Self::Commit(at, _) => at,
        }
    }
    fn current(&self, app: &Axio) -> bool {
        match self {
            Self::File(file) => app.project().accepts_index(app.index, file),
            Self::Commit(at, message) => {
                app.picker.as_ref().is_some_and(|p| p.commit)
                    && app.field.text() == *message
                    && app.project().commit_target(app.index).as_ref() == Some(at)
            }
        }
    }
    fn prepare(&self) -> Result<Plan, &'static str> {
        let target = self.target();
        let root = &target.root;
        match self {
            Self::File(file) => {
                let shown = &target.files[0];
                let plan = stage::prepare(root, &shown.path, file.action)?;
                let read = super::inspect_scope(root, target.scope)?;
                if read.truncated
                    || read.branch != target.branch
                    || read.base != target.base
                    || !read
                        .files
                        .iter()
                        .any(|f| f.path == shown.path && File::from(f) == *shown)
                {
                    return Err(STALE);
                }
                Ok(Plan::File(plan))
            }
            Self::Commit(_, message) => {
                let plan = commit::prepare(root, message)?;
                if !plan.paths.iter().eq(target.files.iter().map(|f| &f.path))
                    || !target.matches(&super::inspect_scope(root, Scope::Staged)?)
                {
                    return Err(STALE);
                }
                Ok(Plan::Commit(plan))
            }
        }
    }
}

impl Plan {
    fn prompt(&self) -> (&'static str, String, &'static str) {
        match self {
            Self::File(plan) => {
                let (title, label, effect) = match plan.action {
                    stage::Action::Stage => (
                        "Stage this entire file?",
                        "Stage file",
                        "Use the saved file, including any permission changes or deletion.",
                    ),
                    stage::Action::Unstage => (
                        "Unstage this entire file?",
                        "Unstage file",
                        "Remove this file’s staged changes. Keep the working copy.",
                    ),
                };
                let partial = if plan.partial {
                    "\n\nThe staged copy differs from disk. Its separate edits will be lost."
                } else {
                    ""
                };
                (
                    title,
                    format!(
                        "{}\n\n{effect}{partial}\n\nOnly continue in a trusted repository. Git can run filters and hooks.",
                        plan.path
                    ),
                    label,
                )
            }
            Self::Commit(plan) => (
                "Commit all staged changes locally?",
                format!(
                    "{}\n\nBranch   {}\nAuthor   {}\n\n{}\n\nOnly continue in a trusted repository. Git can run hooks and signing tools. Axio won’t push.",
                    plan.message,
                    plan.branch,
                    plan.author,
                    plan.paths.join("\n")
                ),
                "Commit locally",
            ),
        }
    }
    fn apply(self) -> Result<&'static str, &'static str> {
        match self {
            Self::File(plan) => {
                stage::apply(&plan)?;
                Ok(match plan.action {
                    stage::Action::Stage => "File staged. Review it in Staged.",
                    stage::Action::Unstage => "File unstaged. Working copy kept.",
                })
            }
            Self::Commit(plan) => {
                commit::apply(&plan)?;
                Ok("Committed locally.")
            }
        }
    }
}

impl Axio {
    pub fn review_file(&mut self, file: IndexTarget, w: &mut Window, cx: &mut Context<Self>) {
        self.review_git(Request::File(file), w, cx);
    }

    pub fn review_commit(&mut self, message: String, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(target) = self.project().commit_target(self.index) {
            self.review_git(Request::Commit(target, message), w, cx);
        } else {
            self.git_error("Review all staged files first. Save open edits and check for shortened or non-text patches.");
            cx.notify();
        }
    }

    fn git_error(&mut self, error: &'static str) {
        if let Some(picker) = self.picker.as_mut().filter(|p| p.commit) {
            picker.commit_error = Some((self.field.revision(), error));
        } else {
            self.fail(error);
        }
    }

    fn review_git(&mut self, request: Request, w: &mut Window, cx: &mut Context<Self>) {
        if self.decision_pending(w) || self.creating_worktree {
            return;
        }
        self.capture();
        if !request.current(self) {
            self.git_error(STALE);
            cx.notify();
            return;
        }
        let token = Arc::new(());
        let checking = Arc::downgrade(&token);
        self.git_check = Some(token);
        let revision = self.field.revision();
        let read = cx.background_executor().spawn(async move {
            let plan = request.prepare();
            (request, plan)
        });
        cx.spawn_in(w, async move |this, cx| {
            let (request, plan) = read.await;
            let _ = this.update_in(cx, move |app, w, cx| {
                if checking.upgrade().is_none() {
                    return;
                }
                app.git_check = None;
                cx.notify();
                if app.decision_pending(w)
                    || app.field.revision() != revision
                    || !request.current(app)
                {
                    return;
                }
                match plan {
                    Err(error) => app.git_error(error),
                    Ok(plan) => app.confirm_git(request, plan, w, cx),
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn confirm_git(
        &mut self,
        request: Request,
        plan: Plan,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (title, detail, label) = plan.prompt();
        let answer = w.prompt(
            PromptLevel::Warning,
            title,
            Some(&detail),
            &[PromptButton::cancel("Cancel"), PromptButton::new(label)],
            cx,
        );
        let revision = self.field.revision();
        self.confirming = true;
        cx.spawn_in(w, async move |this, cx| {
            let yes = matches!(answer.await, Ok(1));
            let ready = this.update_in(cx, |app, w, cx| {
                app.confirming = false;
                cx.notify();
                if !yes || app.decision_pending(w) || app.creating_worktree {
                    return false;
                }
                app.capture();
                if app.field.revision() != revision || !request.current(app) {
                    app.git_error(STALE);
                    return false;
                }
                app.project_mut().git_writing = true;
                true
            });
            if !matches!(ready, Ok(true)) {
                return;
            }
            let result = cx
                .background_executor()
                .spawn(async move { plan.apply() })
                .await;
            let _ = this.update_in(cx, move |app, w, cx| {
                let target = request.target();
                let active = app.index == target.owner;
                let p = &mut app.projects[target.owner];
                p.git_writing = false;
                p.stale = true;
                let refresh = active
                    && p.dock == Some(Dock::Changes)
                    && p.change_scope == target.scope
                    && p.reference.is_none();
                let editing = active
                    && matches!(request, Request::Commit(..))
                    && app.field.revision() == revision
                    && app.picker.as_ref().is_some_and(|p| p.commit);
                match result {
                    Ok(message) => {
                        if editing {
                            app.dismiss_picker(w, cx);
                        }
                        app.tell(message);
                    }
                    Err(error) if editing => app.git_error(error),
                    Err(error) => app.fail(error),
                }
                if refresh {
                    app.compare(w, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
}
