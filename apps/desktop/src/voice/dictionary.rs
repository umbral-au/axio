//! The words that dictation writes the user's way.
use super::*;
use crate::drafts::dictionary;
use dictation::text::Entry as Word;

impl Picker {
    pub(super) fn dictionary(words: &[Word]) -> Self {
        let mut picker = Self {
            dictionary: Some(words.to_vec()),
            ..Self::default()
        };
        picker.search("");
        picker
    }

    pub(super) fn search_dictionary(&mut self, words: &[Word], query: &str) {
        let query = query.trim();
        if self.query.as_deref() == Some(query) {
            return;
        }
        self.query = Some(query.to_owned());
        self.entries.clear();
        let typed = dictionary::typed(query);
        if let Some(word) = typed.as_ref().filter(|w| !words.contains(w)) {
            let shown = dictionary::shown(word);
            let known = words.iter().any(|w| dictionary::same_phrase(w, word));
            self.entries.push(Entry::new(
                if known {
                    format!("Change to {shown}")
                } else {
                    format!("Add {shown}")
                },
                "",
                Command::Voice(voice::Command::AddWord(word.clone())),
            ));
        }
        let search = query.to_lowercase();
        for word in words {
            let shown = dictionary::shown(word);
            if typed.as_ref() == Some(word) {
                self.entries.push(Entry::new(
                    format!("Remove {shown}"),
                    "",
                    Command::Voice(voice::Command::RemoveWord(word.clone())),
                ));
            } else if shown.to_lowercase().contains(&search) {
                self.entries.push(Entry::new(
                    shown,
                    "Edit",
                    Command::Voice(voice::Command::EditWord(word.clone())),
                ));
            }
        }
        self.selected = 0;
        self.total = self.entries.len();
        self.entries.truncate(ROW_LIMIT);
        self.matches = (0..self.entries.len()).collect();
    }
}

impl Axio {
    pub fn load_words(&mut self) {
        match crate::drafts::data_dir().and_then(|data| dictionary::load(&data)) {
            Ok(words) => self.writing.words = words,
            Err(_) => {
                self.fail("Could not read your dictation words. Dictation works without them.")
            }
        }
    }

    pub fn words_hint(&self) -> String {
        match self.writing.words.len() {
            0 => "None".into(),
            1 => "1 word".into(),
            n => format!("{n} words"),
        }
    }

    // Editing starts from the text of the word, so removing one takes two steps.
    pub fn edit_word(&mut self, word: &Word, cx: &mut Context<Self>) {
        self.set_word_field(&dictionary::shown(word), cx);
    }

    pub fn change_word(&mut self, word: &Word, add: bool, cx: &mut Context<Self>) {
        if self.picker.as_ref().is_none_or(|p| p.dictionary.is_none()) {
            return;
        }
        let words = &self.writing.words;
        let listed = words.iter().any(|w| dictionary::same_phrase(w, word));
        if add && !listed && words.len() >= dictionary::LIMIT {
            self.fail("The list is full. Remove a word first.");
            return;
        }
        let change = if add {
            dictionary::add
        } else {
            dictionary::remove
        };
        match crate::drafts::data_dir().and_then(|data| change(&data, word)) {
            Ok(words) => {
                self.writing.words = words;
                self.tell(format!(
                    "{} {}.",
                    if add { "Added" } else { "Removed" },
                    dictionary::shown(word)
                ));
                if let Some(picker) = &mut self.picker {
                    picker.dictionary = Some(self.writing.words.clone());
                    picker.query = None;
                }
                self.set_word_field("", cx);
            }
            Err(_) => self.fail("Could not save your dictation words. Check the data folder."),
        }
    }

    fn set_word_field(&mut self, text: &str, cx: &mut Context<Self>) {
        self.field.set(
            text,
            (31, "Dictation words"),
            text.encode_utf16().count(),
            "",
            cx,
        );
        self.field.focus_text();
        if let Some(picker) = &mut self.picker {
            picker.search(text);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(picker: &Picker) -> Vec<&str> {
        picker.entries.iter().map(|e| e.label.as_str()).collect()
    }

    #[test]
    fn a_word_is_added_edited_and_removed_from_one_field() {
        let words = ["Reef", "sea breeze = Seabreeze"].map(|w| dictionary::typed(w).unwrap());
        let mut list = Picker::dictionary(&words);
        assert_eq!(rows(&list), ["Reef", "sea breeze = Seabreeze"]);
        assert!(matches!(
            list.choice(),
            Some(Command::Voice(voice::Command::EditWord(_)))
        ));
        list.search("bree");
        assert_eq!(rows(&list), ["Add bree", "sea breeze = Seabreeze"]);
        assert!(matches!(
            list.choice(),
            Some(Command::Voice(voice::Command::AddWord(_)))
        ));
        list.search("sea breeze = Seabreeze");
        assert_eq!(rows(&list), ["Remove sea breeze = Seabreeze"]);
        assert!(matches!(
            list.choice(),
            Some(Command::Voice(voice::Command::RemoveWord(_)))
        ));
        list.search("sea breeze = Sea Breeze");
        assert_eq!(rows(&list), ["Change to sea breeze = Sea Breeze"]);
        list.search("tide = ");
        assert!(rows(&list).is_empty());
    }

    #[test]
    fn a_long_list_shows_its_size_and_not_every_row() {
        let words: Vec<_> = (0..200)
            .map(|n| dictionary::typed(&format!("reef {n}")).unwrap())
            .collect();
        let list = Picker::dictionary(&words);
        assert_eq!((list.total, list.matches.len()), (200, ROW_LIMIT));
    }
}
