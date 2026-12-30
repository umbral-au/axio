// A confirmation is for one project and one view of its changes. Compare
// that view with a fresh read before asking, then recheck the Git plan on
// the worker immediately before writing.
use super::own::own;
use super::{Change, CommitMessage, Kind, Scope, Snapshot, commit, stage};
use crate::{Axio, Dock, Project, project};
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
            patch: change.pages.digest().to_owned(),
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

#[cfg(test)]
impl IndexTarget {
    pub fn sample() -> Self {
        Self {
            target: Target {
                owner: 1,
                root: "tide".into(),
                scope: Scope::All,
                branch: String::new(),
                base: String::new(),
                files: vec![],
            },
            action: stage::Action::Stage,
        }
    }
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
    fn listed(&self) -> Option<&Snapshot> {
        if self.dock != Some(Dock::Changes) {
            return None;
        }
        let snapshot = self.changes.snapshot.as_ref()?.as_ref().ok()?;
        (!snapshot.files.is_empty()).then_some(snapshot)
    }

    fn current_changes(&self) -> Option<&Snapshot> {
        self.listed()
            .filter(|_| self.changes.reference.is_none() && self.waits("").is_none())
    }

    // What keeps the whole list from being used, whichever file it is.
    fn waits(&self, action: &str) -> Option<String> {
        let snapshot = self.listed()?;
        Some(if self.work.running() {
            format!("Can’t {action} while an agent is working.")
        } else if self.changes.git_writing {
            format!("Can’t {action} while Git is working.")
        } else if self.changes.comparing || self.changes.inspecting {
            format!("Can’t {action} while Axio compares the files.")
        } else if self.changes.stale {
            format!("Refresh before you {action}.")
        } else if snapshot.truncated {
            format!("Can’t {action} here because this list is partial.")
        } else {
            return None;
        })
    }

