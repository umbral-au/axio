//! Made-up conversations. No agent is started.

use serde_json::{Value, json};

use crate::*;

mod agent;
mod shared;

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
