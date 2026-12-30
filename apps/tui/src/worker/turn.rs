//! Running and recording a prompt, its replies and conversation compaction.

use std::cell::{RefCell, RefMut};
use std::io;
use std::sync::mpsc::Sender;
use std::time::Instant;

use axio_core::{Entry, Event, Item, Kind, Measure, Prompt, Stop, Tool, Turn};
use axio_engine::compaction::{self, Automatic, Hooks, Progress, Trigger, Uncompacted};
use axio_engine::provider::Provider;
use axio_engine::turn::end;
use axio_engine::{context, reasoning};
use axio_providers::provider::Retry;
use axio_runtime::pictures;
use axio_runtime::session::Point;
use axio_runtime::usage::{self, Totals};

use super::changes::TurnCollector;
use super::{Attached, Message, Retrying, Update, Worker};

impl Worker {
    /// Runs one prompt and returns how it ended, why it failed and what
    /// its replies used and cost. `attached` was read before the model was
    /// asked; it is recorded on the session once the prompt is.
    pub(super) fn turn(
        &mut self,
        mut prompt: String,
        draft_bytes: usize,
        attached: Vec<Attached>,
        turn: Turn,
        declared: &[Tool],
    ) -> (
        Result<(), Stop>,
        Option<String>,
        Option<String>,
        Option<String>,
    ) {
        let recorded = reasoning::record(
            &self.provider,
            &mut self.session,
            &mut self.branch.reasoning,
        );
        if let Err(error) = recorded {
            let stop = turn.reject();
            return (
                Err(stop),
                Some(format!("Could not record the session: {error}.")),
                None,
                None,
            );
        }
        let parent = self.session.head();
        let reads: Vec<_> = attached.into_iter().map(|read| read.seen).collect();
        let seq = match context::record_prompt(
            &self.provider,
            &mut self.session,
            &mut self.branch,
            &mut prompt,
            draft_bytes,
            &reads,
            &[],
        ) {
            Ok(seq) => seq,
            Err(error) => {
                let stop = turn.reject();
                return (
                    Err(stop),
                    Some(format!("Could not record the session: {error}.")),
                    None,
                    None,
                );
            }
        };
        self.show_pictures();
        let Worker {
            provider,
            store,
            session,
            branch,
            runtime,
            tools,
            instructions,
            spent,
            threshold_setting,
            max_steps,
            context,
        } = self;
        let mut replies = Totals::default();
        let out = tools.out.clone();
        let name = provider.name().to_owned();
        // Only Responses decodes reasoning exclusively from summary_text.
        let summaries = matches!(provider, Provider::Responses { .. });
        let runtime = &*runtime;
        let store = &*store;
        let problem = RefCell::new(None);
        let turn_changes = RefCell::new(TurnCollector::new(seq));
        let mut ended = false;
        let measure = match context.take() {
            Some(tokens) => Measure::new(tokens.saturating_add(Measure::estimate(prompt.len())), 0),
            None => {
                Measure::estimated(instructions, declared, branch.history.entries(), &prompt, 0)
            }
        };
        let threshold = provider.threshold(*threshold_setting);
        let mut automatic = Automatic::new(threshold, &branch.history, runtime, measure, seq);
        // The executor notes what each file call saw, and the events write
        // it with the call's result, so both need the writer.
        let recorder = RefCell::new(&mut *session);
        let writer = || RefMut::map(recorder.borrow_mut(), |writer| &mut **writer);
        let result = turn.run_steps(
            Prompt {
                instructions,
                history: branch.history.entries(),
                text: &prompt,
            },
            declared,
            *max_steps,
            |request, stream| {
                automatic.step(
                    request,
                    stream,
                    provider,
                    &writer,
                    &mut Hooks {
                        progress: &mut |progress| {
                            compacting(&out, progress, &mut replies, &problem);
                        },
                        retry: &mut |retry| retrying(&out, &name, retry),
                        summary_retry: &mut |retry| retrying(&out, &name, retry),
                    },
                )?;
                let reply = provider.spent(usage::TURN).pop();
                automatic.replied(request.items, reply.as_ref());
                if let Some(reply) = reply {
                    recorder.borrow_mut().usage(&reply);
                    replies.add(&reply);
                }
                Ok(())
            },
            |batch| tools.answer(batch, runtime, store, &recorder, &turn_changes, &problem),
            |event| {
                if let Err(error) = recorder.borrow_mut().record(event) {
                    problem
                        .borrow_mut()
                        .get_or_insert_with(|| error.to_string());
                }
                ended |= matches!(event, Event::TurnEnded { .. });
                show(&out, event, summaries);
                // A step that cannot be recorded must not go on to run tools.
                match *problem.borrow() {
                    Some(_) => Err(io::Error::other("the session could not be recorded")),
                    None => Ok(()),
                }
            },
        );
        let mut problem = problem.into_inner();
        if !ended {
            // A turn stopped before it started reports no events.
            let event = Event::TurnEnded {
                outcome: result.outcome,
            };
            if let Err(error) = session.record(event) {
                problem.get_or_insert_with(|| error.to_string());
            }
        }
        if let Err(error) = session.commit() {
            problem.get_or_insert_with(|| error.to_string());
        }
        // The next turn continues from what the log holds, with what the
        // turn compacted.
        *context = Some(automatic.tokens(&result.items));
        // The script has no model, so no context to fill.
        let used = (provider.model().is_some())
            .then(|| automatic.context(&result.items, provider.window()));
        let overflow = automatic.failure().map(str::to_owned);
        let synced = match automatic.into_compacted() {
            Some((history, synced)) => {
                branch.history = history;
                synced
            }
            None => {
                branch.history.push(seq, Entry::Prompt(prompt));
                0
            }
        };
        let items = result.items.into_iter().zip(session.turn_items());
        for (item, seq) in items.skip(synced) {
            branch.history.push(*seq, Entry::Item(item));
        }
        branch.prompts.push(Point {
            seq,
            parent,
            draft_bytes,
        });
        if let Some(collected) = turn_changes.into_inner().finish() {
            branch.changes.push(collected);
        }
        let failure = match (problem, result.outcome) {
            (Some(problem), _) => Some(format!("Could not record the session: {problem}.")),
            (None, Ok(()) | Err(Stop::Cancelled)) => None,
            (None, Err(Stop::Provider)) if overflow.is_some() => overflow,
            (None, Err(stop)) => Some(end::stopped(stop, provider, *max_steps)),
        };
        spent.merge(&replies);
        let line = crate::usage::brief(&replies, spent, used.as_ref());
        let details = crate::usage::details(Some(&replies), spent, used.as_ref());
        tools.send(Update::Meter(super::status::Status {
            context: used,
            cost: spent.cost(),
        }));
        (result.outcome, failure, line, Some(details))
    }

