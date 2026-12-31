//! Which turn stands above and which below, matched by the folder of each.
use super::*;
use crate::agent::tests::{left_behind, left_by_other, whole as turn, whole_turn};
use crate::agent::{Answer, HISTORY_LIMIT, Mode};
use crate::project::{Project, fixture};
use crate::saved::{Cursor, Hit};
use std::time::{Duration, Instant};

const OURS: &str = "0193f1c2a7b4-9f3c5d7e1a2b4c6d";
const THEIRS: &str = "0193f1c2a7c9-02b4d6f8a0c1e3f5";

fn ask(text: &str) -> Part {
    Part::Question(text.into())
}

fn say(text: &str) -> Part {
    Part::Reply(text.into())
}

/// The whole of a saved chat, or one of several pages of it. Each part comes
/// with the turn it is from.
fn page(at: (usize, usize), parts: Vec<(Option<&str>, Part)>) -> Transcript {
    let (turns, parts) = parts
        .into_iter()
        .map(|(turn, part)| (turn.map(str::to_owned), part))
        .unzip();
    let cursor = Cursor {
        page: at.0,
        pages: at.1,
        snapshot: "s".into(),
    };
    Transcript {
        turns,
        ..Transcript::unnamed(parts, cursor)
    }
}

/// A chat whose turns all came back from their folders.
fn chat(turns: Vec<Answer>) -> Chat {
    let mut chat = Chat::default();
    chat.agent.session = Some("bay".into());
    chat.agent.history = turns;
    chat
}

/// What stands above the turns of this window.
fn above(chat: &Chat) -> Vec<&Part> {
    chat.saved_parts().map(|(_, part)| part).collect()
}

/// The conversation as a person sees it.
fn shown(chat: &Chat) -> String {
    let blocks = crate::transcript::blocks(chat, true);
    let lines: Vec<_> = blocks.iter().map(|block| block.text()).collect();
    lines.join("\n")
}

/// A chat with one turn that came back from its folder with `events`, below a
/// saved page that has this turn and one before it.
fn came_back(own: bool, events: &[serde_json::Value]) -> Chat {
    let data = fixture();
    let (dir, engine) = if own {
        left_behind(&data, Some(Mode::Review), None, events)
    } else {
        left_by_other(&data, Mode::Review, None, events)
    };
    engine.unlock().unwrap();
    let mut chat = Chat::default();
    chat.agent.attach(&dir).unwrap();
    let end = Instant::now() + Duration::from_secs(10);
    while chat.agent.running() {
        chat.agent.catch_up(end);
        assert!(Instant::now() < end, "it did not end");
    }
    assert!(!dir.exists(), "it was read to its end");
    let run = dir.file_name().unwrap().to_str().unwrap();
    chat.put_page(page(
        (1, 1),
        vec![
            (None, ask("check the tide")),
            (None, say("High.")),
            (Some(run), ask("check the tide")),
            (Some(run), say("Low.")),
        ],
    ));
    chat
}

#[test]
fn a_turn_that_came_back_stands_once_with_all_before_it() {
    for own in [true, false] {
        let chat = came_back(own, &whole_turn("bay", "Low."));
        assert_eq!(above(&chat), [&ask("check the tide"), &say("High.")]);
        let shown = shown(&chat);
        assert_eq!(shown.matches("check the tide").count(), 2, "{shown}");
        assert_eq!(shown.matches("High.").count(), 1, "{shown}");
        assert_eq!(shown.matches("Low.").count(), 1, "{shown}");
    }
}

#[test]
fn a_reply_that_the_record_lacks_is_read_in_the_saved_chat() {
    for own in [true, false] {
        let mut events = whole_turn("bay", "Low.");
        events.drain(1..3);
        let chat = came_back(own, &events);
        assert_eq!(above(&chat).len(), 4);
        let shown = shown(&chat);
        assert_eq!(shown.matches("Low.").count(), 1, "{shown}");
    }
}

