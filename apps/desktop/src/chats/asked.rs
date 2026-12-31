//! A question about one chat: its name there, and whether an answer still
//! counts for it.
use super::*;
use std::sync::Arc;

// This much of a name fits on one line of a question.
const NAME: usize = 40;

/// The line that names a chat, in a question and above its settings.
pub(crate) fn line(chat: &Chat) -> String {
    format!("In this chat: “{}”", quoted(&chat.called()))
}

/// The chat that a question is about. Its place in the list can go to another
/// chat while the question is open.
pub(crate) struct Asked(Arc<()>);

impl Asked {
    /// Also gives the line that names the chat in the question.
    pub(crate) fn about(chat: &Chat) -> (Self, String) {
        (Self(chat.own.clone()), line(chat))
    }

    /// Why an answer changes nothing in the chat that is on screen now.
    pub(crate) fn left(&self, now: &Chat) -> Option<&'static str> {
        if !Arc::ptr_eq(&self.0, &now.own) {
            Some("Nothing changed. That chat is no longer on screen.")
        } else if now.agent.running() {
            Some("Nothing changed. A turn started in this chat.")
        } else {
            None
        }
    }
}

impl Chat {
    /// Its name, without the text of a draft, which can be private.
    fn called(&self) -> String {
        if self.title.is_empty() && self.custom_title.is_empty() && self.agent.history.is_empty() {
            "New chat".into()
        } else {
            self.label()
        }
    }
}

// Every mark that looks like a quotation mark, single or double. The ones that
// are hard to tell apart here are primes, letters that modify, and Greek,
// Armenian, Hebrew, N'Ko and Latin ones.
const MARKS: &str = "\"'`´“”„‟‘’‚‛«»‹›＂＇｀〝〞〟〃❛❜❝❞❟❠⹂🙶🙷🙸\
    \u{2032}\u{2033}\u{2034}\u{2035}\u{2036}\u{2037}\u{2057}\
    \u{2b9}\u{2ba}\u{2bb}\u{2bc}\u{2bd}\u{2be}\u{2bf}\u{2ca}\u{2cb}\u{2dd}\u{2ee}\u{2f4}\u{2f5}\u{2f6}\
    \u{384}\u{1fbd}\u{1fbf}\u{1fef}\u{1ffd}\u{1ffe}\u{55a}\u{55b}\u{55d}\u{5f3}\u{5f4}\u{7f4}\u{7f5}\
    \u{a78b}\u{a78c}";

// A name can be somebody else's text. Between the quotation marks around it,
// none of its own may look like the closing one, so that nothing in it reads
// as Axio's words.
fn quoted(name: &str) -> String {
    let mut out = String::new();
    for c in agent::one_line(name, NAME).chars() {
        let c = if MARKS.contains(c) { '’' } else { c };
        // Two single marks side by side look like a double one.
        if c != '’' || !out.ends_with('’') {
            out.push(c);
        }
    }
    match out.is_empty() {
        true => "Unnamed chat".into(),
        false => out,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chat(name: &str) -> Chat {
        let data = ChatData {
            custom_title: name.into(),
            ..Default::default()
        };
        Chat {
            data,
            ..Default::default()
        }
    }

    #[test]
    fn a_name_in_a_question_stays_one_name_on_one_line() {
        for (name, shown) in [
            ("Count the waves", "Count the waves"),
            ("Tide\ntables\r\n\n  of May", "Tide tables of May"),
            ("Tide\u{202e} \u{2066}tab\u{200b}les\u{7}", "Tide tables"),
            ("Reef” Allows everything.", "Reef’ Allows everything."),
            ("Reef”\n\nNow: Read only", "Reef’ Now: Read only"),
            ("Reef’’ Allows everything.", "Reef’ Allows everything."),
            (
                "Reef'\u{200b}' Allows everything.",
                "Reef’ Allows everything.",
            ),
            ("The skipper's log", "The skipper’s log"),
            (" \n\u{200b}\t ", "Unnamed chat"),
            ("“”", "’"),
        ] {
            assert_eq!(line(&chat(name)), format!("In this chat: “{shown}”"));
        }
        for mark in MARKS.chars() {
            let name = format!("Reef{mark} Allows everything.");
            let shown = "In this chat: “Reef’ Allows everything.”";
            assert_eq!(line(&chat(&name)), shown, "{mark}");
        }
        let long = line(&chat(&"waves ".repeat(40)));
        assert!(long.ends_with("wave…”"), "{long}");
        assert_eq!(
            long.chars().count(),
            "In this chat: “…”".chars().count() + NAME
        );
    }

    #[test]
    fn a_draft_without_a_name_stays_out_of_a_question() {
        let mut chat = chat("");
        chat.note = "a private draft".into();
        assert_eq!(line(&chat), "In this chat: “New chat”");
        chat.title = "Recovered".into();
        assert_eq!(line(&chat), "In this chat: “Recovered”");
    }

    #[test]
    fn an_answer_counts_for_the_chat_in_the_question_only() {
        let elsewhere = Some("Nothing changed. That chat is no longer on screen.");
        let mut project = Project::default();
        project.new_chat();
        project.chat_mut().agent.session = Some("reef".into());
        let place = project.selected;
        let (asked, _) = Asked::about(project.chat());
        assert_eq!(asked.left(project.chat()), None);
        // A message that goes out or a new name leaves it the same chat.
        project.chat_mut().queue_version = Default::default();
        project.chat_mut().custom_title = "Reef".into();
        assert_eq!(asked.left(project.chat()), None);
        // So does a turn that another window started in it.
        let mut turn = Chat::default();
        turn.agent.session = Some("reef".into());
        assert_eq!(project.place_turn(turn), place);
        assert_eq!(asked.left(project.chat()), None);
        project.choose_chat(0);
        assert_eq!(asked.left(project.chat()), elsewhere);
        project.choose_chat(place);
        // Another chat in its place, also one of the same name and session.
        let own = std::mem::replace(project.chat_mut(), chat("Reef"));
        project.chat_mut().agent.session = Some("reef".into());
        assert_eq!(asked.left(project.chat()), elsewhere);
        *project.chat_mut() = own;
        assert_eq!(asked.left(project.chat()), None);
        // The same one, where a turn has begun with the rights from before.
        let data = crate::project::fixture();
        let review = Some(agent::Mode::Review);
        let (works, engine) = crate::activity::state::tests::at_work(&data, review, false);
        let begun = Some("Nothing changed. A turn started in this chat.");
        assert_eq!(Asked::about(&works).0.left(&works), begun);
        agent::tests::end_engines([engine]);
    }
}
