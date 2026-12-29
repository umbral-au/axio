use super::Written;
use super::tokens::{abbreviation, closes, ends_sentence, is_mark, same_word};

/// The text on both sides of the cursor or selection. Leave it empty when it
/// isn't known.
#[derive(Clone, Copy, Debug, Default)]
pub struct Place<'a> {
    pub before: &'a str,
    pub after: &'a str,
}

const DATES: [&str; 17] = [
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
    "january",
    "february",
    "april",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

impl Place<'_> {
    pub(super) fn starts_sentence(self) -> bool {
        let line = self.before.rsplit('\n').next().unwrap_or_default();
        // A line that has only a list mark so far is a new one too.
        if !line.contains(char::is_alphanumeric) {
            return true;
        }
        let line = line.trim_end_matches(|c: char| c.is_whitespace() || closes(c));
        let word = line.split_whitespace().next_back().unwrap_or_default();
        line.ends_with(|c| ends_sentence(c) || c == ':')
            && !word.strip_suffix('.').is_some_and(abbreviation)
    }

    /// The sentence continues after the cursor.
    pub(super) fn goes_on(self) -> bool {
        let line = self.after.split('\n').next().unwrap_or_default();
        line.trim_start()
            .starts_with(|c: char| c.is_lowercase() || is_mark(c) || matches!(c, ')' | ']' | '}'))
    }

    /// The word has its capital because it is a name, not because it was the
    /// first one: a date, or a word that is also written this way elsewhere.
    pub(super) fn names(self, word: &str, heard: &str) -> bool {
        let word = word.trim_matches(|c: char| !c.is_alphanumeric());
        DATES.iter().any(|date| same_word(word, date))
            || [self.before, heard, self.after]
                .iter()
                .any(|text| inside_sentence(text, word))
    }

    pub(super) fn fit(self, written: Written) -> String {
        let Written {
            mut text,
            joins_before,
            joins_after,
        } = written;
        if text.is_empty() {
            return text;
        }
        if !joins_after
            && text.ends_with(|c: char| !c.is_whitespace())
            && self.after.starts_with(|c: char| {
                c.is_alphanumeric() || matches!(c, '(' | '[' | '{' | '“' | '‘' | '@' | '#' | '$')
            })
        {
            text.push(' ');
        }
        if !joins_before && self.needs_space() && text.starts_with(|c: char| !c.is_whitespace()) {
            text.insert(0, ' ');
        }
        text
    }

    fn needs_space(self) -> bool {
        let mut chars = self.before.chars().rev();
        let Some(last) = chars.next() else {
            return false;
        };
        let after_text = chars.next().is_some_and(|c| !c.is_whitespace());
        match last {
            '(' | '[' | '{' | '/' | '\\' | '@' | '#' | '_' | '$' | '“' | '‘' => false,
            // A straight quote closes after text and opens after a space.
            '"' | '\'' | '`' => after_text,
            // A dash after a space separates. After text it is a hyphen.
            '-' => !after_text,
            _ => !last.is_whitespace(),
        }
    }
}

fn inside_sentence(text: &str, word: &str) -> bool {
    !word.is_empty()
        && text.match_indices(word).any(|(at, _)| {
            let (before, after) = (&text[..at], &text[at + word.len()..]);
            !after.starts_with(char::is_alphanumeric)
                && before.ends_with(' ')
                && before
                    .trim_end_matches(' ')
                    .ends_with(|c: char| c.is_alphanumeric() || c == ',')
        })
}