#[test]
fn a_turn_that_miscounts_itself_stands_twice_and_nothing_else_changes() {
    use serde_json::{Value, json};
    let whole = whole_turn("bay", "Low.");
    let wrong = [
        Value::Null,
        json!(-1),
        json!(1.5),
        json!("1"),
        json!(true),
        json!([1]),
        json!(1e30),
        json!(u64::MAX),
        json!(u64::MAX - 1),
        // One item and no message to the agent are there.
        json!(2),
    ];
    for own in [true, false] {
        let right = came_back(own, &whole);
        for name in ["items", "steers"] {
            // A turn of Axio's own has nothing to count there.
            if own && name == "steers" {
                continue;
            }
            let few = (name == "items").then(|| json!(0));
            let mut all: Vec<_> = wrong.iter().cloned().chain(few).map(Some).collect();
            all.push(None);
            for number in all {
                let mut events = whole.clone();
                let result = events.last_mut().unwrap().as_object_mut().unwrap();
                match &number {
                    Some(number) => result.insert(name.into(), number.clone()),
                    None => result.remove(name),
                };
                let chat = came_back(own, &events);
                let turn = chat.agent.history.last().unwrap();
                assert_eq!(turn.status, "Complete", "{own} {name} {number:?}");
                assert_eq!(turn.cause, right.agent.history[0].cause);
                assert_eq!(turn.text, "Low.");
                assert_eq!(above(&chat).len(), 4, "{own} {name} {number:?}");
                assert_eq!(shown(&chat).matches("Low.").count(), 2);
            }
        }
    }
}

#[test]
fn the_same_question_from_another_window_stays_with_its_own_reply() {
    for own in [true, false] {
        let mut chat = chat(vec![turn(own, OURS, "go on")]);
        chat.put_page(page(
            (1, 1),
            vec![
                (Some(OURS), ask("go on")),
                (Some(OURS), say("Reply of ours.")),
                (Some(THEIRS), ask("go on")),
                (Some(THEIRS), say("Another reply.")),
            ],
        ));
        assert_eq!(above(&chat), [&ask("go on"), &say("Another reply.")]);
        let shown = shown(&chat);
        assert_eq!(shown.matches("Another reply.").count(), 1, "{shown}");
        assert_eq!(shown.matches("Reply of ours.").count(), 0, "{shown}");
        assert_eq!(shown.matches(&format!("Reply of {OURS}.")).count(), 1);
    }
}

#[test]
fn a_stopped_turn_does_not_hide_a_later_one_that_finished() {
    for own in [true, false] {
        let mut stopped = turn(own, OURS, "go on");
        stopped.status = "Stopped";
        let mut chat = chat(vec![stopped]);
        chat.put_page(page(
            (1, 1),
            vec![
                (Some(OURS), ask("go on")),
                (Some(OURS), say("Half")),
                (Some(OURS), Part::Interrupted),
                (Some(THEIRS), ask("go on")),
                (Some(THEIRS), say("All of it.")),
            ],
        ));
        assert_eq!(above(&chat), [&ask("go on"), &say("All of it.")]);
        // Only one of the two was stopped.
        assert!(!shown(&chat).contains("Stopped before finishing"));
    }
}

#[test]
fn a_message_that_spans_pages_stays_unless_it_is_shown_below() {
    let long = |question, continued| Part::Fragment {
        question,
        text: "tide ".into(),
        continued,
        continues: !continued,
    };
    for own in [true, false] {
        let mut chat = chat(vec![turn(own, OURS, "go on")]);
        // The long question of another window begins on the page before.
        chat.put_page(page(
            (2, 2),
            vec![
                (Some(THEIRS), long(true, true)),
                (Some(THEIRS), say("Theirs.")),
                (Some(OURS), ask("go on")),
                (Some(OURS), say("Ours.")),
            ],
        ));
        assert_eq!(above(&chat), [&long(true, true), &say("Theirs.")]);
        // The reply of our turn does, and each of its pages leaves it out.
        chat.put_page(page(
            (1, 2),
            vec![
                (Some(THEIRS), say("Theirs.")),
                (Some(OURS), ask("go on")),
                (Some(OURS), long(false, false)),
            ],
        ));
        assert_eq!(above(&chat), [&say("Theirs.")]);
        chat.put_page(page((2, 2), vec![(Some(OURS), long(false, true))]));
        assert_eq!(above(&chat), [] as [&Part; 0]);
    }
}

#[test]
fn a_turn_with_pictures_stands_once() {
    for own in [true, false] {
        let mut chat = chat(vec![turn(own, OURS, "look")]);
        chat.put_page(page(
            (1, 1),
            vec![
                (Some(OURS), ask("look\n\n(With 1 picture: 640 × 9)")),
                (Some(OURS), say("A shore.")),
            ],
        ));
        assert_eq!(above(&chat), [] as [&Part; 0]);
        assert_eq!(shown(&chat).matches("look").count(), 1);
    }
}

