//! Permission checks, approval, execution and cancellation of tool calls.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError, mpsc};
use std::time::Instant;

use axio_core::permission::{Decision, Rule, Rules};
use axio_core::{Batch, Stop, StopToken, Turn};
use axio_engine::session;
use axio_engine::turn::gate;
use axio_runtime::files::mention::{self, Spec};
use axio_runtime::files::walk::Stopped;
use axio_runtime::files::{self, Preview, Snapshot};
use axio_runtime::session::{CommandChanges, Store, Writer};
use axio_runtime::{Cancel, Runtime};

use super::changes::{TurnCollector, may_change_files};
use super::{Answer, Approval, AttachError, Attached, Message, Tools, Update, Worker};
use crate::wording::{self, Call, Shade};

#[cfg(test)]
mod tests;

/// What the model is told when the user declines a call.
const DECLINED: &str = "Declined: the user said no to this call, so nothing ran. Do not try \
                        the same call again unless the user asks for it.";
/// A command's result when Esc or the turn stopped it before it started.
const NOT_STARTED: &str = "The command was cancelled before it started.";
/// Lines of a failed or stopped command's result shown below its row.
const RESULT_TAIL: usize = 5;

/// The command running now, which Esc stops while the turn goes on.
#[derive(Default)]
pub(crate) struct Running {
    cancel: Mutex<Option<Cancel>>,
    stopped: AtomicBool,
}

impl Running {
    /// Stops the running command, if there is one.
    pub(crate) fn stop(&self) {
        let mut slot = self.slot();
        if let Some(cancel) = slot.take() {
            // Under the lock, so an `end` that finds the slot empty sees
            // the stop.
            self.stopped.store(true, Ordering::Release);
            drop(slot);
            cancel.cancel();
        }
    }

    /// Announces a command, prepares it and launches it with `cancel`.
    /// Returns what preparation made, the launch's result if it launched,
    /// and whether the user stopped it.
    fn launch<P>(
        &self,
        cancel: &Cancel,
        announce: impl FnOnce(),
        prepare: impl FnOnce(&Cancel) -> P,
        launch: impl FnOnce() -> Result<String, String>,
    ) -> Launched<P> {
        // Esc acts on the row as soon as it shows, so the command must be
        // stoppable before then, and a stop during preparation must keep
        // it from starting.
        self.begin(cancel.clone());
        announce();
        let prepared = prepare(cancel);
        let result = (!cancel.is_cancelled()).then(launch);
        Launched {
            prepared,
            result,
            by_user: self.end(),
        }
    }

    fn begin(&self, cancel: Cancel) {
        self.stopped.store(false, Ordering::Release);
        *self.slot() = Some(cancel);
    }

    /// Ends the command and says whether the user stopped it.
    fn end(&self) -> bool {
        self.slot().take();
        self.stopped.swap(false, Ordering::AcqRel)
    }

