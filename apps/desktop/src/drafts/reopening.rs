//! Opens the projects of the last window again, keeps the list of them up to date, and asks
//! about that choice.
use super::place::{Found, erase_copies, full, probe, rows};
use super::*;
use crate::storage::place::LIMIT;
use crate::{Axio, Context, Window, decision, saved, work};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(10);

const STORAGE: &str = if cfg!(windows) {
    "encrypted for this Windows user"
} else {
    "as unencrypted text that only your account can open"
};

impl Axio {
    // Reserves a slot for each project so they keep their order however long
    // each folder takes. Returns whether to open them now.
    pub fn find_place(&mut self, cx: &mut Context<Self>) -> bool {
        let Ok(data) = data_dir() else { return false };
        match Place::load(&data, now()) {
            Ok(None) => return false,
            Err(_) => {
                self.place_unavailable = true;
                self.tell("Your projects stay with another Axio window, or their list can’t be read. See Settings.");
                return false;
            }
            Ok(Some(place)) => {
                self.projects.extend(place.rows.iter().map(|row| Project {
                    absent: Some(row.clone()),
                    ..Project::default()
                }));
                self.place = Some(place);
            }
        }
        self.watch_place(cx);
        let stopped = self.place.as_ref().is_some_and(|place| place.opening);
        if stopped {
            self.fail("Axio stopped while opening your projects. Choose Open again to retry.");
        }
        !stopped
    }

    /// Adds to the question about a new worktree that it would be left out of
    /// the next window.
    pub fn note_limit(&self, mut question: String) -> String {
        if self.place.is_some() && full(&self.projects) {
            question.push_str(&format!("\n\nAxio opens at most {LIMIT} projects and worktrees again after it closes, and that many are open. This one will not open again by itself. Close another one first to change that."));
        }
        question
    }

    pub fn absent_projects(&self) -> usize {
        let restoring = self.place.as_ref().is_none_or(|place| place.restoring);
        self.projects
            .iter()
            .filter(|p| p.absent.is_some() && !restoring)
            .count()
    }

