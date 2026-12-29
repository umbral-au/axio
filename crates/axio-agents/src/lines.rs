//! Dividing what an agent prints into lines.

/// The longest line of an agent that is read, in bytes, without its end.
pub const LINE_LIMIT: usize = 4 * 1024 * 1024;

/// How much of a line that is too long is kept, to tell what it was.
const HEAD: usize = 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    /// Without its end.
    Whole(Vec<u8>),
    TooLong {
        head: Vec<u8>,
    },
}

/// Collects bytes into lines and never holds more than [`LINE_LIMIT`].
#[derive(Debug, Default)]
pub struct Lines {
    held: Vec<u8>,
    /// The line was too long already. `held` is its head.
    over: bool,
}

impl Lines {
    /// Takes in the next bytes, however they were divided, and gives the
    /// lines that ended in them. Empty ones are left out.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<Line> {
        let mut lines = Vec::new();
        let mut parts = bytes.split(|byte| *byte == b'\n').peekable();
        while let Some(part) = parts.next() {
            self.hold(part);
            if parts.peek().is_some() {
                lines.extend(self.finish());
            }
        }
        lines
    }

    /// The line that is left when the output has ended without a line end.
    pub fn finish(&mut self) -> Option<Line> {
        let mut held = std::mem::take(&mut self.held);
        if std::mem::take(&mut self.over) {
            return Some(Line::TooLong { head: held });
        }
        if held.last() == Some(&b'\r') {
            held.pop();
        }
        (!held.is_empty()).then_some(Line::Whole(held))
    }

    #[cfg(test)]
    pub(crate) fn held(&self) -> usize {
        self.held.len()
    }

    fn hold(&mut self, part: &[u8]) {
        if self.over {
            return;
        }
        if self.held.len() + part.len() > LINE_LIMIT {
            self.over = true;
            let missing = HEAD.saturating_sub(self.held.len()).min(part.len());
            self.held.extend_from_slice(&part[..missing]);
            self.held.truncate(HEAD);
            self.held.shrink_to_fit();
        } else {
            self.held.extend_from_slice(part);
        }
    }
}
