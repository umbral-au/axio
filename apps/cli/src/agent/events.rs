//! What the agent does and says, on its way into the record and the log.

use std::collections::HashMap;
use std::path::Path;

use axio_agents::{
    Answer, Approval, Cause, Command, Event, Helper, Kind, Questions, Raw, Ready, Status,
};
use axio_core::Item;
use axio_protocol::item;
use axio_protocol::status;
use axio_runtime::runs::Mode;
use serde_json::Value;

use super::asked::{Choices, Decision, Question, Wants};
use super::filter::{Filter, Stream};
use super::record::{self, Actor};
use super::turn::{Over, Turn};
use crate::context::without_prefix;
use crate::review_text::PREVIEW_LIMIT;

/// The longest name, notice and reason, in bytes.
const NAME: usize = 200;
const NOTICE: usize = 4 * axio_agents::TITLE_LIMIT;
const REASON: usize = 4096;
/// The most that is kept track of at once, in number and in bytes. An agent
/// gone wild would fill the memory.
const OPEN: usize = 4096;
const ROOM: usize = 32 * 1024 * 1024;

/// What the turn has shown so far, under numbers of its own.
pub(super) struct Items {
    run: String,
    last: u64,
    texts: Vec<Text>,
    steps: HashMap<String, Step>,
    /// Allowed actions that the agent named no step for.
    loose: Vec<u64>,
    /// The agent's ids of its helpers, in the order they came up.
    helpers: Vec<String>,
    /// The last whole message.
    message: String,
}

/// A message or a thought that is still being written.
struct Text {
    theirs: String,
    number: u64,
    kind: &'static str,
    stream: Stream,
}

/// A step that has not ended.
struct Step {
    number: u64,
    kind: Kind,
    title: String,
    target: Option<String>,
    places: Vec<String>,
    actor: Option<Actor>,
    /// What it comes to if the turn ends before it does.
    otherwise: &'static str,
    /// It had a yes, or the agent began with it before it asked, so some of
    /// it may have run, whatever is said about it later.
    tried: bool,
}

impl Step {
    fn size(&self) -> usize {
        let places: usize = self.places.iter().map(String::len).sum();
        let actor = self.actor.as_ref().and_then(|it| it.name.as_ref());
        let texts = [self.target.as_ref(), actor].into_iter().flatten();
        self.title.len() + places + texts.map(String::len).sum::<usize>()
    }

    fn item(&self, end: Option<record::End<'_>>) -> Value {
        record::step(&record::Step {
            kind: self.kind,
            title: &self.title,
            target: self.target.as_deref(),
            places: &self.places,
            actor: self.actor.as_ref(),
            end,
        })
    }
}

impl Items {
    pub(super) fn new(run: &str) -> Items {
        Items {
            run: run.to_owned(),
            last: 0,
            texts: Vec::new(),
            steps: HashMap::new(),
            loose: Vec::new(),
            helpers: Vec::new(),
            message: String::new(),
        }
    }

    /// The last message of the agent.
    pub(super) fn last(&self) -> &str {
        &self.message
    }

    /// How many numbers it gave, also to what no line of the record names.
    pub(super) fn count(&self) -> u64 {
        self.last
    }

    fn number(&mut self) -> u64 {
        self.last += 1;
        self.last
    }

    /// Notes what a step comes to if nothing more is heard of it.
    fn expect(&mut self, step: &str, otherwise: &'static str) {
        if let Some(step) = self.steps.get_mut(step) {
            step.otherwise = otherwise;
        }
    }

    /// Whether more is open than can be kept track of, with the `work` that
    /// runs beside the turn.
    fn crowded(&self, work: &[(String, String)]) -> bool {
        let number = self.texts.len() + self.steps.len() + self.loose.len();
        let number = number + self.helpers.len() + work.len();
        let texts = self.texts.iter();
        let texts = texts.map(|it| it.theirs.len() + it.stream.text().len());
        let steps = self.steps.iter().map(|(id, step)| id.len() + step.size());
        let helpers = self.helpers.iter().map(String::len);
        let work = work.iter().map(|(id, title)| id.len() + title.len());
        let size: usize = texts.chain(steps).chain(helpers).chain(work).sum();
        number > OPEN || size > ROOM
    }

