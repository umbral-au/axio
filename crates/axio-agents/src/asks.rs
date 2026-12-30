//! Requests of an agent that wait for the person.

use serde_json::Value;

use crate::{Access, Event, Output};

/// The open requests, under ids of their own. An agent can use an id twice,
/// and an answer must never reach another request than the one it was
/// given to.
#[derive(Debug, Default)]
pub(crate) struct Asks {
    given: u64,
    open: Vec<(String, Ask)>,
}

#[derive(Debug)]
pub(crate) struct Ask {
    /// The agent's own id, as it wrote it.
    pub theirs: Value,
    /// The request as it came. The answer is made from this and from
    /// nothing that came later.
    pub request: Value,
    /// The step it is about, or no text.
    pub step: String,
    /// The helper that asks, which can outlast the turn.
    pub helper: Option<String>,
    pub wants: Wants,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wants {
    /// A yes or a no to an action that was shown whole, or not.
    Yes {
        complete: bool,
    },
    Words,
}

impl Ask {
    /// Whether a yes to it is passed on.
    pub fn can_be_allowed(&self, access: Access) -> bool {
        match (self.wants, access) {
            (Wants::Words, _) | (_, Access::Read) => false,
            (Wants::Yes { complete }, Access::Review) => complete,
            (Wants::Yes { .. }, Access::Alone) => true,
        }
    }
}

impl Asks {
    /// Whether this very request is open already. Another one that has its id
    /// is over, also if this one is refused at once.
    pub fn knows(&mut self, theirs: &Value, request: &Value, out: &mut Output) -> bool {
        let mut open = self.open.iter();
        let known = open.any(|(_, ask)| ask.theirs == *theirs && ask.request == *request);
        if !known {
            self.withdraw(theirs, out);
        }
        known
    }

    /// The id of a new request. None if it is open already.
    pub fn open(&mut self, ask: Ask, out: &mut Output) -> Option<String> {
        if self.knows(&ask.theirs, &ask.request, out) {
            return None;
        }
        self.given += 1;
        let id = self.given.to_string();
        self.open.push((id.clone(), ask));
        Some(id)
    }

    pub fn take(&mut self, id: &str) -> Option<Ask> {
        let at = self.open.iter().position(|(open, _)| open == id)?;
        Some(self.open.remove(at).1)
    }

    /// The agent needs no answer any more.
    pub fn withdraw(&mut self, theirs: &Value, out: &mut Output) {
        self.withdraw_where(|ask| ask.theirs == *theirs, out);
    }

    /// Withdraws those of a step, which is no longer what was shown.
    pub fn withdraw_step(&mut self, step: &str, out: &mut Output) -> Vec<Ask> {
        self.withdraw_where(|ask| ask.step == step, out)
    }

    /// The turn is over, and with it what the agent itself asked.
    pub fn end_turn(&mut self, out: &mut Output) {
        self.withdraw_where(|ask| ask.helper.is_none(), out);
    }

    /// A helper is done, so nobody is there any more to hear an answer.
    pub fn end_helper(&mut self, id: &str, out: &mut Output) {
        self.withdraw_where(|ask| ask.helper.as_deref() == Some(id), out);
    }

    pub fn end_all(&mut self, out: &mut Output) {
        self.withdraw_where(|_| true, out);
    }

    pub fn take_all(&mut self) -> Vec<Ask> {
        self.open.drain(..).map(|(_, ask)| ask).collect()
    }

    fn withdraw_where(&mut self, over: impl Fn(&Ask) -> bool, out: &mut Output) -> Vec<Ask> {
        let gone = self.open.extract_if(.., |(_, ask)| over(ask));
        let gone = gone.map(|(id, ask)| {
            out.events.push(Event::Withdrawn { id });
            ask
        });
        gone.collect()
    }
}
