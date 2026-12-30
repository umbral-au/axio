//! What Return does in the message box: send, or make a new line.
use super::*;
use gpui::{Div, KeyDownEvent, prelude::*};
use std::cell::{Cell, RefCell};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

gpui::actions!(axio, [SendMessage, NewLine]);

/// The key context of a message box in which Return sends.
pub const CONTEXT: &str = "ReturnSends";

/// Where the other key sends too. Whoever writes an answer to an agent doesn't
/// mean the message box.
#[cfg(not(feature = "voice-local"))]
pub const ELSEWHERE: &str = "!Picker && !AnswerField";

/// Whether Return sends, and since when the message box has the keyboard and
/// the draft that it shows.
#[derive(Default)]
pub struct SendKey {
    /// Return makes a new line, and only the other key sends.
    pub new_line: bool,
    since: Cell<Option<Instant>>,
    /// Whether the box had the keyboard in the last frame.
    had: Cell<bool>,
    /// Whether something was still on its way into the box then.
    waited: Cell<bool>,
    /// The project and chat whose draft was put in the box last, and its
    /// `queue_version`.
    shown: RefCell<((usize, usize), Arc<()>)>,
    /// The key that goes down now is the one that sends.
    pressed: Cell<bool>,
    /// What a shortcut does once the press itself shows that it is a new one.
    once: Cell<Option<Once>>,
}

/// What the repeats of a held key must not do again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Once {
    Ask,
    Choose,
}

impl SendKey {
    /// Every frame says whether the box has the keyboard, also in a window
    /// behind others, where nobody else hears that it came. A press of a key
    /// is looked at only after a frame that shows where the keyboard went, and
    /// what became of a file or of words that were on their way.
    pub fn keyboard(&self, here: bool, waits: bool) {
        let (had, waited) = (self.had.replace(here), self.waited.replace(waits));
        if here && !had || waited && !waits {
            self.came();
        }
    }

    /// The user has to see something first: the window that came to the front,
    /// drawn meanwhile or not, or words that Axio put into the draft.
    pub fn came(&self) {
        self.since.set(Some(Instant::now()));
    }

    /// Whether this press is the one that sends. The mark is for the next
    /// press only, whichever key that is.
    fn takes(&self, press: &KeyDownEvent) -> bool {
        self.pressed.take() && press.keystroke.key == "enter"
    }

    /// What to do for this press, and whether it is a new one.
    fn once(&self, press: &KeyDownEvent, anew: impl FnOnce() -> bool) -> Option<(Once, bool)> {
        if press.keystroke.key != "enter" {
            return None;
        }
        let what = self.once.take()?;
        Some((what, fresh(press, anew())))
    }

