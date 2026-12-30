//! Made-up conversations. No agent is started.

use serde_json::{Value, json};

use crate::*;

mod agent;
mod claude_code;
mod codex;
mod shared;
mod warnings;

const FRESH: &str = "5b0c9a51-3f0e-4c55-9d0e-0a1b2c3d4e5f";

fn setup(access: Access) -> Setup {
    Setup {
        folder: "/work/app".into(),
        resume: None,
        fresh: FRESH.into(),
        model: None,
        effort: None,
        access,
    }
}

fn prompt(text: &str, access: Access) -> Prompt {
    Prompt {
        id: format!("id of {text}"),
        text: text.into(),
        pictures: Vec::new(),
        model: None,
        effort: None,
        access,
        earlier: None,
    }
}

/// A driver and everything that came out of it.
struct Script {
    driver: Box<dyn Driver>,
    sent: Vec<Value>,
    events: Vec<Event>,
    closing: bool,
}

impl Script {
    fn new(agent: Agent, setup: Setup) -> Self {
        let mut script = Self {
            driver: agent.driver(setup),
            sent: Vec::new(),
            events: Vec::new(),
            closing: false,
        };
        script.step(|driver, out| driver.start(out));
        script
    }

    fn step(&mut self, run: impl FnOnce(&mut dyn Driver, &mut Output)) {
        let mut out = Output::default();
        run(&mut *self.driver, &mut out);
        self.sent.extend(out.messages);
        self.events.extend(out.events);
        self.closing |= out.close;
        for sent in &self.sent {
            never_more_than_agreed(sent);
        }
    }

    /// One message, the way it comes from the agent.
    fn hear(&mut self, message: Value) {
        self.hear_line(&message.to_string());
    }

    fn hear_line(&mut self, line: &str) {
        let line = Line::Whole(line.into());
        self.step(|driver, out| driver.line(&line, out));
    }

    fn tell(&mut self, command: Command) {
        self.step(|driver, out| driver.command(command, out));
    }

    fn send(&mut self, text: &str, access: Access) {
        self.tell(Command::Send(prompt(text, access)));
    }

    fn approve(&mut self, id: &str, answer: Answer) {
        let id = id.into();
        self.tell(Command::Approve { id, answer });
    }

    fn steer(&mut self, id: &str, text: &str) {
        self.tell(Command::Steer {
            id: id.into(),
            text: text.into(),
            pictures: Vec::new(),
        });
    }

    fn take(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    /// What was sent since the last time.
    fn sent(&mut self) -> Vec<Value> {
        std::mem::take(&mut self.sent)
    }

    /// The one approval among the events, which are taken.
    fn approval(&mut self) -> Approval {
        let events = self.take();
        let mut found = events.iter().filter_map(|event| match event {
            Event::Approval(approval) => Some(approval.clone()),
            _ => None,
        });
        match (found.next(), found.next()) {
            (Some(approval), None) => approval,
            _ => panic!("not one approval: {events:?}"),
        }
    }

    /// How the turn ended, with the events taken.
    fn end(&mut self) -> End {
        match self.take().pop() {
            Some(Event::TurnEnded(end)) => end,
            other => panic!("the turn goes on: {other:?}"),
        }
    }
}

/// No message ever lifts the limits of an agent or outlasts one request.
fn never_more_than_agreed(message: &Value) {
    // What the person wrote or was shown can hold any word.
    fn words<'a>(value: &'a Value, found: &mut Vec<&'a str>) {
        match value {
            Value::String(word) => found.push(word),
            Value::Array(list) => list.iter().for_each(|it| words(it, found)),
            Value::Object(fields) => {
                for (name, value) in fields {
                    found.push(name);
                    if !["input", "updatedInput", "content", "message"].contains(&name.as_str()) {
                        words(value, found);
                    }
                }
            }
            _ => {}
        }
    }
    let result = &message["result"];
    assert!(result["scope"].is_null() || result["scope"] == "turn");
    assert!(result["permissions"].is_null() || result["permissions"] == json!({}));
    // Codex trusts a project for good when a thread that opens in it may
    // write there.
    let method = message["method"].as_str().unwrap_or_default();
    if method.starts_with("thread/") {
        let params = &message["params"];
        assert_eq!(params["sandbox"], "read-only", "{message}");
        for other in ["sandboxPolicy", "permissions", "config"] {
            assert!(params[other].is_null(), "{other} in {message}");
        }
    }
    let mut found = Vec::new();
    words(message, &mut found);
    for word in found {
        for never in [
            "bypassPermissions",
            "acceptEdits",
            "dontAsk",
            "danger-full-access",
            "dangerFullAccess",
            "acceptForSession",
            "acceptWithExecpolicyAmendment",
            "updatedPermissions",
            "persist",
            "always",
            "auto_review",
        ] {
            assert!(!word.contains(never), "{never} in {message}");
        }
    }
}

