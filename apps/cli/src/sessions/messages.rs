//! Searching what was said on a session's active branch: its questions
//! and replies as an export shows them, and none of the calls, results or
//! reasoning between them.

use std::ops::Range;

use axio_core::Item;
use axio_runtime::session::{Body, Log};
use serde_json::{Value, json};

use super::{chain, clean};
use crate::redact::Redactor;
use crate::review_text::hidden;

/// The most characters of an excerpt.
const EXCERPT_CHARS: usize = 160;

/// The oldest message that holds a phrase.
pub(super) struct Found {
    /// The message's place among the branch's messages.
    pub(super) index: usize,
    /// Where the first match is in the message.
    pub(super) range: Range<usize>,
    role: &'static str,
    text: String,
}

/// Whether an excerpt could show a match of `phrase`.
pub(super) fn searchable(phrase: &str) -> bool {
    super::one_line_phrase(phrase) && phrase.chars().any(|c| !c.is_whitespace() && !hidden(c))
}

/// Looks for `phrase`, ignoring case, only in text that is already
/// redacted, so a search cannot confirm a credential.
pub(super) fn find(log: &Log, phrase: &str, redactor: &Redactor) -> Option<Found> {
    chain(log)
        .into_iter()
        .filter_map(|record| match &record.body {
            Body::Prompt { text, .. } | Body::Item(Item::Steer { text }, _) => {
                Some(("question", text))
            }
            Body::Item(Item::Message { text }, _) => Some(("reply", text)),
            _ => None,
        })
        .enumerate()
        .find_map(|(index, (role, text))| {
            let text = clean(text, redactor);
            let range = axio_term::match_ranges(&text, phrase).into_iter().next()?;
            Some(Found {
                index,
                range,
                role,
                text,
            })
        })
}

impl Found {
    pub(super) fn json(&self, phrase: &str, redactor: &Redactor) -> Value {
        json!({"role": self.role, "excerpt": self.excerpt(phrase, redactor)})
    }

    /// The match and the text around it on one line.
    fn excerpt(&self, phrase: &str, redactor: &Redactor) -> String {
        let mut line = String::new();
        let (mut start, mut end) = (0, None);
        for (at, c) in self.text.char_indices() {
            if at == self.range.start {
                start = line.len();
            }
            if at == self.range.end {
                end = Some(line.len());
            }
            if c.is_whitespace() {
                if !line.is_empty() && !line.ends_with(' ') {
                    line.push(' ');
                }
            } else if !hidden(c) {
                line.push(c);
            }
        }
        let mut hit = start..end.unwrap_or(line.len());
        // Joining lines and dropping hidden characters can complete a
        // credential that they kept apart.
        let shown = redactor.redact(&line);
        if shown != line {
            hit = axio_term::match_ranges(&shown, phrase)
                .into_iter()
                .next()
                .unwrap_or(0..0);
        }
        let shown = shown.as_str();
        let total = shown.chars().count();
        if total <= EXCERPT_CHARS {
            return shown.trim().to_owned();
        }
        // Two characters are kept for the marks of left out text.
        let room = EXCERPT_CHARS - 2;
        let lead = room.saturating_sub(shown[hit.clone()].chars().count()) / 2;
        let from = shown[..hit.start]
            .chars()
            .count()
            .saturating_sub(lead)
            .min(total - room);
        let kept: String = shown.chars().skip(from).take(room).collect();
        let before = if from > 0 { "…" } else { "" };
        let after = if from + room < total { "…" } else { "" };
        format!("{before}{}{after}", kept.trim())
    }
}
