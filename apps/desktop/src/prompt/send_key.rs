//! What Return does in the message box: send, or make a new line.
use super::*;
use crate::question::Down;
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
    /// Since when the draft is on screen again, if the key that sends from
    /// everywhere or its menu only closed the page over it.
    uncovered: question::Since,
}

/// What the repeats of a held key must not do again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Once {
    Ask,
    /// The row that is selected in a list.
    Choose,
    /// The link that is selected in the conversation.
    Follow,
    /// The selected message goes to the front of the queue.
    MakeNext,
    /// The first setting that the search found.
    Settings,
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

    /// What to do for this press.
    fn once(&self, press: &KeyDownEvent) -> Option<Once> {
        (press.keystroke.key == "enter").then(|| self.once.take())?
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

impl Names {
    /// What sends from the box and what makes a new line there.
    fn both(&self, new_line: bool) -> String {
        let (sends, line) = if new_line {
            (&self.always, &self.send)
        } else {
            (&self.send, &self.line)
        };
        format!("{sends} sends, {line} for a new line")
    }

    /// On the button itself Return sends, and a shell takes these keys too.
    fn tip(&self, new_line: bool) -> String {
        format!("In the message box: {}", self.both(new_line))
    }
}

/// What stands beside Send, or beside Stop while the chat runs. An empty box
/// has room for more.
fn beside_send(new_line: bool, empty: bool, roomy: bool, runs: bool) -> Option<String> {
    let Names { send, always, .. } = names();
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
        (false, true) if roomy => Some(names().both(new_line)),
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
            // The native text has none for several selections either.
            word: if self.editor.prompt_range().is_none() {
                Word::Open
            } else {
                self.word()
            },
            down: question::went_down(press, cx),
            here: since.map_or(Duration::MAX, |since| since.elapsed()),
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
            let Some(what) = app.send_key.once(press) else {
                return;
            };
            cx.stop_propagation();
            let word = if app.editor.focused(window, cx) {
                app.word()
            } else {
                Word::None
            };
            let seen = app.page.is_some() || app.send_key.uncovered.takes();
            match shortcut(what, question::went_down(press, cx), word, seen) {
                Shortcut::Goes => app.do_once(what, window, cx),
                Shortcut::Says(why) => {
                    app.say_quietly(&why);
                    cx.notify();
                }
                Shortcut::Nothing => {}
            }
        }))
    }

    // Asks once for each press, or the end of a word is forgotten.
    fn word(&self) -> Word {
        if self.editor.composing() {
            Word::Open
        } else if self.editor.ended_word() {
            Word::Ended
        } else {
            Word::None
        }
    }

    /// Does it for a new press, or at once if it comes from a menu. That sends
    /// nothing right after it closed a page, nor for a key that did.
    pub(crate) fn once(&mut self, what: Once, window: &mut Window, cx: &mut Context<Self>) {
        // A shortcut can match a second one that means less here.
        if self.send_key.once.get().is_none() {
            self.send_key.once.set(Some(what));
            // The press comes before this, and takes it.
            cx.defer_in(window, |app, window, cx| {
                let seen = app.page.is_some() || app.send_key.uncovered.takes_menu(cx);
                let what = app.send_key.once.take();
                if let Some(what) = what.filter(|what| seen || *what != Once::Ask) {
                    app.do_once(what, window, cx);
                }
            });
        }
        cx.propagate();
    }

    fn do_once(&mut self, what: Once, window: &mut Window, cx: &mut Context<Self>) {
        match what {
            Once::Ask => {
                let covered = self.page.is_some();
                self.send_key.uncovered = Default::default();
                if self.editor.focused(window, cx) {
                    self.send_from_box(window, cx);
                } else {
                    self.act(crate::Command::Turns(turns::Command::Ask), window, cx);
                }
                if covered && self.page.is_none() {
                    self.send_key.uncovered = question::Since::now();
                }
            }
            Once::Choose => self.choose(window, cx),
            Once::MakeNext => {
                self.update_picker(0, window, cx);
                let picker = self.picker.as_ref();
                if let Some(cmd) = picker.and_then(crate::picker::Picker::prioritize) {
                    self.act(cmd, window, cx);
                }
            }
            Once::Follow => {
                self.transcript.activate();
            }
            Once::Settings => self.focus_settings_results(true, window, cx),
        }
    }

    // A field in the sidebar can still be open, such as the one for a new name.
    // The command that sends would use that instead.
    fn send_from_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.input.is_some() {
            self.end_message_search();
            self.close_field();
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

    pub(crate) fn send_tip(&self) -> String {
        names().tip(!self.return_sends())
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
        self.keep(&["return_new_line"]);
    }
}