    /// The draft of a chat goes into the box. One that wasn't there before has
    /// to be on screen for a moment before Return may send it.
    /// So has another chat without one, or what the user still types for the
    /// chat before goes to its agent.
    pub fn fill(&self, chat: (usize, usize), version: &Arc<()>, same: bool, empty: bool) {
        let (place, before) = self.shown.replace((chat, version.clone()));
        if place != chat || !empty && !(same && Arc::ptr_eq(&before, version)) {
            self.came();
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

/// What stands beside Send, or beside Stop while the chat runs. An empty box
/// has room for more.
fn beside_send(new_line: bool, empty: bool, roomy: bool, runs: bool) -> Option<String> {
    let Names {
        send, line, always, ..
    } = names();
    if runs {
        return match (new_line, empty) {
            (true, true) => None,
            (true, false) => Some(format!("{always} queues")),
            (false, _) if roomy => Some(format!("{send} queues")),
            (false, _) => Some(format!("{} queues", sign(send))),
        };
    }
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
    pub(crate) fn return_sends(&self) -> bool {
        sends_from(self.index, self.local_composer(), self.send_key.new_line)
    }

    /// Goes before the draft of the chat on screen is put in the box.
    pub(crate) fn note_draft(&self) {
        let place = (self.index, self.project().selected);
        let chat = self.project().chat();
        let same = self.editor.text() == chat.note;
        self.send_key
            .fill(place, &chat.queue_version, same, nothing_in(chat));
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
        // The shortcut is known before the press itself, and only the press
        // says whether it repeats.
        view.on_action(cx.listener(|app, _: &SendMessage, _, cx| {
            app.send_key.pressed.set(true);
            cx.propagate();
        }))
        .capture_key_down(cx.listener(Self::press_return))
    }

    fn press_return(&mut self, press: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.send_key.takes(press) {
            return;
        }
        self.capture();
        self.take_pasted(cx);
        let chat = self.project().chat();
        let since = self.send_key.since.get();
        let pressed = Pressed {
            composing: self.editor.prompt_range().is_none(),
            ended: self.editor.ended_word(),
            fresh: fresh(press, question::pressed_anew(cx)),
            here: match since {
                _ if question::unsure(cx) => Duration::ZERO,
                Some(since) => since.elapsed(),
                None => Duration::MAX,
            },
            empty: nothing_in(chat) && self.on_its_way().is_none(),
            covered: self.covered() || self.decision_pending(window),
        };
        let does = pressed.does();
        if does == Does::Pass {
            return;
        }
        cx.stop_propagation();
        match does {
            Does::Send => self.send_from_box(window, cx),
            Does::TooSoon => self.say_quietly(&too_soon(&names().send)),
            Does::Nothing | Does::Pass => {}
        }
        cx.notify();
    }

    /// Goes on everything that fills the window. The key that sends from
    /// everywhere can be down since it chose something from a list.
    pub(crate) fn hear_ask(view: Div, cx: &mut Context<Self>) -> Div {
        view.on_action(cx.listener(|app, _: &AskAgent, window, cx| {
            app.once(Once::Ask, window, cx);
        }))
        .capture_key_down(cx.listener(|app, press: &KeyDownEvent, window, cx| {
            let Some((what, new)) = app.send_key.once(press, || {
                // Only Linux leaves a repeat unmarked. Elsewhere a dialog of the
                // system can take the release, and the next press is new.
                !cfg!(target_os = "linux") || question::pressed_anew(cx)
            }) else {
                return;
            };
            cx.stop_propagation();
            if !new {
                return;
            }
            let why = (what == Once::Ask)
                .then(|| {
                    shortcut_waits(
                        app.editor.focused(window, cx) && app.editor.composing(),
                        question::unsure(cx),
                    )
                })
                .flatten();
            if let Some(why) = why {
                app.say_quietly(&why);
                cx.notify();
            } else {
                app.do_once(what, window, cx);
            }
        }))
    }

    /// Does it for a new press, or at once if it comes from a menu.
    pub(crate) fn once(&mut self, what: Once, window: &mut Window, cx: &mut Context<Self>) {
        // A shortcut can match a second one that means less here.
        if self.send_key.once.get().is_none() {
            self.send_key.once.set(Some(what));
            // The press comes before this, and takes it.
            cx.defer_in(window, |app, window, cx| {
                if let Some(what) = app.send_key.once.take() {
                    app.do_once(what, window, cx);
                }
            });
        }
        cx.propagate();
    }

    fn do_once(&mut self, what: Once, window: &mut Window, cx: &mut Context<Self>) {
        match what {
            Once::Ask if self.editor.focused(window, cx) => self.send_from_box(window, cx),
            Once::Ask => self.act(crate::Command::Turns(turns::Command::Ask), window, cx),
            Once::Choose => self.choose(window, cx),
        }
    }

    // A field in the sidebar can still be open, such as the one for a new name.
    // The command that sends would use that instead.
    fn send_from_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.input.is_some() {
            self.end_message_search();
            self.input = None;
        }
        self.act(crate::Command::Turns(turns::Command::Ask), window, cx);
    }

    // An announcement could reach an open microphone.
    fn say_quietly(&mut self, text: &str) {
        if self.voice.holding(voice::Mode::Dictate) {
            self.notice.confirm(text.into());
        } else {
            self.tell(text);
        }
    }

    /// Whether the command would send or queue a message while a part of it
    /// is still on its way into the box. Says so, and leaves that part and a
    /// message sent before alone.
    pub(crate) fn still_arriving(
        &mut self,
        cmd: &crate::Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.take_pasted(cx);
        let sends = takes_draft(cmd, self.asks()) && self.index != 0;
        #[cfg(axio_appkit)]
        if sends && let Some(paths) = self.editor.take_drop() {
            self.drop_paths(paths, window, cx);
        }
        let Some(why) = self.on_its_way().filter(|_| sends) else {
            return false;
        };
        if self.picker.is_some() {
            self.dismiss_picker(window, cx);
        }
        self.say_quietly(why);
        cx.notify();
        true
    }

    // Whether the command that sends means the message box. The local voice
    // controls say themselves what they wait for.
    fn asks(&self) -> bool {
        self.input.is_none() && self.page.is_none() && !self.local_composer()
    }

    /// Whether the draft is about to change by itself, or to stay as it is
    /// because that failed.
    pub(crate) fn waits_for_more(&self) -> bool {
        self.on_its_way().is_some() || self.project().chat().pictures.reading()
    }

    fn on_its_way(&self) -> Option<&'static str> {
        on_its_way(
            self.path_drop.is_some(),
            self.voice.holding(voice::Mode::Dictate),
            self.voice.transcribing(),
        )
    }

    pub(crate) fn send_hint(&self, empty: bool, roomy: bool) -> Option<String> {
        let runs = self.project().chat().agent.running();
        beside_send(!self.return_sends(), empty, roomy, runs)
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
        self.tell(switched(self.send_key.new_line));
    }
}

/// Whether the command sends or queues the draft. `asks` says whether the one
/// that sends means the message box.
fn takes_draft(cmd: &crate::Command, asks: bool) -> bool {
    match cmd {
        crate::Command::Turns(turns::Command::Ask) => asks,
        crate::Command::Prompt(Command::QueueFollowUp | Command::ReusePrompt(_, true))
        | crate::Command::Worktrees(worktrees::Command::Send) => true,
        _ => false,
    }
}

fn sends_from(project: usize, local_voice: bool, new_line: bool) -> bool {
    project != 0 && !local_voice && !new_line
}

fn switched(new_line: bool) -> String {
    let Names {
        send, line, always, ..
    } = names();
    if new_line {
        format!("{send} makes a new line. {always} sends. Save preferences to keep this.")
    } else {
        format!("{send} sends. {line} makes a new line. Save preferences to keep this.")
    }
}

/// Some systems mark a repeat, and on the others only the time between the
/// presses tells.
fn fresh(press: &KeyDownEvent, anew: bool) -> bool {
    anew && !press.is_held
}

/// Why the key that sends from everywhere sends nothing yet.
fn shortcut_waits(composing: bool, unsure: bool) -> Option<String> {
    if composing {
        Some("Nothing sent. Finish the word that you are writing first.".into())
    } else {
        unsure.then(|| too_soon(&names().always))
    }
}

/// Why a press right after the box changed sent nothing.
fn too_soon(key: &str) -> String {
    format!("Nothing sent. {key} came right after the message box changed. Press it again.")
}

fn on_its_way(adding: bool, recording: bool, writing: bool) -> Option<&'static str> {
    if adding {
        Some("Still adding the file.")
    } else if recording {
        Some("Still recording what you say.")
    } else {
        writing.then_some("Still writing down what you said.")
    }
}