#[test]
fn a_turn_that_never_left_hides_nothing() {
    for own in [true, false] {
        // It ended before the chat had its question.
        let mut chat = chat(vec![turn(own, OURS, "go on")]);
        let saved = || {
            vec![
                (Some(THEIRS), ask("go on")),
                (Some(THEIRS), say("From before.")),
            ]
        };
        chat.put_page(page((1, 1), saved()));
        assert_eq!(above(&chat), [&ask("go on"), &say("From before.")]);
        assert_eq!(shown(&chat).matches("go on").count(), 2);
    }
}

#[test]
fn a_message_that_was_sent_again_is_another_turn() {
    for own in [true, false] {
        let saved = || {
            vec![
                (Some(OURS), ask("go on")),
                (Some(THEIRS), ask("go on")),
                (Some(THEIRS), say("At last.")),
            ]
        };
        // Only the second try came back, then both.
        let mut one = chat(vec![turn(own, THEIRS, "go on")]);
        one.put_page(page((1, 1), saved()));
        assert_eq!(above(&one), [&ask("go on")]);
        let both = [OURS, THEIRS].map(|run| turn(own, run, "go on"));
        let mut both = chat(both.into());
        both.put_page(page((1, 1), saved()));
        assert_eq!(above(&both), [] as [&Part; 0]);
        for chat in [&one, &both] {
            assert_eq!(shown(chat).matches("go on").count(), 2);
        }
    }
}

#[test]
fn a_part_without_a_name_stays_whatever_it_says() {
    for own in [true, false] {
        // The last question has the words of our turn, but it could be from
        // a terminal, and nothing says that it isn't.
        let mut chat = chat(vec![turn(own, OURS, "go on")]);
        chat.put_page(page(
            (1, 1),
            vec![
                (None, ask("go on")),
                (None, say("From before.")),
                (Some(OURS), ask("go on")),
                (Some(OURS), say("Ours.")),
                (None, ask("go on")),
                (None, say("From a terminal.")),
            ],
        ));
        assert_eq!(
            above(&chat),
            [
                &ask("go on"),
                &say("From before."),
                &ask("go on"),
                &say("From a terminal."),
            ]
        );
        // The turn has a name, and the page doesn't have it.
        chat.put_page(page((1, 1), vec![(None, ask("go on")), (None, say("A"))]));
        assert_eq!(above(&chat), [&ask("go on"), &say("A")]);
    }
}

#[test]
fn a_page_without_names_leaves_nothing_out() {
    // An earlier version wrote it. Its last question has the words of our
    // turn, but another window asked it.
    let saved = || {
        vec![
            (None, ask("go on")),
            (None, say("Reply of ours.")),
            (None, ask("go on")),
            (None, say("Another reply.")),
        ]
    };
    for own in [true, false] {
        for turns in [Vec::new(), vec![None; 4]] {
            let mut chat = chat(vec![turn(own, OURS, "go on")]);
            chat.put_page(Transcript {
                turns,
                ..page((1, 1), saved())
            });
            assert_eq!(above(&chat).len(), 4, "own: {own}");
            assert_eq!(shown(&chat).matches("Another reply.").count(), 1);
        }
    }
}

#[test]
fn nothing_stands_over_a_page_that_shows_nothing() {
    let title = "Earlier in this chat";
    let mut chat = chat(vec![turn(true, OURS, "go on")]);
    let ours = || vec![(Some(OURS), ask("go on")), (Some(OURS), say("Ours."))];
    chat.put_page(page((1, 1), ours()));
    assert!(shown(&chat).starts_with("go on"), "{}", shown(&chat));
    // The way to the other pages stays.
    chat.put_page(page((2, 2), ours()));
    assert!(shown(&chat).contains("Show earlier messages"));
    let mut all = ours();
    all.insert(0, (None, say("High.")));
    chat.put_page(page((1, 1), all));
    assert!(shown(&chat).starts_with(title));
}

#[test]
fn a_long_turn_below_takes_no_room_on_the_page() {
    let mut chat = chat(vec![turn(false, OURS, "go on")]);
    let wave = |n: usize| (None, say(&format!("Wave {n}.")));
    let ours = |_| (Some(OURS), say("Ours."));
    chat.put_page(page(
        (1, 1),
        (0..210).map(wave).chain((0..250).map(ours)).collect(),
    ));
    let text = shown(&chat);
    // The button counts what it brings, and the rest shows.
    assert!(text.contains("Show earlier messages"));
    assert!(!text.contains("Wave 9.") && text.contains("Wave 10."));
    assert_eq!(chat.saved_start(), 10);
    assert!(chat.earlier(10));
    assert!(shown(&chat).contains("Wave 0."));
    assert_eq!(chat.saved_start(), 0);
}