    pub fn reopen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(data) = data_dir() else { return };
        if self.absent_projects() == 0 {
            return;
        }
        self.mark_opening();
        let mut left: Vec<_> = self
            .projects
            .iter()
            .enumerate()
            .filter_map(|(i, p)| Some((i, p.absent.clone()?)))
            .collect();
        left.sort_by_key(|(_, row)| !row.shown);
        self.place.as_mut().unwrap().restoring = true;
        let (send, answers) = mpsc::channel();
        for (i, row) in &left {
            let (send, data, path, i) = (send.clone(), data.clone(), row.path.clone(), *i);
            std::thread::spawn(move || {
                let _ = send.send((i, probe(&data, &path)));
            });
        }
        cx.spawn_in(window, async move |this, cx| {
            let started = Instant::now();
            let mut told = false;
            while !left.is_empty() && started.elapsed() < WAIT {
                if let Ok((i, answer)) = answers.try_recv() {
                    left.retain(|(slot, _)| *slot != i);
                    if let Ok(found) = answer
                        && this
                            .update_in(cx, |app, window, cx| app.fill(i, found, window, cx))
                            .is_err()
                    {
                        return;
                    }
                } else if !told && started.elapsed() > Duration::from_secs(1) {
                    told = true;
                    let _ = this.update(cx, |app, cx| {
                        app.tell("Waiting for a project folder to respond…");
                        cx.notify();
                    });
                }
                cx.background_executor()
                    .timer(Duration::from_millis(15))
                    .await;
            }
            let _ = this.update(cx, |app, cx| {
                if let Some(place) = &mut app.place {
                    place.restoring = false;
                }
                let skipped: Vec<_> = app
                    .projects
                    .iter()
                    .filter_map(|p| Some(p.absent.as_ref()?.path.display().to_string()))
                    .collect();
                if !skipped.is_empty() {
                    app.fail(format!(
                        "Skipped {}. The folder is missing, moved or not responding. Axio will try again next time it starts.",
                        skipped.join(", ")
                    ));
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn mark_opening(&mut self) {
        let rows = rows(&self.projects, self.index, now());
        if let Some(place) = &mut self.place {
            let _ = place.save(rows, true);
        }
    }

    // The choice may have changed, or the person may have opened this folder,
    // while a worker was reading it.
    fn fill(
        &mut self,
        slot: usize,
        (files, linked): Found,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(row) = self.projects[slot].absent.clone() else {
            return;
        };
        let mut p = Project::with_files(row.path, files);
        p.linked = linked;
        p.check_recovery();
        self.add_project(p, window, cx);
        // Never take the window from someone who has started something else.
        if row.shown
            && self.index == 0
            && !self.decision_pending(window)
            && !self.covered()
            && self.input.is_none()
            && self.find.surface.is_none()
            && self.editor.text().is_empty()
        {
            self.index = slot;
            if let Some(panes) = self.project().panes {
                self.apply_panes(panes);
            }
            self.display(window, cx);
        }
        cx.notify();
    }

    // Puts a newly opened project in the slot that waited for it, or a new one.
    pub fn add_project(
        &mut self,
        mut p: Project,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        p.chat_mut().agent.choice = self.agents.last.clone();
        let slot = self
            .projects
            .iter()
            .position(|other| other.absent.as_ref().is_some_and(|row| row.path == p.root))
            .unwrap_or(self.projects.len());
        let row = if slot == self.projects.len() {
            self.projects.push(p);
            None
        } else {
            let kept = std::mem::replace(&mut self.projects[slot], p);
            // Folders answer in any order. Their first chats keep the order
            // of the last window.
            self.projects[slot].chat_mut().added = kept.chat().added;
            kept.absent
        };
        if let Some(row) = &row {
            self.projects[slot].left.clone_from(&row.chats);
        }
        self.find_chats(slot, cx);
        if self.place.is_none() {
            self.place_turns(slot, window, cx);
            return slot;
        }
        self.keep_copies(
            slot,
            row.as_ref().map_or(Keep::Layout, |r| r.keep),
            window,
            cx,
        );
        self.place_turns(slot, window, cx);
        if let Some(key) = self.projects[slot].left_in(row) {
            self.resume_chat(slot, key, window, cx);
        }
        slot
    }

    // Lists the pinned chats and those the last window had open. Only a click
    // opens one.
    fn find_chats(&self, index: usize, cx: &mut Context<Self>) {
        let p = &self.projects[index];
        let (asked, root) = (p.wanted_chats(), p.root.clone());
        if asked.is_empty() {
            return;
        }
        let (keys, folder) = (asked.clone(), root.clone());
        let found = cx.background_executor().spawn(async move {
            let exe = work::executable().ok()?;
            saved::selected(&exe, &folder, &keys).ok()
        });
        cx.spawn(async move |this, cx| {
            let Some(found) = found.await else { return };
            let _ = this.update(cx, |app, cx| {
                let p = &mut app.projects[index];
                if p.root == root {
                    p.found_chats(&asked, found);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn keep_copies(&mut self, i: usize, keep: Keep, window: &mut Window, cx: &mut Context<Self>) {
        let panes = (keep == Keep::Layout).then(|| self.current_panes());
        let p = &mut self.projects[i];
        let name = p.root.display().to_string();
        let Some(data) = data_dir()
            .ok()
            .filter(|data| recent::eligible(&p.root) && apart(data, &p.root).is_ok())
        else {
            self.fail(format!("Axio can’t return to {name}. Its path is unsupported or it holds Axio’s data folder."));
            return;
        };
        p.keep = Some(keep);
        let watched = p.drafts.is_some();
        let result = match keep {
            Keep::Nothing => return,
            _ if watched => p.set_layout(panes),
            _ => p.enable_recovery(&data, true, panes),
        };
        if result.is_err() {
            self.fail(format!("Drafts in {name} are not being kept. Check for unsaved edits, another window or an unsafe recovery folder."));
        } else if !watched {
            if let Some(drafts) = &mut self.projects[i].drafts {
                drafts.shared = true;
            }
            self.watch_drafts(i, window, cx);
        }
    }

    pub(super) fn save_place(&mut self) {
        let rows = rows(&self.projects, self.index, now());
        let Some(place) = &mut self.place else { return };
        let failed = place.save(rows, false).is_err();
        if failed && !std::mem::replace(&mut place.failed, failed) {
            self.fail("Could not save which projects are open. Check the data folder.");
        } else {
            place.failed = failed;
        }
    }

    // Saves for the last time. The window clears its projects after this.
    pub fn close_place(&mut self) {
        self.save_place();
        self.place = None;
    }

    fn watch_place(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                let open = this.update(cx, |app, _| {
                    app.save_place();
                    app.place.is_some()
                });
                if !open.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    /// What closing says about keeping the work instead of losing it, while
    /// that is off and would help.
    pub fn keep_offer(&self) -> Option<String> {
        let data = data_dir().ok()?;
        let helps = self
            .projects
            .iter()
            .any(|p| p.unkept() && !p.root.as_os_str().is_empty());
        (helps && self.place.is_none() && !self.place_unavailable).then(|| {
            format!(
                "Keep and quit copies the drafts and edits in your projects first. Each time Axio starts, it then opens the same projects, chats and layout. The copies are stored {STORAGE}, in {}, for seven days. Likely secrets are skipped, but some can still be saved. You can turn this off in Settings.",
                data.display()
            )
        })
    }

    /// Turns on opening where this window stopped, then closes as usual. That
    /// asks again about anything without a copy.
    pub fn keep_and_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Ok(data) = data_dir() else { return false };
        if self.place.is_none() {
            self.start_place(&data, window, cx);
        }
        self.place.is_some() && self.may_close(window, cx)
    }

    pub fn keep_place(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.decision_pending(window) {
            return;
        }
        let Ok(data) = data_dir() else {
            self.fail("Axio needs an absolute data folder.");
            return;
        };
        let on = self.place.is_some();
        let unavailable = self.place_unavailable;
        // Each answer says whether it deletes copies.
        let (title, detail, answers) = if on {
            (
                "Stop opening where you left off?",
                "Axio will open to the start screen and delete its list of open projects. Your open work stays in this window.\n\nAxio stops copying drafts and layouts, except in projects where you chose Draft Recovery yourself since they opened. The copies it has made expire after seven days.\n\nDelete copies also removes the drafts and layouts Axio has kept for every project, including any you turned on with Draft Recovery.".to_owned(),
                vec![
                    ("Turn off and delete copies", true),
                    ("Turn off, keep copies", false),
                ],
            )
        } else if unavailable {
            (
                "Delete the list of open projects?",
                "Another Axio window is using the list, or it can’t be read. Close other windows first. Deleting it turns off opening where you left off. Drafts and layouts stay on disk.".to_owned(),
                vec![("Delete list", true)],
            )
        } else {
            (
                "Open where you left off?",
                format!(
                    "Each time Axio starts, it will open the same projects with the chat, tabs, layout and unsent drafts you had. It never sends a prompt or starts an agent or terminal.\n\n\
                     For every project you open, Axio will keep its folder path, open file names, pane sizes, which chats were open and how each ended, unsent prompts and unsaved edits. They are stored {STORAGE}, in {}.\n\n\
                     Each copy expires after seven days without a change and is deleted when Axio next opens that project. Likely secrets are skipped, but some can still be saved. Quitting won’t ask about work with a recent copy.\n\n\
                     Turn this off or delete the copies in Settings.",
                    data.display()
                ),
                vec![("Open where I left off", false)],
            )
        };
        let keep = if on || unavailable {
            "Cancel"
        } else {
            "Not now"
        };
        let answer = decision::ask_or(keep, title, &detail, answers, window, cx);
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let choice = answer.await;
            let _ = this.update_in(cx, |app, window, cx| {
                app.confirming = false;
                if let Some(delete) = choice
                    && app.place.is_some() == on
                {
                    app.capture();
                    if on {
                        app.leave_place(&data, delete);
                    } else if unavailable {
                        app.delete_place(&data);
                    } else {
                        app.start_place(&data, window, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn start_place(&mut self, data: &Path, window: &mut Window, cx: &mut Context<Self>) {
        match Place::create(data) {
            Err(_) => {
                self.fail("Nothing was turned on. Check the data folder and any other window.");
                return;
            }
            Ok(place) => self.place = Some(place),
        }
        self.tell("Axio will open where you left off.");
        for i in 1..self.projects.len() {
            let p = &self.projects[i];
            if p.root.as_os_str().is_empty() {
                continue;
            }
            // Older copies join the project without moving the person's view.
            let (chat, active, dock) = (p.selected, p.active.clone(), p.dock);
            self.keep_copies(i, Keep::Layout, window, cx);
            let p = &mut self.projects[i];
            p.selected = chat;
            p.active = active.or(p.active.take());
            p.dock = dock.or(p.dock);
            p.returning = None;
        }
        self.save_place();
        self.watch_place(cx);
        self.display(window, cx);
    }

    fn leave_place(&mut self, data: &Path, delete: bool) {
        let place = self.place.as_mut().unwrap();
        if place.store.erase().is_err() {
            self.fail("Could not turn this off. Check the data folder.");
            return;
        }
        self.place = None;
        let mut result = Ok(());
        for p in &mut self.projects {
            p.keep = None;
            p.absent = None;
            p.returning = None;
            if p.root.as_os_str().is_empty() {
                continue;
            }
            result = result.and(if delete {
                p.forget(data)
            } else {
                p.stop_shared_copies(data)
            });
        }
        if delete {
            result = result.and(erase_copies(data));
        }
        if result.is_err() && !delete {
            self.fail("Turned off. Some of the latest changes could not be copied first. They are still open in this window.");
        } else if result.is_err() {
            self.fail("Turned off, but some copies could not be deleted. Close other Axio windows and use Draft Recovery in that project.");
        } else if delete {
            self.tell("Turned off. Copies deleted. Open work kept in this window.");
        } else {
            self.tell(
                "Turned off. Use Draft Recovery in a project to recover or delete its copies.",
            );
        }
    }

    fn delete_place(&mut self, data: &Path) {
        if Place::lock(data)
            .and_then(|mut place| place.store.erase())
            .is_err()
        {
            self.fail("The list is still in use or can’t be deleted. Close other Axio windows.");
            return;
        }
        self.place_unavailable = false;
        self.tell("List deleted.");
    }
}