    fn slot(&self) -> std::sync::MutexGuard<'_, Option<Cancel>> {
        self.cancel.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A command [`Running::launch`] prepared, and launched unless stopped.
struct Launched<P> {
    prepared: P,
    /// `None` when Esc or the turn stopped the command before it started.
    result: Option<Result<String, String>>,
    by_user: bool,
}

impl Worker {
    /// Reads each selected mention through the file tools. A deny rule or a
    /// failed read returns [`AttachError::Failed`] and reads nothing
    /// further. Asking is declined the same way. Stopping returns
    /// [`AttachError::Stopped`].
    pub(super) fn attach(
        &mut self,
        turn: &Turn,
        prompt: &str,
        specs: &[Spec],
    ) -> Result<(String, Vec<Attached>), AttachError> {
        if specs.is_empty() {
            return Ok((prompt.to_owned(), Vec::new()));
        }
        let rules = self.tools.approved.with(&self.tools.rules);
        let mut attached = Vec::with_capacity(specs.len());
        for spec in specs {
            let arguments = spec.arguments();
            let verdict = gate::gate(&rules, &self.tools.files, files::READ, &arguments)
                .map_err(|failure| AttachError::Failed(format!("{failure} Nothing was sent.")))?;
            if verdict.decision == Decision::Deny {
                return Err(AttachError::Failed(format!(
                    "{} Nothing was sent.",
                    verdict.reason
                )));
            }
            if verdict.decision == Decision::Ask {
                let call = Call::new("mention", files::READ, &arguments);
                match self
                    .tools
                    .ask(&turn.stop_token(), &call, None, None, None, None)
                {
                    Ok(Answer::Yes) => {}
                    Ok(Answer::No(_)) => {
                        return Err(AttachError::Failed(format!(
                            "Declined reading {}. Nothing was sent.",
                            spec.path
                        )));
                    }
                    Ok(Answer::Stopped) | Err(_) => return Err(AttachError::Stopped),
                }
            }
            let read = mention::read(&mut self.tools.files, spec)
                .map_err(|failure| AttachError::Failed(format!("{failure} Nothing was sent.")))?;
            attached.push(Attached {
                spec: spec.clone(),
                output: read.output,
                seen: read.seen,
            });
        }
        let pairs: Vec<_> = attached
            .iter()
            .map(|read| (&read.spec, read.output.as_str()))
            .collect();
        let model = mention::with_reads(prompt, &pairs);
        if model.len() > crate::MAX_PROMPT {
            return Err(AttachError::Failed(
                "The attached file makes the prompt longer than 65,536 bytes. Mention a shorter \
                 range, then send it again. Nothing was sent."
                    .into(),
            ));
        }
        Ok((model, attached))
    }
}

impl Tools {
    fn finish(&self, key: u64, title: String, failed: bool, body: String, details: String) {
        self.send(Update::Finished {
            patch_path: None,
            operation: None,
            key,
            title,
            failed,
            body,
            details,
        });
    }

    /// The executor: checks each call against the rules, asks the user
    /// about calls that need approval and runs what is allowed.
    pub(super) fn answer(
        &mut self,
        batch: &mut Batch<'_>,
        runtime: &Runtime,
        store: &Store,
        session: &RefCell<&mut Writer>,
        turn_changes: &RefCell<TurnCollector>,
        problem: &RefCell<Option<String>>,
    ) -> Result<(), Stop> {
        for index in 0..batch.calls().len() {
            batch.check()?;
            let call = batch.calls()[index];
            let call = Call::new(call.call_id, call.name, call.arguments);
            self.next += 1;
            let key = self.next;
            let rules = self.approved.with(&self.rules);
            let verdict = match gate::gate(&rules, &self.files, &call.name, &call.arguments) {
                Ok(verdict) => verdict,
                // The path is unusable; the tool would fail the same way.
                Err(failure) => {
                    let details = wording::details(&call, &failure, None);
                    self.finish(key, wording::failed(&call), true, failure.clone(), details);
                    batch.report(index, Err(failure))?;
                    continue;
                }
            };
            if verdict.decision == Decision::Deny {
                let (_, model) = gate::refusal(&call.id, &call.name, &verdict);
                let title = format!("Refused: {} · {}", wording::action(&call), verdict.reason);
                let details = wording::details(&call, &model, None);
                self.finish(key, title, false, String::new(), details);
                batch.refuse(index, model)?;
                continue;
            }
            // A change is worked out first, to show it and to fail early.
            let planned = if verdict.decision == Decision::Ask {
                self.files.review_preview(&call.name, &call.arguments)
            } else {
                self.files
                    .preview(&call.name, &call.arguments)
                    .map(|r| r.map(|p| (p, None)))
            };
            let (preview, full_diff) = match planned {
                None => (None, None),
                Some(Ok((preview, full))) => (Some(preview), full),
                Some(Err(failure)) => {
                    let failure = failure.to_string();
                    let details = wording::details(&call, &failure, None);
                    self.finish(key, wording::failed(&call), true, failure.clone(), details);
                    batch.report(index, Err(failure))?;
                    continue;
                }
            };
            if verdict.decision == Decision::Ask {
                let session = gate::exact_rules(&rules, &self.files, &call.name, &call.arguments);
                match self.ask(
                    &batch.stop_token(),
                    &call,
                    preview.as_ref(),
                    session,
                    full_diff,
                    Some(&verdict.reason),
                )? {
                    Answer::Yes => {}
                    Answer::No(reason) => {
                        let title = format!("Declined: {}", wording::action(&call));
                        let mut refusal = DECLINED.to_owned();
                        if let Some(reason) = reason {
                            refusal.push_str("\nUser reason: ");
                            refusal.push_str(&reason);
                        }
                        let details = wording::details(&call, &refusal, None);
                        self.finish(key, title, false, String::new(), details);
                        batch.refuse(index, refusal)?;
                        continue;
                    }
                    Answer::Stopped => {
                        batch.check()?;
                        return Err(Stop::Cancelled);
                    }
                }
                // The approval covers the change as shown and nothing else.
                if let Some(shown) = &preview
                    && self.files.preview(&call.name, &call.arguments) != Some(Ok(shown.clone()))
                {
                    let message = format!(
                        "{} changed after the user was shown this change, so nothing was \
                         written. Read it again before changing it.",
                        call.path()
                    );
                    let details = wording::details(&call, &message, None);
                    self.finish(key, wording::withdrawn(&call), true, String::new(), details);
                    batch.report(index, Err(message))?;
                    continue;
                }
            }
            let outcome = if call.name == axio_runtime::tasks::NAME {
                match axio_runtime::tasks::Plan::parse(&call.arguments) {
                    Ok(plan) => {
                        batch.report(index, Ok("Task list updated.".into()))?;
                        self.send(Update::Tasks(plan));
                        Ok(())
                    }
                    Err(message) => batch.report(index, Err(message)),
                }
            } else if call.is_shell() {
                self.command(
                    batch,
                    index,
                    key,
                    &call,
                    runtime,
                    &rules,
                    session,
                    turn_changes,
                    problem,
                )
            } else if call.is_process() {
                self.process(batch, index, key, &call)
            } else if call.is_saved_output() {
                self.saved(batch, index, key, &call)
            } else {
                self.file(
                    batch,
                    index,
                    key,
                    &call,
                    preview.as_ref(),
                    store,
                    session,
                    turn_changes,
                    problem,
                )
            };
            if may_change_files(&call) {
                self.send(Update::RefreshFiles);
            }
            outcome?;
        }
        Ok(())
    }

