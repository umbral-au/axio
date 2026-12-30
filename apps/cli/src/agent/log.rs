//! The chat that a turn belongs to, as Axio keeps it.

use std::path::Path;

use axio_agents::{Cause, Kind};
use axio_core::{Item, Picture, Reason, Status, Stop};
use axio_runtime::pictures;
use axio_runtime::runs::{Agent, Run as Folder};
use axio_runtime::session::{
    self, Body, Cleanup, Conversation, Delivery, Ended, Error, Store, TurnEnd, Writer,
};
use serde_json::json;

use super::record;

/// The most of the earlier text that a new conversation starts with.
const EARLIER: usize = 64 * 1024;

pub(super) struct Log {
    store: Store,
    writer: Writer,
    run: String,
    conversation: Option<Conversation>,
    earlier: Option<String>,
    /// Whether this turn has its prompt in the chat.
    prompted: bool,
    /// Why the chat can no longer be recorded. Nothing new is sent then.
    pub(super) failed: Option<String>,
}

impl Log {
    /// Opens the chat of `folder`, or starts one, for a turn of `agent` in
    /// `project`. Calls of a turn that was cut off get the answer that
    /// nobody knows what came of them.
    pub(super) fn open(folder: &Folder, agent: &Agent, project: &Path) -> Result<Log, String> {
        let failed = |error: Error| match error {
            Error::OtherAgent(Some(name)) => crate::session::belongs(&name),
            error => format!("Could not open the chat: {error}."),
        };
        let store = Store::locate().map_err(|error| failed(error.into()))?;
        let project = project.to_string_lossy();
        let owner = session::Agent {
            id: agent.id.clone(),
            kind: agent.kind.clone(),
            name: agent.name.clone(),
        };
        let mut conversation = None;
        let mut earlier = None;
        let mut writer = match folder.session() {
            None => store
                .create_for_agent(None, &project, &owner)
                .map_err(failed)?,
            Some(id) => {
                if store.workspace(id).is_some_and(|other| other != project) {
                    return Err("This chat belongs to another folder.".into());
                }
                let (log, mut writer) = store.open_for_agent(id, &owner).map_err(failed)?;
                let mut branch = log.branch();
                writer.settle(&mut branch).map_err(failed)?;
                conversation = branch.conversation;
                earlier = agent.anew.then(|| self::earlier(&log.records));
                writer
            }
        };
        writer.of_run(folder.id());
        Ok(Log {
            store,
            writer,
            run: folder.id().to_owned(),
            conversation: conversation.filter(|_| !agent.anew),
            earlier,
            prompted: false,
            failed: None,
        })
    }

    pub(super) fn id(&self) -> &str {
        self.writer.id()
    }

    /// The conversation to go on with, by the agent's own id.
    pub(super) fn resume(&self) -> Option<String> {
        self.conversation.as_ref().map(|it| it.session.clone())
    }

    /// The earlier text for a conversation that starts anew.
    pub(super) fn earlier(&self) -> Option<String> {
        self.earlier.clone().filter(|text| !text.is_empty())
    }

    /// Remembers why a write failed. What came before it stays.
    fn keep<T>(&mut self, written: Result<T, Error>) {
        if let Err(error) = written
            && self.failed.is_none()
        {
            self.failed = Some(format!("Could not record the chat: {error}."));
        }
    }

    pub(super) fn conversation(&mut self, id: &str, version: Option<&str>) {
        let now = Conversation {
            session: id.to_owned(),
            version: version.map(str::to_owned),
        };
        if self.conversation.as_ref() != Some(&now) {
            let written = self.writer.conversation(&now);
            self.keep(written);
            self.conversation = Some(now);
        }
    }

    pub(super) fn prompt(&mut self, text: &str, shown: &[Picture]) {
        let written = pictures::keep(&self.store, shown)
            .and_then(|_kept| self.writer.prompt_with_pictures(text, "", &[], None, shown));
        self.prompted = written.is_ok();
        self.keep(written);
    }

    pub(super) fn delivery(&mut self, message: &str, state: Delivery) {
        let written = self.writer.delivery(message, state);
        self.keep(written);
    }

    pub(super) fn item(&mut self, item: &Item) {
        let written = self.writer.item(item);
        self.keep(written);
    }

    /// The step's own id in the log. Every turn counts from 1.
    fn step(&self, item: u64) -> String {
        format!("{}/{item}", self.run)
    }

    /// What step `item` of the turn is about to do. The target stands under
    /// the name that a reader of any chat looks for.
    pub(super) fn call(&mut self, item: u64, kind: Kind, title: &str, target: Option<&str>) {
        let about = match kind {
            Kind::Run => "command",
            Kind::Read | Kind::Edit => "path",
            Kind::Search => "pattern",
            Kind::Web => "query",
            Kind::Other => "target",
        };
        let mut arguments = json!({"title": title});
        if let Some(target) = target {
            arguments[about] = target.into();
        }
        self.item(&Item::ToolCall {
            call_id: self.step(item),
            name: record::kind(kind).to_owned(),
            arguments: arguments.to_string(),
        });
    }

    pub(super) fn answer(&mut self, item: u64, status: &str, output: String) {
        self.item(&Item::ToolResult {
            call_id: self.step(item),
            status: match status {
                "done" => Status::Done,
                "failed" => Status::Failed,
                "declined" => Status::NotRun(Reason::Refused),
                "not_run" => Status::NotRun(Reason::Stopped(Stop::Cancelled)),
                _ => Status::Interrupted,
            },
            output,
        });
    }

