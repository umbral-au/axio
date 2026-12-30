//! The parts of the app that answer for themselves. Each has a folder or a file of
//! its own and one line in every list here.
use super::*;
use rules::{Open, Rules};

/// What a command says about itself. The defaults fit most of them.
pub trait Act {
    /// Another command that this one stands for at the moment.
    fn stands_for(&self, _: &Axio) -> Option<Command> {
        None
    }
    fn rules(&self, _: &Open) -> Rules {
        Rules::default()
    }
}

impl Command {
    /// The part that a command belongs to, once it has moved there.
    pub fn of(&self) -> Option<&dyn Act> {
        match self {
            Self::Find(cmd) => Some(cmd),
            _ => None,
        }
    }
}
