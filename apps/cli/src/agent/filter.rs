//! What an agent says, without the credentials in it.

use axio_agents::Raw;

use crate::redact::Redactor;

/// The longest message or thought that is kept, in bytes.
const LIMIT: usize = 1024 * 1024;
/// The longest name, in bytes, which is what a turn's folder can hold.
const NAME: usize = 100;
/// Stands where a longer one was cut.
const CUT: &str = "\n\n[The rest was too long to keep.]";
/// What a private key begins with. All that follows is held back until the
/// text is whole.
const KEY: &str = "-----BEGIN ";

pub(crate) struct Filter(Redactor);

impl Filter {
    /// Knows the credentials of the environment, which the agent gets too.
    pub(crate) fn new() -> Filter {
        Filter(Redactor::from_environment(Vec::new()))
    }

    pub(super) fn text(&self, text: &str) -> String {
        self.0.redact(text)
    }

    pub(crate) fn raw(&self, text: &Raw) -> String {
        self.text(text.unfiltered())
    }

    /// A name that the agent has for something, such as a model or its own
    /// version, or `None` for one that could not be kept just as it is.
    pub(crate) fn name(&self, name: &str) -> Option<String> {
        let fits = !name.is_empty() && name.len() <= NAME && !name.starts_with('-');
        (fits && self.raw(&Raw::line(name)) == name).then(|| name.to_owned())
    }

    pub(super) fn places(&self, places: &[Raw]) -> Vec<String> {
        places.iter().map(|place| self.raw(place)).collect()
    }

    /// One line or a few of them, cut to `limit` bytes.
    pub(super) fn short(&self, text: &Raw, limit: usize) -> String {
        let mut text = self.raw(text);
        if text.len() > limit {
            text.truncate(text.floor_char_boundary(limit));
            text.push('…');
        }
        text
    }

    /// The end of an error output. If it was `cut` at its start, it goes on
    /// from the first whole line, and not from inside a private key.
    pub(super) fn errors(&self, bytes: &[u8], cut: bool) -> String {
        let text = String::from_utf8_lossy(bytes);
        let mut text = text.as_ref();
        if cut {
            text = text.split_once('\n').map_or("", |(_, rest)| rest);
            let end = text.find("-----END ");
            if end < text.find(KEY).or(Some(usize::MAX))
                && let Some(end) = end
            {
                text = text[end..].split_once('\n').map_or("", |(_, rest)| rest);
            }
        }
        self.text(&axio_term::sanitize(text))
    }

    /// A whole message, cut to the longest that is kept.
    pub(super) fn whole(&self, text: &str) -> String {
        match text.get(..text.floor_char_boundary(LIMIT)) {
            Some(start) if start.len() < text.len() => self.text(start) + CUT,
            _ => self.text(text),
        }
    }
}

/// A text that comes in pieces. A piece can end in the middle of a
/// credential, so only whole words are passed on.
#[derive(Default)]
pub(super) struct Stream {
    text: String,
    passed: usize,
}

impl Stream {
    /// Takes in the next piece and gives what can be shown now.
    pub(super) fn push(&mut self, piece: &str, filter: &Filter) -> Option<String> {
        let room = LIMIT.saturating_sub(self.text.len());
        self.text
            .push_str(&piece[..piece.floor_char_boundary(room)]);
        let held = &self.text[self.passed..];
        let words = held.rfind(char::is_whitespace);
        let words = words.map_or(0, |at| {
            at + held[at..].chars().next().map_or(1, char::len_utf8)
        });
        let safe = held.find(KEY).map_or(words, |key| words.min(key));
        if safe == 0 {
            return None;
        }
        let shown = filter.text(&held[..safe]);
        self.passed += safe;
        Some(shown)
    }

    /// All of it so far.
    pub(super) fn text(&self) -> &str {
        &self.text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_credential_in_pieces_is_never_passed_on() {
        let filter = Filter(Redactor::new(["made-up-password".to_owned()]));
        let mut stream = Stream::default();
        let mut shown = String::new();
        let key = "ghp_0123456789abcdefghijABCDEFGHIJ";
        let text = format!("The key is {key} and made-up-password.\nThat is all, I think.");
        for piece in text.as_bytes().chunks(3) {
            shown.extend(stream.push(std::str::from_utf8(piece).unwrap(), &filter));
        }
        assert_eq!(
            shown,
            "The key is [redacted] and [redacted].\nThat is all, I "
        );
        assert_eq!(stream.text(), text);
    }

    #[test]
    fn a_private_key_is_held_back_until_the_text_is_whole() {
        let filter = Filter(Redactor::new(None));
        let mut stream = Stream::default();
        assert_eq!(stream.push("Here: ", &filter).as_deref(), Some("Here: "));
        for piece in ["-----BEGIN PRIVATE", " KEY-----\nMIIB made up\n", "more "] {
            assert_eq!(stream.push(piece, &filter), None);
        }
        assert_eq!(filter.whole(stream.text()), "Here: [redacted private key]");
    }

    #[test]
    fn the_end_of_an_error_output_begins_with_a_whole_line() {
        let filter = Filter(Redactor::new(None));
        let text =
            b"456789abcdefghijABCDEFGHIJ\nMIIB made up\n-----END PRIVATE KEY-----\nIt broke.\n";
        assert_eq!(filter.errors(text, true), "It broke.\n");
        assert_eq!(filter.errors(b"no line", true), "");
        let whole = b"\x1b[31mBad key ghp_0123456789abcdefghijABCDEFGHIJ\n";
        let shown = filter.errors(whole, false);
        assert!(
            shown.ends_with("Bad key [redacted]\n") && !shown.contains('\u{1b}'),
            "{shown}"
        );
    }

    #[test]
    fn a_text_without_an_end_is_cut() {
        let filter = Filter(Redactor::new(None));
        let mut stream = Stream::default();
        for _ in 0..3 {
            stream.push(&"é ".repeat(LIMIT / 4), &filter);
        }
        assert!(stream.text().len() <= LIMIT);
        let whole = filter.whole(&"é".repeat(LIMIT));
        assert!(whole.ends_with(CUT) && whole.len() <= LIMIT + CUT.len());
    }
}