    /// Makes all of it durable. Comes before anything goes to the agent.
    pub(super) fn commit(&mut self) {
        let written = self.writer.commit();
        self.keep(written);
    }

    /// Says how the turn ended. One without a prompt in the chat left
    /// nothing there, so the turn before it stays the latest.
    pub(super) fn end(&mut self, cause: Cause, cleanup: Cleanup) {
        if !self.prompted {
            return self.commit();
        }
        let outcome = match cause {
            Cause::Completed => Ended::Completed,
            Cause::Interrupted | Cause::Unattended => Ended::Interrupted,
            _ => Ended::Failed,
        };
        let written = self.writer.turn_ended(&TurnEnd {
            run: self.run.clone(),
            outcome,
            cause: record::cause(cause).map(str::to_owned),
            cleanup,
        });
        self.keep(written);
        self.commit();
    }
}

/// What was said in the chat before, for an agent that lost it: the newest
/// of it, with who said it, and without a message that never arrived.
fn earlier(records: &[session::Record]) -> String {
    let mut said: Vec<String> = Vec::new();
    let states = session::deliveries(records);
    for record in records {
        match &record.body {
            Body::Prompt { text, .. } | Body::Item(Item::Steer { text }, _) => {
                if states.get(&record.seq) != Some(&Delivery::NotArrived) {
                    said.push(format!("User:\n{text}"));
                }
            }
            Body::Item(Item::Message { text }, _) if !text.is_empty() => {
                said.push(format!("You:\n{text}"));
            }
            _ => {}
        }
    }
    const HEAD: &str = "What was said in this chat before. Your own record of it is lost, so this \
                        is the text that Axio kept, without the steps between.";
    const LEFT_OUT: &str = "[Older messages were left out.]";
    let mut room = EARLIER - HEAD.len() - LEFT_OUT.len() - 4;
    let mut kept = Vec::new();
    for text in said.iter().rev() {
        if text.len() + 2 > room {
            // Part of a long one is better than nothing at all.
            if kept.is_empty() {
                let start = text.ceil_char_boundary(text.len() - (room - 2));
                kept.push(&text[start..]);
            }
            kept.push(LEFT_OUT);
            break;
        }
        room -= text.len() + 2;
        kept.push(text);
    }
    if kept.is_empty() {
        return String::new();
    }
    kept.push(HEAD);
    kept.reverse();
    kept.join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use axio_runtime::session::Record;

    fn records(bodies: impl IntoIterator<Item = Body>) -> Vec<Record> {
        let bodies = bodies.into_iter().enumerate();
        bodies
            .map(|(seq, body)| Record {
                seq: seq as u64 + 1,
                parent: Some(seq as u64),
                body,
            })
            .collect()
    }

    fn asked(text: &str) -> Body {
        Body::Prompt {
            text: text.into(),
            attachments: String::new(),
            reads: Vec::new(),
            model: None,
            pictures: Vec::new(),
            run: None,
        }
    }

    fn told(text: &str) -> Body {
        Body::Item(Item::Message { text: text.into() }, None)
    }

    #[test]
    fn the_earlier_text_says_who_said_what_and_leaves_out_what_never_arrived() {
        let id = || "0e7c1a52-5b0e-4a1f-9a55-3f0d2c6b8e11".to_owned();
        let text = earlier(&records([
            asked("Tidy up"),
            Body::Delivery(id(), Delivery::Sending),
            Body::Delivery(id(), Delivery::Arrived),
            told("Done."),
            asked("And now?"),
            Body::Delivery(id(), Delivery::Sending),
            Body::Delivery(id(), Delivery::NotArrived),
        ]));
        assert!(
            text.ends_with("between.\n\nUser:\nTidy up\n\nYou:\nDone."),
            "{text}"
        );
        assert_eq!(earlier(&[]), "");
    }

    #[test]
    fn a_refused_word_takes_nothing_but_itself_from_the_earlier_text() {
        let prompt = || "0e7c1a52-5b0e-4a1f-9a55-3f0d2c6b8e11".to_owned();
        let word = |last: char| format!("5d2f0b7e-3c1a-4e8b-8a44-9be0c1d2e3f{last}");
        let added = |text: &str| Body::Item(Item::Steer { text: text.into() }, None);
        let text = earlier(&records([
            asked("Tidy up"),
            Body::Delivery(prompt(), Delivery::Sending),
            Body::Delivery(prompt(), Delivery::Arrived),
            // All before the first answer.
            added("Only the first table."),
            Body::Delivery(word('1'), Delivery::Sending),
            added("And the second."),
            Body::Delivery(word('2'), Delivery::Sending),
            Body::Delivery(word('1'), Delivery::NotArrived),
            Body::Delivery(word('2'), Delivery::Arrived),
        ]));
        assert!(
            text.ends_with("between.\n\nUser:\nTidy up\n\nUser:\nAnd the second."),
            "{text}"
        );
    }

    #[test]
    fn only_the_newest_of_a_long_chat_goes_along() {
        let long = |n: usize| told(&format!("{n} {}", "x".repeat(20_000)));
        let text = earlier(&records((0..6).map(long)));
        assert!(text.len() <= EARLIER);
        assert!(text.contains("[Older messages were left out.]\n\nYou:\n3 "));
        assert!(text.contains("You:\n5 "));
        let one = earlier(&records([told(&"é".repeat(EARLIER))]));
        assert!(one.len() <= EARLIER && one.ends_with('é'));
    }
}
