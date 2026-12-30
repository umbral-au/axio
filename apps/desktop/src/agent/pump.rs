//! Follow a turn's record until the process ends and settle outstanding actions.
use super::*;

impl Answer {
    // Settles the steps whose result never arrived, once the engine is gone.
    // Only a call that provably never started counts as not run.
    pub(super) fn settle(&mut self) {
        let mut acted = !self.approved.is_empty();
        for step in self.tools.iter_mut().filter(|s| s.result.is_empty()) {
            // The engine runs a call only after the model has finished it.
            let unasked = step.call_id.is_empty() && self.outcome.is_some();
            step.result = if step.declined {
                "Declined"
            } else if (step.held && !self.approved.contains(&step.call_id)) || unasked {
                "Not run"
            } else {
                acted |= !step.call_id.is_empty()
                    && !matches!(step.name, "Read file" | "Find files" | "Search files");
                "Outcome unknown"
            };
        }
        if acted {
            self.notice = UNSETTLED.into();
        }
    }
}

impl Agent {
    pub fn pump(&mut self) -> bool {
        let mut changed = self.insist();
        let Some(f) = self.flight.as_mut() else {
            return false;
        };
        if f.child.is_some() && !f.alive() {
            f.over.store(true, Ordering::Release);
        }
        let seconds = f.started.elapsed().as_secs();
        changed |= seconds != self.elapsed_seconds;
        self.elapsed_seconds = seconds;
        let answer = self.history.last_mut().unwrap();
        for _ in 0..128 {
            match f.events.try_recv() {
                // What follows an event that cannot be read is not reliable.
                Ok(run::Output::Line(_)) if f.error.is_some() => {}
                Ok(run::Output::Line(line)) => {
                    f.read += line.len() as u64;
                    self.last_update = seconds;
                    f.see_answer(answer);
                    if answer.event(&line).is_err()
                        || answer.review.as_ref().is_some_and(|review| match f.mode {
                            Mode::ReadOnly => true,
                            // A person only approves what they can see in full.
                            // Another agent's request can still be declined.
                            Mode::Review => review.approvable() && review.missing().is_some(),
                            Mode::Alone => false,
                        })
                        || (self.session.is_some()
                            && answer.session.is_some()
                            && self.session != answer.session)
                    {
                        f.give_up(INVALID, answer);
                    }
                    answer.see_words(&f.run);
                    if f.read <= self.stood.record {
                        self.stood.request = answer.last_request;
                        self.stood.ended |= answer.outcome.is_some() || f.error.is_some();
                    }
                    // Another program can ask for the stop.
                    if answer.waits() || answer.outcome.is_some() {
                        answer.stopped |= f.run.stopping();
                    }
                    if f.goes_on.is_some() {
                        answer.open_review();
                        f.go_on(answer.last_request);
                    }
                    if f.stopped.is_some() {
                        answer.notice.clear();
                        answer.status = if f.told { "Stopping" } else { UNCHECKED };
                    }
                    if self.session.is_none() {
                        self.session.clone_from(&answer.session)
                    }
                    changed = true;
                }
                Ok(run::Output::Problem(e)) => f.give_up(e, answer),
                // Raw error output is classified and redacted here and never kept.
                Ok(run::Output::Printed(mut bytes, whole)) => {
                    if !whole {
                        // The cut can fall inside a secret, so drop the partial line.
                        let end = bytes.iter().rposition(|&b| b == b'\n').map_or(0, |n| n + 1);
                        bytes.truncate(end);
                    }
                    let text = without_notes(&String::from_utf8_lossy(&bytes));
                    f.hint = hint(&text);
                    f.diagnostic = redact(&text, std::env::home_dir().as_deref());
                }
                Err(TryRecvError::Empty) => {
                    changed |= f.see_answer(answer);
                    // Nothing in the record says that another program asked
                    // for a stop while the question was open.
                    if answer.waits() {
                        answer.stopped |= f.run.stopping();
                    }
                    break;
                }
                Err(TryRecvError::Disconnected) => {
                    // The result has to speak for an engine that another app started.
                    let status = match f.child.as_mut().map(Child::try_wait) {
                        Some(Ok(None)) => break,
                        Some(Ok(Some(s))) => s.success(),
                        Some(Err(_)) => false,
                        // The record cannot be read to its end.
                        None if f.lock.state() != run::State::Ended => break,
                        None => true,
                    };
                    // The engine may have died after an answer let it act.
                    answer.see_last_answer(&f.run);
                    answer.stopped |= f.run.stopping();
                    answer.unask();
                    answer.notice.clear();
                    // A turn can finish before Stop reaches it. Any other
                    // result may only describe the interruption.
                    let finished =
                        status && f.error.is_none() && answer.outcome == Some("Complete");
                    if f.error.is_some() || f.mode == Mode::ReadOnly {
                        answer.receipt = None;
                    }
                    // A stop that got lost ended nothing. One that is there
                    // counts, also if this window could not see it for a while.
                    let told = match f.child {
                        Some(_) => f.told,
                        None => f.run.stopping() && (f.stopped.is_some() || answer.unstopped),
                    };
                    answer.status = if told && !finished {
                        "Stopped"
                    } else if let Some(e) = f.error {
                        e
                    } else {
                        match answer.outcome {
                            Some("Complete") if !status => "Engine failed",
                            Some(s) => s,
                            None if answer.session.is_none() => "Could not start",
                            None => "Incomplete reply",
                        }
                    };
                    // Stderr also carries notices and refusals, so it names
                    // the cause only when no result does.
                    let hint = match answer.status {
                        "Could not start" | "Incomplete reply" => f.hint,
                        "Tool refused" | "Turn failed" => answer.why,
                        _ => None,
                    };
                    // The engine records turn.started before starting an agent.
                    // An unreadable stream is not proof of non-delivery.
                    answer.cause = match &mut answer.other {
                        Some(other) => {
                            if other.message != Some(Delivery::Arrived)
                                && (f.error.is_some()
                                    || other.message.is_none()
                                        && answer.session.is_some()
                                        && answer.status != "Stopped")
                            {
                                other.message = Some(Delivery::Unknown);
                            }
                            self.undelivered = f.sent.is_none()
                                && (other.message == Some(Delivery::NotArrived)
                                    || answer.session.is_none() && other.message.is_none());
                            if other.unsent() && answer.status == "Incomplete reply" {
                                answer.status = "Turn failed";
                                format!("Axio lost touch with {}.", other.name).into()
                            } else {
                                other.cause(answer.status, hint).into()
                            }
                        }
                        None => cause(answer.status, answer.stop, hint).into(),
                    };
                    // Nobody knows what a record says that cannot be read.
                    if answer.outcome.is_none() && f.error != Some(UNREADABLE) {
                        answer.unreported();
                    }
                    answer.settle();
                    if !answer.cause.is_empty() {
                        answer.diagnostic =
                            evidence(&answer.error, std::mem::take(&mut f.diagnostic));
                    }
                    // It may have ended long before this window opened.
                    if let Some(took) = f.sent.and_then(|sent| f.run.lasted(sent)) {
                        self.elapsed_seconds = took.as_secs();
                    }
                    self.ended = self.flight.take().filter(|_| self.asked);
                    self.take_back();
                    return true;
                }
            }
        }
        self.take_back();
        self.give_way() || changed
    }
}