    /// The id of a helper, which holds in the whole chat.
    fn helper(&mut self, theirs: &str) -> String {
        let known = self.helpers.iter().position(|it| it == theirs);
        let at = known.unwrap_or_else(|| {
            self.helpers.push(theirs.to_owned());
            self.helpers.len() - 1
        });
        format!("{}/{}", self.run, at + 1)
    }

    fn actor(&mut self, helper: Option<&Helper>, filter: &Filter) -> Option<Actor> {
        let helper = helper?;
        let parent = helper.parent.as_deref().map(|parent| self.helper(parent));
        Some(Actor {
            id: self.helper(&helper.id),
            parent,
            name: helper.name.as_ref().map(|name| filter.short(name, NAME)),
        })
    }
}

impl Turn {
    pub(super) fn event(&mut self, event: Event) {
        match event {
            Event::Ready(ready) => self.answered(&ready),
            Event::Abilities(now) if self.ready => self.tell(&record::abilities(now)),
            Event::Conversation(id) => match self.filter.name(&id) {
                Some(id) => self.log.conversation(&id, self.version.as_deref()),
                // Nobody could go on with it later.
                None => self.broken = Some(Over::new(Cause::Protocol)),
            },
            Event::TurnStarted => {
                self.running = true;
                self.ended = None;
            }
            Event::Text { item, delta } => self.piece(&item, item::MESSAGE, &delta),
            Event::Reasoning { item, delta } => self.piece(&item, item::REASONING, &delta),
            Event::TextDone { item, text } => self.whole(&item, &text),
            Event::Step(step) => self.step(&step),
            // The whole output comes with the end of the step.
            Event::Abilities(_) | Event::StepOutput { .. } => {}
            Event::Plan(steps) => {
                let plan = record::plan(&steps, &self.filter);
                self.tell(&plan);
            }
            Event::Approval(approval) => self.approve(&approval),
            Event::Questions(questions) => self.ask(&questions),
            Event::Withdrawn { id } => {
                let mut events = Vec::new();
                let question = self.asked.withdraw(&id, &self.folder, &mut events);
                for event in &events {
                    self.tell(event);
                }
                // The agent may have found its answer elsewhere, unless it
                // only gave up its turn.
                if self.stopping.is_none()
                    && let Some(step) = question.and_then(|it| it.step)
                {
                    self.items.expect(&step, status::INTERRUPTED);
                }
            }
            Event::Background(work) => {
                let had = self.work.len();
                self.work.retain(|(id, _)| *id != work.id);
                if work.running {
                    let title = self.filter.short(&work.title, NAME);
                    self.work.push((work.id, title));
                }
                if self.ended.is_some() && had != 0 {
                    self.wait();
                }
            }
            Event::Usage(usage) => self.tell(&record::usage(&usage)),
            Event::Limit(limit) => {
                let limit = record::limit(&limit, &self.filter);
                self.tell(&limit);
            }
            Event::MoreWarnings => self.tell(&record::notice(axio_protocol::event::MORE_WARNINGS)),
            Event::Notice(text) => {
                let text = self.filter.short(&text, NOTICE);
                self.tell(&record::agent_notice(&text));
            }
            Event::Delivery { id, state } => self.delivered(&id, state),
            Event::TurnEnded(end) => {
                self.running = false;
                let said = end.said.filter(|_| end.cause != Cause::Crashed);
                self.ended = Some(Over {
                    cause: end.cause,
                    said: said.map(|said| self.filter.short(&said, REASON)),
                    next: None,
                });
                if !self.work.is_empty() {
                    self.wait();
                }
            }
        }
        if self.items.crowded(&self.work) {
            let much = "It has more open at once than Axio can keep track of.";
            self.broken.get_or_insert(Over::failed(much));
        }
    }

    /// Names what the turn still waits for after the agent's answer.
    fn wait(&mut self) {
        let waiting = record::waiting(self.work.iter().map(|(_, title)| title));
        self.tell(&waiting);
    }