/// Whether the command sends or queues a message, or says which one goes next,
/// so that a button for it takes only a key that was pressed anew, and not the
/// click that brings the window to the front.
pub(crate) fn sends(cmd: &crate::Command) -> bool {
    takes_draft(cmd, true)
        || matches!(
            cmd,
            crate::Command::Prompt(Command::SendQueued | Command::MakeNext(_))
        )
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
        format!("{send} makes a new line. {always} sends.")
    } else {
        format!("{send} sends. {line} makes a new line.")
    }
}

/// The word in the message box that an input method writes.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Word {
    None,
    /// It still holds letters that aren't in the text.
    Open,
    /// The key that goes down now may be the one that ended it.
    Ended,
}

#[derive(Debug, PartialEq)]
enum Shortcut {
    Goes,
    Nothing,
    Says(String),
}

/// What the key that sends from everywhere does, or one that chooses a row, a
/// link or what goes next. Those can send too, and a row can stay selected.
/// `seen` says whether the draft was on screen long enough since that key closed
/// a page over it.
fn shortcut(what: Once, down: Down, word: Word, seen: bool) -> Shortcut {
    match (what, down) {
        (_, Down::Held) => Shortcut::Nothing,
        (Once::Ask, _) if word == Word::Open => {
            Shortcut::Says("Nothing sent. Finish the word that you are writing first.".into())
        }
        (Once::Ask, Down::New) if word == Word::None && seen => Shortcut::Goes,
        (Once::Ask, _) => Shortcut::Says(too_soon(&names().always)),
        (_, Down::New) => Shortcut::Goes,
        (_, Down::Unsure) => Shortcut::Nothing,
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

pub fn makes_a_new_line() -> String {
    format!("{} makes a new line", names().send)
}

fn nothing_in(chat: &project::Chat) -> bool {
    chat.note.trim().is_empty() && chat.pictures.is_empty() && !chat.pictures.reading()
}

/// A press of Return in the message box.
struct Pressed {
    word: Word,
    down: Down,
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
        if self.word == Word::Open {
            Does::Pass
        } else if self.covered || self.word == Word::Ended || self.down == Down::Held || self.empty
        {
            Does::Nothing
        } else if self.down == Down::Unsure || self.here < question::READ {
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
        word: Word::None,
        down: Down::New,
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
    fn the_tip_on_send_names_both_keys_as_they_are_set() {
        let usual = keys::hint(
            "In the message box: Return sends, Shift+Return for a new line",
            "In the message box: Enter sends, Shift+Enter for a new line",
        );
        assert_eq!(names().tip(false), usual);
        let turned = keys::hint(
            "In the message box: ⌘Return sends, Return for a new line",
            "In the message box: Ctrl+Enter sends, Enter for a new line",
        );
        assert_eq!(names().tip(true), turned);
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
            word: Word::Ended,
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
        for (down, empty) in [(Down::New, false), (Down::New, true), (Down::Held, false)] {
            let pressed = Pressed {
                word: Word::Open,
                down,
                empty,
                ..USUAL
            };
            assert_eq!(pressed.does(), Does::Pass);
        }
    }

    #[test]
    fn a_held_return_does_nothing() {
        let pressed = Pressed {
            down: Down::Held,
            ..USUAL
        };
        assert_eq!(pressed.does(), Does::Nothing);
    }

    #[test]
    fn a_return_that_can_be_a_repeat_says_so() {
        let pressed = Pressed {
            down: Down::Unsure,
            here: Duration::MAX,
            ..USUAL
        };
        assert_eq!(pressed.does(), Does::TooSoon);
    }

    fn press(key: &'static str, is_held: bool) -> KeyDownEvent {
        KeyDownEvent {
            keystroke: gpui::Keystroke::parse(key).unwrap(),
            is_held,
            prefer_character_input: false,
        }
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
    fn a_shortcut_acts_once_for_each_press() {
        let key = SendKey::default();
        let enter = press("ctrl-enter", false);
        assert_eq!(key.once(&enter), None, "no shortcut was seen");
        key.once.set(Some(Once::Ask));
        assert_eq!(key.once(&press("a", false)), None, "another key took it");
        assert_eq!(key.once(&enter), Some(Once::Ask));
        assert_eq!(key.once(&enter), None, "it stayed");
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
    fn the_shortcut_goes_by_the_same_press_and_word_as_return() {
        let named = keys::hint("⌘Return", "Ctrl+Enter");
        for word in [Word::None, Word::Open, Word::Ended] {
            for down in [Down::New, Down::Held, Down::Unsure] {
                let plain = Pressed {
                    word,
                    down,
                    ..USUAL
                };
                let ask = shortcut(Once::Ask, down, word, true);
                let goes = ask == Shortcut::Goes;
                assert_eq!(goes, plain.does() == Does::Send, "{word:?}, {down:?}");
                // Right after it closed a page the draft has to be seen first.
                let early = shortcut(Once::Ask, down, word, false);
                if goes {
                    assert_eq!(early, Shortcut::Says(too_soon(&names().always)));
                } else {
                    assert_eq!(early, ask, "{word:?}, {down:?}");
                }
                match ask {
                    Shortcut::Says(why) if word == Word::Open => {
                        assert!(why.contains("Finish the word"), "{why}");
                    }
                    Shortcut::Says(why) => assert!(why.contains(named), "{why}"),
                    Shortcut::Nothing => assert_eq!(down, Down::Held),
                    Shortcut::Goes => {}
                }
                // A row in a list and a link have no word.
                for what in [Once::Choose, Once::Follow, Once::MakeNext, Once::Settings] {
                    for seen in [true, false] {
                        let goes = shortcut(what, down, word, seen) == Shortcut::Goes;
                        assert_eq!(goes, down == Down::New, "{what:?}, {down:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_button_that_sends_asks_for_a_new_press() {
        let prompt = |cmd| sends(&crate::Command::Prompt(cmd));
        assert!(sends(&crate::Command::Turns(turns::Command::Ask)));
        assert!(sends(&crate::Command::Worktrees(worktrees::Command::Send)));
        for cmd in [
            Command::QueueFollowUp,
            Command::SendQueued,
            Command::ReusePrompt(1, true),
            Command::MakeNext(project::Chat::default().queued(1)),
        ] {
            assert!(prompt(cmd));
        }
        // Nothing may keep these waiting.
        assert!(!sends(&crate::Command::Turns(turns::Command::Stop)));
        assert!(!prompt(Command::NextFollowUp));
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
        for (empty, down) in [(true, Down::New), (false, Down::Held)] {
            let pressed = Pressed {
                here: Duration::ZERO,
                empty,
                down,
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
    fn the_switch_says_what_each_key_does_now() {
        let Names {
            send, line, always, ..
        } = names();
        let said = format!("{send} makes a new line. {always} sends.");
        assert_eq!(switched(true), said);
        assert_eq!(
            switched(false),
            format!("{send} sends. {line} makes a new line.")
        );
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
