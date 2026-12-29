use super::*;
use crate::{Axio, Context, PromptLevel, Window, ask, group, ui};
use std::collections::BTreeSet;

const SAVED: &str = "Recovery on";
const SKIPPED: &str = "Some drafts skipped";
const FAILED: &str = "Recovery failed";
// More names would push a question's buttons off a small screen.
const LISTED: usize = 8;

impl Project {
    pub fn check_recovery(&mut self) {
        let Ok(data) = data_dir() else { return };
        self.organization_unavailable = self.open_organization(&data, now()).is_err();
        self.check_queues(&data, now());
        if !Store::available(&data, &self.root) {
            return;
        }
        // Opening the folder is a chance to prune expired copies, never to
        // load their text into any editor or opt this window in.
        self.recoverable =
            Store::open(&data, &self.root, now()).is_err() || Store::available(&data, &self.root);
    }

    pub(super) fn enable_recovery(
        &mut self,
        data: &Path,
        restore: bool,
        layout: Option<Panes>,
    ) -> io::Result<usize> {
        if self.drafts.is_some() {
            return Err(reject());
        }
        let mut store = Store::open(data, &self.root, now())?;
        if !restore && (!store.entries.is_empty() || store.layout.is_some()) {
            self.recoverable = true;
            return Err(reject());
        }
        let count = store.restore(self)?;
        store.layout_enabled = layout.is_some();
        if layout.is_some() {
            self.panes = layout;
            if let Some((state, _)) = &store.layout {
                // These cursors belong to the text that a draft just replaced.
                for name in store.entries.keys().filter_map(|k| k.strip_prefix("f:")) {
                    self.positions.remove(name);
                }
                state.restore(self);
            }
        }
        self.recoverable = false;
        self.keep_only(if layout.is_some() {
            Keep::Layout
        } else {
            Keep::Drafts
        });
        self.drafts = Some(Recovery {
            store: Arc::new(Mutex::new(store)),
            label: "Saving drafts…",
            excluded: Excluded::default(),
            shared: false,
        });
        Ok(count)
    }
    /// Saves for the last time and leaves the copies where they are, unless
    /// the project has a choice of its own.
    pub(super) fn stop_shared_copies(&mut self, data: &Path) -> io::Result<()> {
        if !self.drafts.as_ref().is_some_and(|d| d.shared) {
            return Ok(());
        }
        let saved = self.flush_recovery(true);
        self.drafts = None;
        self.panes = None;
        self.recoverable = Store::available(data, &self.root);
        saved.map(|_| ())
    }
    pub(super) fn set_layout(&mut self, panes: Option<Panes>) -> io::Result<usize> {
        let active = self.drafts.as_ref().ok_or_else(reject)?;
        let mut store = active.store.lock().map_err(|_| reject())?;
        if store.closed {
            return Err(reject());
        }
        let previous = self.panes;
        self.panes = panes;
        match store.update(Batch::collect(self), now()) {
            Ok(n) => {
                store.layout_enabled = panes.is_some();
                drop(store);
                self.drafts.as_mut().unwrap().shared = false;
                self.keep_only(if panes.is_some() {
                    Keep::Layout
                } else {
                    Keep::Drafts
                });
                Ok(n)
            }
            Err(e) => {
                self.panes = previous;
                Err(e)
            }
        }
    }
    pub fn load_follow_up(&mut self, item: Option<&project::Queued>) -> Result<(), &'static str> {
        let loaded = match item {
            Some(item) => self.chat_mut().load_queued(item),
            None => self.chat_mut().recall_next(),
        }?;
        // A saved item must reach the draft store before its queue copy
        // disappears. A successful batch can still skip this particular chat.
        if let (Some(queues), Some(drafts)) = (&self.queues, &self.drafts)
            && queues.contains(&loaded)
            && !self.flush_recovery(false).is_ok_and(|skipped| {
                skipped == 0
                    || drafts.store.lock().is_ok_and(|store| {
                        let slot = self.prompt_slot(self.selected);
                        store.entries.contains_key(&format!("p:{slot}"))
                    })
            })
        {
            let chat = self.chat_mut();
            chat.clear_draft();
            chat.follow_ups.insert(item.map_or(0, |i| i.index), loaded);
            return Err("Follow-up kept in the queue. Check draft recovery and try again.");
        }
        Ok(())
    }

    pub fn finish_recovery(&mut self) {
        let _ = self.close_queues(now());
        let _ = self.flush_recovery(true);
        // A late quit callback must never save an already cleared workspace,
        // even if the last write failed.
        self.drafts = None;
    }

    pub fn flush_recovery(&self, closing: bool) -> io::Result<usize> {
        let Some(active) = &self.drafts else {
            return Ok(0);
        };
        let mut store = active.store.lock().map_err(|_| reject())?;
        let skipped = self.write_recovery(&mut store, closing)?;
        store.closed = closing;
        Ok(skipped)
    }
    fn write_recovery(&self, store: &mut Store, closing: bool) -> io::Result<usize> {
        if store.closed {
            return Err(reject());
        }
        let skipped = store.update(Batch::collect(self), now())?;
        if closing && !store.layout_enabled && store.entries.is_empty() && store.layout.is_none() {
            // Keep the user's choice through a clean close, without any
            // project path, layout, prompt or edit in the record.
            store.version = store.replace(
                &serde_json::json!({"project":store.id(),"version":1,"edits":{},"drafts_only":now()}),
                MAX_DISK,
            )?;
        }
        Ok(skipped)
    }
    pub(super) fn forget(&mut self, data: &Path) -> io::Result<()> {
        if let Some(active) = &self.drafts {
            active.store.lock().map_err(|_| reject())?.erase()?;
        } else if Store::available(data, &self.root) {
            Store::lock(data, &self.root)?.erase()?;
        }
        self.drafts = None;
        self.panes = None;
        self.recoverable = false;
        self.keep_only(Keep::Nothing);
        Ok(())
    }
    fn removable(&self) -> bool {
        !self.root.as_os_str().is_empty() && self.in_the_way().is_none()
    }
    /// What has to end before this project can close.
    pub fn in_the_way(&self) -> Option<&'static str> {
        Some(if self.work.running() {
            "an agent is working"
        } else if self.work.terminals.running() {
            "a terminal is open"
        } else if self.git_writing {
            "Git is still writing"
        } else if self.loading || self.comparing || self.inspecting {
            "Axio is still reading"
        } else {
            return None;
        })
    }
    /// Unsaved work that closing this project would lose, or may.
    fn closing_loses(&self, unavailable: bool) -> Option<&'static str> {
        Some(if unavailable {
            "An open file is unavailable on disk. Save a copy before closing. Work without recovery copies will be lost."
        } else if !self.dirty() {
            return None;
        } else if self.loses_follow_ups() {
            "Queued follow-ups, drafts and edits without recovery copies will be lost."
        } else if self.drafts.is_none() {
            "Draft recovery is off. Unsaved edits and drafts will be lost. Follow-up copies stay on disk."
        } else if self.loses_pictures() {
            "Pictures in drafts are not kept. Recovery stays on disk. Any other unsaved work without a recovery copy will be lost."
        } else {
            "Recovery stays on disk. Any unsaved work without a recovery copy will be lost."
        })
    }
    #[cfg(test)]
    pub(super) fn close_preserving_data(&mut self) -> Result<(), usize> {
        close_together(std::slice::from_mut(self), &[0])
    }
    pub(super) fn remove(&mut self, data: &Path) -> io::Result<()> {
        if !self.removable() {
            return Err(reject());
        }
        if let Some(active) = &self.organization {
            active.preflight()?;
        }
        let mut inactive = self.inactive_organization(data)?;
        if let Some(store) = &inactive {
            store.preflight_erase()?;
        }
        let queues = self.preflight_queues(data)?;
        recent::forget(data, &self.root, now())?;
        self.forget(data)?;
        self.erase_queues(queues)?;
        if let Some(active) = &mut self.organization {
            active.erase()?;
        } else if let Some(store) = &mut inactive {
            store.erase()?;
        }
        // Never recycle a project number. Delayed UI actions and background
        // work in other projects must keep pointing at the same rows.
        *self = Project::default();
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Manage {
    Remove,
    SwitchLayout,
    Forget,
    Keep { layout: bool },
}

/// What a project offers about its recovery copies, by whether they are kept
/// now, with the layout, and whether there are some to recover.
pub(super) fn recovery_offers(on: bool, layout: bool, available: bool) -> Vec<ask::Offer<Manage>> {
    let drafts = Some(Manage::Keep { layout: false });
    let both = Some(Manage::Keep { layout: true });
    let mut offers = vec![(None, "Cancel")];
    offers.extend(match (on, available) {
        (true, _) => vec![
            (
                Some(Manage::SwitchLayout),
                if layout {
                    "Switch to drafts only"
                } else {
                    "Include layout"
                },
            ),
            (Some(Manage::Forget), "Turn off and delete"),
        ],
        (false, true) => vec![
            (drafts, "Recover drafts only"),
            (both, "Recover drafts + layout"),
            (Some(Manage::Forget), "Delete copies"),
        ],
        (false, false) => vec![(drafts, "Drafts only"), (both, "Drafts + layout")],
    });
    offers
}

/// Asks about closing these projects, the one on screen first. Those in
/// `unavailable` have an open file that is gone from the disk.
pub(super) fn closing_question(
    projects: &[Project],
    which: &[usize],
    unavailable: &BTreeSet<usize>,
) -> (String, String) {
    const STAYS: &str =
        "Recovery copies, recent projects and the names and pins of chats will stay on disk.";
    let label = |i| ui::project_label(projects, i);
    let loses = |i: usize| projects[i].closing_loses(unavailable.contains(&i));
    let root = projects[which[0]].root.display();
    let [only] = which else {
        let mut detail = group::closes_with(projects, which);
        let losses: Vec<_> = which.iter().filter_map(|&i| Some((i, loses(i)?))).collect();
        for &(i, loss) in losses.iter().take(LISTED) {
            detail.push_str(&format!("\n\n{}: {loss}", label(i)));
        }
        if losses.len() > LISTED {
            let more = losses.len() - LISTED;
            detail.push_str(&format!("\n\n{more} more have unsaved work as well."));
        } else if losses.is_empty() {
            detail.push_str(&format!("\n\n{STAYS}"));
        }
        return (format!("Close {root} and its worktrees?"), detail);
    };
    let detail = loses(*only).unwrap_or(STAYS);
    if group::branch(projects, *only).is_none() {
        return (format!("Close {root}?"), detail.into());
    }
    let title = format!("Close the worktree {}?", label(*only));
    let stays = "The project stays open. The worktree’s folder and branch stay on disk.";
    (title, format!("{root}\n\n{stays} {detail}"))
}

/// Closes all of these projects, or none and says which one was in the way.
/// Recovery copies stay.
pub(super) fn close_together(projects: &mut [Project], which: &[usize]) -> Result<(), usize> {
    if let Some(&i) = which.iter().find(|&&i| !projects[i].removable()) {
        return Err(i);
    }
    // Queue writes are synchronous. Keep their lease usable if flushing
    // drafts fails and these projects have to stay open.
    for &i in which {
        projects[i].save_queues(now()).map_err(|_| i)?;
    }
    let drafts = which
        .iter()
        .filter_map(|&i| Some((i, projects[i].drafts.as_ref()?)));
    let stores: Vec<_> = drafts.map(|(i, r)| (i, r.store.clone())).collect();
    // A worker that finds its store closed stops saving for good. Hold each
    // one until all are written, so that none looks closed if another fails.
    let mut held = Vec::new();
    for (i, store) in &stores {
        let mut store = store.lock().map_err(|_| *i)?;
        projects[*i]
            .write_recovery(&mut store, true)
            .map_err(|_| *i)?;
        held.push(store);
    }
    for mut store in held {
        store.closed = true;
    }
    for &i in which {
        projects[i] = Project::default();
    }
    Ok(())
}

impl Axio {
    /// Asks before it closes the project on screen. A main folder takes its
    /// open worktrees with it. A worktree closes alone.
    pub fn close_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.decision_pending(window) {
            return;
        }
        let owner = self.index;
        if owner == 0 {
            self.fail("Open a project first.");
            return;
        }
        let which = group::members(&self.projects, owner);
        if !self.can_close(&which) {
            return;
        }
        for &i in &which {
            let _ = self.projects[i].save_queues(now());
        }
        let (mut unavailable, mut gone) = (BTreeSet::new(), BTreeSet::new());
        for &i in &which {
            for path in self.projects[i].unavailable_files() {
                unavailable.insert(path);
                gone.insert(i);
            }
        }
        let (title, detail) = closing_question(&self.projects, &which, &gone);
        let close = if group::branch(&self.projects, owner).is_some() {
            "Close worktree"
        } else {
            "Close project"
        };
        let offers = vec![(None, "Keep open"), (Some(()), close)];
        let answer = ask::choose(PromptLevel::Warning, &title, &detail, offers, window, cx);
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let close = answer.await.is_some();
            let _ = this.update_in(cx, move |app, window, cx| {
                app.confirming = false;
                if close && owner == app.index {
                    app.capture();
                    if group::members(&app.projects, owner) == which {
                        app.leave_project(None, &unavailable, window, cx);
                    } else {
                        app.fail(
                            "The project’s open worktrees changed. Nothing was closed. Try again.",
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    // Says what is in the way of closing, by name.
    fn can_close(&mut self, which: &[usize]) -> bool {
        let busy: Vec<_> = which
            .iter()
            .filter_map(|&i| Some((i, self.projects[i].in_the_way()?)))
            .map(|(i, why)| format!("{}: {why}.", ui::project_label(&self.projects, i)))
            .collect();
        if busy.is_empty() {
            return true;
        }
        let more = match busy.len().saturating_sub(LISTED) {
            0 => String::new(),
            more => format!(" And {more} more."),
        };
        let shown = busy[..busy.len().min(LISTED)].join(" ");
        self.fail(format!("Nothing was closed. {shown}{more}"));
        false
    }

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
             Include layout to reopen up to 16 tabs and restore paths, cursors and pane sizes. \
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
        let offers = if remove {
            vec![(None, "Cancel"), (Some(Manage::Remove), "Remove project")]
        } else {
            recovery_offers(on, layout, available)
        };
        let decision = ask::choose(PromptLevel::Warning, title, &message, offers, window, cx);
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
                    Manage::Remove => app.leave_project(Some(&data), &unavailable, window, cx),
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

    fn leave_project(
        &mut self,
        remove_from: Option<&Path>,
        unavailable: &BTreeSet<std::path::PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let i = self.index;
        let which = match remove_from {
            Some(_) => vec![i],
            None => group::members(&self.projects, i),
        };
        if which
            .iter()
            .flat_map(|&i| self.projects[i].unavailable_files())
            .any(|path| !unavailable.contains(&path))
        {
            self.fail("A file became unavailable. Project kept open. Save a copy before closing.");
            return;
        }
        let home = group::home(&self.projects, i);
        // The editors keep undo steps by these names.
        let mut kept = Vec::new();
        for &i in &which {
            let p = &self.projects[i];
            let files = p.buffers.keys().chain(p.closed.iter().map(|tab| &tab.path));
            let files: Vec<_> = files.map(|path| format!("file {i} {path}")).collect();
            kept.push((i, p.work.chats.len(), files));
        }
        let failed = match remove_from {
            Some(data) => self.project_mut().remove(data).map_err(|_| i),
            None => close_together(&mut self.projects, &which),
        };
        if let Err(at) = failed {
            if self.can_close(&which) {
                self.fail(format!(
                    "{} kept. Check the recovery folder.",
                    ui::project_label(&self.projects, at)
                ));
            }
            return;
        }
        if let Some(data) = remove_from {
            self.recent = recent::load(data, now()).unwrap_or_default();
        }
        let open = |i: &usize| !self.projects[*i].root.as_os_str().is_empty();
        self.index = Some(home)
            .filter(open)
            .or_else(|| (0..self.projects.len()).rfind(open))
            .unwrap_or(0);
        self.archived = false;
        self.display(window, cx);
        for (i, chats, files) in kept {
            for n in 0..chats {
                self.editor.forget(&format!("chat {i} {n}"));
            }
            for file in files {
                self.document.forget(&file);
            }
        }
        self.tell(if remove_from.is_some() {
            "Project removed from this window.".into()
        } else if home != i {
            "Worktree closed. Its folder and branch stay on disk.".into()
        } else if let more @ 1.. = which.len() - 1 {
            let s = if more == 1 { "" } else { "s" };
            format!("Project closed with {more} worktree{s}.")
        } else {
            "Project closed.".to_owned()
        });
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
                if layout && restore && let Some(panes) = self.project().panes {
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
        if self.project().loading {
            self.tell("Wait for history to finish loading.");
            return;
        }
        let index = self.index;
        let p = self.project();
        let root = p.root.clone();
        if p.organized_keys().is_empty() && !p.organization_unavailable {
            self.tell("Axio keeps names, pins and archived chats here once you choose one.");
            cx.notify();
            return;
        }
        let detail = format!(
            "{}\n\nRemove the names, pins and archive choices Axio keeps for this project. Open chats keep them until you close the window. Saved chats and drafts stay.",
            root.display()
        );
        let choice = ask::choose(
            PromptLevel::Warning,
            "Delete saved names and pins?",
            &detail,
            vec![(None, "Cancel"), (Some(()), "Delete")],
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
                    || app.project().loading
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
