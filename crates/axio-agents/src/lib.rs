//! Driving the coding agents a person has installed, without I/O.
//!
//! An agent such as Claude Code or Codex runs as a program of its own, with
//! its own tools, sign-in and settings. A [`Driver`] speaks its protocol:
//! one line of the agent or one [`Command`] of the person goes in, and
//! messages for the agent and [`Event`]s for the app come out in an
//! [`Output`]. A driver starts nothing, opens nothing, waits for nothing
//! and knows no time, so whole turns can be tested as scripts.
//!
//! # What the caller does
//!
//! The caller owns the process, the pipes, the files and the clock.
//!
//! 1. Give [`Setup::folder`] with its links resolved, since a driver
//!    compares paths only by their text.
//! 2. Start a dialogue only if the version command succeeds and returns
//!    a version on stdout that [`Agent::read_version`] recognises and meets
//!    [`Agent::lowest_version`]. Run [`Agent::launch`]
//!    in that folder with the checked search path. Remove Axio's own
//!    variables and those in [`Launch::remove`], apply [`Launch::set`] and
//!    preserve the person's other variables for sign-in. The program leads
//!    its own process group so its children can be ended with it.
//! 3. Call [`Driver::start`]. Here and later, keep what the events of an
//!    [`Output`] say first, so that a conversation is known before anything
//!    is sent to it. Then write each of [`Output::messages`] to the agent
//!    as one line, in order. Write on a thread of its own: an agent that
//!    waits for its output to be read does not read its input.
//! 4. Feed what the agent prints to [`Lines`] and each line to
//!    [`Driver::line`]. Never read lines any other way, as only `Lines`
//!    bounds them.
//! 5. Send one [`Command::Send`] for the turn. It may follow the start at
//!    once; the driver keeps it until the agent can take it.
//! 6. Answer every [`Approval`] and every [`Questions`] once. One that
//!    changes is withdrawn and comes again under a new id. A driver allows
//!    nothing by itself. It declines what the person cannot be asked, such
//!    as leave for more than one action, and says so in a notice.
//! 7. End the turn when the person's window is gone and they did not choose
//!    to let it work on. An agent that [`Agent::acts_unasked`] goes on
//!    changing files then, even if nobody answers it.
//! 8. Pass every [`Raw`] text through Axio's filter for secrets before it
//!    is stored or shown. A step's output can come in pieces that divide a
//!    secret, so filter the pieces together.
//! 9. After [`Event::TurnEnded`], go on while [`Event::Background`] says
//!    that something still runs. The agent may begin another turn by itself
//!    then, which [`Event::TurnStarted`] tells. A step that is still
//!    running when all of it ends was interrupted.
//! 10. Send [`Command::End`], close the agent's input when
//!     [`Output::close`] says so, and end its process group if it stays.
//!     Do this without waiting for a lock that writing holds.
//! 11. When the agent's output ends, also when the process lives on, call
//!     [`Driver::closed`] with the last of its error output.
//!
//! The caller sets the time limits: for the agent to be [`Event::Ready`],
//! for it to end the turn after an interrupt, and for it to leave.
//!
//! # What a driver promises
//!
//! It asks for no more than the [`Access`] of the turn, says so again with
//! every message, and never tells an agent to stop asking. An answer goes
//! to the request that was shown, with exactly what stood in it, and holds
//! for that one action. An unknown message is passed over and an unknown
//! request is refused, so nothing waits for ever. What the person's own
//! settings of an agent already allow runs without a request here too, and
//! still shows as a [`Step`]. So do the hooks that it tells of.
#![forbid(unsafe_code)]

use serde_json::Value;

mod agent;
mod asks;
mod claude_code;
mod codex;
mod command;
mod event;
mod fields;
mod lines;
mod sent;
mod steps;
mod text;

#[cfg(test)]
mod tests;

pub use agent::{Account, Agent, Launch, SignIn, Unfit, Variable, version};
pub use command::{Access, Answer, Command, Picture, Prompt, Reply};
pub use event::{
    Abilities, Approval, Cause, Choice, Context, Delivery, End, Event, File, Helper, Kind, Limit,
    Model, PlanStep, Question, Questions, Ready, State, Status, Step, Usage, Work,
};
pub use lines::{LINE_LIMIT, Line, Lines};
pub use text::{OUTPUT_LIMIT, PLACE_LIMIT, Raw, TITLE_LIMIT};

/// The most questions asked at once, and the most options of each. A
/// request with more is refused.
pub const QUESTION_LIMIT: usize = 4;
pub const OPTION_LIMIT: usize = 8;

/// One conversation with one running agent.
pub trait Driver: Send {
    /// What the agent can do, as far as it is known now.
    fn abilities(&self) -> Abilities;

    /// Greets the agent. Called once, first.
    fn start(&mut self, out: &mut Output);

    /// Takes in one message of the agent.
    fn message(&mut self, message: &Value, out: &mut Output);

    /// Takes in that a message could not be read, because it was too long
    /// or broken. `head` is how it began, which may tell what was lost.
    /// Ends the turn unless the lost message was one to do without.
    fn unreadable(&mut self, head: &[u8], out: &mut Output);

    fn command(&mut self, command: Command, out: &mut Output);

    /// Takes in that the agent will say nothing more. `errors` is the last
    /// of its error output. Ends the turn if one is open.
    fn closed(&mut self, errors: &str, out: &mut Output);

    /// Takes in one line of the agent. Text that is no message is passed
    /// over, since programs print notes among them.
    fn line(&mut self, line: &Line, out: &mut Output) {
        match line {
            Line::Whole(line) => match serde_json::from_slice(line) {
                Ok(message @ Value::Object(_)) => self.message(&message, out),
                Err(_) if line.trim_ascii_start().starts_with(b"{") => self.unreadable(line, out),
                _ => {}
            },
            Line::TooLong { head } => self.unreadable(head, out),
        }
    }
}

/// What a driver wants done, in the order it came up. The caller empties it.
#[derive(Debug, Default, PartialEq)]
pub struct Output {
    /// Each goes to the agent as one line of JSON.
    pub messages: Vec<Value>,
    pub events: Vec<Event>,
    /// Close the agent's input once the messages are written.
    pub close: bool,
}

impl Output {
    fn notice(&mut self, words: &str) {
        self.events.push(Event::Notice(Raw::line(words)));
    }

    fn delivery(&mut self, id: String, state: Delivery) {
        self.events.push(Event::Delivery { id, state });
    }
}

/// How a conversation is opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setup {
    /// The absolute path the agent works in, with its links resolved.
    pub folder: String,
    /// The agent's own id of the conversation to go on with.
    pub resume: Option<String>,
    /// A UUID that was never used before. Without `resume`, the new
    /// conversation gets it if the agent lets it be chosen.
    pub fresh: String,
    /// Left to the agent if not given.
    pub model: Option<String>,
    /// Left to the agent if not given.
    pub effort: Option<String>,
    pub access: Access,
}
