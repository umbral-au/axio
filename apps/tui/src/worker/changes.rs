//! File changes collected during a turn and their later review and undo.

use std::collections::BTreeSet;
use std::path::PathBuf;

use axio_engine::session;
use axio_runtime::files::{self, UndoChoice, UndoOutcome, UndoPlan};
use axio_runtime::session::{FileEdit, TurnChanges, UndoRecord};

use super::{UndoUpdate, Update, Worker};
use crate::undo;
use crate::wording::Call;

#[cfg(test)]
mod tests;

impl Worker {
    /// A numbered change set always gets a review, even when clean.
    pub(super) fn undo(&mut self, request: undo::Request) {
        let number = match request {
            undo::Request::Latest => None,
            undo::Request::Review(n) => Some(n),
            undo::Request::List => {
                let changes = &self.branch.changes;
                let result = if changes.is_empty() {
                    UndoUpdate::Nothing
                } else {
                    UndoUpdate::List(undo::List::new(changes, self.tools.files.root()))
                };
                self.tools.send(Update::Undo(result));
                return;
            }
        };
        let latest = match number {
            Some(n) => match earlier_change(&self.branch.changes, n, self.tools.files.root()) {
                Ok(change) => Some(change),
                Err(reason) => {
                    self.tools
                        .send(Update::Undo(UndoUpdate::Unavailable(reason)));
                    return;
                }
            },
            None => self.branch.changes.last(),
        };
        let Some(latest) = latest else {
            self.tools.send(Update::Undo(UndoUpdate::Nothing));
            return;
        };
        if number.is_none() && latest.files.is_empty() {
            self.tools.send(Update::Undo(UndoUpdate::UntrackedOnly {
                earlier: self.branch.changes.len() > 1,
                paths: latest.command_paths.clone(),
                incomplete: latest.command_incomplete,
            }));
            return;
        }
        let plan = files::inspect_undo(&self.store, latest);
        if number.is_some() || plan.has_conflicts() {
            self.tools
                .send(Update::Undo(UndoUpdate::Review(Box::new(plan), number)));
            return;
        }
        match files::apply_undo(&self.store, &plan, UndoChoice::All) {
            Ok(outcome) => self.finish_undo(
                plan.turn,
                outcome,
                plan.command_paths,
                plan.command_incomplete,
            ),
            Err(conflicted) => self
                .tools
                .send(Update::Undo(UndoUpdate::Review(Box::new(conflicted), None))),
        }
    }

    /// Handles `r` (restore clean files) or `d` (show difference) on an open
    /// `/undo` conflict prompt.
    pub(super) fn undo_choice(&mut self, plan: UndoPlan, action: undo::Action) {
        match action {
            undo::Action::Stay => {}
            undo::Action::ShowDiff => {
                let root = self.tools.files.root();
                let mut diffs = Vec::new();
                for item in plan
                    .items
                    .iter()
                    .filter(|item| undo::is_conflict(&item.status))
                {
                    let shown = session::display_path(root, &item.path);
                    diffs.push(files::conflict_diff(&self.store, item, &shown));
                }
                self.tools
                    .send(Update::Undo(UndoUpdate::Diff(diffs.join("\n"))));
            }
            undo::Action::RestoreClean => {
                let outcome = match files::apply_undo(&self.store, &plan, UndoChoice::RestoreClean)
                {
                    Ok(outcome) => outcome,
                    Err(_) => return,
                };
                self.finish_undo(
                    plan.turn,
                    outcome,
                    plan.command_paths,
                    plan.command_incomplete,
                );
            }
        }
    }

    fn finish_undo(
        &mut self,
        turn: u64,
        outcome: UndoOutcome,
        command_paths: Vec<PathBuf>,
        command_incomplete: bool,
    ) {
        if !outcome.restored.is_empty() {
            for path in &outcome.restored {
                self.tools.files.forget(path);
            }
            let record = UndoRecord {
                turn,
                restored: outcome.restored.clone(),
                kept: outcome.kept.clone(),
            };
            if let Err(error) = self
                .session
                .undo(&record)
                .and_then(|_| self.session.commit())
            {
                self.tools.send(Update::Failure(format!(
                    "Could not record the undo in the session log: {error}."
                )));
            }
            self.branch.changes.retain_mut(|entry| {
                record.retain_changes(entry.turn, &mut entry.files)
                    || !entry.command_paths.is_empty()
                    || entry.command_incomplete
            });
        }
        self.tools.send(Update::Undo(UndoUpdate::Applied {
            outcome,
            command_paths,
            command_incomplete,
        }));
    }
}

/// Collects file-tool edits and command changes within one running turn so
/// `Branch::changes` stays current in memory (including if the turn stops early).
pub(super) struct TurnCollector {
    turn: u64,
    files: Vec<FileEdit>,
    command_paths: BTreeSet<PathBuf>,
    command_incomplete: bool,
}

impl TurnCollector {
    pub(super) fn new(turn: u64) -> TurnCollector {
        TurnCollector {
            turn,
            files: Vec::new(),
            command_paths: BTreeSet::new(),
            command_incomplete: false,
        }
    }

    pub(super) fn file(&mut self, applied: &files::Applied) {
        if let Some(existing) = self.files.iter_mut().find(|edit| edit.path == applied.path) {
            existing.extend(applied.before, applied.after);
        } else {
            self.files.push(FileEdit::new(
                applied.path.clone(),
                applied.before,
                applied.after,
            ));
        }
    }

    pub(super) fn command(&mut self, paths: &[PathBuf], incomplete: bool) {
        for path in paths {
            self.command_paths.insert(path.clone());
        }
        self.command_incomplete |= incomplete;
    }

    pub(super) fn finish(mut self) -> Option<TurnChanges> {
        self.files.retain(|edit| !edit.is_no_op());
        if self.files.is_empty() && self.command_paths.is_empty() && !self.command_incomplete {
            return None;
        }
        Some(TurnChanges {
            turn: self.turn,
            files: self.files,
            command_paths: self.command_paths.into_iter().collect(),
            command_incomplete: self.command_incomplete,
        })
    }
}

pub(super) fn may_change_files(call: &Call) -> bool {
    call.is_shell() || call.is_process() || matches!(call.name.as_str(), files::WRITE | files::EDIT)
}

/// Numbered reviews count outstanding change sets, including command-only turns.
/// Matching bytes alone cannot distinguish an older write from a newer one.
fn earlier_change<'a>(
    changes: &'a [TurnChanges],
    number: usize,
    root: &std::path::Path,
) -> Result<&'a TurnChanges, String> {
    if number == 0 {
        return Err("Change sets start at 1.".into());
    }
    let Some(index) = changes.len().checked_sub(number) else {
        return Err(match changes.len() {
            0 => "Nothing to undo.".into(),
            1 => "Only 1 change set remains.".into(),
            count => format!("Only {count} change sets remain."),
        });
    };
    let selected = &changes[index];
    let paths: BTreeSet<_> = selected.files.iter().map(|edit| &edit.path).collect();
    for newer in &changes[index + 1..] {
        if newer.command_incomplete {
            return Err("A newer command's file list is incomplete. Nothing was restored.".into());
        }
        for path in newer
            .files
            .iter()
            .map(|edit| &edit.path)
            .chain(&newer.command_paths)
        {
            if paths.contains(path) {
                let shown = session::display_path(root, path);
                return Err(format!(
                    "A newer change set also touched {shown}. Nothing was restored."
                ));
            }
        }
    }
    Ok(selected)
}
