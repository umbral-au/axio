//! Review the latest saved file-tool edits independently of Git's working tree.
use crate::agent::review_text::visible;
use crate::markdown::{self, Block, Kind, Run};
use crate::{Axio, project, saved, work};
use gpui::{Context, PromptButton, PromptLevel, Window};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub enum Action {
    Review,
    Hide,
    Undo,
}

impl Action {
    fn href(self, run: u64) -> String {
        let verb = match self {
            Self::Review => "turn-files",
            Self::Hide => "hide-files",
            Self::Undo => "undo-files",
        };
        format!("axio:{verb}/{run}")
    }

    pub fn parse(href: &str, run: u64) -> Option<Self> {
        [Self::Review, Self::Hide, Self::Undo]
            .into_iter()
            .find(|a| a.href(run) == href)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Target {
    pub run: u64,
    pub root: PathBuf,
    pub session: String,
    pub receipt: String,
}

struct File {
    path: String,
    diff: String,
    created: bool,
    ready: bool,
}

pub struct Review {
    files: Vec<File>,
    confirm: Option<String>,
}

pub fn digest(value: &Value) -> Option<String> {
    let s = value.as_str()?;
    (s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f')))
    .then(|| s.to_owned())
}

impl Review {
    fn parse(value: Value) -> Option<Self> {
        let rows = value.get("files")?.as_array()?;
        if !(1..=32).contains(&rows.len()) {
            return None;
        }
        let mut left = 32 * 1024usize;
        let mut files = Vec::new();
        for row in rows {
            let raw = row["path"].as_str()?;
            let diff = row["diff"].as_str()?;
            left = left.checked_sub(raw.len() + diff.len())?;
            if raw.len() > 512
                || !visible(raw, false)
                || !project::visible(Path::new(raw))
                || !visible(diff, true)
            {
                return None;
            }
            let path = project::relative_name(Path::new(raw));
            if files.iter().any(|f: &File| f.path == path) {
                return None;
            }
            files.push(File {
                path,
                diff: diff.into(),
                created: row["created"].as_bool()?,
                ready: row["ready"].as_bool()?,
            });
        }
        let confirm = match value.get("confirm")? {
            Value::Null => None,
            key if files.iter().all(|f| f.ready) => Some(digest(key)?),
            _ => return None,
        };
        Some(Self { files, confirm })
    }

    pub fn can_undo(&self) -> bool {
        self.confirm.is_some()
    }

    fn detail(&self) -> String {
        let mut msg = String::from(
            "Undo only the file edits shown in this turn. Commands, folders and staged changes will stay as they are.\n",
        );
        for f in &self.files {
            msg.push_str(if f.created {
                "\nDelete created file — "
            } else {
                "\nRestore previous contents — "
            });
            msg.push_str(&f.path);
        }
        msg
    }
}

pub fn blocks(out: &mut Vec<Block>, run: u64, preview: Option<&Review>) {
    let Some(review) = preview else {
        out.push(Block::new(
            Kind::Label,
            vec![Run::link("Review this turn", Action::Review.href(run))],
        ));
        return;
    };
    for f in &review.files {
        let verb = if f.created { "Created" } else { "Edited" };
        let mut header = vec![Run::new(format!("{verb} · {}", f.path), markdown::MUTED)];
        if !f.ready {
            header.push(Run::new(" · Can't safely restore", markdown::WARNING));
        }
        out.push(Block::new(Kind::Label, header));
        out.push(Block::new(Kind::Code, vec![Run::new(&f.diff, 0)]));
    }
    let mut actions = vec![
        Run::link("Hide edits", Action::Hide.href(run)),
        Run::new("   ", 0),
        Run::link("Refresh", Action::Review.href(run)),
        Run::new("   ", 0),
    ];
    actions.push(if review.can_undo() {
        Run::link("Undo file edits…", Action::Undo.href(run))
    } else {
        Run::new(
            "Undo unavailable · couldn't verify every edit",
            markdown::WARNING,
        )
    });
    out.push(Block::new(Kind::Label, actions));
}

impl Target {
    fn command(&self) -> Option<Command> {
        #[cfg(feature = "window-trial")]
        let exe = std::env::var_os("AXIO_TEST_ENGINE")
            .map(PathBuf::from)
            .or_else(|| work::executable().ok())?;
        #[cfg(not(feature = "window-trial"))]
        let exe = work::executable().ok()?;
        let mut command = saved::base(&exe, &self.root);
        // Ctrl-C in Desktop's launching terminal must not interrupt the
        // writer between two files or before recording the undo.
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        command.arg("--desktop-turn");
        Some(command)
    }

    fn read(&self) -> Option<Review> {
        let input = json!(["review", self.session, self.receipt]).to_string();
        let text = saved::run(self.command()?, &[], 256 * 1024, Some(&input), None).ok()?;
        Review::parse(serde_json::from_str(&text).ok()?)
    }

    fn restore(&self, review: &Review) -> Result<String, String> {
        let key = review
            .confirm
            .as_ref()
            .ok_or("Review the file edits again.")?;
        let input = json!(["restore", self.session, self.receipt, key]).to_string();
        // A read can time out. Never kill a writer between restoring the
        // files and recording the outcome in the session.
        let mut child = self
            .command()
            .ok_or("Can't find the Axio engine.")?
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "Couldn't start the file restore.")?;
        let sent = child.stdin.take().unwrap().write_all(input.as_bytes());
        let mut bytes = Vec::new();
        let read = child
            .stdout
            .take()
            .unwrap()
            .take(1025)
            .read_to_end(&mut bytes);
        let exit = child.wait();
        let uncertain = "Couldn't verify the restore. Check the files before continuing.";
        if sent.is_err() || read.is_err() || bytes.len() > 1024 {
            return Err(uncertain.into());
        }
        let status = exit.map_err(|_| uncertain)?;
        if status.code() == Some(1) && bytes.is_empty() {
            return Err("The session or files changed or are busy. Review this turn again.".into());
        }
        let reply: Value = serde_json::from_slice(&bytes).map_err(|_| uncertain)?;
        let count = reply["restored"].as_u64().ok_or(uncertain)?;
        if status.success() && count == review.files.len() as u64 && reply.get("recorded").is_none()
        {
            Ok(format!(
                "Undid file edits in {count} {}.",
                if count == 1 { "file" } else { "files" }
            ))
        } else if let Some(recorded) = reply["recorded"].as_bool() {
            let log = if recorded {
                "Recorded in chat."
            } else {
                "Chat history wasn't updated."
            };
            Err(format!(
                "Restored {count} of {} files. {log} Check the files before continuing.",
                review.files.len()
            ))
        } else {
            Err(uncertain.into())
        }
    }

    fn current(&self, app: &Axio) -> bool {
        let p = app.project();
        app.index != 0
            && self.root == p.root
            && !p.chat().archived
            && p.chat().agent.session.as_ref() == Some(&self.session)
            && p.chat().agent.turn_files().as_ref() == Some(self)
    }

    fn overlaps(&self, root: &Path) -> bool {
        !root.as_os_str().is_empty()
            && (root.starts_with(&self.root) || self.root.starts_with(root))
    }

    fn invalidate(&self, projects: &mut [project::Project]) {
        for p in projects.iter_mut().filter(|p| self.overlaps(&p.root)) {
            p.stale = true;
        }
    }

    fn ready(&self, app: &Axio, review: &Arc<Review>) -> bool {
        if !self.current(app)
            || app.creating_worktree
            || !review.can_undo()
            || !app
                .project()
                .chat()
                .agent
                .turn_review
                .as_ref()
                .is_some_and(|r| Arc::ptr_eq(r, review))
        {
            return false;
        }
        app.projects
            .iter()
            .filter(|p| self.overlaps(&p.root))
            .all(|p| {
                !p.git_writing
                    && !p.work.running()
                    && !review
                        .files
                        .iter()
                        .any(|f| p.has_pending_edit(&self.root.join(&f.path)))
            })
    }
}

impl Axio {
    pub fn turn_files(&mut self, action: Action, run: u64, w: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.project().chat().agent.turn_files() else {
            return;
        };
        if target.run != run || !target.current(self) || self.decision_pending(w) {
            return;
        }
        match action {
            Action::Hide => self.project_mut().chat_mut().agent.turn_review = None,
            Action::Review => {
                self.show_draft(w, cx);
                self.project_mut().chat_mut().agent.turn_review = None;
                let token = Arc::new(());
                let checking = Arc::downgrade(&token);
                self.git_check = Some(token);
                self.tell("Checking this turn’s file edits…");
                let read = cx.background_executor().spawn(async move {
                    let result = target.read();
                    (target, result)
                });
                cx.spawn_in(w, async move |this, cx| {
                    let (target, result) = read.await;
                    let _ = this.update_in(cx, move |app, w, cx| {
                        if checking.upgrade().is_none() {
                            return;
                        }
                        app.git_check = None;
                        if !target.current(app) || app.decision_pending(w) {
                            return;
                        }
                        if let Some(review) = result {
                            app.project_mut().chat_mut().agent.turn_review = Some(Arc::new(review));
                            app.tell(
                                "Showing this turn’s file edits. Command effects are separate.",
                            );
                            app.sync_transcript();
                            app.transcript.latest();
                        } else {
                            app.fail("Can't verify the preview. Check the files in Changes.");
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            Action::Undo => {
                if let Some(review) = self.project().chat().agent.turn_review.clone() {
                    self.confirm_restore(target, review, w, cx);
                }
            }
        }
    }

    fn confirm_restore(
        &mut self,
        target: Target,
        review: Arc<Review>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.capture();
        let stale = "Check for unsaved edits or active work, then review this turn again.";
        if !target.ready(self, &review) {
            self.fail(stale);
            return;
        }
        let answer = w.prompt(
            PromptLevel::Warning,
            "Undo this turn’s file edits?",
            Some(&review.detail()),
            &[
                PromptButton::cancel("Cancel"),
                PromptButton::new("Undo file edits"),
            ],
            cx,
        );
        self.confirming = true;
        cx.spawn_in(w, async move |this, cx| {
            let yes = matches!(answer.await, Ok(1));
            let ready = this.update_in(cx, |app, w, cx| {
                app.confirming = false;
                cx.notify();
                if !yes || app.decision_pending(w) {
                    return false;
                }
                app.capture();
                if !target.ready(app, &review) {
                    app.fail(stale);
                    return false;
                }
                app.restoring_files = true;
                app.tell("Restoring files…");
                true
            });
            if !matches!(ready, Ok(true)) {
                return;
            }
            let (target, outcome) = cx
                .background_executor()
                .spawn(async move {
                    let result = target.restore(&review);
                    (target, result)
                })
                .await;
            let _ = this.update_in(cx, move |app, w, cx| {
                app.restoring_files = false;
                target.invalidate(&mut app.projects);
                if target.current(app) {
                    let agent = &mut app.project_mut().chat_mut().agent;
                    if outcome.is_ok() {
                        agent.forget_turn_files();
                    } else {
                        agent.turn_review = None;
                    }
                    app.refresh_visible(w, cx);
                }
                match outcome {
                    Ok(message) => app.tell(message),
                    Err(error) => app.fail(error),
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

    #[test]
    fn restore_invalidates_overlapping_projects_only() {
        let mut projects: Vec<_> = ["", "app", "app/lib", "app/lib/src", "other"]
            .iter()
            .map(|name| project::Project {
                root: name.into(),
                ..Default::default()
            })
            .collect();
        let target = Target {
            root: "app/lib".into(),
            session: "sample".into(),
            receipt: "a".repeat(64),
            run: 1,
        };
        target.invalidate(&mut projects);
        assert_eq!(
            projects.iter().map(|p| p.stale).collect::<Vec<_>>(),
            [false, true, true, true, false]
        );
    }

    #[cfg(all(unix, feature = "window-trial"))]
    #[test]
    #[ignore = "requires locally built engine"]
    fn restore_is_isolated_from_launching_terminal_interrupts() {
        let dir = project::fixture();
        let target = Target {
            root: dir.to_path_buf(),
            session: "sample".into(),
            receipt: "a".repeat(64),
            run: 1,
        };
        let mut child = target
            .command()
            .unwrap()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id() as libc::pid_t;
        // The engine is blocked reading its private pipe until wait closes stdin.
        let group = unsafe { libc::getpgid(pid) };
        let status = child.wait().unwrap();
        assert!(!status.success());
        assert_eq!(group, pid);
    }

    #[test]
    fn invalid_previews_cannot_offer_undo() {
        let file = json!({"path":"task.txt","created":true,"ready":true,"diff":"+line"});
        let valid = json!({"files":[file],"confirm":"a".repeat(64)});
        assert!(Review::parse(valid.clone()).unwrap().can_undo());
        for (name, value) in [
            ("ready", json!(false)),
            ("path", json!("../task.txt")),
            ("diff", json!("a\u{2060}b")),
            ("diff", json!("x".repeat(32768))),
        ] {
            let mut malformed = valid.clone();
            malformed["files"][0][name] = value;
            assert!(Review::parse(malformed).is_none());
        }
        assert!(Review::parse(json!({"files":[file,file],"confirm":null})).is_none());
        assert!(
            !Review::parse(json!({"files":[file],"confirm":null}))
                .unwrap()
                .can_undo()
        );
        assert!(Review::parse(json!({"files":[file],"confirm":"not a digest"})).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn dirty_alias_cannot_be_bypassed_by_a_different_spelling() {
        let dir = project::fixture();
        let mut p = project::Project::open(&dir).unwrap();
        let path = p.root.join("task.txt");
        std::fs::write(&path, "written").unwrap();
        p.install_text("alias.txt", "written".into());
        std::os::unix::fs::symlink(&path, p.root.join("alias.txt")).unwrap();
        p.buffers.get_mut("alias.txt").unwrap().text = "unsaved".into();
        assert!(!p.has_pending_edit(&p.root.join("another.txt")));
        assert!(p.has_pending_edit(&path));
    }
}
