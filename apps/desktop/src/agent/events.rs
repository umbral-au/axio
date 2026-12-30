//! Read one line of the turn's record and put each message in its place.
use super::*;

impl Answer {
    // The index of the message `id` names, added when it is new.
    pub(super) fn message(&mut self, id: Option<u64>) -> usize {
        self.messages
            .iter()
            .position(|(known, _)| *known == id)
            .unwrap_or_else(|| {
                self.messages.push((id, String::new()));
                self.messages.len() - 1
            })
    }

    pub(super) fn add_text(&mut self, at: usize, delta: &str) {
        let last = at + 1 == self.messages.len();
        let message = &mut self.messages[at].1;
        let appends = last && !message.trim().is_empty();
        message.push_str(delta);
        if appends && let Some((_, text)) = self.said.last_mut() {
            self.text.push_str(delta);
            text.end = self.text.len();
        } else {
            self.join();
        }
    }

    // Separates messages as `axio sessions export` does, so a chat reads the
    // same once it is reopened.
    pub(super) fn join(&mut self) {
        self.joined += 1;
        self.text.clear();
        self.said.clear();
        for (id, message) in &self.messages {
            if message.trim().is_empty() {
                continue;
            }
            self.text.truncate(self.text.trim_end().len());
            if let Some((_, last)) = self.said.last_mut() {
                last.end = self.text.len();
                self.text.push_str("\n\n");
            }
            let start = self.text.len();
            self.text.push_str(message);
            self.said.push((*id, start..self.text.len()));
        }
    }

