//! What the worker reports, and what it changes on screen.

use std::time::Instant;

use axio_term::{BlockId, Notice, Outcome, Work};

use super::backend::Backend;
use super::pickers::Picker;
use super::questions::Reply;
use super::worker::{Approval, Update};
use super::{Session, activity, copy, sessions};

/// A redraw may have committed some, all or none of the partial text.
const DISCARDED: &str =
    "The reply broke off. Axio discarded the partial reply and is trying again.";

/// The row of a running call, whose sentence counts the seconds.
pub(super) struct LiveRow {
    pub(super) preview: String,
    pub(super) id: BlockId,
    /// The sentence without the time.
    pub(super) title: String,
    pub(super) started: Instant,
    /// The whole seconds the row shows.
    pub(super) shown: u64,
}

impl Session {
    pub(super) fn update(&mut self, update: Update) {
        if let Some(Picker::Workspace(view)) = &mut self.picker {
            match &update {
                Update::Ended { .. }
                | Update::Refused { .. }
                | Update::Closed { .. }
                | Update::Approval(_)
                | Update::Failure(_) => self.close_workspace(),
                Update::Text(_)
                | Update::Step
                | Update::Discarded
                | Update::Progress { .. }
                | Update::Started { .. }
                | Update::Finished { .. }
                | Update::Compacting(_)
                | Update::Compacted { .. }
                | Update::TextEnd
                | Update::Retrying(_) => view.invalidate(),
                _ => {}
            }
        }
        if !matches!(
            &update,
            Update::Step
                | Update::Meter(_)
                | Update::Started { search: true, .. }
                | Update::Finished {
                    operation: Some(_),
                    ..
                }
        ) {
            self.group.finish(&mut self.transcript);
        }
        // Whatever else the worker reports, the wait is over.
        self.retrying = None;
        match update {
            Update::Tasks(tasks) => self.tasks = tasks,
            Update::Steered => {
                if let Some(index) = self.queued.iter().position(|item| item.steer) {
                    let item = self.queued.remove(index).unwrap();
                    self.group.finish(&mut self.transcript);
                    self.transcript.prompt(&item.text);
                }
            }
            Update::Thinking => self.fold.start(),
            Update::Summary(text) => self.fold.finish(text),
            Update::Meter(status) => self.status = status,
            Update::Retrying(retrying) => self.retrying = Some(retrying),
            Update::Text(delta) => {
                let id = match self.text {
                    Some(id) => id,
                    None => {
                        let id = self.transcript.text();
                        self.reply.push(id);
                        *self.text.insert(id)
                    }
                };
                self.answer.append(&delta);
                self.transcript.append(id, &delta);
            }
            Update::Step => {
                self.answer = copy::Answer::default();
                self.reply.clear();
            }
            Update::Discarded => {
                self.fold.clear_summary();
                self.answer = copy::Answer::default();
                self.text = None;
                // Lines already in scrollback stay, so a notice says they
                // are not part of the answer; the rest is dropped.
                let had_text = !self.reply.is_empty();
                for id in self.reply.drain(..) {
                    self.transcript.abandon(id);
                }
                if had_text {
                    self.transcript.notice(Notice::Info, DISCARDED);
                }
            }
            Update::TextEnd => {
                if let Some(id) = self.text.take() {
                    self.transcript.finish(id, Outcome::Done);
                }
            }
            Update::Started { key, title, search } => {
                if search && self.design.activity == "grouped" {
                    self.searching = Some((title, Instant::now()));
                    self.control.set_work(Work::Tool);
                    return;
                }
                let id = self.transcript.output(&title);
                let row = LiveRow {
                    preview: String::new(),
                    id,
                    title,
                    started: Instant::now(),
                    shown: 0,
                };
                self.rows.insert(key, row);
                self.control.set_work(Work::Tool);
            }
            Update::Progress { key, lines } => {
                if let Some(row) = self.rows.get_mut(&key) {
                    self.transcript.replace(row.id, &lines);
                    let start = lines.ceil_char_boundary(lines.len().saturating_sub(8192));
                    row.preview = lines[start..].to_owned();
                }
            }
            Update::RefreshFiles => self.index_stale = true,
            Update::Finished {
                operation,
                key,
                title,
                failed,
                body,
                details,
                patch_path,
            } => {
                self.searching = None;
                if !details.is_empty() {
                    self.fold.calls += 1;
                }
                self.keep_details(&title, details, patch_path);
                if self.design.activity == "grouped"
                    && let Some(op) = operation
                {
                    self.group.push(&mut self.transcript, op, &title);
                    self.control.set_work(Work::Responding);
                    return;
                }
                let id = match self.rows.remove(&key) {
                    Some(row) => {
                        // The latest lines go; only the result stays.
                        self.transcript.replace(row.id, "");
                        self.transcript.set_title(row.id, &title);
                        row.id
                    }
                    None => self.transcript.output(&title),
                };
                if !body.is_empty() {
                    self.transcript.append(id, &body);
                }
                let outcome = if failed {
                    Outcome::Failed
                } else {
                    Outcome::Done
                };
                self.transcript.finish(id, outcome);
                if self.control.work() == Work::Tool {
                    self.control.set_work(Work::Responding);
                }
            }
            Update::Approval(Approval {
                can_explain,
                full_diff,
                title,
                rows,
                session,
                reply,
            }) => {
                let reply = if can_explain {
                    Reply::Call(reply)
                } else {
                    Reply::Attachment(reply)
                };
                self.open(title, rows, session, reply, full_diff);
            }
            Update::Compacting(title) => {
                self.status.context = None;
                self.compacting = Some(self.transcript.output(&title));
            }
            Update::Compacted {
                title,
                body,
                failed,
            } => {
                let id = self
                    .compacting
                    .take()
                    .unwrap_or_else(|| self.transcript.output(""));
                self.transcript.set_title(id, &title);
                if !body.is_empty() {
                    self.transcript.append(id, &body);
                }
                let outcome = if failed {
                    Outcome::Failed
                } else {
                    Outcome::Done
                };
                self.transcript.finish(id, outcome);
            }
            Update::Branch(result) => {
                self.pending_change = None;
                match result {
                    Ok(index) => {
                        self.status.context = None;
                        self.answer = copy::Answer::default();
                        self.details.clear();
                        self.fold = activity::Fold::default();
                        self.replies.truncate(index);
                        let text = sessions::restore_branch(
                            &mut self.prompts,
                            index,
                            self.control.editor_mut(),
                        );
                        let first = text.lines().next().unwrap_or("");
                        self.transcript.notice(
                            Notice::Info,
                            &format!(
                                "Branched before “{first}”. Revise it and press Enter; the earlier \
                                 branch stays in the session log."
                            ),
                        );
                    }
                    Err(message) => {
                        self.transcript.notice(Notice::Failure, &message);
                    }
                }
            }
            Update::Failure(failure) => {
                self.transcript.notice(Notice::Failure, &failure);
            }
            Update::Undo(update) => self.undo_update(update),
            Update::Refused { prompt, message } => self.refused(prompt, message),
            Update::Ended {
                outcome,
                failure,
                usage,
                details,
            } => {
                if details.is_some() {
                    self.usage_details = details;
                }
                if self.turn.is_some() {
                    self.bell.finished(self.turn_started.elapsed());
                }
                self.ended(outcome, failure, usage);
            }
            Update::Closed {
                lingering,
                failure,
                spent,
            } => {
                let closed = Backend::Broken("The session has closed.".into());
                match std::mem::replace(&mut self.backend, closed) {
                    // The session left with /resume has closed.
                    Backend::Closing {
                        thread,
                        next,
                        waiting,
                    } => {
                        let _ = thread.join();
                        if lingering {
                            self.transcript.notice(
                                Notice::Failure,
                                "Some commands of the last session were still stopping.",
                            );
                        }
                        if let Some(failure) = failure {
                            self.transcript.notice(Notice::Failure, &failure);
                        }
                        self.backend = Backend::Ready(next);
                        for job in waiting {
                            if !self.send(job) {
                                self.pending_change = None;
                                // The worker could not start, and has said why.
                                self.ended(Ok(()), None, None);
                                break;
                            }
                        }
                    }
                    _ => self.closed = Some((lingering, failure, spent)),
                }
            }
        }
    }
}