#[test]
fn a_name_that_two_turns_here_have_hides_nothing() {
    for own in [true, false] {
        let mut chat = chat(vec![turn(own, OURS, "go on"), turn(own, OURS, "go on")]);
        let saved = vec![(Some(OURS), ask("go on")), (Some(OURS), say("One."))];
        chat.put_page(page((1, 1), saved));
        assert_eq!(above(&chat), [&ask("go on"), &say("One.")]);
    }
}

#[test]
fn a_turn_stays_on_the_page_until_it_stands_whole_below_and_after_it_left() {
    let data = fixture();
    let mut chat = chat(vec![turn(false, OURS, "go on")]);
    chat.put_page(page(
        (1, 1),
        vec![(Some(OURS), ask("go on")), (Some(OURS), say("Ours."))],
    ));
    assert_eq!(above(&chat), [] as [&Part; 0]);
    // A window keeps so many turns, and then the first one leaves it.
    let more = (1..HISTORY_LIMIT).map(|n| turn(false, &format!("later-{n}"), "more"));
    chat.agent.history.extend(more);
    assert_eq!(above(&chat), [] as [&Part; 0]);
    let (dir, engine) = left_by_other(&data, Mode::Review, Some("bay"), &[]);
    chat.agent.attach(&dir).unwrap();
    assert_eq!(chat.agent.history.len(), HISTORY_LIMIT);
    assert_eq!(above(&chat), [&ask("go on"), &say("Ours.")]);
    // The new one has yet to say anything, so its copy would stay as well.
    let run = dir.file_name().unwrap().to_str().unwrap().to_owned();
    assert_eq!(chat.agent.history.last().unwrap().run, run);
    let saved = vec![(Some(&*run), ask("check the tide"))];
    chat.put_page(page((1, 1), saved));
    assert_eq!(above(&chat), [&ask("check the tide")]);
    drop(engine);
}

#[test]
fn a_turn_that_joins_an_open_chat_leaves_its_page() {
    let row = crate::saved::Saved {
        id: "bay".into(),
        key: crate::drafts::fingerprint(b"bay"),
        title: String::new(),
        turns: 2,
        state: "ready",
        modified: String::new(),
        agent: Some(crate::agents::Other {
            id: "harbour-1".into(),
            name: "Harbour".into(),
        }),
    };
    let mut p = Project::default();
    let at = p.restore(row, Vec::new());
    p.work.chats[at].put_page(page(
        (1, 1),
        vec![
            (Some(THEIRS), ask("go on")),
            (Some(THEIRS), say("Theirs.")),
            (Some(OURS), ask("go on")),
            (Some(OURS), say("Ours.")),
        ],
    ));
    assert_eq!(above(&p.work.chats[at]).len(), 4);
    let back = chat(vec![turn(false, OURS, "go on")]);
    assert_eq!(p.place_turn(back), at);
    let chat = &p.work.chats[at];
    assert_eq!(above(chat), [&ask("go on"), &say("Theirs.")]);
    assert_eq!(shown(chat).matches("go on").count(), 2);
}

#[test]
fn a_search_finds_each_message_where_it_stands() {
    let mut chat = chat(vec![turn(false, OURS, "low tide")]);
    chat.put_page(page(
        (1, 1),
        vec![
            (Some(THEIRS), say("tide, tide")),
            (Some(OURS), ask("low tide")),
            (Some(OURS), say("The tide is low.")),
            (None, ask("which tide?")),
        ],
    ));
    let hit = |part, start| Hit {
        part,
        start,
        end: start + 4,
        continues: false,
    };
    // Find counts what is on screen: two, then this one, then our turn's.
    assert_eq!(chat.reveal_message("tide", Some(hit(0, 6))), Ok(2));
    assert_eq!(chat.reveal_message("tide", Some(hit(3, 6))), Ok(3));
    assert_eq!(chat.reveal_message("tide", None), Ok(4));
    // The saved copy that the search names stands below.
    assert_eq!(chat.reveal_message("tide", Some(hit(1, 4))), Ok(4));
    // Each question counts once, in the order of the conversation.
    assert_eq!(chat.prompts(), ["which tide?", "low tide"]);
}
