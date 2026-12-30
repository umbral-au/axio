//! Sending a draft, keeping one for later and the end of a turn.

use std::time::Instant;

use axio_core::Stop;
use axio_runtime::files::mention;
use axio_term::{Notice, Outcome, Work};

use super::backend::Backend;
use super::commands::{self, Parsed};
use super::pacing::submit_queue;
use super::worker::Job;
use super::{Session, activity, copy};

pub(super) struct FollowUp {
    pub(super) steer: bool,
    pub(super) id: u64,
    pub(super) text: String,
}

impl Session {
    /// Runs a draft sent while Axio is idle: a command, or a prompt as a
    /// turn. An unknown command stays in the editor.
    pub(super) fn submit(&mut self, text: String) {
        self.history.reset();
        if text.trim().is_empty() {
            self.control.editor_mut().set_text(&text);
            return;
        }
        match commands::parse(&text) {
            Parsed::Prompt => self.turn(text, None),
            Parsed::Unknown { word, closest } => {
                let why = commands::unknown(word, closest);
                self.refuse(&text, Notice::Failure, &why);
            }
            Parsed::Command(spec, rest) => self.dispatch(spec, rest, &text),
        }
    }

    pub(super) fn busy(&mut self, text: String, steer: bool) {
        self.history.reset();
        match commands::parse(&text) {
            Parsed::Prompt if text.trim().is_empty() => self.control.editor_mut().set_text(&text),
            Parsed::Prompt => {
                // Attachments and oversized drafts need the normal turn checks.
                let steer = steer
                    && !self.stopping
                    && text.len() <= crate::MAX_PROMPT
                    && !mention::has_token(&text)
                    && self.steering.is_some();
                if steer && let Some(inbox) = &self.steering {
                    inbox.push(self.next_follow_up, text.clone());
                }
                self.queued.push_back(FollowUp {
                    steer,
                    id: self.next_follow_up,
                    text,
                });
                self.next_follow_up += 1;
            }
            Parsed::Unknown { word, closest } => {
                let why = commands::unknown(word, closest);
                self.refuse(&text, Notice::Failure, &why);
            }
            Parsed::Command(spec, rest) => match spec.busy {
                None => self.dispatch(spec, rest, &text),
                Some(why) => self.refuse(&text, Notice::Info, why),
            },
        }
    }

    pub(super) fn queue_command(&mut self, rest: &str, text: &str) {
        let count = self.queued.len();
        let mut args = rest.split_whitespace();
        match (args.next(), args.next(), args.next()) {
            (None | Some("edit"), None, None) if count == 0 => {
                self.transcript
                    .notice(Notice::Info, "No prompts are queued.");
            }
            (None, None, None) => {
                let noun = if count == 1 { "prompt" } else { "prompts" };
                let id = self.transcript.output(&format!(
                    "{count} queued {noun} · /queue edit N · /queue drop N"
                ));
                for item in &self.queued {
                    let preview = item.text.lines().next().unwrap_or_default();
                    self.transcript
                        .append(id, &format!("{} · {preview}\n", item.id));
                }
                self.transcript.finish(id, Outcome::Done);
            }
            (Some("edit"), None, None) => self.restore_drafts(None),
            (Some(action @ ("edit" | "drop")), Some(number), None) => {
                // A turn can finish while the command is being typed.
                let Some(at) = number
                    .parse::<u64>()
                    .ok()
                    .and_then(|id| self.queued.iter().position(|item| item.id == id))
                else {
                    self.refuse(text, Notice::Info, "No such queued prompt. Check /queue.");
                    return;
                };
                let item = &self.queued[at];
                if item.steer && !self.steering.as_ref().is_some_and(|s| s.withdraw(item.id)) {
                    self.refuse(text, Notice::Info, "That prompt has already been sent.");
                    return;
                }
                let item = self.queued.remove(at).unwrap();
                if action == "edit" {
                    self.control.editor_mut().set_text(&item.text);
                } else {
                    self.transcript
                        .notice(Notice::Info, &format!("Removed queued prompt {}.", item.id));
                }
            }
            _ => self.refuse(
                text,
                Notice::Failure,
                "Use /queue, /queue edit [N] or /queue drop N.",
            ),
        }
    }

