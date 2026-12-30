//! Closes projects and removes one: what is in the way, what would be lost, the question
//! and the last save.
use super::*;
use crate::{Axio, Context, PromptLevel, Window, ask, group, ui};
use std::collections::BTreeSet;

// More names would push a question's buttons off a small screen.
const LISTED: usize = 8;

impl Project {
    pub(super) fn removable(&self) -> bool {
        !self.root.as_os_str().is_empty() && self.in_the_way().is_none()
    }
    /// What has to end before this project can close.
    pub fn in_the_way(&self) -> Option<&'static str> {
        Some(if self.work.running() {
            "an agent is working"
        } else if self.work.terminals.running() {
            "a terminal is open"
        } else if self.changes.git_writing {
            "Git is still writing"
        } else if self.history.loading || self.changes.comparing || self.changes.inspecting {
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
                        app.leave_project(&which, None, &unavailable, window, cx);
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

    /// Closes `which`. The selected project has to be one of them.
    pub(crate) fn leave_project(
        &mut self,
        which: &[usize],
        remove_from: Option<&Path>,
        unavailable: &BTreeSet<std::path::PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let i = self.index;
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
        for &i in which {
            let p = &self.projects[i];
            let files = p.buffers.keys().chain(p.closed.iter().map(|tab| &tab.path));
            let files: Vec<_> = files.map(|path| format!("file {i} {path}")).collect();
            kept.push((i, p.work.chats.len(), files));
        }
        let failed = match remove_from {
            Some(data) => self.project_mut().remove(data).map_err(|_| i),
            None => close_together(&mut self.projects, which),
        };
        if let Err(at) = failed {
            if self.can_close(which) {
                self.fail(format!(
                    "{} kept. Check the recovery folder.",
                    ui::project_label(&self.projects, at)
                ));
            }
            return;
        }
        self.keep_pulls();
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
}
