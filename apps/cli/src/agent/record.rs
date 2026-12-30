//! The events of a turn in the forms that the [parent module](super)
//! lists, and the one place that writes them.

use std::io::{self, Write};
use std::path::Path;

use axio_agents::{Abilities, Cause, Kind, Limit, Model, Raw, State, Usage};
use axio_protocol::cause;
use axio_protocol::event::EventName;
use axio_protocol::item;
use axio_protocol::status;
use axio_protocol::{LINE_LIMIT as LINE, exit};
use serde_json::{Value, json};

use super::filter::Filter;
use super::program::Program;
use crate::ask::json::VERSION;
use crate::json::line;

/// The most a turn may write. An agent that never stops talking would
/// fill the disk.
const LIMIT: usize = 64 * 1024 * 1024;
/// The most models, levels, steps of a plan and the like in one event.
const MANY: usize = 200;

/// What stands after a text that was cut to fit into its line.
const CUT: &str = "\n\n[The rest is in the chat.]";

pub(super) struct Record {
    out: Box<dyn Write>,
    written: usize,
    /// The last line was not written to its end.
    torn: bool,
    /// Why nothing more can be written.
    pub(super) broken: Option<&'static str>,
    /// A line is missing, so nobody can rely on the record.
    pub(super) lost: bool,
}

impl Record {
    pub(super) fn new(out: Box<dyn Write>) -> Record {
        Record {
            out,
            written: 0,
            torn: false,
            broken: None,
            lost: false,
        }
    }

    pub(super) fn line(&mut self, event: &Value) {
        if self.written > LIMIT {
            self.broken = Some("It said more than Axio keeps of one turn.");
        }
        if self.broken.is_none() {
            self.write(&line(event));
        }
    }

    /// Writes the end of the turn, which has room of its own, also when
    /// nothing more could be written before it. A text that is too long for
    /// its line is cut.
    pub(super) fn last(&mut self, mut result: Value) {
        let mut whole = line(&result);
        if whole.len() > LINE {
            // No character takes more than 6 times its bytes in JSON.
            let text = result["text"].as_str().unwrap_or_default();
            let text = &text[..text.floor_char_boundary(LINE / 8)];
            result["text"] = format!("{text}{CUT}").into();
            whole = line(&result);
        }
        self.write(&whole);
    }

    fn write(&mut self, line: &[u8]) {
        if line.len() > LINE {
            self.broken = Some("It said more at once than Axio can pass on.");
            self.lost = true;
            return;
        }
        self.written += line.len();
        if self.put(line).is_err() {
            self.broken = Some("Axio could not write the turn's record.");
            self.lost = true;
        }
    }

    /// Writes a whole line, on a new one if the last was cut off.
    fn put(&mut self, line: &[u8]) -> io::Result<()> {
        if self.torn {
            self.out.write_all(b"\n")?;
            self.torn = false;
        }
        let mut rest = line;
        while !rest.is_empty() {
            match self.out.write(rest) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(written) => rest = &rest[written..],
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
            self.torn = !rest.is_empty();
        }
        Ok(())
    }
}

pub(super) fn started(session: &str) -> Value {
    json!({"type": EventName::TurnStarted.name(), "version": VERSION, "experimental": true, "session": session})
}

pub(super) fn starting(name: &str, program: &Program, filter: &Filter) -> Value {
    // Whole, since two long ones can differ only at their end.
    let path = |path: &Path| filter.raw(&Raw::exact(&path.to_string_lossy()));
    json!({
        "type": EventName::AgentStarting.name(),
        "name": name,
        "program": path(&program.path),
        "started": program.started().map(path).collect::<Vec<_>>(),
    })
}

/// What is known once the agent has answered.
pub(super) struct Ready<'a> {
    pub(super) name: &'a str,
    pub(super) version: Option<&'a str>,
    pub(super) model: Option<&'a str>,
    pub(super) effort: Option<&'a str>,
    pub(super) can: Abilities,
    pub(super) models: &'a [Model],
}

pub(super) fn ready(ready: &Ready<'_>, filter: &Filter) -> Value {
    // One that `about` could not name is none to choose.
    let models = ready.models.iter().filter_map(|model| {
        let id = filter.name(&model.id)?;
        let name = filter.name(&model.name).unwrap_or_else(|| id.clone());
        let efforts = model.efforts.iter().filter_map(|it| filter.name(it));
        let efforts: Vec<_> = efforts.take(MANY).collect();
        Some(json!({"id": id, "name": name, "efforts": efforts}))
    });
    let models: Value = models.take(MANY).collect();
    json!({
        "type": EventName::AgentReady.name(),
        "name": ready.name,
        "version": ready.version,
        "model": ready.model,
        "effort": ready.effort,
        "can": can(ready.can),
        "models": models,
    })
}