    /// Prepares the pictures that Desktop sent in this session for the
    /// next request.
    fn show_pictures(&mut self) {
        let readable = self.provider.reads_pictures();
        pictures::choose(&mut self.branch.history, readable, &self.store);
    }

    /// Replaces older entries of the conversation with a summary the
    /// model writes, and records the checkpoint. The summary request has
    /// no tools and no part in the conversation.
    pub(super) fn compact(&mut self, note: &str, turn: Turn) -> (Result<(), Stop>, Option<String>) {
        // A level chosen since the last request is recorded before the
        // summary request, which carries it, at most high.
        let recorded = reasoning::record(
            &self.provider,
            &mut self.session,
            &mut self.branch.reasoning,
        );
        if let Err(error) = recorded {
            let stop = turn.reject();
            self.tools.send(Update::Compacted {
                title: "Did not compact the conversation".into(),
                body: String::new(),
                failed: true,
            });
            return (
                Err(stop),
                Some(format!("Could not record the session: {error}.")),
            );
        }
        self.show_pictures();
        let name = self.provider.name().to_owned();
        let out = &self.tools.out;
        let recorder = RefCell::new(&mut self.session);
        let compaction = compaction::compact(
            &self.branch.history,
            note,
            None,
            turn,
            &mut self.provider,
            &self.runtime,
            &|| RefMut::map(recorder.borrow_mut(), |writer| &mut **writer),
            &mut |retry| retrying(out, &name, retry),
        );
        if let Some(used) = &compaction.used {
            self.spent.add(used);
        }
        let (title, failed) = match &compaction.result {
            Ok(done) => {
                let tokens = (done.checkpoint.before, done.checkpoint.after);
                let used = compaction.used.as_ref();
                let title = compaction::done(done.dropped, false, tokens, compaction.elapsed, used);
                (title, false)
            }
            Err(Uncompacted::Nothing) => (
                "Nothing older than the recent work to compact.".into(),
                false,
            ),
            Err(Uncompacted::Larger) => (
                "Not compacted: the summary would not be smaller than what it replaces.".into(),
                false,
            ),
            Err(Uncompacted::Failed(_) | Uncompacted::Stopped) => {
                ("Did not compact the conversation".into(), true)
            }
        };
        self.tools.send(Update::Compacted {
            title,
            body: String::new(),
            failed,
        });
        let failure = match compaction.result {
            Ok(done) => {
                self.branch.history = done.history;
                self.context = None;
                None
            }
            Err(Uncompacted::Failed(reason)) => Some(reason),
            Err(_) => None,
        };
        let unrecorded = compaction
            .unrecorded
            .map(|problem| format!("Could not record the session: {problem}."));
        (compaction.outcome, failure.or(unrecorded))
    }
}