    fn answered(&mut self, ready: &Ready) {
        if std::mem::replace(&mut self.ready, true) {
            return;
        }
        // It knows best, as it may have been updated since it was asked.
        if let Some(version) = ready.version.as_ref().and_then(|it| self.filter.name(it)) {
            if let Some(id) = self.log.resume() {
                self.log.conversation(&id, Some(&version));
            }
            self.version = Some(version);
        }
        let own = ready.models.iter().find(|model| model.default);
        let own = own.and_then(|model| self.filter.name(&model.id));
        let (model, effort) = self.chosen();
        let event = record::Ready {
            name: self.name(),
            version: self.version.as_deref(),
            model: model.or(own.as_deref()),
            effort,
            can: ready.abilities,
            models: &ready.models,
        };
        let event = record::ready(&event, &self.filter);
        self.tell(&event);
    }

    /// The next piece of a message or a thought.
    fn piece(&mut self, theirs: &str, kind: &'static str, piece: &str) {
        let known = |text: &Text| text.theirs == theirs && text.kind == kind;
        if !self.items.texts.iter().any(known) {
            self.end_thoughts();
            let number = self.items.number();
            self.tell(&record::item_started(number, &record::text(kind, "")));
            self.items.texts.push(Text {
                theirs: theirs.to_owned(),
                number,
                kind,
                stream: Stream::default(),
            });
        }
        let Some(text) = self.items.texts.iter_mut().find(|text| known(text)) else {
            return;
        };
        let number = text.number;
        if let Some(shown) = text.stream.push(piece, &self.filter) {
            self.tell(&record::item_delta(number, kind, &shown));
        }
    }

    /// A message as the agent ended it, which replaces its pieces.
    fn whole(&mut self, theirs: &str, text: &str) {
        let mut texts = self.items.texts.iter();
        let known = texts.position(|it| it.theirs == theirs && it.kind == item::MESSAGE);
        if known.is_none() && text.trim().is_empty() {
            return;
        }
        let number = match known {
            Some(at) => self.items.texts.remove(at).number,
            None => {
                self.end_thoughts();
                let number = self.items.number();
                self.tell(&record::item_started(
                    number,
                    &record::text(item::MESSAGE, ""),
                ));
                number
            }
        };
        self.said(number, text, false);
    }

    fn said(&mut self, number: u64, text: &str, stopped: bool) {
        let text = self.filter.whole(text);
        let item = record::text(item::MESSAGE, &text);
        self.tell(&record::item_completed(number, &item, stopped));
        if !text.is_empty() {
            self.log.item(&Item::Message { text: text.clone() });
            self.items.message = text;
        }
    }

    /// A thought has no end of its own, so it ends when something else
    /// begins.
    fn end_thoughts(&mut self) {
        let thoughts = self
            .items
            .texts
            .extract_if(.., |it| it.kind == item::REASONING);
        for thought in thoughts.collect::<Vec<_>>() {
            self.end_thought(&thought, false);
        }
    }

    fn end_thought(&mut self, thought: &Text, stopped: bool) {
        let item = record::text(thought.kind, &self.filter.whole(thought.stream.text()));
        self.tell(&record::item_completed(thought.number, &item, stopped));
    }

    fn step(&mut self, step: &axio_agents::Step) {
        let filter = &self.filter;
        let target = step.target.as_ref().map(|target| filter.raw(target));
        let title = filter.raw(&step.title);
        let places = filter.places(&step.outside);
        let known = self.items.steps.get_mut(&step.id);
        let new = known.is_none();
        let changed = match known {
            Some(known) => {
                let now = (&title, &target, &places);
                let changed = now != (&known.title, &known.target, &known.places);
                (known.title, known.target, known.places) = (title, target, places);
                changed
            }
            None => {
                self.end_thoughts();
                let number = self.items.number();
                let actor = self.items.actor(step.from.as_ref(), &self.filter);
                self.log.call(number, step.kind, &title, target.as_deref());
                let begun = Step {
                    number,
                    kind: step.kind,
                    title,
                    target,
                    places,
                    actor,
                    otherwise: status::INTERRUPTED,
                    tried: false,
                };
                self.tell(&record::item_started(number, &begun.item(None)));
                self.items.steps.insert(step.id.clone(), begun);
                false
            }
        };
        let status = match step.status {
            Status::Running if changed && !new => {
                if let Some(step) = self.items.steps.get(&step.id) {
                    let event = record::item_updated(step.number, &step.item(None));
                    self.tell(&event);
                }
                return;
            }
            Status::Running => return,
            Status::Done => status::DONE,
            Status::Failed => status::FAILED,
            Status::Declined => status::DECLINED,
        };
        if let Some(known) = self.items.steps.remove(&step.id) {
            let output = step.output.as_ref().map(|output| self.filter.raw(output));
            self.end_step(&known, status, output.unwrap_or_default(), step.omitted);
        }
    }