/// What it can do was found out later or changed.
pub(super) fn abilities(now: Abilities) -> Value {
    json!({"type": EventName::AgentCan.name(), "can": can(now)})
}

pub(crate) fn can(can: Abilities) -> Value {
    json!({
        "resume": can.resume,
        "steer": can.steer,
        "pictures": can.pictures,
        "plan": can.plan,
        "effort": can.effort,
        "reasons": can.reasons,
        "usage": can.usage,
        "read_only": can.read_only,
    })
}

pub(super) fn item_started(id: u64, item: &Value) -> Value {
    json!({"type": EventName::ItemStarted.name(), "id": id, "item": item})
}

pub(super) fn item_updated(id: u64, item: &Value) -> Value {
    json!({"type": EventName::ItemUpdated.name(), "id": id, "item": item})
}

pub(super) fn item_delta(id: u64, kind: &str, delta: &str) -> Value {
    json!({"type": EventName::ItemDelta.name(), "id": id, "kind": kind, "delta": delta})
}

pub(super) fn item_completed(id: u64, item: &Value, stopped: bool) -> Value {
    let stop = stopped.then_some(cause::CANCELLED);
    json!({"type": EventName::ItemCompleted.name(), "id": id, "item": item, "stop": stop})
}

pub(super) fn text(kind: &str, text: &str) -> Value {
    json!({"type": kind, "text": text})
}

pub(super) fn kind(kind: Kind) -> &'static str {
    match kind {
        Kind::Read => item::READ,
        Kind::Search => item::SEARCH,
        Kind::Edit => item::EDIT,
        Kind::Run => item::RUN,
        Kind::Web => item::WEB,
        Kind::Other => item::OTHER,
    }
}

/// Who did or asks something, if it is a helper of the agent. Its `id` is
/// unlike that of any helper in another turn.
#[derive(Clone, Debug)]
pub(super) struct Actor {
    pub(super) id: String,
    pub(super) parent: Option<String>,
    pub(super) name: Option<String>,
}

fn actor(actor: Option<&Actor>) -> Value {
    actor.map_or(
        Value::Null,
        |it| json!({"id": it.id, "parent": it.parent, "name": it.name}),
    )
}

fn places(places: &[String]) -> Value {
    match places {
        [] => Value::Null,
        places => places.into(),
    }
}

/// A step of the agent, all of it each time.
pub(super) struct Step<'a> {
    pub(super) kind: Kind,
    pub(super) title: &'a str,
    pub(super) target: Option<&'a str>,
    /// What it names outside the folder.
    pub(super) places: &'a [String],
    pub(super) actor: Option<&'a Actor>,
    pub(super) end: Option<End<'a>>,
}

pub(super) struct End<'a> {
    pub(super) status: &'static str,
    pub(super) output: &'a str,
    pub(super) omitted: usize,
}

pub(super) fn step(step: &Step<'_>) -> Value {
    let mut item = json!({
        "type": item::AGENT_STEP,
        "kind": kind(step.kind),
        "title": step.title,
        "target": step.target,
        "outside": !step.places.is_empty(),
        "places": places(step.places),
        "actor": actor(step.actor),
    });
    if let Some(end) = &step.end {
        item["status"] = end.status.into();
        item["output"] = end.output.into();
        item["omitted"] = end.omitted.into();
    }
    said(item)
}

/// An action to agree to, without the number it gets when it is asked.
pub(super) struct Review<'a> {
    pub(super) step: Option<u64>,
    pub(super) kind: Kind,
    pub(super) title: &'a str,
    pub(super) action: &'a str,
    /// The parts of `action` that nobody sees, when it is not the whole.
    pub(super) omitted: usize,
    pub(super) folder: Option<&'a str>,
    pub(super) why: Option<&'a str>,
    pub(super) actor: Option<&'a Actor>,
    /// What it names outside the folder.
    pub(super) places: &'a [String],
    pub(super) repeat: bool,
    pub(super) note: bool,
    /// The agent has tried it already and asks a second time.
    pub(super) tried: bool,
}

pub(super) fn review(review: &Review<'_>) -> Value {
    let mut event = json!({
        "type": EventName::DesktopReview.name(),
        "id": review.step,
        "tool": axio_protocol::tool::AGENT,
        "kind": kind(review.kind),
        "title": review.title,
        "folder": review.folder,
        "why": review.why,
        "actor": actor(review.actor),
        "outside": !review.places.is_empty(),
        "places": places(review.places),
        "repeat": review.repeat,
        "note": review.note,
    });
    if review.omitted == 0 {
        event["action"] = review.action.into();
    } else {
        event["part"] = review.action.into();
        event["omitted"] = review.omitted.into();
    }
    if review.tried {
        event["tried"] = true.into();
    }
    said(event)
}

