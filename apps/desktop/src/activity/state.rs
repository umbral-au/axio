//! What a chat is doing, in the one word, mark and colour that every place
//! shows for it.
use crate::{project::Chat, theme::*, work::queue::Flow};
use gpui::Rgba;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    /// An agent waits for the user's answer.
    NeedsYou,
    /// Axio cannot read the turn or check whether it has ended, so it knows
    /// neither what it does nor how it ended.
    CantTell,
    Running,
    /// The next queued message waits until the folder is free.
    Waiting,
    Draft,
    Queued(usize),
    /// How the last turn ended, and whether the user has seen it.
    Ended {
        word: &'static str,
        seen: bool,
    },
}
use State::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mark {
    Circle,
    Square,
    Ring,
}

impl State {
    /// How the turn of an answer ended, from its `label`.
    fn ended(label: &'static str, seen: bool) -> Self {
        match label {
            "Unknown" => CantTell,
            word => Ended { word, seen },
        }
    }

    pub fn failed(self) -> bool {
        matches!(
            self,
            Ended {
                word: "Failed" | "Errors" | "Blocked",
                ..
            }
        )
    }

    /// Whether an agent is at work, which includes one that asks something.
    pub fn works(self) -> bool {
        matches!(self, NeedsYou | Running)
    }

    // The most urgent first.
    fn order(self) -> u8 {
        match self {
            NeedsYou => 1,
            Ended { seen: false, .. } if self.failed() => 2,
            Ended { seen: false, .. } => 3,
            CantTell => 4,
            Running => 5,
            Waiting => 6,
            Draft | Queued(_) => 7,
            Ended { seen: true, .. } => 8,
        }
    }

    pub fn word(self) -> String {
        match self {
            NeedsYou => "Needs you".into(),
            CantTell => "Can’t tell".into(),
            Running => "Running".into(),
            Waiting => "Waiting".into(),
            Draft => "Draft".into(),
            Queued(count) => format!("{count} queued"),
            Ended { word, .. } => word.into(),
        }
    }

    /// Whether a row shows it. A finished turn that was seen is only spoken.
    pub fn shows(self) -> bool {
        !matches!(
            self,
            Ended {
                word: "Done",
                seen: true
            }
        )
    }

    pub fn color(self) -> Rgba {
        match self {
            NeedsYou => STATUS_WARNING_FG,
            Ended { seen: true, .. } | CantTell => TEXT_MUTED,
            Ended { word: "Failed", .. } => STATUS_DANGER_FG,
            Ended { .. } if self.failed() => STATUS_WARNING_FG,
            Running => STATUS_SUCCESS_FG,
            Ended { .. } | Waiting | Draft | Queued(_) => STATUS_INFO_FG,
        }
    }

    pub fn mark(self) -> Option<(Mark, Rgba)> {
        let mark = match self {
            Draft | Queued(_) | Ended { seen: true, .. } => return None,
            CantTell => return Some((Mark::Ring, STATUS_NEUTRAL_FG)),
            Waiting => Mark::Ring,
            Ended { .. } if self.failed() => Mark::Square,
            NeedsYou | Running | Ended { .. } => Mark::Circle,
        };
        Some((mark, self.color()))
    }
}

/// What the latest turn of an open chat does, or how it ended.
pub fn turn(chat: &Chat) -> Option<State> {
    let agent = &chat.agent;
    if agent.asks().is_some() {
        Some(NeedsYou)
    } else if agent.unreadable() {
        Some(CantTell)
    } else if agent.failing() {
        Some(FAILED)
    } else if agent.running() {
        Some(Running)
    } else {
        let label = agent.history.last().map(crate::agent::Answer::label);
        ending(label, chat.unread)
    }
}

// Something new can also come without an ending that this window knows, such
// as a queued message that could not be sent.
fn ending(label: Option<&'static str>, unread: bool) -> Option<State> {
    label
        .or(unread.then_some("New"))
        .map(|label| State::ended(label, !unread))
}