    /// Starts a turn for a prompt, or a compaction with its `note`, or
    /// keeps the draft and says why not.
    pub(super) fn turn(&mut self, text: String, note: Option<String>) {
        if matches!(self.backend, Backend::None) {
            self.restore_drafts(Some(text));
            self.transcript.notice(Notice::Info, &self.setup_hint());
            return;
        }
        if note.is_none() && text.len() > crate::MAX_PROMPT {
            self.restore_drafts(Some(text));
            self.transcript.notice(
                Notice::Failure,
                "A prompt holds at most 65,536 bytes. Shorten it, then send it again.",
            );
            return;
        }
        let reads = if note.is_none() {
            match self.mention_reads(&text) {
                Ok(reads) => reads,
                Err(message) => {
                    self.restore_drafts(Some(text));
                    self.transcript.notice(Notice::Info, &message);
                    return;
                }
            }
        } else {
            Vec::new()
        };
        let (turn, cancel) = axio_core::turn();
        let steering = note.is_none().then(|| turn.steering());
        let job = match &note {
            Some(note) => Job::Compact {
                note: note.clone(),
                turn,
            },
            None => Job::Prompt {
                prompt: text.clone(),
                reads,
                turn,
            },
        };
        if !self.send(job) {
            self.restore_drafts(Some(text));
            return;
        }
        if note.is_some() {
            self.status.context = None;
            self.compacting = Some(self.transcript.output("Compacting the conversation"));
        } else {
            self.transcript.prompt(&text);
            self.pending_prompt = Some(text);
        }
        self.fold = activity::Fold::default();
        self.turn_started = Instant::now();
        self.answer = copy::Answer::default();
        self.steering = steering;
        self.turn = Some(cancel);
        self.control.set_work(Work::Responding);
    }

    pub(super) fn stop_turn(&mut self) {
        if let Some(turn) = &self.turn {
            self.stopping = true;
            turn.request();
        }
        self.running.stop();
    }

    /// Ends the turn's rows and shows what its replies used and cost, and
    /// how it stopped.
    pub(super) fn ended(
        &mut self,
        outcome: Result<(), Stop>,
        failure: Option<String>,
        usage: Option<String>,
    ) {
        self.group.finish(&mut self.transcript);
        self.searching = None;
        if outcome.is_err() || failure.is_some() {
            self.fold.clear_summary();
            self.answer = copy::Answer::default();
        }
        if let Some(text) = self.pending_prompt.take() {
            self.replies
                .record(self.prompts.len(), self.answer.preview());
            self.prompts.push(text);
        }
        if let Some(id) = self.text.take() {
            self.transcript.finish(id, Outcome::Done);
        }
        for (_, row) in self.rows.drain() {
            self.transcript.replace(row.id, "");
            self.transcript.finish(row.id, Outcome::Done);
        }
        if let Some(id) = self.compacting.take() {
            self.transcript.finish(id, Outcome::Failed);
        }
        if self.approval.take().is_some() {
            self.control.close();
        }
        let stopping = std::mem::take(&mut self.stopping);
        self.turn = None;
        self.control.set_work(Work::Idle);
        if let Some(usage) = &usage {
            self.transcript.notice(Notice::Info, usage);
        }
        if outcome == Err(Stop::Cancelled) {
            self.transcript.notice(Notice::Info, "Stopped.");
        }
        if let Some(failure) = &failure {
            self.transcript.notice(Notice::Failure, failure);
        }
        self.steering = None;
        for draft in &mut self.queued {
            draft.steer = false;
        }
        if self.queued.is_empty() || self.closing {
            return;
        }
        if submit_queue(outcome, stopping, failure.as_deref()) {
            let next = self.queued.pop_front().unwrap();
            self.history.reset();
            self.turn(next.text, None);
        } else {
            let count = self.queued.len();
            let noun = if count == 1 { "prompt" } else { "prompts" };
            self.restore_drafts(None);
            self.transcript.notice(
                Notice::Info,
                &format!("{count} queued {noun} restored to the draft."),
            );
        }
    }

    /// Puts a draft back in the editor and says why it did not run.
    pub(super) fn refuse(&mut self, text: &str, notice: Notice, why: &str) {
        self.control.editor_mut().set_text(text);
        self.transcript.notice(notice, why);
    }

    /// Puts a prompt back when its files could not be attached, or when the
    /// user stopped before it was sent. It was not recorded.
    pub(super) fn refused(&mut self, prompt: String, message: Option<String>) {
        self.steering = None;
        self.pending_prompt = None;
        self.stopping = false;
        self.turn = None;
        self.control.set_work(Work::Idle);
        if self.approval.take().is_some() {
            self.control.close();
        }
        self.restore_drafts(Some(prompt));
        match message {
            Some(message) => self.transcript.notice(Notice::Failure, &message),
            None => self.transcript.notice(Notice::Info, "Stopped."),
        };
    }

    /// Puts `prompt` and the queued drafts back ahead of the draft being
    /// typed, one per line, each with its large pastes as placeholders.
    fn restore_drafts(&mut self, prompt: Option<String>) {
        // A claimed steer may still have its acknowledgement in flight.
        let mut recalled = Vec::new();
        self.queued.retain_mut(|item| {
            if item.steer && self.steering.as_ref().is_some_and(|s| !s.withdraw(item.id)) {
                return true;
            }
            recalled.push(std::mem::take(&mut item.text));
            false
        });
        let drafts: Vec<String> = prompt.into_iter().chain(recalled).collect();
        let drafts: Vec<&str> = drafts.iter().map(String::as_str).collect();
        self.control.editor_mut().put_back(&drafts);
    }
}