/// Questions to answer with a choice or in words, without their number.
pub(super) fn questions(asked: &axio_agents::Questions, by: Option<&Actor>, f: &Filter) -> Value {
    const LONG: usize = 16 * 1024;
    let questions = asked.questions.iter().map(|question| {
        let options = question.options.iter().map(|option| {
            json!({"label": f.short(&option.label, LONG), "detail": f.short(&option.detail, LONG)})
        });
        json!({
            "text": f.short(&question.text, LONG),
            "options": options.collect::<Vec<_>>(),
            "many": question.many,
            "free": question.free,
        })
    });
    said(json!({
        "type": EventName::DesktopQuestion.name(),
        "actor": actor(by),
        "questions": questions.collect::<Vec<_>>(),
    }))
}

/// The same without the fields that say nothing.
fn said(mut event: Value) -> Value {
    if let Some(fields) = event.as_object_mut() {
        fields.retain(|_, it| !it.is_null());
    }
    event
}

pub(super) fn plan(steps: &[axio_agents::PlanStep], filter: &Filter) -> Value {
    let steps = steps.iter().take(MANY).map(|step| {
        let state = match step.state {
            State::Pending => status::PENDING,
            State::Active => status::ACTIVE,
            State::Done => status::DONE,
        };
        json!({"text": filter.raw(&step.text), "state": state})
    });
    json!({"type": EventName::AgentPlan.name(), "steps": steps.collect::<Value>()})
}

pub(super) fn withdrawn(request: u64) -> Value {
    json!({"type": EventName::RequestWithdrawn.name(), "request": request})
}

pub(super) fn waiting<'a>(titles: impl Iterator<Item = &'a String>) -> Value {
    let titles: Value = titles
        .take(MANY)
        .map(|title| json!({"title": title}))
        .collect();
    json!({"type": EventName::AgentWaiting.name(), "for": titles})
}

pub(super) fn usage(usage: &Usage) -> Value {
    json!({
        "type": EventName::AgentUsage.name(),
        "input": usage.input,
        "output": usage.output,
        "cached": usage.cached,
        "context": usage.context.map(|it| json!({"used": it.used, "window": it.window})),
        "cost": usage.reported_cost.map(|usd| json!({"usd": usd, "source": "agent"})),
    })
}

pub(super) fn limit(limit: &Limit, filter: &Filter) -> Value {
    json!({
        "type": EventName::AgentLimit.name(),
        "name": filter.raw(&limit.name),
        "used_percent": limit.used_percent,
        "resets_at": limit.resets_at,
    })
}

pub(super) fn agent_notice(text: &str) -> Value {
    json!({"type": EventName::AgentNotice.name(), "text": text})
}

pub(super) fn notice(text: &str) -> Value {
    json!({"type": EventName::AgentNotice.name(), "text": text, "axio": true})
}

/// What a delivery is about: the turn's message, or a word sent while the
/// agent worked.
#[derive(Clone, Debug)]
pub(super) enum Parcel {
    Message(String),
    Steer(u64),
}

pub(super) fn delivery(parcel: &Parcel, state: &str) -> Value {
    match parcel {
        Parcel::Message(id) => {
            json!({"type": EventName::AgentDelivery.name(), "message": id, "state": state})
        }
        Parcel::Steer(number) => {
            json!({"type": EventName::AgentDelivery.name(), "steer": number, "state": state})
        }
    }
}

/// How the turn ended, as every reader of a turn knows it: the outcome,
/// why it stopped and the exit code.
pub(super) fn outcome(cause: Cause) -> (&'static str, Option<&'static str>, u8) {
    match cause {
        Cause::Completed => (status::COMPLETED, None, exit::SUCCESS),
        Cause::Interrupted | Cause::Unattended => (
            status::INTERRUPTED,
            Some(cause::CANCELLED),
            exit::INTERRUPTED,
        ),
        _ => (status::FAILED, Some(cause::PROVIDER), exit::FAILURE),
    }
}

pub(super) fn cause(cause: Cause) -> Option<&'static str> {
    Some(match cause {
        Cause::Completed | Cause::Interrupted => return None,
        Cause::NotInstalled => cause::NOT_INSTALLED,
        Cause::TooOld => cause::TOO_OLD,
        Cause::NotSignedIn => cause::NOT_SIGNED_IN,
        Cause::StartTimeout => cause::START_TIMEOUT,
        Cause::Silent => cause::SILENT,
        Cause::Crashed => cause::CRASHED,
        Cause::Protocol => cause::PROTOCOL,
        Cause::Limit => cause::LIMIT,
        Cause::ConversationLost => cause::CONVERSATION_LOST,
        Cause::CannotReadOnly => cause::CANNOT_READ_ONLY,
        Cause::FolderBusy => cause::FOLDER_BUSY,
        Cause::TooLarge => cause::TOO_LARGE,
        Cause::ProgramChanged => cause::PROGRAM_CHANGED,
        Cause::Failed => cause::AGENT_ERROR,
        Cause::Unattended => cause::UNATTENDED,
    })
}