/// Everything that is true of an open chat, the most urgent first. A row has
/// room for the first, and its spoken name lists them all. Drafts and queued
/// messages are private, so nothing here has any of their text.
pub fn all(chat: &Chat) -> Vec<State> {
    let queued = chat.follow_ups.len();
    let waits =
        queued > 0 && matches!(chat.flow, Flow::Due | Flow::Checking(_)) && !chat.edits_queued();
    sorted([
        turn(chat),
        (waits && !chat.agent.running()).then_some(Waiting),
        chat.has_draft().then_some(Draft),
        (queued > 0).then_some(Queued(queued)),
    ])
}

/// The same for a chat that is not open, as the last window left it.
pub fn left(label: Option<&'static str>, unread: bool, queued: usize) -> Vec<State> {
    sorted([
        ending(label, unread),
        (queued > 0).then_some(Queued(queued)),
    ])
}

fn sorted<const N: usize>(states: [Option<State>; N]) -> Vec<State> {
    let mut states: Vec<_> = states.into_iter().flatten().collect();
    states.sort_by_key(|state| state.order());
    states
}

/// The one that a row has room for.
pub fn shown(states: &[State]) -> Option<State> {
    states.first().copied().filter(|state| state.shows())
}

/// The place of a chat in a list with the most urgent first.
pub fn rank(chat: &Chat) -> u8 {
    all(chat).first().map_or(u8::MAX, |state| state.order())
}

const FAILED: State = Ended {
    word: "Failed",
    seen: false,
};
const NEW: State = Ended {
    word: "New",
    seen: false,
};

/// What a chat counts as in a tally, if it needs a look or is at work. What a
/// list of archived chats holds needs none.
pub fn counts_as(chat: &Chat) -> Option<State> {
    match turn(chat).filter(|_| !chat.archived)? {
        CantTell => (chat.unread || chat.agent.running()).then_some(CantTell),
        Ended { seen: true, .. } => None,
        state if state.failed() => Some(FAILED),
        Ended { .. } => Some(NEW),
        state => Some(state),
    }
}

/// Counts chats, the most urgent first, each with the state it stands for.
pub fn tally<'a>(chats: impl IntoIterator<Item = &'a Chat>) -> Vec<(String, State)> {
    let found: Vec<_> = chats.into_iter().filter_map(counts_as).collect();
    let count = |state| {
        let count = found.iter().filter(|other| **other == state).count();
        let word = match state {
            NeedsYou if count > 1 => "need you".into(),
            _ => state.word().to_lowercase(),
        };
        (count > 0).then(|| (format!("{count} {word}"), state))
    };
    [NeedsYou, FAILED, NEW, CantTell, Running]
        .into_iter()
        .filter_map(count)
        .collect()
}

