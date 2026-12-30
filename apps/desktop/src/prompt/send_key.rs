//! What Return does in the message box: send, or make a new line.
use super::*;
use gpui::{Div, prelude::*};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

gpui::actions!(axio, [SendMessage, NewLine]);

/// The key context of a message box in which Return sends.
pub const CONTEXT: &str = "ReturnSends";

/// Whether Return sends, and since when the message box has the keyboard and
/// the draft that it shows.
#[derive(Default)]
pub struct SendKey {
    /// Return makes a new line, and only the other key sends.
    pub new_line: bool,
    since: Rc<Cell<Option<Instant>>>,
    /// The `queue_version` of the chat whose draft was put in the box last.
    shown: RefCell<Arc<()>>,
}

impl SendKey {
    pub fn new(editor: &Editor, window: &mut Window, cx: &mut App) -> Self {
        let send_key = Self::default();
        let came = send_key.since.clone();
        // Also when a question in the window closes, or the window is in front
        // again after a dialog of the system.
        window
            .on_focus_in(&editor.view.focus_handle(cx), cx, move |_, _| {
                came.set(Some(Instant::now()));
            })
            .detach();
        send_key
    }

    /// The draft of a chat goes into the box. One that wasn't there before has
    /// to be on screen for a moment before Return may send it.
    pub fn fill(&self, chat: &Arc<()>, same: bool, empty: bool) {
        let before = self.shown.replace(chat.clone());
        if !empty && !(same && Arc::ptr_eq(&before, chat)) {
            self.since.set(Some(Instant::now()));
        }
    }
}

/// The keys of the message box, as the table of shortcuts has them.
struct Names {
    send: String,
    line: String,
    always: String,
    send_said: String,
    always_said: String,
}

fn names() -> &'static Names {
    static NAMES: OnceLock<Names> = OnceLock::new();
    NAMES.get_or_init(|| Names {
        send: keys::named(&SendMessage),
        line: keys::named(&NewLine),
        always: keys::named(&AskAgent),
        send_said: keys::said(&SendMessage),
        always_said: keys::said(&AskAgent),
    })
}

/// What stands beside Send. An empty box has room for more.
fn beside_send(new_line: bool, empty: bool, roomy: bool) -> Option<String> {
    let Names {
        send, line, always, ..
    } = names();
    match (new_line, empty) {
        (true, true) => None,
        (false, true) if roomy => Some(format!("{send} sends, {line} for a new line")),
        (false, true) => Some(format!("{send} sends")),
        (true, false) => Some(sign(always)),
        (false, false) => Some(sign(send)),
    }
}

// The sign on the key, where there is one.
fn sign(key: &str) -> String {
    key.replace("Return", "↩")
}

impl Axio {
    /// Whether Return sends from the box on screen. The scratchpad has nobody
    /// to send to, and with the local voice controls few drafts may go.
    fn return_sends(&self) -> bool {
        self.index != 0 && !self.local_composer() && !self.send_key.new_line
    }

    /// Goes before the draft of the chat on screen is put in the box.
    pub(crate) fn note_draft(&self) {
        let chat = self.project().chat();
        let same = self.editor.text() == chat.note;
        self.send_key
            .fill(&chat.queue_version, same, nothing_in(chat));
    }

    /// What the key context of the message box says about Return.
    pub(crate) fn return_context(&self) -> &'static str {
        if self.return_sends() {
            " ReturnSends"
        } else {
            ""
        }
    }

    pub(crate) fn hear_return(&self, view: Div, cx: &mut Context<Self>) -> Div {
        #[cfg(axio_appkit)]
        self.editor.return_sends(self.return_sends());
        view.on_action(cx.listener(Self::press_return))
    }

    fn press_return(&mut self, _: &SendMessage, window: &mut Window, cx: &mut Context<Self>) {
        self.capture();
        let chat = self.project().chat();
        let since = self.send_key.since.get();
        let pressed = Pressed {
            composing: self.editor.prompt_range().is_none(),
            fresh: question::pressed_anew(cx),
            here: since.map_or(Duration::MAX, |since| since.elapsed()),
            empty: nothing_in(chat),
            covered: self.covered() || self.decision_pending(window),
        };
        match pressed.does() {
            Does::Send => self.act(crate::Command::Turns(turns::Command::Ask), window, cx),
            Does::Nothing => {}
            Does::Pass => cx.propagate(),
        }
    }

    pub(crate) fn send_hint(&self, empty: bool, roomy: bool) -> Option<String> {
        beside_send(!self.return_sends(), empty, roomy)
    }

    /// The key that sends, as a screen reader says it.
    pub(crate) fn send_said(&self) -> &'static str {
        if self.return_sends() {
            &names().send_said
        } else {
            &names().always_said
        }
    }

    pub(crate) fn add_return_key(&self, add: &mut impl FnMut(&str, &str, crate::Command)) {
        add(
            &format!("{} key", names().send),
            if self.send_key.new_line {
                "New line"
            } else {
                "Sends"
            },
            crate::Command::Settings(settings::Command::ReturnKey),
        );
    }

    pub(crate) fn toggle_return_key(&mut self) {
        self.send_key.new_line = !self.send_key.new_line;
        let Names {
            send, line, always, ..
        } = names();
        self.tell(if self.send_key.new_line {
            format!("{send} makes a new line. {always} sends.")
        } else {
            format!("{send} sends. {line} makes a new line.")
        });
    }
}