    // Nothing is staged or committed that a person cannot page through in
    // full. The reason follows the name of the file.
    fn obstacle(&self, file: &Change) -> Option<&'static str> {
        let buffer = self.buffers.get(&file.path);
        if buffer.is_some_and(project::Buffer::dirty) {
            Some("has unsaved edits")
        } else if !file.patch.is_empty() && !file.patch.starts_with("@@ ") {
            Some("can’t be shown as text")
        } else if file.pages.held() {
            Some("may contain credentials and only its first page is shown")
        } else if file.pages.wide() {
            Some("has a line too long to show whole")
        } else {
            None
        }
    }

    fn index_action(&self, file: &Change) -> Option<stage::Action> {
        if self.changes.reference.is_some() {
            return None;
        }
        match self.changes.scope {
            Scope::Staged => Some(stage::Action::Unstage),
            Scope::Unstaged | Scope::Untracked => Some(stage::Action::Stage),
            // Other files here may be staged in part already. Unstaged shows
            // what staging one of those would add.
            Scope::All if file.kind == Kind::Untracked => Some(stage::Action::Stage),
            Scope::All | Scope::Tracked => None,
        }
    }

    /// Why the open file has no button to stage or unstage it.
    pub fn index_refusal(&self) -> Option<String> {
        if matches!(
            self.changes.reference.as_deref(),
            Some(super::Reference::Commit(_))
        ) {
            return None;
        }
        let file = self.listed()?.files.get(self.changes.patch?)?;
        let path = &file.path;
        let Some(action) = self.index_action(file) else {
            return Some(format!("To stage {path}, choose Unstaged."));
        };
        let action = match action {
            stage::Action::Stage => format!("stage {path}"),
            stage::Action::Unstage => format!("unstage {path}"),
        };
        self.waits(&action).or_else(|| {
            let why = self.obstacle(file)?;
            Some(format!("Can’t {action} here because it {why}."))
        })
    }

    /// Why the files in Staged cannot be committed as they are.
    pub fn commit_refusal(&self) -> Option<String> {
        if self.changes.scope != Scope::Staged || self.changes.reference.is_some() {
            return None;
        }
        let files = &self.listed()?.files;
        self.waits("commit").or_else(|| {
            let blocked = files
                .iter()
                .filter_map(|f| Some((f.path.clone(), self.obstacle(f)?)));
            commit::refusal(&blocked.collect::<Vec<_>>())
        })
    }

    fn git_target(&self, owner: usize, snapshot: &Snapshot, files: &[Change]) -> Target {
        Target {
            owner,
            root: self.root.clone(),
            scope: self.changes.scope,
            branch: snapshot.branch.clone(),
            base: snapshot.base.clone(),
            files: files.iter().map(File::from).collect(),
        }
    }

    pub fn index_target(&self, owner: usize) -> Option<IndexTarget> {
        let snapshot = self.current_changes()?;
        let file = snapshot.files.get(self.changes.patch?)?;
        let action = self.index_action(file)?;
        self.obstacle(file).is_none().then(|| IndexTarget {
            target: self.git_target(owner, snapshot, std::slice::from_ref(file)),
            action,
        })
    }

    pub fn accepts_index(&self, owner: usize, target: &IndexTarget) -> bool {
        self.index_target(owner).as_ref() == Some(target)
    }

    pub fn can_commit(&self) -> bool {
        self.changes.scope == Scope::Staged && self.current_changes().is_some()
    }

    pub fn commit_target(&self, owner: usize) -> Option<Target> {
        let snapshot = self.current_changes()?;
        (self.can_commit() && snapshot.files.iter().all(|f| self.obstacle(f).is_none()))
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
                app.picker
                    .as_ref()
                    .and_then(|p| p.shown::<CommitMessage>())
                    .is_some()
                    && app.field.text() == *message
                    && app.project().commit_target(app.index).as_ref() == Some(at)
            }
        }
    }
    fn prepare(&self) -> Result<Plan, String> {
        let target = self.target();
        let root = &target.root;
        match self {
            Self::File(file) => {
                let shown = &target.files[0];
                let plan =
                    stage::prepare(root, &shown.path, file.action, &crate::drafts::data_root)
                        .map_err(|error| format!("{}: {error}", shown.path))?;
                let read = super::inspect_scope(root, target.scope)?;
                if read.truncated
                    || read.branch != target.branch
                    || read.base != target.base
                    || !read
                        .files
                        .iter()
                        .any(|f| f.path == shown.path && File::from(f) == *shown)
                {
                    return Err(STALE.into());
                }
                Ok(Plan::File(plan))
            }
            Self::Commit(_, message) => {
                let plan = commit::prepare(root, message, &own)?;
                if !plan.paths.iter().eq(target.files.iter().map(|f| &f.path))
                    || !target.matches(&super::inspect_scope(root, Scope::Staged)?)
                {
                    return Err(STALE.into());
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
    fn apply(self) -> Result<&'static str, String> {
        match self {
            Self::File(plan) => {
                stage::apply(&plan, &crate::drafts::data_root, &own)
                    .map_err(|error| format!("{}: {error}", plan.path))?;
                Ok(match plan.action {
                    stage::Action::Stage => "File staged. Review it in Staged.",
                    stage::Action::Unstage => "File unstaged. Working copy kept.",
                })
            }
            Self::Commit(plan) => {
                commit::apply(&plan, &own)?;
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
            let reason = self.project().commit_refusal();
            self.git_error(reason.unwrap_or_else(|| STALE.into()));
            cx.notify();
        }
    }

    pub fn git_error(&mut self, error: impl Into<String>) {
        if let Some((message, _)) = self
            .picker
            .as_mut()
            .and_then(|p| p.shown_mut::<CommitMessage>())
        {
            message.error = Some((self.field.revision(), error.into()));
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
                app.project_mut().changes.git_writing = true;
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
                p.changes.git_writing = false;
                p.changes.stale = true;
                let refresh = active
                    && p.dock == Some(Dock::Changes)
                    && p.changes.scope == target.scope
                    && p.changes.reference.is_none();
                let editing = active
                    && matches!(request, Request::Commit(..))
                    && app.field.revision() == revision
                    && app
                        .picker
                        .as_ref()
                        .and_then(|p| p.shown::<CommitMessage>())
                        .is_some();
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::changes::tests::Repo;

    fn lines(count: usize) -> String {
        (1..=count).map(|n| format!("tide {n}\n")).collect()
    }

    fn reviewing(repo: &Repo, scope: Scope, path: &str) -> Project {
        let mut p = Project::open(&repo.0).unwrap();
        p.dock = Some(Dock::Changes);
        p.changes.scope = scope;
        let snapshot = super::super::inspect_scope(&repo.0, scope).unwrap();
        p.changes.patch = snapshot.files.iter().position(|f| f.path == path);
        p.changes.snapshot = Some(Ok(snapshot));
        p
    }

    fn long_edit() -> Repo {
        let repo = Repo::new();
        repo.git(&["config", "user.name", "Test"]);
        repo.git(&["config", "user.email", "test@example.invalid"]);
        repo.write("long.txt", &lines(3000));
        repo.commit();
        let edited = lines(3000).replace("tide 7\n", &lines(500));
        repo.write("long.txt", &edited.replace("tide 2900\n", "ebb\n"));
        repo
    }

    #[test]
    fn a_change_of_several_pages_can_be_staged_and_committed() {
        #[cfg(windows)]
        let _kept = crate::changes::starter::keep();
        let repo = long_edit();
        let p = reviewing(&repo, Scope::Unstaged, "long.txt");
        assert!(p.open_patch().unwrap().pages.count() > 1);
        let request = Request::File(p.index_target(1).expect("no way to stage it"));
        request.prepare().ok().unwrap().apply().unwrap();
        assert_eq!(repo.git(&["diff", "--name-only"]), "");

        let p = reviewing(&repo, Scope::Staged, "long.txt");
        let target = p.commit_target(1).expect("no way to commit it");
        let request = Request::Commit(target, "feat: move the tide".into());
        request.prepare().ok().unwrap().apply().unwrap();
        assert_eq!(repo.git(&["status", "--short"]), "");
        assert_eq!(
            repo.git(&["log", "-1", "--format=%s"]),
            "feat: move the tide"
        );
    }

    #[test]
    fn a_change_on_a_later_page_after_the_review_is_never_staged_or_committed() {
        let repo = long_edit();
        let p = reviewing(&repo, Scope::Unstaged, "long.txt");
        let request = Request::File(p.index_target(1).expect("no way to stage it"));
        let edit = |from: &str, to: &str| {
            let text = std::fs::read_to_string(repo.0.join("long.txt")).unwrap();
            repo.write("long.txt", &text.replace(from, to));
        };
        edit("ebb\n", "flood\n");
        assert_eq!(request.prepare().err().unwrap(), STALE);
        edit("flood\n", "ebb\n");
        repo.git(&["add", "long.txt"]);
        let p = reviewing(&repo, Scope::Staged, "long.txt");
        let target = p.commit_target(1).expect("no way to commit it");
        let request = Request::Commit(target, "feat: move the tide".into());
        // An edit that is not staged is no part of the commit.
        edit("ebb\n", "flood\n");
        assert!(request.prepare().is_ok());
        repo.git(&["add", "long.txt"]);
        assert_eq!(request.prepare().err().unwrap(), STALE);
    }

    #[test]
    fn a_file_that_cannot_be_staged_says_why_and_is_named() {
        let repo = Repo::new();
        let wide = "w".repeat(super::super::PREVIEW_WIDTH);
        for (path, text) in [
            ("wide.txt", format!("{wide}\n")),
            ("held.txt", format!("password=synthetic\n{}", lines(900))),
            ("notes.txt", lines(3)),
        ] {
            repo.write(path, "old\n");
            repo.git(&["add", path]);
            repo.git(&["commit", "-qm", path]);
            repo.write(path, &text);
        }
        std::fs::write(repo.0.join("data.bin"), "old\n").unwrap();
        repo.git(&["add", "data.bin"]);
        repo.git(&["commit", "-qm", "data"]);
        std::fs::write(repo.0.join("data.bin"), b"a\0b").unwrap();
        let blocked = [
            ("data.bin", "can’t be shown as text"),
            (
                "held.txt",
                "may contain credentials and only its first page is shown",
            ),
            ("wide.txt", "has a line too long to show whole"),
        ];
        for (path, why) in blocked {
            let mut p = reviewing(&repo, Scope::Unstaged, path);
            let expected = format!("Can’t stage {path} here because it {why}.");
            assert_eq!(p.index_refusal(), Some(expected));
            assert!(p.index_target(1).is_none());
            p.changes.scope = Scope::All;
            let expected = format!("To stage {path}, choose Unstaged.");
            assert_eq!(p.index_refusal(), Some(expected));
        }
        let mut p = reviewing(&repo, Scope::Unstaged, "notes.txt");
        assert!(p.index_target(1).is_some() && p.index_refusal().is_none());
        p.select("notes.txt").unwrap();
        p.edit("draft".into());
        p.dock = Some(Dock::Changes);
        let expected = "Can’t stage notes.txt here because it has unsaved edits.";
        assert_eq!(p.index_refusal().unwrap(), expected);
        assert!(p.index_target(1).is_none());

        // What cannot be used now is said before what cannot be used here.
        let mut p = reviewing(&repo, Scope::Unstaged, "notes.txt");
        type Set = fn(&mut Project);
        let set: [(Set, &str); 5] = [
            (
                |p| {
                    p.changes
                        .snapshot
                        .as_mut()
                        .unwrap()
                        .as_mut()
                        .unwrap()
                        .truncated = true
                },
                "Can’t stage notes.txt here because this list is partial.",
            ),
            (
                |p| p.changes.stale = true,
                "Refresh before you stage notes.txt.",
            ),
            (
                |p| p.changes.inspecting = true,
                "Can’t stage notes.txt while Axio compares the files.",
            ),
            (
                |p| p.changes.git_writing = true,
                "Can’t stage notes.txt while Git is working.",
            ),
            (|p| p.dock = None, ""),
        ];
        for (set, expected) in set {
            set(&mut p);
            assert_eq!(p.index_refusal().unwrap_or_default(), expected);
            assert!(p.index_target(1).is_none());
        }

        repo.git(&["add", "-A"]);
        let p = reviewing(&repo, Scope::Staged, "wide.txt");
        let expected = "Can’t unstage wide.txt here because it has a line too long to show whole.";
        assert_eq!(p.index_refusal().unwrap(), expected);
        assert_eq!(
            p.commit_refusal().unwrap(),
            "Can’t commit here because data.bin can’t be shown as text, and 2 more files can’t be committed here either."
        );
        assert!(p.commit_target(1).is_none());
        repo.git(&["reset", "-q", "data.bin", "held.txt"]);
        let p = reviewing(&repo, Scope::Staged, "notes.txt");
        assert_eq!(
            p.commit_refusal().unwrap(),
            "Can’t commit here because wide.txt has a line too long to show whole."
        );
        repo.git(&["reset", "-q", "wide.txt"]);
        let p = reviewing(&repo, Scope::Staged, "notes.txt");
        assert!(p.commit_refusal().is_none() && p.commit_target(1).is_some());
        // An error after the question names the file too.
        let request = Request::File(p.index_target(1).unwrap());
        repo.git(&["reset", "-q", "notes.txt"]);
        assert_eq!(
            request.prepare().err().unwrap(),
            "notes.txt: Nothing is staged for this file."
        );
    }
}