    /// Shows the call, and what `session` would approve for the session,
    /// and waits for the user's answer, or for the turn to stop.
    fn ask(
        &self,
        token: &StopToken,
        call: &Call,
        preview: Option<&Preview>,
        session: Option<Vec<Rule>>,
        full_diff: Option<axio_runtime::files::ReviewDiff>,
        why: Option<&str>,
    ) -> Result<Answer, Stop> {
        let (reply, answers) = mpsc::channel();
        let wake = reply.clone();
        let _registration = token.register(move || {
            let _ = wake.send(Answer::Stopped);
        })?;
        let mut rows = Vec::new();
        if let Some(preview) = preview {
            rows = wording::diff_rows(&preview.diff);
        } else if call.is_shell() {
            for line in call.command_lines() {
                rows.push((format!("  {line}"), Shade::Context));
            }
            let dir = self.files.root().display();
            rows.push((format!("in {dir}"), Shade::Path));
            rows.push(("no sandbox".into(), Shade::Note));
        } else if call.is_process() {
            for line in call.input_lines() {
                rows.push((format!("  {line}"), Shade::Context));
            }
        }
        if let Some(rules) = &session {
            rows.push((
                "s allows these for the rest of this session, exactly as written:".into(),
                Shade::Note,
            ));
            for rule in rules {
                let text = rule.pattern().unwrap_or_default();
                rows.push((format!("  {text}"), Shade::Context));
            }
        }
        if let Some(why) = why {
            rows.push((format!("Why · {why}"), Shade::Note));
        }
        let approval = Approval {
            can_explain: why.is_some(),
            full_diff,
            title: wording::proposal(call, preview),
            rows,
            session,
            reply,
        };
        if self
            .out
            .send(Message::Worker(Update::Approval(approval)))
            .is_err()
        {
            return Ok(Answer::Stopped);
        }
        Ok(answers.recv().unwrap_or(Answer::Stopped))
    }