/// Says that the settings could not be read, and what Return does then.
pub fn defaults_used() -> String {
    let send = &names().send;
    format!("Could not read Desktop settings. Using defaults, so {send} sends.")
}

fn nothing_in(chat: &project::Chat) -> bool {
    chat.note.trim().is_empty() && chat.pictures.is_empty() && !chat.pictures.reading()
}

/// A press of Return in the message box.
struct Pressed {
    /// An input method still holds letters that aren't in the text.
    composing: bool,
    /// It may be the press that ended a composed word.
    ended: bool,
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
    /// Nothing either, but says why, since the user may have meant it.
    TooSoon,
    /// The input method takes it.
    Pass,
}

impl Pressed {
    fn does(&self) -> Does {
        if self.composing {
            Does::Pass
        } else if self.covered || self.ended || !self.fresh || self.empty {
            Does::Nothing
        } else if self.here < question::READ {
            Does::TooSoon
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
        ended: false,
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
        let hint = |new_line, empty, roomy| beside_send(new_line, empty, roomy, false);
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
    fn the_hint_says_that_a_running_chat_queues() {
        let hint = |new_line, empty, roomy| beside_send(new_line, empty, roomy, true);
        let (full, short) = (
            keys::hint("Return queues", "Enter queues"),
            keys::hint("↩ queues", "Enter queues"),
        );
        for empty in [true, false] {
            assert_eq!(hint(false, empty, true).as_deref(), Some(full));
            assert_eq!(hint(false, empty, false).as_deref(), Some(short));
        }
        assert_eq!(
            hint(true, false, true).as_deref(),
            Some(keys::hint("⌘Return queues", "Ctrl+Enter queues"))
        );
        assert_eq!(hint(true, true, true), None);
    }

    #[test]
    fn a_message_waits_for_what_is_still_on_its_way() {
        assert_eq!(on_its_way(false, false, false), None);
        let file = Some("Still adding the file.");
        assert_eq!(on_its_way(true, false, false), file);
        let speech = Some("Still recording what you say.");
        assert_eq!(on_its_way(false, true, false), speech);
        let words = Some("Still writing down what you said.");
        assert_eq!(on_its_way(false, false, true), words);
    }

    #[test]
    fn settings_that_cannot_be_read_say_what_return_does() {
        let said = defaults_used();
        assert!(
            said.starts_with("Could not read Desktop settings."),
            "{said}"
        );
        let sends = keys::hint("Return sends", "Enter sends");
        assert!(said.contains(sends), "{said}");
    }

    #[test]
    fn return_that_ended_a_composed_word_does_not_send() {
        let pressed = Pressed {
            ended: true,
            ..USUAL
        };
        assert_eq!(pressed.does(), Does::Nothing);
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

    fn press(key: &'static str, is_held: bool) -> KeyDownEvent {
        KeyDownEvent {
            keystroke: gpui::Keystroke::parse(key).unwrap(),
            is_held,
            prefer_character_input: false,
        }
    }

    #[test]
    fn a_press_marked_as_a_repeat_is_held() {
        assert!(fresh(&press("enter", false), true));
        assert!(!fresh(&press("enter", true), true));
        assert!(!fresh(&press("enter", false), false));
    }

    #[test]
    fn only_the_press_of_return_itself_sends() {
        let key = SendKey::default();
        let enter = press("enter", false);
        assert!(!key.takes(&enter), "no shortcut was seen");
        key.pressed.set(true);
        assert!(key.takes(&enter) && !key.takes(&enter));
        key.pressed.set(true);
        assert!(!key.takes(&press("a", false)), "another key sent");
        assert!(!key.takes(&enter), "the mark outlived a press");
    }

    #[test]
    fn a_shortcut_that_is_held_down_acts_once() {
        let key = SendKey::default();
        let first = press("ctrl-enter", false);
        assert_eq!(key.once(&first, || true), None, "no shortcut was seen");
        for (is_held, anew, new) in [
            (false, true, true),
            (true, true, false),
            // X11 marks no repeat.
            (false, false, false),
        ] {
            key.once.set(Some(Once::Ask));
            let press = press("ctrl-enter", is_held);
            assert_eq!(key.once(&press, || anew), Some((Once::Ask, new)));
            assert_eq!(key.once(&press, || anew), None, "it stayed");
        }
    }

    #[test]
    fn everything_that_takes_the_draft_waits_for_what_is_on_its_way() {
        let ask = crate::Command::Turns(turns::Command::Ask);
        assert!(takes_draft(&ask, true) && !takes_draft(&ask, false));
        let prompt = |cmd| takes_draft(&crate::Command::Prompt(cmd), false);
        assert!(prompt(Command::QueueFollowUp));
        assert!(prompt(Command::ReusePrompt(1, true)), "it queues the draft");
        assert!(!prompt(Command::ReusePrompt(1, false)));
        let send = crate::Command::Worktrees(worktrees::Command::Send);
        assert!(takes_draft(&send, false), "it takes the draft along");
    }

    #[test]
    fn the_shortcut_waits_for_the_end_of_a_word() {
        assert_eq!(shortcut_waits(false, false), None);
        let word = shortcut_waits(true, false).unwrap();
        assert!(word.contains("Finish the word"), "{word}");
        let held = shortcut_waits(false, true).unwrap();
        assert!(held.contains(keys::hint("⌘Return", "Ctrl+Enter")), "{held}");
    }

    #[test]
    fn return_does_nothing_right_after_the_keyboard_came_to_the_box() {
        for (here, does) in [
            (Duration::ZERO, Does::TooSoon),
            (READ - Duration::from_millis(1), Does::TooSoon),
            (READ, Does::Send),
        ] {
            assert_eq!(Pressed { here, ..USUAL }.does(), does, "{here:?}");
        }
        // Nobody asks why these did nothing.
        for (empty, fresh) in [(true, true), (false, false)] {
            let pressed = Pressed {
                here: Duration::ZERO,
                empty,
                fresh,
                ..USUAL
            };
            assert_eq!(pressed.does(), Does::Nothing);
        }
        let why = too_soon(&names().send);
        assert!(why.contains(keys::hint("Return", "Enter")), "{why}");
    }

    #[test]
    fn the_time_starts_when_the_keyboard_comes_to_the_box() {
        let key = SendKey::default();
        let starts = |here| {
            key.since.set(None);
            key.keyboard(here, false);
            key.since.get().is_some()
        };
        assert!(!starts(false), "another part has it");
        assert!(starts(true), "it came");
        assert!(!starts(true), "it stayed");
        assert!(!starts(false), "it left");
        assert!(starts(true), "it came back");
    }

    #[test]
    fn the_time_starts_when_nothing_is_on_its_way_any_more() {
        let key = SendKey::default();
        key.keyboard(true, false);
        for (waits, starts) in [(true, false), (true, false), (false, true), (false, false)] {
            key.since.set(None);
            key.keyboard(true, waits);
            assert_eq!(key.since.get().is_some(), starts, "{waits}");
        }
    }

    #[test]
    fn return_does_nothing_right_after_another_draft_came_into_the_box() {
        let (reef, tide) = ((1, 0, Arc::default()), (1, 1, Arc::default()));
        let starts = |key: &SendKey, (project, chat, version): &(_, _, _), same, empty| {
            key.since.set(None);
            key.fill((*project, *chat), version, same, empty);
            key.since.get().is_some()
        };
        let key = SendKey::default();
        assert!(starts(&key, &reef, false, false), "the first draft");
        assert!(!starts(&key, &reef, true, false), "the same one again");
        // Two chats can hold the same words.
        assert!(starts(&key, &tide, true, false), "another chat");
        assert!(starts(&key, &tide, false, false), "a draft that was loaded");
        let again = (1, 1, Arc::default());
        assert!(starts(&key, &again, true, false), "the same words, loaded");
        // Whatever stands there next, the user types it here.
        assert!(!starts(&key, &tide, false, true), "a message went out");
        let queued = (1, 1, Arc::default());
        assert!(!starts(&key, &queued, false, true), "a message was queued");
        // What the user types may still be meant for the chat before.
        assert!(starts(&key, &reef, false, true), "a chat without a draft");
        assert!(!starts(&key, &reef, true, false), "typed since");
        assert!(starts(&key, &tide, true, false), "another chat again");
        let shore = (2, 1, Arc::default());
        assert!(
            starts(&key, &shore, true, true),
            "a chat of another project"
        );
    }

    #[test]
    fn return_never_sends_from_the_scratchpad() {
        assert!(sends_from(1, false, false));
        assert!(!sends_from(0, false, false), "the scratchpad");
        assert!(!sends_from(1, true, false), "the local voice controls");
        assert!(!sends_from(1, false, true), "against the setting");
    }

    #[test]
    fn the_switch_says_how_to_keep_the_choice() {
        for new_line in [true, false] {
            let said = switched(new_line);
            assert!(said.ends_with("Save preferences to keep this."), "{said}");
        }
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
