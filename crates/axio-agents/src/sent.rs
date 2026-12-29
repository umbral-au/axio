//! Messages of the person on their way to the agent.

use crate::{Delivery, Output};

/// Those of a turn that went out, until it is known what came of them. Each
/// is told of once.
#[derive(Debug, Default)]
pub(crate) struct Sent {
    prompt: Option<String>,
    additions: Vec<String>,
}

impl Sent {
    pub fn prompt(&mut self, id: String) {
        self.prompt = Some(id);
    }

    pub fn addition(&mut self, id: String) {
        self.additions.push(id);
    }

    pub fn is_prompt(&self, id: &str) -> bool {
        self.prompt.as_deref() == Some(id)
    }

    pub fn is_open(&self) -> bool {
        self.prompt.is_some() || !self.additions.is_empty()
    }

    pub fn settle_prompt(&mut self, state: Delivery, out: &mut Output) {
        if let Some(id) = self.prompt.take() {
            out.delivery(id, state);
        }
    }

    /// Says whether it was one of them, and not told of before.
    pub fn settle(&mut self, id: &str, state: Delivery, out: &mut Output) -> bool {
        let addition = self.additions.iter().position(|open| open == id);
        let id = match addition {
            Some(at) => Some(self.additions.remove(at)),
            None => self.prompt.take_if(|open| open == id),
        };
        let open = id.is_some();
        if let Some(id) = id {
            out.delivery(id, state);
        }
        open
    }

    /// Nothing more will be heard of any of them.
    pub fn end(&mut self, state: Delivery, out: &mut Output) {
        for id in self
            .prompt
            .take()
            .into_iter()
            .chain(self.additions.drain(..))
        {
            out.delivery(id, state);
        }
    }
}
