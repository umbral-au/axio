//! What Axio last did, and what it could not do.
use crate::ui::messages::Copied;

#[derive(Default)]
pub struct Notice {
    pub text: String,
    pub problem: Option<String>,
    pub copied: Option<Copied>,
    pub offers: bool,
    /// The turn that `text` says is stopping.
    pub stopping: Option<u64>,
}

impl Notice {
    // Typing and each action clear a confirmation. An error stays until the
    // user dismisses it, so it can still be read.
    pub fn settle(&mut self) {
        self.text.clear();
        self.copied = None;
        self.offers = false;
        self.stopping = None;
    }
    pub fn confirm(&mut self, text: String) {
        self.settle();
        self.text = text;
    }
    pub fn failure(&mut self, text: String) {
        self.settle();
        self.problem = Some(text);
    }

    /// Clears the words about a stop once that turn no longer `runs`, and says
    /// whether it did. Whatever was said since has taken their place.
    pub fn turn_over(&mut self, runs: impl Fn(u64) -> bool) -> bool {
        let over = self.stopping.is_some_and(|turn| !runs(turn));
        if over {
            self.settle();
        }
        over
    }
}