    fn end_step(&mut self, step: &Step, status: &'static str, output: String, omitted: usize) {
        // An agent can ask again for a step that it has begun with, and only
        // the last question had the no.
        let status = match status {
            status::DECLINED | status::NOT_RUN if step.tried => status::INTERRUPTED,
            status => status,
        };
        let item = step.item(Some(record::End {
            status,
            output: &output,
            omitted,
        }));
        self.tell(&record::item_completed(step.number, &item, false));
        self.log.answer(step.number, status, output);
    }

    /// The agent wants a yes. In a turn that may only read there is none to
    /// give, also not to start on a plan, which would end the reading.
    fn approve(&mut self, approval: &Approval) {
        if self.folder.mode() == Mode::Read {
            let answer = Answer::Decline { words: None };
            let id = approval.id.clone();
            if approval.leaves_planning {
                let plan = approval.action.unfiltered().to_owned();
                self.whole(&format!("plan {id}"), &plan);
                self.notice("This turn may only read. Acting on the plan needs “Review actions”.");
            } else {
                let title = self.filter.raw(&approval.title);
                self.notice(&format!("Declined, as this turn may only read: {title}."));
            }
            return self.command(Command::Approve { id, answer });
        }
        let filter = &self.filter;
        let shown = filter.raw(&approval.action);
        let folder = approval.folder.as_ref().map(|folder| filter.raw(folder));
        let raw = approval.folder.as_ref().map(Raw::unfiltered);
        let same = shown == approval.action.unfiltered() && folder.as_deref() == raw;
        let (part, rest) = cut(&shown);
        let whole = approval.complete && same && rest == 0;
        // It can be found again only by its folder's real path.
        let found = folder.as_deref().is_some_and(|it| {
            let real = Path::new(it).canonicalize();
            real.is_ok_and(|real| {
                Path::new(&without_prefix(&real.to_string_lossy())) == Path::new(it)
            })
        });
        let step = approval.step.as_ref();
        let step = step.and_then(|step| self.items.steps.get(step));
        let step = step.map(|step| step.number);
        let title = filter.raw(&approval.title);
        let why = approval.why.as_ref().map(|why| filter.short(why, REASON));
        let actor = self.items.actor(approval.from.as_ref(), &self.filter);
        let event = record::review(&record::Review {
            step,
            kind: approval.kind,
            title: &title,
            action: part,
            omitted: if whole { 0 } else { rest.max(1) },
            folder: folder.as_deref(),
            why: why.as_deref(),
            actor: actor.as_ref(),
            places: &filter.places(&approval.outside),
            repeat: approval.repeat && whole && approval.outside.is_empty() && found,
            note: approval.reasons,
            tried: approval.tried,
        });
        let step = approval.step.as_ref();
        if let Some(step) = step.and_then(|step| self.items.steps.get_mut(step)) {
            step.otherwise = status::NOT_RUN;
            step.tried |= approval.tried;
        }
        self.queue(Question {
            id: approval.id.clone(),
            kind: approval.kind,
            step: approval.step.clone(),
            event,
            wants: Wants::Yes { whole },
            seen: false,
        });
    }

    /// The agent wants to know something, which it may in every turn.
    fn ask(&mut self, questions: &Questions) {
        let actor = self.items.actor(questions.from.as_ref(), &self.filter);
        let choices = questions.questions.iter().map(|question| Choices {
            options: question.options.len(),
            many: question.many,
            free: question.free,
        });
        self.queue(Question {
            id: questions.id.clone(),
            kind: Kind::Other,
            step: None,
            event: record::questions(questions, actor.as_ref(), &self.filter),
            wants: Wants::Words(choices.collect()),
            seen: false,
        });
    }

