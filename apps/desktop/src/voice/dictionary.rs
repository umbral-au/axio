//! The words that dictation writes the user's way.
use crate::drafts::dictionary;
use crate::*;
use dictation::text::Entry as Word;
use picker::{Entry, List, ROW_LIMIT, Rows, list::Fill};
use std::borrow::Cow;

/// The list of these words, where they are added, changed and removed.
pub struct Words;

impl List for Words {
    fn title(&self, _: &Axio) -> Cow<'static, str> {
        "Dictation words".into()
    }

    fn value_field(&self) -> bool {
        true
    }

    fn returns(&self) -> Option<&'static str> {
        Some("↵  Apply")
    }

    fn field(&self) -> (i32, &'static str) {
        (31, "Dictation words")
    }

    fn count(&self, _: &Rows, _: &Axio) -> Option<Cow<'static, str>> {
        Some("Type a name, or what is heard = what to write".into())
    }

    fn nothing(&self, _: &Rows, _: &Axio) -> &'static str {
        "Add a name the way you write it, such as Seabreeze. If it is heard as something else, write both: sea breeze = Seabreeze."
    }

    fn fill(&self) -> Option<Fill> {
        Some(|app, _, _| app.search_words(&app.field.text()))
    }

    fn leads_on(&self) -> bool {
        false
    }
}

/// Lists what can be done with the text in the field, then the words that have it.
fn search(rows: &mut Rows, words: &[Word], query: &str) {
    let query = query.trim();
    if rows.query.as_deref() == Some(query) {
        return;
    }
    rows.query = Some(query.to_owned());
    rows.entries.clear();
    let typed = dictionary::typed(query);
    if let Some(word) = typed.as_ref().filter(|w| !words.contains(w)) {
        let shown = dictionary::shown(word);
        let known = words.iter().any(|w| dictionary::same_phrase(w, word));
        rows.entries.push(Entry::new(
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
            rows.entries.push(Entry::new(
                format!("Remove {shown}"),
                "",
                Command::Voice(voice::Command::RemoveWord(word.clone())),
            ));
        } else if shown.to_lowercase().contains(&search) {
            rows.entries.push(Entry::new(
                shown,
                "Edit",
                Command::Voice(voice::Command::EditWord(word.clone())),
            ));
        }
    }
    rows.selected = 0;
    rows.total = rows.entries.len();
    rows.entries.truncate(ROW_LIMIT);
    rows.matches = (0..rows.entries.len()).collect();
}

impl Axio {
    pub fn open_words(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(back) = self.leave_list(window, cx) else {
            return;
        };
        self.show_list(Words, "", back, window, cx);
    }

    fn search_words(&mut self, query: &str) {
        if let Some((_, rows)) = self.picker.as_mut().and_then(|p| p.shown_mut::<Words>()) {
            search(rows, &self.writing.words, query);
        }
    }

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
        if self
            .picker
            .as_ref()
            .is_none_or(|p| p.shown::<Words>().is_none())
        {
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
                    picker.query = None;
                }
                self.set_word_field("", cx);
            }
            Err(_) => self.fail("Could not save your dictation words. Check the data folder."),
        }
    }

    fn set_word_field(&mut self, text: &str, cx: &mut Context<Self>) {
        self.field
            .set(text, Words.field(), text.encode_utf16().count(), "", cx);
        self.field.focus_text();
        self.search_words(text);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(rows: &Rows) -> Vec<&str> {
        rows.entries.iter().map(|e| e.label.as_str()).collect()
    }

    #[test]
    fn a_word_is_added_edited_and_removed_from_one_field() {
        let words = ["Reef", "sea breeze = Seabreeze"].map(|w| dictionary::typed(w).unwrap());
        let mut list = Rows::default();
        search(&mut list, &words, "");
        assert_eq!(labels(&list), ["Reef", "sea breeze = Seabreeze"]);
        assert!(matches!(
            Words.choice(&list),
            Some(Command::Voice(voice::Command::EditWord(_)))
        ));
        search(&mut list, &words, "bree");
        assert_eq!(labels(&list), ["Add bree", "sea breeze = Seabreeze"]);
        assert!(matches!(
            Words.choice(&list),
            Some(Command::Voice(voice::Command::AddWord(_)))
        ));
        search(&mut list, &words, "sea breeze = Seabreeze");
        assert_eq!(labels(&list), ["Remove sea breeze = Seabreeze"]);
        assert!(matches!(
            Words.choice(&list),
            Some(Command::Voice(voice::Command::RemoveWord(_)))
        ));
        search(&mut list, &words, "sea breeze = Sea Breeze");
        assert_eq!(labels(&list), ["Change to sea breeze = Sea Breeze"]);
        search(&mut list, &words, "tide = ");
        assert!(labels(&list).is_empty());
    }

    #[test]
    fn a_long_list_shows_its_size_and_not_every_row() {
        let words: Vec<_> = (0..200)
            .map(|n| dictionary::typed(&format!("reef {n}")).unwrap())
            .collect();
        let mut list = Rows::default();
        search(&mut list, &words, "");
        assert_eq!((list.total, list.matches.len()), (200, ROW_LIMIT));
    }
}
