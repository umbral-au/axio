//! How dictated words are written. The rules are in the `dictation` crate.
//! This module keeps the choices and the user's own words.
pub use dictation::text::Spelling;
#[cfg(feature = "voice-demo")]
pub use dictation::text::Style;
#[cfg(feature = "voice-demo")]
use dictation::text::{Entry, Place, Rules};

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

#[cfg(feature = "voice-demo")]
#[derive(Default)]
pub struct Writing {
    pub style: Style,
    pub spelling: Spelling,
    pub words: Vec<Entry>,
}

#[cfg(feature = "voice-demo")]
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

#[cfg(all(test, feature = "voice-demo"))]
mod tests {
    use super::*;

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