fn nothing_in(chat: &project::Chat) -> bool {
    chat.note.trim().is_empty() && chat.pictures.is_empty() && !chat.pictures.reading()
}

/// A press of Return in the message box.
struct Pressed {
    /// An input method still holds letters that aren't in the text.
    composing: bool,
    /// Not held down, and no repeat of an earlier press.
    fresh: bool,
    /// How long the box has had the keyboard.
    here: Duration,
    /// Nothing but spaces, and no picture.
    empty: bool,
    /// A list, a page or a question is open.
    covered: bool,
}

#[derive(Debug, PartialEq)]
enum Does {
    Send,
    Nothing,
    /// The input method takes it.
    Pass,
}

impl Pressed {
    fn does(&self) -> Does {
        if self.composing {
            Does::Pass
        } else if self.covered || !self.fresh || self.empty || self.here < question::READ {
            Does::Nothing
        } else {
            Does::Send
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::question::READ;

    const USUAL: Pressed = Pressed {
        composing: false,
        fresh: true,
        here: READ,
        empty: false,
        covered: false,
    };

    #[test]
    fn return_sends_what_the_box_holds() {
        assert_eq!(USUAL.does(), Does::Send);
    }

    #[test]
    fn the_hint_names_the_key_that_sends() {
        let hint = |new_line, empty, roomy| beside_send(new_line, empty, roomy);
        let full = keys::hint(
            "Return sends, Shift+Return for a new line",
            "Enter sends, Shift+Enter for a new line",
        );
        assert_eq!(hint(false, true, true).as_deref(), Some(full));
        assert_eq!(
            hint(false, true, false).as_deref(),
            Some(keys::hint("Return sends", "Enter sends"))
        );
        for roomy in [true, false] {
            assert_eq!(
                hint(false, false, roomy).as_deref(),
                Some(keys::hint("↩", "Enter"))
            );
            assert_eq!(
                hint(true, false, roomy).as_deref(),
                Some(keys::hint("⌘↩", "Ctrl+Enter"))
            );
            assert_eq!(hint(true, true, roomy), None);
        }
    }

    #[test]
    fn return_in_an_open_list_never_sends() {
        let pressed = Pressed {
            covered: true,
            ..USUAL
        };
        assert_eq!(pressed.does(), Does::Nothing);
    }

    #[test]
    fn return_finishes_a_word_that_is_being_composed() {
        for (fresh, empty) in [(true, false), (true, true), (false, false)] {
            let pressed = Pressed {
                composing: true,
                fresh,
                empty,
                ..USUAL
            };
            assert_eq!(pressed.does(), Does::Pass);
        }
    }

    #[test]
    fn a_held_return_does_nothing() {
        let pressed = Pressed {
            fresh: false,
            ..USUAL
        };
        assert_eq!(pressed.does(), Does::Nothing);
    }

    #[test]
    fn return_does_nothing_right_after_the_keyboard_came_to_the_box() {
        for (here, does) in [
            (Duration::ZERO, Does::Nothing),
            (READ - Duration::from_millis(1), Does::Nothing),
            (READ, Does::Send),
        ] {
            assert_eq!(Pressed { here, ..USUAL }.does(), does, "{here:?}");
        }
    }

    #[test]
    fn return_does_nothing_right_after_another_draft_came_into_the_box() {
        let (reef, tide) = (Arc::default(), Arc::default());
        let starts = |key: &SendKey, chat, same, empty| {
            key.since.set(None);
            key.fill(chat, same, empty);
            key.since.get().is_some()
        };
        let key = SendKey::default();
        assert!(starts(&key, &reef, false, false), "the first draft");
        assert!(!starts(&key, &reef, true, false), "the same one again");
        // Two chats can hold the same words.
        assert!(starts(&key, &tide, true, false), "another chat");
        assert!(starts(&key, &tide, false, false), "a draft that was loaded");
        // Whatever stands there next, the user types it.
        assert!(!starts(&key, &tide, false, true), "a message went out");
        assert!(!starts(&key, &reef, false, true), "a chat without a draft");
        assert!(!starts(&key, &reef, true, false), "typed since");
        assert!(starts(&key, &tide, true, false), "another chat again");
    }

    #[test]
    fn return_in_an_empty_box_does_nothing() {
        let pressed = Pressed {
            empty: true,
            ..USUAL
        };
        assert_eq!(pressed.does(), Does::Nothing);
    }
}