    /// Runs a command. Esc stops it through [`Running`] and the turn goes
    /// on; stopping the turn stops it too.
    #[allow(clippy::too_many_arguments)]
    fn command(
        &self,
        batch: &mut Batch<'_>,
        index: usize,
        key: u64,
        call: &Call,
        runtime: &Runtime,
        rules: &Rules,
        session: &RefCell<&mut Writer>,
        turn_changes: &RefCell<TurnCollector>,
        problem: &RefCell<Option<String>>,
    ) -> Result<(), Stop> {
        let started = Instant::now();
        let cancel = Cancel::new();
        let registration = batch.stop_token().register({
            let cancel = cancel.clone();
            move || cancel.cancel()
        });
        let registration = match registration {
            Ok(registration) => registration,
            Err(stop) => {
                self.send(Update::Started {
                    search: false,
                    key,
                    title: wording::running(call),
                });
                let title = wording::ran(call, started.elapsed(), false, true);
                self.finish(key, title, false, String::new(), String::new());
                return Err(stop);
            }
        };
        let ledger_paths = self.files.seen_paths();
        let mut show = |lines: &str| {
            self.send(Update::Progress {
                key,
                lines: lines.to_owned(),
            });
        };
        let Launched {
            prepared: before,
            result,
            by_user,
        } = self.running.launch(
            &cancel,
            || {
                self.send(Update::Started {
                    search: false,
                    key,
                    title: wording::running(call),
                });
            },
            |cancel| Snapshot::capture(self.files.root(), rules, &ledger_paths, cancel),
            || {
                self.shell
                    .run_watched(runtime, &call.arguments, &cancel, &mut show)
            },
        );
        drop(registration);
        let elapsed = started.elapsed();
        let turn_stopping = batch.check().is_err();
        let Some(result) = result else {
            let text = NOT_STARTED.to_owned();
            let title = wording::ran(call, elapsed, false, true);
            let details = wording::details(call, &text, None);
            self.finish(
                key,
                title,
                false,
                wording::tail(&text, RESULT_TAIL),
                details,
            );
            let text = if by_user {
                format!("Stopped by the user. {text}")
            } else {
                text
            };
            return batch.report(index, Err(text));
        };
        let after = if turn_stopping {
            Snapshot::capture_ledger_only(&ledger_paths)
        } else {
            Snapshot::capture(self.files.root(), rules, &ledger_paths, &Cancel::new())
        };
        let diff = before.diff(&after, self.files.root(), rules);
        if !diff.paths.is_empty() || diff.incomplete {
            turn_changes
                .borrow_mut()
                .command(&diff.paths, diff.incomplete);
            if let Err(error) = session.borrow_mut().command_changes(&CommandChanges {
                call_id: call.id.clone(),
                paths: diff.paths,
                incomplete: diff.incomplete,
            }) {
                problem
                    .borrow_mut()
                    .get_or_insert_with(|| error.to_string());
            }
        }
        let stopped = result.is_err() && (by_user || turn_stopping);
        let (title, body) = match &result {
            Ok(_) => (wording::ran(call, elapsed, true, false), String::new()),
            Err(text) => (
                wording::ran(call, elapsed, false, stopped),
                wording::tail(text, RESULT_TAIL),
            ),
        };
        let failed = result.is_err() && !stopped;
        let result = match result {
            Err(text) if stopped && by_user => Err(format!("Stopped by the user. {text}")),
            result => result,
        };
        let (Ok(text) | Err(text)) = &result;
        self.finish(key, title, failed, body, wording::details(call, text, None));
        batch.report(index, result)
    }

    /// Polls, writes to or stops a background command. Esc or stopping
    /// the turn ends a wait, never the command.
    fn process(
        &self,
        batch: &mut Batch<'_>,
        index: usize,
        key: u64,
        call: &Call,
    ) -> Result<(), Stop> {
        let cancel = Cancel::new();
        let registration = batch.stop_token().register({
            let cancel = cancel.clone();
            move || cancel.cancel()
        })?;
        self.running.begin(cancel.clone());
        self.send(Update::Started {
            search: false,
            key,
            title: wording::running(call),
        });
        let result = self.shell.processes().call(&call.arguments, &cancel);
        self.running.end();
        drop(registration);
        let (Ok(text) | Err(text)) = &result;
        let details = wording::details(call, text, None);
        match &result {
            Ok(_) => self.finish(
                key,
                wording::done(call, None),
                false,
                String::new(),
                details,
            ),
            Err(failure) => self.finish(key, wording::failed(call), true, failure.clone(), details),
        }
        batch.report(index, result)
    }

