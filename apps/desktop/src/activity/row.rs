#[cfg(test)]
use crate::agent;
use crate::project;
use crate::state::{self, State};

/// What a row of Activity or Commands says about its chat.
pub(crate) struct Row {
    pub(crate) state: Option<State>,
    pub(crate) detail: String,
    pub(crate) heard: String,
}

// The state is the one that the chat's row in the sidebar shows. What else is
// true comes with the detail.
pub(crate) fn activity(chat: &project::Chat) -> Row {
    let mut states = state::all(chat);
    let turn = chat.agent.activity();
    let mut heard = state::spoken(&states);
    if chat.unread {
        heard.push_str(" · unread");
    }
    if !turn.is_empty() {
        heard.push_str(" · ");
        heard.push_str(&turn);
    }
    states.retain(|state| state.shows());
    let mut detail: Vec<_> = states.iter().skip(1).map(|state| state.word()).collect();
    detail.extend((!turn.is_empty()).then_some(turn));
    Row {
        state: state::shown(&states),
        detail: detail.join(" · "),
        heard,
    }
}

#[cfg(test)]
#[test]
fn a_chat_has_the_same_state_in_activity_as_in_the_sidebar() {
    for (status, unread, draft, detail, heard) in [
        ("Complete", true, false, "0:00", " · done · unread · 0:00"),
        ("Complete", false, false, "0:00", " · done · 0:00"),
        (
            "Incomplete reply",
            true,
            true,
            "Draft · Incomplete reply · 0:00",
            " · failed · draft · unread · Incomplete reply · 0:00",
        ),
        (
            "Tool refused",
            false,
            true,
            "Blocked · 0:00",
            " · draft · blocked · 0:00",
        ),
        (
            "From another version of Axio",
            false,
            false,
            "From another version of Axio · 0:00",
            " · can’t tell · From another version of Axio · 0:00",
        ),
    ] {
        let mut answer = agent::Answer::default();
        answer.status = status;
        let mut chat = project::Chat {
            data: crate::chats::ChatData {
                unread,
                ..Default::default()
            },
            ..Default::default()
        };
        chat.agent.history.push(answer);
        if draft {
            chat.note = "private words".into();
        }
        let row = activity(&chat);
        assert_eq!(row.state, state::shown(&state::all(&chat)));
        assert_eq!((row.detail.as_str(), row.heard.as_str()), (detail, heard));
    }
    let new = activity(&project::Chat::default());
    assert!(new.state.is_none() && new.detail.is_empty() && new.heard.is_empty());
}