pub(super) fn ended(how: Cause) -> Value {
    let (outcome, stop, _) = outcome(how);
    json!({"type": EventName::TurnEnded.name(), "outcome": outcome, "stop": stop})
}

pub(super) struct Result<'a> {
    /// How the agent's turn ended.
    pub(super) turn: Cause,
    /// How it went in all, which is worse if Axio could not keep it.
    pub(super) cause: Cause,
    pub(super) error: Option<&'a str>,
    pub(super) next: Option<&'a str>,
    /// The last message of the agent.
    pub(super) text: &'a str,
    /// How many items it had, by which a reader knows that it lacks none.
    pub(super) items: u64,
    /// The same for what the user said meanwhile.
    pub(super) steers: u64,
    pub(super) session: &'a str,
    pub(super) cleanup: &'a str,
}

pub(super) fn result(result: &Result<'_>) -> Value {
    let (outcome, stop, code) = outcome(result.cause);
    json!({
        "type": EventName::Result.name(),
        "version": VERSION,
        "outcome": outcome,
        "turn_outcome": self::outcome(result.turn).0,
        "stop": stop,
        "exit_code": code,
        "error": result.error,
        "cause": cause(result.cause),
        "next": result.next,
        "text": result.text,
        "items": result.items,
        "steers": result.steers,
        "session": result.session,
        // What the agent says about both is in `agent.usage`.
        "usage": null,
        "cost": null,
        "cleanup": result.cleanup,
    })
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;

    #[test]
    fn a_line_or_a_record_over_its_limit_is_not_written() {
        let mut record = Record::new(Box::new(io::sink()));
        record.line(&notice(&"x".repeat(LINE)));
        assert!(record.broken.is_some_and(|why| why.contains("at once")));
        assert_eq!(record.written, 0);
        let mut record = Record::new(Box::new(io::sink()));
        record.written = LIMIT + 1;
        record.line(&notice("One more."));
        assert!(record.broken.is_some_and(|why| why.contains("one turn")));
        assert_eq!(record.written, LIMIT + 1);
    }

    /// A disk with room for so many more bytes.
    #[derive(Clone, Default)]
    struct Disk(Rc<RefCell<(Vec<u8>, usize)>>);

    impl Disk {
        fn lines(&self) -> Vec<Option<Value>> {
            let written = String::from_utf8(self.0.borrow().0.clone()).unwrap();
            let lines = written.lines().map(|line| serde_json::from_str(line).ok());
            lines.collect()
        }
    }

    impl Write for Disk {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let (written, room) = &mut *self.0.borrow_mut();
            let fits = bytes.len().min(*room);
            if fits == 0 {
                return Err(io::ErrorKind::StorageFull.into());
            }
            written.extend(&bytes[..fits]);
            *room -= fits;
            Ok(fits)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn the_result_stands_on_a_line_of_its_own_after_one_that_was_cut_off() {
        let end = json!({"type": "result"});
        let whole = line(&notice("Whole.")).len();
        // The second line has no room at all, or only for a part of it.
        for part in [0, 5] {
            let disk = Disk::default();
            let mut record = Record::new(Box::new(disk.clone()));
            disk.0.borrow_mut().1 = whole + part;
            record.line(&notice("Whole."));
            record.line(&notice("Cut off."));
            record.line(&notice("Not even tried."));
            assert!(record.lost && record.broken.is_some());
            disk.0.borrow_mut().1 = 100;
            record.last(end.clone());
            let mut lines = vec![Some(notice("Whole."))];
            lines.extend((part != 0).then_some(None));
            lines.push(Some(end.clone()));
            assert_eq!(disk.lines(), lines);
        }
    }

    #[test]
    fn a_result_that_is_too_long_keeps_the_start_of_its_text() {
        let disk = Disk::default();
        disk.0.borrow_mut().1 = usize::MAX;
        let mut record = Record::new(Box::new(disk.clone()));
        // Each of these takes the most room there is in JSON.
        let text = "\u{1}".repeat(LINE / 5);
        record.last(json!({"type": "result", "outcome": "completed", "text": text}));
        assert!(!record.lost);
        let lines = disk.lines();
        let [Some(result)] = &lines[..] else {
            panic!("{} lines", lines.len());
        };
        assert_eq!(result["outcome"], "completed");
        let kept = result["text"].as_str().unwrap().strip_suffix(CUT).unwrap();
        assert!(text.starts_with(kept) && kept.len() == LINE / 8);
    }
}
