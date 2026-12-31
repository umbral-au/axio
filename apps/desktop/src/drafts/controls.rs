use super::*;
use crate::{Axio, Context, Window, decision, group};
use std::collections::BTreeSet;

const SAVED: &str = "Recovery on";
const SKIPPED: &str = "Some drafts skipped";
const FAILED: &str = "Recovery failed";

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Manage {
    Remove,
    SwitchLayout,
    Forget,
    Keep { layout: bool },
}

/// What a project offers about its recovery copies, by whether they are kept
/// now, with the layout, and whether there are some to recover.
pub(super) fn recovery_answers(
    on: bool,
    layout: bool,
    available: bool,
) -> Vec<(&'static str, Manage)> {
    let drafts = Manage::Keep { layout: false };
    let both = Manage::Keep { layout: true };
    match (on, available) {
        (true, _) => vec![
            (
                if layout {
                    "Switch to drafts only"
                } else {
                    "Include layout"
                },
                Manage::SwitchLayout,
            ),
            ("Turn off and delete", Manage::Forget),
        ],
        (false, true) => vec![
            ("Recover drafts only", drafts),
            ("Recover drafts + layout", both),
            ("Delete copies", Manage::Forget),
        ],
        (false, false) => vec![("Drafts only", drafts), ("Drafts + layout", both)],
    }
}