/// Shows an automatic compaction as a row, and counts its summary request
/// with the turn's replies.
fn compacting(
    out: &Sender<Message>,
    progress: Progress<'_>,
    replies: &mut Totals,
    problem: &RefCell<Option<String>>,
) {
    let update = match progress {
        Progress::Started {
            tokens,
            threshold,
            trigger,
            ..
        } => Update::Compacting(match (trigger, threshold) {
            (Trigger::Threshold, Some(threshold)) => format!(
                "Compacting automatically: ~{} tokens, over the threshold of {}",
                context::grouped(tokens),
                context::grouped(threshold)
            ),
            _ => format!(
                "Compacting automatically: the request was too long for the model at ~{} tokens",
                context::grouped(tokens)
            ),
        }),
        Progress::Ended(report) => {
            if let Some(used) = &report.used {
                replies.add(used);
            }
            if let Some(unrecorded) = &report.unrecorded {
                problem
                    .borrow_mut()
                    .get_or_insert_with(|| unrecorded.clone());
            }
            let (title, body, failed) = report.row();
            Update::Compacted {
                title,
                body,
                failed,
            }
        }
    };
    let _ = out.send(Message::Worker(update));
}

/// Tells the interface that the request is sent again after a wait.
fn retrying(out: &Sender<Message>, name: &str, retry: &Retry) {
    let update = Update::Retrying(Retrying {
        name: name.to_owned(),
        retry: *retry,
        until: Instant::now() + retry.delay,
    });
    let _ = out.send(Message::Worker(update));
}

/// Passes assistant text on as it streams, with where each reply starts
/// and whether it was discarded.
fn show(out: &Sender<Message>, event: Event<'_>, summaries: bool) {
    let update = match event {
        Event::ItemStarted {
            item: Item::Reasoning { .. },
            ..
        } if summaries => Update::Thinking,
        Event::ItemCompleted {
            item: Item::Reasoning { text },
            stop,
            ..
        } if summaries => {
            let summary = if stop.is_none() {
                let end = text.floor_char_boundary(4096);
                let mut clean = axio_term::sanitize(&text[..end]).replace('\t', "    ");
                if end < text.len() {
                    clean.push('…');
                }
                clean
            } else {
                String::new()
            };
            Update::Summary(summary)
        }
        Event::ItemStarted {
            item: Item::Steer { .. },
            ..
        } => Update::Steered,
        Event::StepStarted { .. } => Update::Step,
        Event::ReplyDiscarded { .. } => Update::Discarded,
        Event::ItemDelta {
            kind: Kind::Message,
            delta,
            ..
        } => Update::Text(delta.to_owned()),
        Event::ItemCompleted {
            item: Item::Message { .. },
            ..
        } => Update::TextEnd,
        _ => return,
    };
    let _ = out.send(Message::Worker(update));
}
