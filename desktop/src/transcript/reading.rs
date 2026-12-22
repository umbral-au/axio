//! Only offsets and fingerprints survive a chat switch. A changed status or
//! tool row can move both the visible line and the words selected for Copy.
use crate::project::position::{line_start, lines, newline};
use sha2::{Digest, Sha256};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    ops::Range,
};
use unicode_segmentation::GraphemeCursor;

pub struct Reading {
    row: Mark,
    clipped: f64,
    selection: Option<Mark>,
    reversed: bool,
}

struct Mark {
    line: usize,
    offset: usize,
    len: usize,
    sample: usize,
    hint: u64,
    digest: [u8; 32],
}

// Screen candidate rows in constant time before comparing long spans.
fn hint(bytes: &[u8]) -> u64 {
    let mut h = DefaultHasher::new();
    bytes[..bytes.len().min(32)].hash(&mut h);
    h.finish()
}

impl Mark {
    fn new(text: &str, range: Range<usize>) -> Self {
        let line = line_start(&text[..range.start]);
        let tail = &text[line..];
        // For blank rows include the next line. A selection ends exactly at
        // its last character so streaming beyond it cannot invalidate Copy.
        let sample = if range.is_empty() {
            let prefix = &tail[..tail.floor_char_boundary(tail.len().min(64))];
            let rest = prefix.trim_start_matches(newline);
            let n = prefix.len() - rest.len() + rest.find(newline).unwrap_or(rest.len());
            n.max(range.end - line)
        } else {
            range.end - line
        };
        Self {
            line,
            offset: range.start - line,
            len: range.len(),
            sample,
            hint: hint(&tail.as_bytes()[..sample]),
            digest: Sha256::digest(&tail.as_bytes()[..sample]).into(),
        }
    }

    fn locate(&self, text: &str) -> Option<Range<usize>> {
        let candidate = |i: usize| text.as_bytes().get(i..i + self.sample);
        let matches = |s: &[u8]| <[u8; 32]>::from(Sha256::digest(s)) == self.digest;
        let line = if text
            .get(..self.line)
            .is_some_and(|s| s.is_empty() || s.ends_with(newline))
            && candidate(self.line).is_some_and(matches)
        {
            self.line
        } else {
            // Bound work for large selections. Never guess between duplicates.
            if self.sample == 0 {
                return None;
            }
            let mut budget = 2 * text.len();
            let mut found = None;
            for line in lines(text) {
                let Some(span) = candidate(line.start) else {
                    break;
                };
                if hint(span) == self.hint {
                    budget = budget.checked_sub(self.sample)?;
                    if matches(span) && found.replace(line.start).is_some() {
                        return None;
                    }
                }
            }
            found?
        };
        let start = line + self.offset;
        let end = start + self.len;
        for i in [start, end] {
            if !text.is_char_boundary(i)
                || GraphemeCursor::new(i, text.len(), true).is_boundary(text, 0) != Ok(true)
            {
                return None;
            }
        }
        Some(start..end)
    }
}

impl Reading {
    pub fn new(text: &str, at: usize, clipped: f64, anchor: usize, caret: usize) -> Self {
        Self {
            row: Mark::new(text, at..at),
            clipped,
            selection: (anchor != caret)
                .then(|| Mark::new(text, anchor.min(caret)..anchor.max(caret))),
            reversed: anchor > caret,
        }
    }
    pub fn row(&self, text: &str) -> Option<(usize, f64)> {
        self.row.locate(text).map(|r| (r.start, self.clipped))
    }
    pub fn selection(&self, text: &str) -> Option<(usize, usize)> {
        let r = self.selection.as_ref()?.locate(text)?;
        Some(if self.reversed {
            (r.end, r.start)
        } else {
            (r.start, r.end)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_break_before_a_long_selection_moves_with_the_reply() {
        let text = format!("Working\n\nStart 🪸\n{}End\n", "word\n".repeat(200));
        let end = text.len() - 1;
        let place = Reading::new(&text, 8, 3., end, 9);
        let next = text.replacen("Working", "Done", 1);
        assert_eq!(place.row(&next), Some((5, 3.)));
        assert_eq!(place.selection(&next), Some((end - 3, 6)));
    }

    #[test]
    fn a_shifted_duplicate_or_changed_grapheme_is_not_selected() {
        let place = Reading::new("first\nword", 6, 0., 6, 10);
        assert_eq!(place.selection("new\nword\nword"), None);
        assert_eq!(place.selection("first\nword\u{301}"), None);
        assert_eq!(place.selection("first\n🦀"), None);
    }

    #[test]
    fn a_changed_suffix_outside_the_selection_does_not_break_copy() {
        let place = Reading::new("first\nword above", 6, 0., 6, 10);
        assert_eq!(place.selection("first\nword below"), Some((6, 10)));
    }
}