impl Axio {
    pub fn manage_drafts(&mut self, remove: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.decision_pending(window) {
            return;
        }
        if self.index == 0 {
            self.fail("Open a project first.");
            return;
        }
        if remove && !self.project().removable() {
            self.fail("Finish the project’s tasks and close its terminal first.");
            return;
        }
        let i = self.index;
        let p = self.project();
        let root = p.root.clone();
        let on = p.drafts.is_some();
        let available = p.recoverable;
        let layout = p.panes.is_some();
        let storage = if cfg!(windows) {
            "encrypted for this Windows user"
        } else {
            "as unencrypted text"
        };
        let recovery = format!(
            "Store unsent prompts and unsaved edits {storage} in Axio’s data folder. \
             Copies expire after seven days and are cleaned up on next open. \
             Large or sensitive drafts may be skipped. Some secrets can still be saved.\n\n\
             Include layout to reopen up to 16 tabs and restore paths, cursors and, until you choose your own, pane sizes. \
             Drafts only removes saved layout data. Recovery never sends or saves your edits."
        );
        let (title, detail) = if remove {
            (
                "Remove project from this window?",
                "Discard this project’s open drafts, chats, queued follow-ups and local copies, including the recent shortcut and the names and pins of its chats. Project files and saved sessions stay on disk.",
            )
        } else if on {
            (
                "Manage project recovery",
                if layout {
                    "Switching to drafts only removes saved paths, cursors and pane sizes. Turning off recovery deletes all copies. Your current edits stay open."
                } else {
                    recovery.as_str()
                },
            )
        } else {
            ("Keep recovery copies on this device?", recovery.as_str())
        };
        let mut message = format!("{}\n\n{detail}", root.display());
        let mut unavailable = BTreeSet::new();
        if remove {
            unavailable.extend(p.unavailable_files());
            if !unavailable.is_empty() {
                message.push_str("\n\nAn open file is unavailable on disk. Save a copy before removing this project.");
            }
            if group::members(&self.projects, i).len() > 1 {
                message.push_str("\n\nIts worktrees stay open, each as a project of its own.");
            }
        }
        if let Some(active) = p.drafts.as_ref().filter(|r| r.excluded.count() > 0) {
            message = format!("{message}\n\n{}", active.excluded.message());
        }
        let answers = if remove {
            vec![("Remove project", Manage::Remove)]
        } else {
            recovery_answers(on, layout, available)
        };
        let decision = decision::ask(title, &message, answers, window, cx);
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let choice = decision.await;
            let _ = this.update_in(cx, move |app, window, cx| {
                app.confirming = false;
                let Some(choice) = choice else { return };
                if app.index != i
                    || app.project().root != root
                    || app.project().panes.is_some() != layout
                    || app.project().drafts.is_some() != on
                    || app.project().recoverable != available
                {
                    return;
                }
                app.capture();
                let Ok(data) = data_dir() else {
                    app.fail("Axio needs an absolute data folder for recovery.");
                    return;
                };
                match choice {
                    Manage::Remove => app.leave_project(&[i], Some(&data), &unavailable, window, cx),
                    Manage::SwitchLayout => {
                        let panes = (!layout).then(|| app.current_panes());
                        match app.project_mut().set_layout(panes) {
                            Ok(0) if layout => app.tell("Keeping drafts only. Saved layout removed."),
                            Ok(0) => app.tell("Saving drafts and workspace layout."),
                            Ok(_) => app.tell("Recovery changed. Some drafts were skipped."),
                            Err(_) => app.fail("Could not change recovery. Your previous setting is still in effect."),
                        }
                    }
                    Manage::Forget => {
                        if app.project_mut().forget(&data).is_err() {
                            app.fail("Could not delete recovery copies. Check the folder and any other open window.");
                        } else {
                            app.tell("Recovery off. Copies deleted. Current edits kept.");
                        }
                    }
                    Manage::Keep { layout } => {
                        app.begin_recovery(&data, available, layout, window, cx);
                    }
                }
                cx.notify();
            });
        }).detach();
    }

    pub(crate) fn begin_recovery(
        &mut self,
        data: &Path,
        restore: bool,
        layout: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let panes = layout.then(|| self.current_panes());
        match self.project_mut().enable_recovery(data, restore, panes) {
            Err(_) => self.fail("Recovery paused. Check for unsaved edits, missing files, another window or an unsafe recovery folder."),
            Ok(n) => {
                if layout
                    && restore
                    && self.takes_copied_sizes()
                    && let Some(panes) = self.project().panes
                {
                    self.apply_panes(panes);
                }
                if n > 0 || (layout && restore) {
                    self.archived = false;
                    self.display(window, cx);
                    if n > 0 {
                        self.tell(format!("Recovered {n} drafts. Review before saving or sending."));
                    } else {
                        self.tell("Workspace recovery enabled. Unavailable files were skipped.");
                    }
                } else {
                    self.tell("Recovery enabled for this project in this window.");
                }
                self.watch_drafts(self.index, window, cx);
            }
        }
    }

    fn recovery_status(
        &mut self,
        i: usize,
        label: &'static str,
        excluded: Excluded,
        cx: &mut Context<Self>,
    ) {
        let Some(active) = &mut self.projects[i].drafts else {
            return;
        };
        if active.label == label && active.excluded == excluded {
            return;
        }
        let message = excluded.message();
        active.label = label;
        active.excluded = excluded;
        if i == self.index {
            if label == FAILED {
                self.fail("Could not save recovery copies. Save your edits separately.");
            }
            if label == SKIPPED {
                self.tell(message);
            }
        }
        cx.notify();
    }

    pub fn watch_drafts(&self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let lease = Arc::downgrade(&self.projects[i].drafts.as_ref().unwrap().store);
        cx.spawn_in(window, async move |this, cx| {
            loop {
                let Ok(Some(batch)) = this.update_in(cx, |app, _, _| {
                    if i == app.index {
                        app.capture_layout();
                    }
                    let p = &app.projects[i];
                    p.drafts
                        .as_ref()
                        .filter(|r| lease.ptr_eq(&Arc::downgrade(&r.store)))
                        .map(|_| Batch::collect(p))
                }) else {
                    break;
                };
                let worker = lease.clone();
                let saved = cx
                    .background_executor()
                    .spawn(async move {
                        let store = worker.upgrade()?;
                        let mut store = store.lock().ok()?;
                        if store.closed {
                            return None;
                        }
                        let saved = if store.accepts(&batch) {
                            store.update(batch, now())
                        } else {
                            Ok(store.excluded.count())
                        };
                        Some(match saved {
                            Ok(0) => (SAVED, Excluded::default()),
                            Ok(_) => (SKIPPED, store.excluded.clone()),
                            Err(_) => (FAILED, Excluded::default()),
                        })
                    })
                    .await;
                let Some((label, excluded)) = saved else {
                    break;
                };
                if this
                    .update_in(cx, |app, _, cx| {
                        if lease.strong_count() > 0 {
                            app.recovery_status(i, label, excluded, cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(2))
                    .await;
            }
        })
        .detach();
    }
}

impl Axio {
    pub fn remember_current(&mut self, index: usize) {
        let kept =
            data_dir().and_then(|data| self.project_mut().remember_chat(&data, index, now()));
        match kept {
            Ok(false) => {}
            Ok(true) => self.tell("That name may contain sensitive text. It stays in this window."),
            Err(_) => self.fail(
                "Chat changes kept in this window only. Check storage, or remove some if 1,024 chats here have a name or pin.",
            ),
        }
    }

    pub fn manage_organization(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.index == 0 || self.decision_pending(window) {
            return;
        }
        if self.project().history.loading {
            self.tell("Wait for history to finish loading.");
            return;
        }
        let index = self.index;
        let p = self.project();
        let root = p.root.clone();
        if p.organized_chats() == 0 && !p.organization_unavailable {
            self.tell("Axio keeps names, pins and archived chats here once you choose one.");
            cx.notify();
            return;
        }
        let detail = format!(
            "{}\n\nRemove the names, pins and archive choices Axio keeps for this project. Open chats keep them until you close the window. Saved chats and drafts stay.",
            root.display()
        );
        let choice = decision::ask(
            "Delete saved names and pins?",
            &detail,
            vec![("Delete", ())],
            window,
            cx,
        );
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let accepted = choice.await.is_some();
            let _ = this.update_in(cx, move |app, _, cx| {
                app.confirming = false;
                if !accepted
                    || app.index != index
                    || app.project().root != root
                    || app.project().history.loading
                {
                    return;
                }
                let deleted =
                    data_dir().and_then(|data| app.project_mut().forget_organization(&data));
                match deleted {
                    Ok(()) => app.tell("Saved names and pins deleted. Open chats keep theirs."),
                    Err(_) => app.fail("Could not delete saved names and pins. Check for another window or changed data."),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
