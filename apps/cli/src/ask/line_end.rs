//! Keeps an answer's last line apart from what is said beside it. A model
//! often leaves out the final line end, and stderr often goes to the same
//! place as the answer.

use super::{FINISH_LIMIT, Host, Out};
use crate::stdio;

impl Host<'_> {
    /// Says `text` on stderr, below an answer line that is still open.
    pub(super) fn say(&mut self, text: &str) {
        if !self.json {
            self.out.end_line();
        }
        stdio::diagnostic(text);
    }
}

impl Out<'_> {
    /// Ends the answer line that is open, unless it belongs to a reply that
    /// is still held and may yet be discarded. The next message would end
    /// it too, so this only does it earlier.
    pub(super) fn end_line(&mut self) {
        let held = self.reply.as_ref().is_some_and(|reply| !reply.is_empty());
        if !held && self.last.is_some_and(|last| last != b'\n') {
            let _ = self.write(b"\n").and_then(|()| self.release());
        }
    }

    /// Ends the answer once the turn has, if its text did not.
    pub(super) fn end_answer(&mut self) {
        let last = match self.terminal {
            Some(_) => self.last,
            None => self.written,
        };
        if !self.broken && last.is_some_and(|last| last != b'\n') {
            let _ = stdio::finish(b"\n", FINISH_LIMIT);
        }
    }
}
