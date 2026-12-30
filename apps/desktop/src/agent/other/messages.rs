use super::{Answer, Delivery, Word};

/// A message as a saved chat should have it.
pub struct Said {
    pub text: String,
    /// It can also be missing there.
    pub maybe: bool,
}

// What the engine's export adds to such a message.
fn saved_as(state: Delivery) -> &'static str {
    match state {
        Delivery::Arrived => "",
        Delivery::NotArrived => "\n\n(This message did not arrive.)",
        Delivery::Unknown => "\n\n(Nobody knows whether this message arrived.)",
    }
}

impl Word {
    pub fn saved(&self) -> Said {
        Said {
            text: self.text.trim_end().to_owned() + saved_as(self.state),
            maybe: self.state == Delivery::NotArrived,
        }
    }
}

impl Answer {
    /// The message that began the turn.
    pub fn saved_message(&self) -> Said {
        let text = self.prompt.trim_end().to_owned() + &crate::pictures::line(&self.shown);
        let Some(other) = &self.other else {
            return Said { text, maybe: false };
        };
        let state = other.message.unwrap_or(Delivery::Unknown);
        Said {
            text: text + saved_as(state),
            // Nobody can tell what came of a message without news of it, and
            // one that never left is not saved.
            maybe: other.message.is_none() || state == Delivery::NotArrived,
        }
    }
}
