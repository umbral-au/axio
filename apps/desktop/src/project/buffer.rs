//! One open file: its text, what was last read from disk, and how the two differ.
use std::io;

#[derive(Clone, PartialEq)]
pub enum Conflict {
    Changed(String),
    Unavailable,
}

#[derive(Clone, PartialEq)]
pub struct Buffer {
    pub keep_history: bool,
    pub recovered_base: Option<String>,
    pub conflict: Option<Conflict>,
    pub original: String,
    pub text: String,
}

impl Buffer {
    pub fn observe_disk(&mut self, data: io::Result<String>) -> bool {
        // Another editor can save exactly our draft. Adopt the matching
        // bytes without replacing the file or resetting the view's history.
        let was_dirty = self.dirty();
        let next = match data {
            Ok(text) if was_dirty && self.recovered_base.is_none() && text == self.text => {
                self.original = text;
                None
            }
            Ok(text)
                if self
                    .recovered_base
                    .as_ref()
                    .is_some_and(|base| *base == crate::drafts::fingerprint(text.as_bytes())) =>
            {
                self.original = text;
                self.recovered_base = None;
                None
            }
            Ok(text) if self.recovered_base.is_none() && text == self.original => None,
            Ok(text) => Some(Conflict::Changed(text)),
            Err(_) => Some(Conflict::Unavailable),
        };
        if next.is_none() {
            self.keep_history = false;
        }
        if next == self.conflict {
            return was_dirty != self.dirty();
        }
        self.conflict = next;
        true
    }
    pub fn baseline(&self) -> &str {
        match &self.conflict {
            Some(Conflict::Changed(text)) => text,
            _ => &self.original,
        }
    }
    pub fn dirty(&self) -> bool {
        self.recovered_base.is_some() || self.text != self.original
    }
    // Undo can return to the old text with a pending conflict. Replacing
    // that text on focus or tab switch would destroy the redo steps.
    pub(crate) fn keep_edits(&self) -> bool {
        self.dirty() || self.keep_history
    }
}