/// The states as they are read aloud after a chat's name.
pub fn spoken(states: &[State]) -> String {
    let words = states.iter().map(|state| state.word().to_lowercase());
    words.map(|word| format!(" · {word}")).collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{agent, project};

    pub(crate) fn ended(status: &'static str, unread: bool) -> Chat {
        let mut answer = agent::Answer::default();
        answer.status = status;
        let mut chat = Chat {
            data: crate::chats::ChatData {
                unread,
                ..Default::default()
            },
            ..Default::default()
        };
        chat.agent.history.push(answer);
        chat
    }

    // Each engine is at work until the file beside it is unlocked.
    pub(crate) fn at_work(
        data: &std::path::Path,
        mode: Option<agent::Mode>,
        asks: bool,
    ) -> (Chat, std::fs::File) {
        use serde_json::json;
        let mut events = vec![json!({"type":"turn.started","session":"bay","version":1})];
        if asks {
            events.push(json!({"type":"desktop.review","request":1,"tool":"shell","path":"","preview":"make"}));
        }
        let (dir, engine) = agent::tests::left_behind(data, mode, None, &events);
        let mut chat = Chat::default();
        chat.agent.attach(&dir).unwrap();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let read = |chat: &Chat| match mode {
            None => true,
            Some(_) if asks => chat.agent.pending_review().is_some(),
            Some(_) => chat.agent.history[0].status == "Thinking",
        };
        while !read(&chat) {
            assert!(std::time::Instant::now() < end, "the turn was not read");
            chat.agent.pump();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        (chat, engine)
    }

    fn words(states: &[State]) -> Vec<String> {
        states.iter().map(|state| state.word()).collect()
    }

    // The table: which state each turn has, and its place among the others.
    #[test]
    fn every_combination_shows_one_state_in_the_order_of_the_table() {
        let data = project::fixture();
        let review = Some(agent::Mode::Review);
        let (asks, a) = at_work(&data, review, true);
        let (runs, b) = at_work(&data, review, false);
        let (other, c) = at_work(&data, None, false);
        let turns = [
            (Chat::default(), None, 0),
            (asks, Some("Needs you"), 1),
            (ended("Incomplete reply", true), Some("Failed"), 2),
            (ended("Finished with errors", true), Some("Errors"), 2),
            (ended("Tool refused", true), Some("Blocked"), 2),
            (ended("Complete", true), Some("Done"), 3),
            (ended("Stopped", true), Some("Stopped"), 3),
            (other, Some("Can’t tell"), 4),
            (
                ended("From another version of Axio", true),
                Some("Can’t tell"),
                4,
            ),
            (
                ended("From another version of Axio", false),
                Some("Can’t tell"),
                4,
            ),
            (ended("May still be working", true), Some("Can’t tell"), 4),
            (runs, Some("Running"), 5),
            (ended("Incomplete reply", false), Some("Failed"), 8),
            (ended("Tool refused", false), Some("Blocked"), 8),
            (ended("Stopped", false), Some("Stopped"), 8),
            (ended("Complete", false), Some("Done"), 8),
        ];
        let mut seen = Vec::new();
        for (mut chat, word, place) in turns {
            for own in 0..8 {
                let (draft, queued, due) = (own & 1 > 0, own & 2 > 0, own & 4 > 0);
                chat.follow_ups.clear();
                chat.recalled = None;
                chat.note.clear();
                if queued {
                    chat.note = "private words".into();
                    chat.queue().unwrap();
                }
                if draft {
                    chat.note = "private words".into();
                }
                chat.flow = match (due, draft) {
                    (true, true) => Flow::Due,
                    (true, false) => Flow::Checking(Default::default()),
                    _ => Flow::Follows,
                };
                let mut expected = Vec::new();
                expected.extend(word.map(|word| (place, word)));
                if queued && due && !chat.agent.running() {
                    expected.push((6, "Waiting"));
                }
                if draft {
                    expected.push((7, "Draft"));
                }
                if queued {
                    expected.push((7, "1 queued"));
                }
                expected.sort_by_key(|(place, _)| *place);
                let expected: Vec<_> = expected.into_iter().map(|(_, word)| word).collect();
                let states = all(&chat);
                assert_eq!(words(&states), expected);
                assert!(!spoken(&states).contains("private"));
            }
            seen.push(chat);
        }
        agent::tests::end_engines([a, b, c]);
    }

    // Every state with its place, mark and colour. States of one place come
    // from the same turn or are both the user's own words.
    #[test]
    fn each_state_has_its_place_mark_and_colour() {
        let new = |word| Ended { word, seen: false };
        let seen = |word| Ended { word, seen: true };
        let circle = Some(Mark::Circle);
        let square = Some(Mark::Square);
        let ring = Some(Mark::Ring);
        let table = [
            (NeedsYou, 1, circle, STATUS_WARNING_FG),
            (new("Failed"), 2, square, STATUS_DANGER_FG),
            (new("Errors"), 2, square, STATUS_WARNING_FG),
            (new("Blocked"), 2, square, STATUS_WARNING_FG),
            (new("Done"), 3, circle, STATUS_INFO_FG),
            (new("Stopped"), 3, circle, STATUS_INFO_FG),
            (new("Declined"), 3, circle, STATUS_INFO_FG),
            (new("New"), 3, circle, STATUS_INFO_FG),
            (CantTell, 4, ring, TEXT_MUTED),
            (Running, 5, circle, STATUS_SUCCESS_FG),
            (Waiting, 6, ring, STATUS_INFO_FG),
            (Draft, 7, None, STATUS_INFO_FG),
            (Queued(2), 7, None, STATUS_INFO_FG),
            (seen("Failed"), 8, None, TEXT_MUTED),
            (seen("Errors"), 8, None, TEXT_MUTED),
            (seen("Blocked"), 8, None, TEXT_MUTED),
            (seen("Stopped"), 8, None, TEXT_MUTED),
            (seen("Declined"), 8, None, TEXT_MUTED),
            (seen("Done"), 8, None, TEXT_MUTED),
        ];
        for (state, place, mark, color) in table {
            assert_eq!(state.order(), place, "{state:?}");
            assert_eq!(state.color(), color, "{state:?}");
            // Only the ring of a turn that can't be read is lighter than its word.
            let fill = if state == CantTell {
                STATUS_NEUTRAL_FG
            } else {
                color
            };
            assert_eq!(state.mark(), mark.map(|mark| (mark, fill)), "{state:?}");
        }
    }

    #[test]
    fn a_tally_counts_each_chat_once_with_the_most_urgent_first() {
        let data = project::fixture();
        let review = Some(agent::Mode::Review);
        let (asks, a) = at_work(&data, review, true);
        let (also, b) = at_work(&data, review, true);
        let (runs, c) = at_work(&data, review, false);
        let (other, d) = at_work(&data, None, false);
        let mut archived = ended("Complete", true);
        archived.archived = true;
        let mut chats = vec![
            runs,
            other,
            ended("Complete", true),
            ended("Stopped", true),
            ended("Tool refused", true),
            asks,
            also,
            ended("Incomplete reply", false),
            ended("Complete", false),
            Chat::default(),
            archived,
        ];
        assert_eq!(
            tally(&chats),
            [
                ("2 need you".into(), NeedsYou),
                ("1 failed".into(), FAILED),
                ("2 new".into(), NEW),
                ("1 can’t tell".into(), CantTell),
                ("1 running".into(), Running),
            ]
        );
        let asked = chats.remove(5);
        assert_eq!(tally(&chats)[0].0, "1 needs you");
        agent::tests::end_engines([a, b, c, d]);
        drop(asked);
    }

    #[test]
    fn a_failure_keeps_its_mark_until_it_was_seen_and_its_word_after() {
        for (status, word, color) in [
            ("Incomplete reply", "Failed", STATUS_DANGER_FG),
            ("Finished with errors", "Errors", STATUS_WARNING_FG),
            ("Tool refused", "Blocked", STATUS_WARNING_FG),
        ] {
            let mut chat = ended(status, true);
            let new = all(&chat)[0];
            assert_eq!((new.word().as_str(), new.color()), (word, color));
            assert_eq!(new.mark(), Some((Mark::Square, color)));
            assert_eq!(tally([&chat]), [("1 failed".into(), FAILED)]);
            chat.unread = false;
            let seen = all(&chat)[0];
            assert!(seen.shows() && seen.failed());
            assert_eq!((seen.word().as_str(), seen.mark()), (word, None));
            assert_eq!(seen.color(), TEXT_MUTED);
            assert!(tally([&chat]).is_empty());
        }
        let done = all(&ended("Complete", false));
        assert!(!done[0].shows());
        assert_eq!(spoken(&done), " · done");
    }

    #[test]
    fn a_turn_that_cannot_be_read_is_never_running_or_done() {
        let data = project::fixture();
        let (mut chat, engine) = at_work(&data, None, false);
        assert!(chat.agent.running());
        assert_eq!(turn(&chat), Some(CantTell));
        assert_eq!(tally([&chat]), [("1 can’t tell".into(), CantTell)]);
        assert!(!CantTell.works());
        engine.unlock().unwrap();
        while chat.agent.running() {
            chat.agent.pump();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(all(&chat), [CantTell]);
        assert_eq!(CantTell.mark(), Some((Mark::Ring, STATUS_NEUTRAL_FG)));
        assert_eq!(left(Some("Unknown"), true, 0), [CantTell]);
    }

    #[test]
    fn a_chat_from_the_last_window_has_the_same_states() {
        for status in ["Incomplete reply", "Tool refused", "Stopped", "Complete"] {
            for unread in [false, true] {
                let mut chat = ended(status, unread);
                chat.note = "next".into();
                chat.queue().unwrap();
                let label = chat.agent.history[0].label();
                assert_eq!(left(Some(label), unread, 1), all(&chat));
            }
        }
        // Something new that no ending explains still has a mark.
        assert_eq!(words(&left(None, true, 0)), ["New"]);
        assert!(left(None, true, 0)[0].mark().is_some());
        assert!(left(None, false, 0).is_empty());
    }
}