    fn queue(&mut self, question: Question) {
        let Err(Question { id, wants, .. }) = self.asked.add(question) else {
            return;
        };
        self.notice("The agent asked too many things at once. One was declined.");
        self.command(match wants {
            Wants::Yes { .. } => Command::Approve {
                id,
                answer: Answer::Decline { words: None },
            },
            Wants::Words(_) => Command::Reply { id, replies: None },
        });
    }

    /// Passes on what was decided about a question.
    pub(super) fn decided(&mut self, question: Question, decision: Decision) {
        let id = question.id.clone();
        let step = question.step.as_deref();
        match decision {
            Decision::Allow => {
                match step.and_then(|step| self.items.steps.get_mut(step)) {
                    Some(step) => (step.otherwise, step.tried) = (status::INTERRUPTED, true),
                    // The log has every action before the agent hears a yes.
                    None => self.loose(&question),
                }
                let answer = Answer::Allow;
                self.command(Command::Approve { id, answer });
            }
            Decision::Decline(words) => {
                if let Some(step) = step {
                    self.items.expect(step, status::DECLINED);
                }
                let answer = Answer::Decline { words };
                self.command(Command::Approve { id, answer });
            }
            Decision::Reply(replies) => self.command(Command::Reply { id, replies }),
        }
    }

    /// Logs an action that belongs to no step the agent told of.
    fn loose(&mut self, question: &Question) {
        let number = self.items.number();
        let shown = |name: &str| question.event[name].as_str();
        let action = shown("action").or(shown("part")).unwrap_or_default();
        let title = shown("title").unwrap_or_default();
        let action = Raw::line(action);
        let action = Some(action.unfiltered());
        self.log.call(number, question.kind, title, action);
        self.items.loose.push(number);
    }

    /// The turn is over, so nothing stays open.
    pub(super) fn settle(&mut self, stopped: bool) {
        for text in std::mem::take(&mut self.items.texts) {
            match text.kind {
                item::MESSAGE => self.said(text.number, text.stream.text(), stopped),
                _ => self.end_thought(&text, stopped),
            }
        }
        let mut events = Vec::new();
        self.asked.close(&mut events);
        for event in &events {
            self.tell(event);
        }
        let mut steps: Vec<Step> = self.items.steps.drain().map(|(_, step)| step).collect();
        steps.sort_by_key(|step| step.number);
        for step in steps {
            self.end_step(&step, step.otherwise, String::new(), 0);
        }
        for number in std::mem::take(&mut self.items.loose) {
            let unknown = "The agent did not say what came of this.";
            self.log.answer(number, status::INTERRUPTED, unknown.into());
        }
    }
}

/// As much of a text as is shown, in whole lines if there are some, and how
/// many lines that leaves out.
fn cut(text: &str) -> (&str, usize) {
    if text.len() <= PREVIEW_LIMIT {
        return (text, 0);
    }
    let end = text.floor_char_boundary(PREVIEW_LIMIT);
    let end = text[..end].rfind('\n').map_or(end, |at| at + 1);
    (&text[..end], text[end..].lines().count())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_open_has_a_limit_in_number_and_in_size() {
        let text = |number: u64, length: usize| {
            let mut stream = Stream::default();
            stream.push(&"x".repeat(length), &Filter::new());
            Text {
                theirs: number.to_string(),
                number,
                kind: "message",
                stream,
            }
        };
        let mut items = Items::new("turn-1");
        items.texts.extend((0..31).map(|at| text(at, 1024 * 1024)));
        assert!(!items.crowded(&[]));
        items.texts.push(text(31, 1024 * 1024));
        assert!(items.crowded(&[]));

        let mut items = Items::new("turn-1");
        for at in 0..OPEN {
            items.helper(&at.to_string());
        }
        assert!(!items.crowded(&[]));
        assert!(items.crowded(&[("1".into(), "make watch".into())]));
    }

    #[test]
    fn a_long_action_is_cut_at_a_line_and_the_rest_is_counted() {
        assert_eq!(cut("one\ntwo"), ("one\ntwo", 0));
        let long = format!("first\n{}\nlast", "x".repeat(PREVIEW_LIMIT));
        assert_eq!(cut(&long), ("first\n", 2));
        let line = "é".repeat(PREVIEW_LIMIT);
        let (part, rest) = cut(&line);
        assert!(part.len() <= PREVIEW_LIMIT && line.starts_with(part) && rest == 1);
    }
}