    /// Reads saved output. Stopping the turn stops a search of it.
    fn saved(
        &self,
        batch: &mut Batch<'_>,
        index: usize,
        key: u64,
        call: &Call,
    ) -> Result<(), Stop> {
        let cancel = Cancel::new();
        let registration = batch.stop_token().register({
            let cancel = cancel.clone();
            move || cancel.cancel()
        })?;
        let result = self.outputs.call(&call.arguments, &cancel);
        let result = self.shell.processes().noted(result);
        drop(registration);
        let (Ok(text) | Err(text)) = &result;
        let details = wording::details(call, text, None);
        match &result {
            Ok(_) => self.finish(
                key,
                wording::done(call, None),
                false,
                String::new(),
                details,
            ),
            Err(failure) => self.finish(key, wording::failed(call), true, failure.clone(), details),
        }
        batch.report(index, result)
    }

    /// Runs a file call and shows an applied change as its diff. A search
    /// shows a row while it runs, and Esc stops it through [`Running`] as
    /// it stops a command.
    #[allow(clippy::too_many_arguments)]
    fn file(
        &mut self,
        batch: &mut Batch<'_>,
        index: usize,
        key: u64,
        call: &Call,
        preview: Option<&Preview>,
        store: &Store,
        session: &RefCell<&mut Writer>,
        turn_changes: &RefCell<TurnCollector>,
        problem: &RefCell<Option<String>>,
    ) -> Result<(), Stop> {
        let search = [files::FIND, files::SEARCH].contains(&call.name.as_str());
        let cancel = Cancel::new();
        let mut registration = None;
        if search {
            registration = Some(batch.stop_token().register({
                let cancel = cancel.clone();
                move || cancel.cancel()
            })?);
            self.running.begin(cancel.clone());
            self.send(Update::Started {
                search,
                key,
                title: wording::running(call),
            });
        }
        let result = self
            .files
            .call(&call.name, &call.arguments, &cancel, &self.rules);
        let by_user = search && self.running.end();
        drop(registration);
        let result = match result {
            Some(Ok(done)) => {
                if let Some(seen) = &done.seen {
                    session.borrow_mut().seen(&call.id, seen);
                }
                if let Some(applied) = &done.change {
                    turn_changes.borrow_mut().file(applied);
                    if let Err(error) = session::record_file_change(
                        store,
                        &mut session.borrow_mut(),
                        &call.id,
                        applied,
                    ) {
                        problem
                            .borrow_mut()
                            .get_or_insert_with(|| error.to_string());
                    }
                }
                Ok(done)
            }
            Some(Err(failure)) => Err(failure.to_string()),
            None => Err(format!("{} is not a file tool.", call.name)),
        };
        use super::activity::Operation;
        let operation = match &result {
            Ok(done) if call.name == files::READ => {
                // Each returned source line ends with LF before the range note.
                Some(Operation::Read(
                    done.output.bytes().filter(|&b| b == b'\n').count(),
                ))
            }
            Ok(done)
                if search
                    && !by_user
                    && done
                        .found
                        .as_ref()
                        .is_some_and(|found| found.stopped.is_none()) =>
            {
                Some(Operation::Search)
            }
            _ => None,
        };
        let (title, failed, body, result) = match result {
            Ok(done) => {
                let mut stopped = false;
                let title = match &done.found {
                    Some(found) => {
                        stopped = by_user && found.stopped == Some(Stopped::Cancelled);
                        wording::searched(call, found, stopped)
                    }
                    None => wording::done(call, preview),
                };
                let body = preview
                    .map(|preview| wording::applied(&preview.diff))
                    .unwrap_or_default();
                let output = match stopped {
                    true => format!("Stopped by the user.\n{}", done.output),
                    false => done.output,
                };
                (title, false, body, Ok(output))
            }
            Err(failure) => (wording::failed(call), true, failure.clone(), Err(failure)),
        };
        let (Ok(text) | Err(text)) = &result;
        let diff = preview
            .filter(|_| !failed)
            .map(|preview| preview.diff.as_str());
        self.send(Update::Finished {
            key,
            title,
            failed,
            body,
            details: wording::details(call, text, diff),
            patch_path: diff
                .filter(|s| !s.is_empty())
                .map(|_| call.path().to_owned()),
            operation,
        });
        batch.report(index, self.shell.processes().noted(result))
    }
}
