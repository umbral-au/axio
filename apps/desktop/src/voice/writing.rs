//! How dictated words are written. The rules are in the `dictation` crate.
//! This module keeps the choices and the user's own words.
use dictation::text::{Entry, Place, Rules};
pub use dictation::text::{Spelling, Style};

pub const SPELLINGS: [(Spelling, &str); 3] = [
    (Spelling::Australian, "Australian"),
    (Spelling::British, "British"),
    (Spelling::American, "American"),
];

pub fn spelling_name(spelling: Spelling) -> &'static str {
    SPELLINGS
        .iter()
        .find(|(s, _)| *s == spelling)
        .map_or("", |(_, name)| name)
}

#[derive(Default)]
pub struct Writing {
    pub style: Style,
    pub spelling: Spelling,
    pub words: Vec<Entry>,
}

impl Writing {
    /// Fits what was heard into `text`, replacing `at`.
    pub fn write(&self, heard: &str, text: &str, at: std::ops::Range<usize>) -> String {
        let place = Place {
            before: text.get(..at.start).unwrap_or_default(),
            after: text.get(at.end..).unwrap_or_default(),
        };
        let rules = Rules {
            style: self.style,
            spelling: self.spelling,
            words: &self.words,
        };
        dictation::text::write(heard, place, &rules)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dictated_line_breaks_stay_text() {
        let writing = Writing::default();
        for heard in ["Shells\nand sand", "Shells\r\nand sand"] {
            let written = writing.write(heard, "", 0..0);
            assert_eq!(written.lines().count(), 2, "{written:?}");
            assert!(!written.contains('\r'), "{written:?}");
        }
        let spoken = writing.write("shells new line sand", "", 0..0);
        assert_eq!(spoken.lines().count(), 2, "{spoken:?}");
    }

    #[test]
    fn words_fit_the_selection_they_replace() {
        let writing = Writing {
            words: vec![Entry {
                heard: "sea breeze".into(),
                written: "Seabreeze".into(),
            }],
            ..Writing::default()
        };
        let draft = "Fix the old color. Then stop.";
        assert_eq!(
            writing.write("The sea breeze gray.", draft, 4..17),
            "the Seabreeze grey"
        );
        assert_eq!(writing.write("Run it.", draft, 29..29), " Run it.");
        // A range that no longer fits can only cost the spacing.
        assert_eq!(writing.write("run it", "é", 1..9), "Run it.");
    }
}