fn done(cause: Cause) -> Event {
    Event::TurnEnded(End { cause, said: None })
}

fn came(id: &str, state: Delivery) -> Event {
    let id = id.into();
    Event::Delivery { id, state }
}

fn failed(cause: Cause, said: &str) -> End {
    End {
        cause,
        said: Some(Raw::text(said)),
    }
}

fn no() -> Answer {
    Answer::Decline { words: None }
}

/// The smallest driver there is: it says what it is told, and asks first.
#[derive(Default)]
struct Echo {
    asked: Option<String>,
}

impl Driver for Echo {
    fn abilities(&self) -> Abilities {
        Abilities::default()
    }

    fn start(&mut self, out: &mut Output) {
        out.messages.push(json!({ "hello": "from Axio" }));
    }

    fn message(&mut self, message: &Value, out: &mut Output) {
        if let Some(words) = message["ask"].as_str() {
            self.asked = Some(words.into());
            out.events.push(Event::Approval(Approval {
                id: "1".into(),
                step: None,
                kind: Kind::Run,
                title: Raw::line("Run a command"),
                action: Raw::exact(words),
                complete: true,
                repeat: false,
                folder: None,
                outside: Vec::new(),
                why: None,
                from: None,
                tried: false,
                reasons: false,
                leaves_planning: false,
            }));
        }
    }

    fn unreadable(&mut self, _head: &[u8], out: &mut Output) {
        out.events.push(Event::TurnEnded(End {
            cause: Cause::Protocol,
            said: None,
        }));
    }

    fn command(&mut self, command: Command, out: &mut Output) {
        match command {
            Command::Send(prompt) => out.messages.push(json!({ "say": prompt.text })),
            Command::Approve { id, answer } if id == "1" && self.asked.take().is_some() => {
                let allow = answer == Answer::Allow;
                out.messages.push(json!({ "allow": allow }));
            }
            Command::End => out.close = true,
            _ => {}
        }
    }

    fn closed(&mut self, _errors: &str, out: &mut Output) {
        out.events.push(Event::TurnEnded(End {
            cause: Cause::Crashed,
            said: None,
        }));
    }
}

#[test]
fn a_caller_drives_any_agent_the_same_way() {
    let mut driver: Box<dyn Driver> = Box::new(Echo::default());
    let mut out = Output::default();
    let mut lines = Lines::default();
    driver.start(&mut out);
    // Divided in the middle of a message, with a note among the lines.
    for bytes in ["starting up\n{\"as", "k\":\"ls\"}\n"] {
        for line in lines.push(bytes.as_bytes()) {
            driver.line(&line, &mut out);
        }
    }
    let Some(Event::Approval(approval)) = out.events.pop() else {
        panic!("no question")
    };
    assert_eq!(approval.action.unfiltered(), "ls");
    for _ in 0..2 {
        let answer = Answer::Allow;
        let id = approval.id.clone();
        driver.command(Command::Approve { id, answer }, &mut out);
    }
    driver.command(Command::End, &mut out);
    assert_eq!(
        out.messages,
        [json!({ "hello": "from Axio" }), json!({ "allow": true })]
    );
    assert!(out.events.is_empty() && out.close);
}