    pub(super) fn event(&mut self, line: &[u8]) -> Result<(), ()> {
        let v: Value = serde_json::from_slice(line).map_err(|_| ())?;
        let kind = EventName::parse(v["type"].as_str().ok_or(())?);
        let ends = kind == EventName::ItemCompleted;
        if (ends || kind == EventName::ItemStarted)
            && let Some(id) = v["id"].as_u64()
        {
            // What comes after the end of the turn does not show here.
            let whole = ends && self.items.contains_key(&id) && self.ended.is_none();
            self.items.insert(id, whole);
        }
        if kind == EventName::Result {
            (self.numbered, self.steered) = (v["items"].as_u64(), v["steers"].as_u64());
        }
        if self.other.is_some() && self.outcome.is_none() {
            return self.other_event(&v, kind);
        }
        // Nothing follows an open question but its answer or the end of the
        // turn, which another program can stop.
        if self.outcome.is_some() || (self.review.is_some() && kind != EventName::TurnEnded) {
            return Err(());
        }
        // Whatever comes next, the wait the notice describes is over.
        if !self.notice.is_empty() {
            self.notice.clear();
            self.status = "Thinking";
        }
        match kind {
            EventName::TurnStarted => {
                if v["version"] != VERSION || self.session.is_some() {
                    return Err(());
                }
                self.session = Some(session(&v).ok_or(())?);
                self.known.begin();
                self.status = "Thinking";
            }
            EventName::ItemDelta if v["kind"] == item::MESSAGE => {
                if self.ended.is_some() || self.session.is_none() {
                    return Err(());
                }
                let delta = v["delta"].as_str().ok_or(())?;
                if self.text.len() + delta.len() > LIMIT {
                    return Err(());
                }
                let at = self.message(v["id"].as_u64());
                self.add_text(at, delta);
                self.status = "Responding";
            }
            EventName::ItemCompleted if v["item"]["type"] == item::MESSAGE => {
                if self.ended.is_some() || self.session.is_none() {
                    return Err(());
                }
                let text = v["item"]["text"].as_str().ok_or(())?;
                let at = self.message(v["id"].as_u64());
                if self.messages[at].1 != text {
                    let others = self.text.len().saturating_sub(self.messages[at].1.len());
                    if others + text.len() > LIMIT {
                        return Err(());
                    }
                    self.messages[at].1 = text.into();
                    self.join();
                }
            }
            EventName::ItemStarted if v["item"]["type"] == item::TOOL_CALL => {
                let name = match v["item"]["name"].as_str() {
                    Some(tool::READ_FILE) => "Read file",
                    Some(tool::FIND_FILES) => "Find files",
                    Some(tool::SEARCH_FILES) => "Search files",
                    Some(tool::SHELL) => "Shell requested",
                    Some(tool::EDIT_FILE | tool::WRITE_FILE) => "Write requested",
                    _ => "Tool requested",
                };
                self.status = name;
                let id = v["id"].as_u64().ok_or(())?;
                if self.tools.len() < STEPS {
                    self.tools.push(Step {
                        name,
                        id,
                        ..Default::default()
                    });
                } else {
                    self.unlisted.push(id);
                }
            }
            EventName::ItemStarted if v["item"]["type"] == item::WEB_SEARCH => {
                self.status = "Searching the web";
                let id = v["id"].as_u64().ok_or(())?;
                if self.tools.len() < STEPS {
                    self.tools.push(Step {
                        name: "Web search",
                        id,
                        ..Default::default()
                    });
                } else {
                    self.unlisted.push(id);
                }
            }
            EventName::ItemCompleted if v["item"]["type"] == item::WEB_SEARCH => {
                let (id, item) = (v["id"].as_u64().ok_or(())?, &v["item"]);
                // It runs in the next reply, which has a step for it.
                if item["status"] == status::LATER {
                    self.tools.retain(|s| s.id != id);
                    self.unlisted.retain(|other| *other != id);
                } else if let Some(step) = self.tools.iter_mut().find(|s| s.id == id) {
                    let pages = item["sources"].as_array().map_or(&[][..], Vec::as_slice);
                    step.pages = pages.iter().filter_map(Page::parse).collect();
                    // It left this machine, so all of it shows. The engine
                    // bounds it and marks what it had to cut.
                    step.target = one_line(item["query"].as_str().unwrap_or_default(), LIMIT);
                    if step.target.is_empty() && item["status"] == status::DONE {
                        step.name = "Web page";
                        step.target = match &step.pages[..] {
                            [page] => page.url.split_once("://").map_or("", |(_, rest)| rest),
                            _ => "address not given",
                        }
                        .into();
                    }
                    step.result = match item["status"].as_str() {
                        Some(status::DONE) => "Done",
                        _ => "Failed",
                    };
                }
                self.status = "Thinking";
            }
            // The arguments are complete only once the call is.
            EventName::ItemCompleted if v["item"]["type"] == item::TOOL_CALL => {
                let id = v["id"].as_u64().ok_or(())?;
                let name = v["item"]["name"].as_str().unwrap_or_default();
                let arguments: Value =
                    serde_json::from_str(v["item"]["arguments"].as_str().unwrap_or_default())
                        .unwrap_or_default();
                let field = |key: &str| arguments[key].as_str().unwrap_or_default();
                let (target, path) = match name {
                    tool::READ_FILE | tool::EDIT_FILE | tool::WRITE_FILE => {
                        (field("path").into(), field("path"))
                    }
                    tool::FIND_FILES | tool::SEARCH_FILES if !field("path").is_empty() => {
                        (format!("{} in {}", field("pattern"), field("path")), "")
                    }
                    tool::FIND_FILES | tool::SEARCH_FILES => (field("pattern").into(), ""),
                    tool::SHELL => (field("command").into(), ""),
                    _ => (String::new(), ""),
                };
                if let Some(step) = self.tools.iter_mut().find(|s| s.id == id) {
                    step.call_id = v["item"]["call_id"].as_str().unwrap_or_default().into();
                    step.target = one_line(&target, 80);
                    step.file = match markdown::target(&self.root, path) {
                        markdown::Target::File(file) if !path.is_empty() => Some(file),
                        _ => None,
                    };
                }
            }
            EventName::DesktopReview => {
                if self.session.is_none() || self.ended.is_some() {
                    return Err(());
                }
                let next = self.last_request.checked_add(1).ok_or(())?;
                self.review = Some(Review::parse(&v, next)?);
                if let Some(call) = v["call_id"].as_str()
                    && let Some(step) = self.tools.iter_mut().rev().find(|s| s.call_id == call)
                {
                    step.held = true;
                }
                self.last_request = next;
                self.status = "Needs you";
            }
            EventName::ItemCompleted if v["item"]["type"] == item::TOOL_RESULT => {
                let item = &v["item"];
                let call = item["call_id"].as_str().ok_or(())?;
                if matches!(
                    item["status"].as_str(),
                    Some(status::DONE | status::FAILED | status::NOT_RUN | status::INTERRUPTED)
                ) {
                    self.reported(call);
                }
                // A tool or command that failed can have written something.
                let step = self.tools.iter().rev().find(|s| s.call_id == call);
                self.writes += usize::from(
                    item["status"] != status::NOT_RUN
                        && step.is_none_or(|s| s.name.ends_with(" requested")),
                );
                if let Some(step) = self
                    .tools
                    .iter_mut()
                    .rev()
                    .find(|s| s.call_id == call && s.result.is_empty())
                {
                    step.result = match item["status"].as_str() {
                        Some(status::DONE) => "Done",
                        Some(status::FAILED) => "Failed",
                        Some(status::NOT_RUN) if step.declined => "Declined",
                        Some(status::NOT_RUN) if item["reason"] == cause::REFUSED => "Blocked",
                        Some(status::NOT_RUN) => "Skipped",
                        Some(status::INTERRUPTED) => "Stopped",
                        _ => return Err(()),
                    };
                    // A declined call's output only repeats that to the model.
                    if let Some(why) = step.blocked.take() {
                        step.output = why;
                    } else if !step.declined
                        && (step.name == "Shell requested" || step.result != "Done")
                    {
                        step.output = redact::output(
                            item["output"].as_str().unwrap_or_default(),
                            std::env::home_dir().as_deref(),
                        );
                        step.gap = redact::excerpt(&step.output);
                    }
                    step.name = match step.name {
                        "Shell requested" => "Command",
                        "Write requested" => "File change",
                        name => name,
                    };
                }
                self.status = "Thinking";
            }
            // It comes just before the call's result.
            EventName::ToolRefused => {
                let call = v["call_id"].as_str().ok_or(())?;
                if let Some(step) = self
                    .tools
                    .iter_mut()
                    .rev()
                    .find(|s| s.call_id == call && s.result.is_empty())
                {
                    step.declined = declined(&v["reason"]);
                    step.blocked = (!step.declined).then(|| blocked(&v, self.read_only));
                }
            }
            EventName::StepUsage if v["purpose"] == "turn" => {
                self.report(Fullness::reported(&v["context"]));
            }
            // A reply that is sent again voids its text and the calls it
            // had started, which never ran. Earlier replies stand.
            EventName::StepRetrying => {
                let void = v["discarded"].as_array().ok_or(())?;
                let gone = |id: u64| void.iter().any(|v| v.as_u64() == Some(id));
                self.items
                    .extend(void.iter().filter_map(Value::as_u64).map(|id| (id, true)));
                self.tools.retain(|s| !gone(s.id));
                self.unlisted.retain(|id| !gone(*id));
                self.messages.retain(|(id, _)| !id.is_some_and(gone));
                self.join();
                self.status = retrying(v["attempt"].as_u64());
                self.notice = wait(&v, !void.is_empty());
            }
            EventName::CompactionStarted => {
                self.status = "Compacting";
                self.notice = "Summarizing earlier messages to free up context.".into();
            }
            EventName::TurnEnded => {
                if self.ended.is_some() || self.session.is_none() {
                    return Err(());
                }
                let outcome = v["outcome"].as_str().ok_or(())?;
                self.ended = Some(outcome.to_owned());
                self.stop = stop(&v["stop"]);
                if self.review.take().is_some() {
                    self.status = "Thinking";
                }
            }
            EventName::Result => {
                if v["version"] != VERSION
                    || self.ended.is_none()
                    || self.ended.as_deref() != v["turn_outcome"].as_str()
                    || self.session.as_deref() != v["session"].as_str()
                {
                    return Err(());
                }
                self.used = crate::choice::used(&v);
                self.stop = stop(&v["stop"]).or(self.stop);
                if v["cleanup"] == status::COMPLETE {
                    self.receipt = crate::turn_files::digest(&v["desktop_turn"]);
                }
                let mut spent = vec![spent(&v["usage"], &v["cost"])];
                spent.extend(news::whole(&v));
                spent.retain(|part| !part.is_empty());
                self.usage = spent.join(" · ");
                self.report(Fullness::reported(&v["context"]));
                self.messages = Vec::new();
                let error = v["error"].as_str().unwrap_or_default();
                let refusals = v["refusals"].as_array().map_or(&[][..], Vec::as_slice);
                let declined = refusals.iter().filter(|r| declined(&r["reason"])).count();
                self.refused = !refusals.is_empty();
                // A refusal explains only a turn that otherwise completed. One
                // that failed, was not recorded or had a tool fail has a cause
                // of its own.
                let outcome = if v["turn_outcome"] == status::INTERRUPTED
                    || v["outcome"] == status::INTERRUPTED
                {
                    "Stopped"
                } else if v["turn_outcome"] != status::COMPLETED || error.starts_with(UNRECORDED) {
                    "Turn failed"
                } else if v["strict"] == true
                    && v["exit_code"] == exit::FAILURE
                    && v["cleanup"] == status::COMPLETE
                    && self.tools.iter().any(|s| s.result == "Failed")
                {
                    "Finished with errors"
                } else if !refusals.is_empty() {
                    "Tool refused"
                } else if v["outcome"] == status::COMPLETED
                    && v["exit_code"] == exit::SUCCESS
                    && v["cleanup"] == status::COMPLETE
                {
                    "Complete"
                } else {
                    "Turn failed"
                };
                self.why = match outcome {
                    "Turn failed" => hint(error),
                    "Tool refused" if declined == refusals.len() => Some(USER_DECLINED),
                    "Tool refused" if declined > 0 => Some(
                        "Some actions did not run. You declined at least one, and Axio blocked another.",
                    ),
                    "Tool refused" => {
                        let why = |refusal: &Value| match unreviewable(&refusal["reason"]) {
                            None if self.read_only && only_reads(refusal) => Some(READ_ONLY),
                            why => why,
                        };
                        let first = why(&refusals[0]);
                        first.filter(|_| refusals.iter().all(|refusal| why(refusal) == first))
                    }
                    _ => None,
                };
                if outcome == "Turn failed" {
                    self.error = redact(error, std::env::home_dir().as_deref());
                    self.status = outcome;
                }
                self.outcome = Some(outcome);
            }
            _ => self.news(&v, kind),
        }
        Ok(())
    }
}

// The chat an event names.
pub(super) fn session(event: &Value) -> Option<String> {
    let id = event["session"].as_str()?;
    let plain = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
    (!id.is_empty() && id.len() <= 128 && id.bytes().all(plain)).then(|| id.to_owned())
}

pub(super) fn stop(value: &Value) -> Option<&'static str> {
    ["provider", "tool", "step_limit", "output", "input"]
        .into_iter()
        .find(|s| value == s)
}
