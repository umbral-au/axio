//! Dictation edits one selection and does nothing else. In the trial of
//! local conversations, a question may also converse, read status, show a run
//! or request a confirmation.
//! No event in this protocol can send a prompt or confirm an action.
mod commands;
#[cfg(feature = "voice-local")]
mod controls;
#[cfg(feature = "voice-local")]
pub mod conversation;
pub mod dictate;
pub mod dictation_key;
pub mod dictionary;
mod input;
mod row;
#[cfg(feature = "voice-local")]
pub mod speech;
pub mod speech_model;
pub mod writing;
pub use commands::Here;
pub(crate) use input::VoiceMessage;

use dictation::Ended;
use std::time::{Duration, Instant};

#[derive(Clone)]
pub enum Command {
    Input(Input),
    // Copy the words that could not be inserted, or let them go.
    KeptWords(bool),
    AllowMicrophone(crate::dictate::Access),
    Model,
    // Start downloading the speech model, or stop.
    FetchModel(bool),
    ToggleKey,
    ToggleStyle,
    NextSpelling,
    Words,
    AddWord(dictation::text::Entry),
    EditWord(dictation::text::Entry),
    RemoveWord(dictation::text::Entry),
    #[cfg(feature = "voice-local")]
    Setup,
    #[cfg(feature = "voice-local")]
    Toggle,
    #[cfg(feature = "voice-local")]
    ToggleInterruption,
    #[cfg(feature = "voice-local")]
    ToggleShortReplies,
    #[cfg(feature = "voice-local")]
    ToggleReplies,
    #[cfg(feature = "voice-local")]
    StartConversation,
    #[cfg(feature = "voice-local")]
    SpeakNow,
}

// The dictation key is also part of ordinary shortcuts and typed characters.
// Below these limits a press was one of those, not somebody speaking.
const TAP: Duration = Duration::from_millis(180);
const BRIEF: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Dictate,
    #[cfg(feature = "voice-local")]
    Question,
    #[cfg(feature = "voice-local")]
    Conversation,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub project: usize,
    pub chat: usize,
    pub stamp: u64,
    pub turn: Option<u64>,
    pub project_turn: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hold {
    pub id: u64,
    mode: Mode,
    target: Target,
    keyboard: bool,
    // When a key held down for dictation was pressed.
    key: Option<Instant>,
    pub released: bool,
    sequence: u64,
}

#[derive(Default)]
pub struct Session {
    #[cfg(feature = "voice-local")]
    conversational: bool,
    #[cfg(feature = "voice-local")]
    pub wait_for_playback: bool,
    #[cfg(feature = "voice-local")]
    pub hands_free: Option<HandsFree>,
    next: u64,
    pub active: Option<Hold>,
}

#[cfg(feature = "voice-local")]
#[derive(Clone, Copy)]
pub struct HandsFree {
    pub id: u64,
    pub turn: u64,
    pub can_interrupt: bool,
    target: Target,
}

#[cfg(feature = "voice-local")]
impl HandsFree {
    pub fn matches(self, now: Target) -> bool {
        (self.target.project, self.target.chat, self.target.stamp)
            == (now.project, now.chat, now.stamp)
    }

    // The question shortcut can cut a reply short, as Speak now does. The
    // conversation then listens again by itself, so nothing here opens an input.
    pub fn control(input: Input, busy: bool) -> Control {
        match input {
            Input::Cancel => Control::End,
            // The key can also be part of a character being typed.
            Input::Release(_) | Input::KeyDown | Input::KeyUp => Control::Ignore,
            Input::Toggle(Mode::Question) if busy => Control::SpeakNow,
            Input::Toggle(Mode::Question) => {
                Control::Unsupported("No reply to interrupt. Speak when Listening appears.")
            }
            Input::Press(_) | Input::Toggle(_) => {
                Control::Unsupported("End the conversation before dictating.")
            }
            Input::Typed => {
                Control::Unsupported("End the conversation before asking text. Draft kept.")
            }
        }
    }
}

#[cfg(feature = "voice-local")]
#[derive(Debug, PartialEq)]
pub enum Control {
    End,
    SpeakNow,
    Ignore,
    Unsupported(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Refusal {
    #[cfg(feature = "voice-local")]
    Unfocused,
    Changed,
    #[cfg(feature = "voice-local")]
    Empty,
    NoSpeech,
    TooLong,
    Unreadable,
    #[cfg(feature = "voice-local")]
    NoTurn,
    #[cfg(feature = "voice-local")]
    Unknown,
    #[cfg(feature = "voice-local")]
    AgentControl,
}

impl Refusal {
    pub fn message(self) -> &'static str {
        match self {
            #[cfg(feature = "voice-local")]
            Self::Unfocused => "Click in the prompt and finish any text entry, then try again.",
            Self::Changed => "The chat or prompt changed. Nothing used. Try again.",
            #[cfg(feature = "voice-local")]
            Self::Empty => "Type a question first.",
            Self::NoSpeech => "No words recognized. Try again.",
            Self::TooLong => "Too long. Shorten it to a few paragraphs and try again.",
            Self::Unreadable => "Hidden control characters found. Retype the text and try again.",
            #[cfg(feature = "voice-local")]
            Self::NoTurn => "That turn is not running. Nothing changed.",
            #[cfg(feature = "voice-local")]
            Self::Unknown => "No change. Focus the prompt or try “workspace status”.",
            #[cfg(feature = "voice-local")]
            Self::AgentControl => "Use the on-screen buttons to stop or view an agent run.",
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum Effect<'a> {
    None,
    Insert(u64, &'a str),
    // Finished words whose place in the draft is gone. Never inserted.
    Keep(&'a str),
    #[cfg(feature = "voice-local")]
    Status,
    #[cfg(feature = "voice-local")]
    Talk(&'a str),
    #[cfg(feature = "voice-local")]
    EndConversation(Option<Refusal>),
    #[cfg(feature = "voice-local")]
    ConfirmStop(u64),
    #[cfg(feature = "voice-local")]
    ViewRun(u64),
    Cancelled(&'static str),
    Refused(Refusal),
}

pub fn insert_feedback(ended: Ended) -> String {
    let result = match ended {
        Ended::Released => "Inserted text.",
        Ended::TimeLimit => "Time limit reached. Inserted what was heard.",
        Ended::Microphone => "The microphone went away. Inserted what was heard.",
    };
    format!("{result} Undo with {}.", crate::keys::hint("⌘Z", "Ctrl+Z"))
}

impl Session {
    #[cfg(feature = "voice-local")]
    pub fn conversational() -> Self {
        Self {
            conversational: true,
            ..Self::default()
        }
    }

    #[cfg(feature = "voice-local")]
    pub fn start_conversation(&mut self, target: Target) -> Option<u64> {
        if !self.conversational || self.hands_free.is_some() {
            return None;
        }
        let id = self.begin(Mode::Conversation, target, false)?;
        self.hands_free = Some(HandsFree {
            id,
            turn: 1,
            can_interrupt: !self.wait_for_playback,
            target,
        });
        Some(id)
    }

    #[cfg(feature = "voice-local")]
    pub fn resume_conversation(&mut self, previous: u64, now: Target) -> Option<u64> {
        let session = self.hands_free?;
        if session.id != previous || self.active.is_some() {
            return None;
        }
        if !session.matches(now) {
            self.cancel();
            return None;
        }
        let id = self.begin(Mode::Conversation, now, false)?;
        self.hands_free = Some(HandsFree {
            id,
            turn: session.turn + 1,
            can_interrupt: session.can_interrupt,
            target: now,
        });
        Some(id)
    }

    #[cfg(feature = "voice-local")]
    pub fn accepts_interruption(&self, id: u64, now: Target) -> bool {
        self.hands_free
            .is_some_and(|s| s.id == id && s.can_interrupt && s.matches(now))
            && self
                .active
                .is_some_and(|h| h.id == id && !h.released && h.mode == Mode::Conversation)
    }

    #[cfg(feature = "voice-local")]
    pub fn disable_overlap(&mut self, id: u64) -> bool {
        let Some(session) = &mut self.hands_free else {
            return false;
        };
        if session.id != id || !self.active.is_some_and(|h| h.id == id && !h.released) {
            return false;
        }
        session.can_interrupt = false;
        self.active = None;
        true
    }

    #[cfg(feature = "voice-local")]
    fn query<'a>(&self, raw: &'a str, start: Target, now: Target) -> Effect<'a> {
        let words = raw.trim().trim_end_matches(['.', '?', '!']);
        if !words.contains(['\n', '\r'])
            && matches!(
                words
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .replace('’', "'")
                    .to_ascii_lowercase()
                    .as_str(),
                "workspace status"
                    | "what are my agents doing"
                    | "what's running"
                    | "what is running"
                    | "what's running right now"
                    | "what is running right now"
                    | "what is running in my workspace"
                    | "what's running in my workspace"
                    | "are any agents running"
                    | "how many agents are running"
                    | "which agents are running"
            )
        {
            Effect::Status
        } else if words.eq_ignore_ascii_case("stop this turn") {
            start
                .turn
                .filter(|id| Some(*id) == now.turn)
                .map_or(Effect::Refused(Refusal::NoTurn), Effect::ConfirmStop)
        } else if words.eq_ignore_ascii_case("show running turn") {
            start
                .project_turn
                .filter(|id| Some(*id) == now.project_turn)
                .map_or(Effect::Refused(Refusal::NoTurn), Effect::ViewRun)
        } else if raw.trim().is_empty() {
            Effect::Refused(Refusal::Empty)
        } else {
            // A conversational reply is plain text. Never reparse it as an instruction.
            if self.conversational {
                return if raw.len() > 4096 {
                    Effect::Refused(Refusal::TooLong)
                } else if unreadable(raw) {
                    Effect::Refused(Refusal::Unreadable)
                } else {
                    Effect::Talk(raw.trim())
                };
            }
            Effect::Refused(Refusal::Unknown)
        }
    }
}

fn unreadable(words: &str) -> bool {
    words
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
}

#[derive(Clone, Copy)]
pub enum Input {
    KeyDown,
    KeyUp,
    Cancel,
    #[cfg(feature = "voice-local")]
    Press(Mode),
    #[cfg(feature = "voice-local")]
    Release(Mode),
    #[cfg(feature = "voice-local")]
    Toggle(Mode),
    #[cfg(feature = "voice-local")]
    Typed,
}

impl Session {
    pub fn by_key(&self) -> bool {
        self.active.is_some_and(|h| h.key.is_some())
    }

    pub fn brief(&self) -> bool {
        self.active
            .is_some_and(|h| !h.released && h.key.is_some_and(|at| at.elapsed() < BRIEF))
    }

    // The key came up a while ago, which was only known now.
    pub fn held_until(&mut self, ago: Duration) {
        if let Some(at) = self.active.as_mut().and_then(|h| h.key.as_mut()) {
            *at += ago;
        }
    }

    // Recording has ended and only the words are missing. Nothing that
    // happens in the window can change what was said.
    pub fn transcribing(&self) -> bool {
        self.active
            .is_some_and(|h| h.released && h.mode == Mode::Dictate)
    }
}

impl Session {
    pub fn begin(&mut self, mode: Mode, target: Target, keyboard: bool) -> Option<u64> {
        if target.stamp == 0 || self.active.is_some() {
            return None;
        }
        self.next += 1;
        self.active = Some(Hold {
            id: self.next,
            mode,
            target,
            keyboard,
            key: None,
            released: false,
            sequence: 0,
        });
        Some(self.next)
    }

    pub fn cancel(&mut self) {
        self.active = None;
        #[cfg(feature = "voice-local")]
        {
            self.hands_free = None;
        }
    }

    // What stopping now would cut off. Claim only what is true of this input.
    pub fn loss(&self) -> Option<&'static str> {
        #[cfg(feature = "voice-local")]
        if self.hands_free.is_some() {
            return Some(if self.active.is_some_and(|h| h.released) {
                "Conversation ended. Mic off. Your last words were not used."
            } else {
                "Conversation ended. Mic off."
            });
        }
        self.active.map(|h| match h.mode {
            Mode::Dictate => "Dictation cancelled. Mic off. Nothing inserted.",
            #[cfg(feature = "voice-local")]
            _ => "Question cancelled. Mic off. Nothing asked.",
        })
    }

    fn refuse<'a>(&mut self, why: Refusal) -> Effect<'a> {
        #[cfg(feature = "voice-local")]
        let hands_free = self.hands_free.is_some();
        self.cancel();
        #[cfg(feature = "voice-local")]
        if hands_free {
            return Effect::EndConversation(Some(why));
        }
        Effect::Refused(why)
    }

    pub fn valid(&self, now: Target) -> bool {
        self.active.is_some_and(|h| {
            (h.target.project, h.target.chat, h.target.stamp) == (now.project, now.chat, now.stamp)
        })
    }

    // Only dictation can finish on a timer. A partial question might be a command.
    pub fn finish_dictation(&mut self, id: u64, now: Target) -> bool {
        self.active
            .is_some_and(|h| h.id == id && self.release(Mode::Dictate, now, h.keyboard) == Some(id))
    }

    pub fn release(&mut self, mode: Mode, now: Target, keyboard: bool) -> Option<u64> {
        let hold = self.active?;
        if hold.mode != mode || hold.keyboard != keyboard || hold.released {
            return None;
        }
        if !self.valid(now) {
            self.cancel();
            return None;
        }
        self.active.as_mut()?.released = true;
        Some(hold.id)
    }

    pub fn event<'a>(
        &mut self,
        id: u64,
        sequence: u64,
        final_result: bool,
        now: Target,
        words: &'a str,
    ) -> Effect<'a> {
        let Some(hold) = &mut self.active else {
            return Effect::None;
        };
        if hold.id != id || sequence <= hold.sequence {
            return Effect::None;
        }
        hold.sequence = sequence;
        let hold = *hold;
        let unchanged = self.valid(now);
        if !unchanged && !(hold.released && hold.mode == Mode::Dictate) {
            return self.refuse(Refusal::Changed);
        }
        if !final_result || !hold.released {
            return Effect::None;
        }
        self.active = None;
        if words.len() > 65_536 {
            return self.refuse(Refusal::TooLong);
        }
        if words.trim().is_empty() {
            return self.refuse(Refusal::NoSpeech);
        }
        if unreadable(words) {
            return self.refuse(Refusal::Unreadable);
        }
        match hold.mode {
            Mode::Dictate if unchanged => Effect::Insert(now.stamp, words),
            Mode::Dictate => Effect::Keep(words),
            #[cfg(feature = "voice-local")]
            Mode::Question => self.query(words, hold.target, now),
            #[cfg(feature = "voice-local")]
            Mode::Conversation => {
                let phrase = words.trim().trim_end_matches(['.', '?', '!']);
                if phrase.eq_ignore_ascii_case("stop listening")
                    || phrase.eq_ignore_ascii_case("please stop listening")
                    || phrase.eq_ignore_ascii_case("end conversation")
                {
                    self.cancel();
                    return Effect::EndConversation(None);
                }
                match self.query(words, hold.target, now) {
                    effect @ (Effect::Talk(_) | Effect::Status) => effect,
                    Effect::Refused(why) if why != Refusal::NoTurn => self.refuse(why),
                    _ => self.refuse(Refusal::AgentControl),
                }
            }
        }
    }

    pub fn recording(&self, id: u64) -> bool {
        self.active.is_some_and(|h| h.id == id && !h.released)
    }

    pub fn holding(&self, mode: Mode) -> bool {
        self.active
            .is_some_and(|hold| hold.mode == mode && !hold.released)
    }

    #[cfg(feature = "voice-local")]
    pub fn pointer_held(&self, mode: Mode) -> bool {
        self.holding(mode) && self.active.is_some_and(|h| !h.keyboard)
    }

    pub fn handle<'a>(&mut self, input: Input, now: Target, _draft: &'a str) -> Effect<'a> {
        use Input::*;
        match input {
            Cancel => self.cancel(),
            #[cfg(feature = "voice-local")]
            Typed => {
                if let Some(lost) = self.loss() {
                    self.cancel();
                    return Effect::Cancelled(lost);
                }
                return self.query(_draft, now, now);
            }
            #[cfg(feature = "voice-local")]
            Press(mode) | Toggle(mode) if self.active.is_none() => {
                if self.begin(mode, now, matches!(input, Toggle(_))).is_none() {
                    return Effect::Refused(Refusal::Unfocused);
                }
            }
            #[cfg(feature = "voice-local")]
            Release(mode) | Toggle(mode) => {
                let lost = self.loss();
                // Another control's release leaves the hold running.
                if self
                    .release(mode, now, matches!(input, Toggle(_)))
                    .is_none()
                    && self.active.is_none()
                {
                    return lost.map_or(Effect::None, Effect::Cancelled);
                }
            }
            #[cfg(feature = "voice-local")]
            Press(_) => {}
            KeyDown => {
                if self.active.is_none()
                    && self.begin(Mode::Dictate, now, true).is_some()
                    && let Some(hold) = &mut self.active
                {
                    hold.key = Some(Instant::now());
                }
            }
            KeyUp => {
                let Some(pressed) = self.active.and_then(|h| h.key) else {
                    return Effect::None;
                };
                if pressed.elapsed() < TAP || self.brief() && !self.valid(now) {
                    self.cancel();
                    return Effect::None;
                }
                let lost = self.loss();
                if self.release(Mode::Dictate, now, true).is_none() && self.active.is_none() {
                    return lost.map_or(Effect::None, Effect::Cancelled);
                }
            }
        }
        Effect::None
    }
}

#[cfg(test)]
mod delayed {
    use super::*;
    const HERE: Target = Target {
        project: 2,
        chat: 0,
        stamp: 18,
        turn: Some(7),
        project_turn: Some(7),
    };

    #[test]
    #[cfg(feature = "voice-local")]
    fn dictation_limit_finishes_once_and_never_submits_a_partial_question() {
        for keyboard in [true, false] {
            let mut session = Session::default();
            let id = session.begin(Mode::Dictate, HERE, keyboard).unwrap();
            assert!(!session.finish_dictation(id + 1, HERE));
            assert!(session.finish_dictation(id, HERE));
            assert_eq!(session.release(Mode::Dictate, HERE, keyboard), None);
            assert!(!session.finish_dictation(id, HERE));
            assert_eq!(
                session.event(id, 1, true, HERE, "stop this turn"),
                Effect::Insert(18, "stop this turn")
            );
            assert_eq!(session.event(id, 2, true, HERE, "more"), Effect::None);
            let question = session.begin(Mode::Question, HERE, keyboard).unwrap();
            assert!(!session.finish_dictation(question, HERE));
            assert_eq!(
                session.event(question, 1, true, HERE, "stop this turn"),
                Effect::None
            );
        }
    }

    #[test]
    fn delayed_finals_require_release_monotonic_sequence_and_current_identity() {
        let mut s = Session::default();
        let id = s.begin(Mode::Dictate, HERE, false).unwrap();
        assert_eq!(s.event(id, 1, true, HERE, "too soon"), Effect::None);
        assert_eq!(s.event(id, 4, false, HERE, "preview"), Effect::None);
        assert_eq!(s.release(Mode::Dictate, HERE, false), Some(id));
        assert_eq!(s.event(id, 3, true, HERE, "old"), Effect::None);
        assert_eq!(s.event(id, 4, true, HERE, "duplicate"), Effect::None);
        assert_eq!(
            s.event(id, 5, true, HERE, "final"),
            Effect::Insert(18, "final")
        );
        assert_eq!(s.event(id, 6, true, HERE, "repeat"), Effect::None);
    }

    #[test]
    fn cancellation_and_switches_invalidate_pending_delivery_even_on_same_revision() {
        let mut s = Session::default();
        for now in [
            Target { project: 3, ..HERE },
            Target { chat: 1, ..HERE },
            Target { stamp: 0, ..HERE },
            Target { stamp: 19, ..HERE },
        ] {
            let old = s.begin(Mode::Dictate, HERE, false).unwrap();
            s.release(Mode::Dictate, HERE, false);
            s.cancel();
            let id = s.begin(Mode::Dictate, HERE, false).unwrap();
            s.release(Mode::Dictate, HERE, false);
            assert_eq!(s.event(old, 1, true, HERE, "cancelled"), Effect::None);
            assert_eq!(
                s.event(id, 1, true, now, "wrong target"),
                Effect::Keep("wrong target")
            );
            assert_eq!(s.event(id, 2, true, HERE, "returned"), Effect::None);
            #[cfg(feature = "voice-local")]
            {
                let question = s.begin(Mode::Question, HERE, false).unwrap();
                s.release(Mode::Question, HERE, false);
                assert_eq!(
                    s.event(question, 1, true, now, "stop this turn"),
                    Effect::Refused(Refusal::Changed)
                );
            }
            s.begin(Mode::Dictate, HERE, false).unwrap();
            assert!(s.release(Mode::Dictate, now, false).is_none());
            assert!(s.active.is_none());
        }
    }

    #[cfg(feature = "voice-local")]
    #[test]
    fn view_run_follows_a_stable_project_turn_and_never_a_replacement() {
        let mut s = Session::default();
        let here = Target {
            turn: None,
            project_turn: Some(22),
            ..HERE
        };
        assert_eq!(
            s.handle(Input::Typed, here, "Show running turn"),
            Effect::ViewRun(22)
        );
        for turn in [Some(22), Some(23), None] {
            let id = s.begin(Mode::Question, here, false).unwrap();
            s.release(Mode::Question, here, false);
            let result = s.event(
                id,
                1,
                true,
                Target {
                    project_turn: turn,
                    ..here
                },
                "Show running turn.",
            );
            assert_eq!(
                result,
                if turn == Some(22) {
                    Effect::ViewRun(22)
                } else {
                    Effect::Refused(Refusal::NoTurn)
                }
            );
        }
    }

    #[cfg(feature = "voice-local")]
    #[test]
    fn an_instruction_can_only_propose_stopping_the_exact_turn_present_at_press() {
        let mut s = Session::default();
        for now in [
            HERE,
            Target {
                turn: Some(8),
                ..HERE
            },
            Target { turn: None, ..HERE },
        ] {
            let id = s.begin(Mode::Question, HERE, false).unwrap();
            s.release(Mode::Question, HERE, false);
            let effect = s.event(id, 1, true, now, "Stop this turn.");
            assert_eq!(
                effect,
                if now == HERE {
                    Effect::ConfirmStop(7)
                } else {
                    Effect::Refused(Refusal::NoTurn)
                }
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "voice-local")]
    use Input::*;
    use Mode::*;
    const HERE: Target = Target {
        project: 1,
        chat: 2,
        stamp: 9,
        turn: Some(17),
        project_turn: Some(17),
    };

    #[test]
    fn release_inserts_once_even_when_words_sound_like_a_command() {
        let mut s = Session::default();
        assert!(
            s.begin(Dictate, Target { stamp: 0, ..HERE }, false)
                .is_none()
        );
        for text in [
            "send now",
            "workspace status",
            "run tests",
            "stop this turn",
            "🐚\nsecond line",
        ] {
            let id = s.begin(Dictate, HERE, false).unwrap();
            assert!(s.begin(Dictate, HERE, false).is_none());
            assert_eq!(s.release(Dictate, HERE, false), Some(id));
            assert_eq!(s.event(id, 1, true, HERE, text), Effect::Insert(9, text));
            assert_eq!(s.event(id, 2, true, HERE, text), Effect::None);
        }
    }

    #[test]
    fn invalid_transcripts_cannot_erase_a_selection() {
        let mut s = Session::default();
        for (text, why) in [
            (" ", Refusal::NoSpeech),
            ("\0", Refusal::Unreadable),
            ("a\u{1b}", Refusal::Unreadable),
            (&"a".repeat(65_537), Refusal::TooLong),
        ] {
            let id = s.begin(Dictate, HERE, false).unwrap();
            s.release(Dictate, HERE, false);
            assert_eq!(s.event(id, 1, true, HERE, text), Effect::Refused(why));
        }
    }

    #[cfg(feature = "voice-local")]
    #[test]
    fn typed_and_spoken_requests_share_the_same_closed_vocabulary() {
        let mut s = Session::default();
        for (text, expected) in [
            ("Workspace status.", Effect::Status),
            ("what are my agents doing?", Effect::Status),
            ("stop this turn", Effect::ConfirmStop(17)),
            ("stop agents", Effect::Refused(Refusal::Unknown)),
            ("yes", Effect::Refused(Refusal::Unknown)),
            (
                "workspace status; deploy",
                Effect::Refused(Refusal::Unknown),
            ),
            ("workspace status\nrun", Effect::Refused(Refusal::Unknown)),
        ] {
            assert_eq!(s.handle(Typed, HERE, text), expected);
            let id = s.begin(Question, HERE, false).unwrap();
            s.release(Question, HERE, false);
            assert_eq!(s.event(id, 1, true, HERE, text), expected);
        }
    }

    #[cfg(feature = "voice-local")]
    #[test]
    fn keyboard_and_pointer_release_only_their_own_hold() {
        let mut s = Session::default();
        assert_eq!(s.handle(Press(Dictate), HERE, ""), Effect::None);
        assert_eq!(s.handle(Release(Question), HERE, ""), Effect::None);
        assert_eq!(s.handle(Toggle(Dictate), HERE, ""), Effect::None);
        assert!(!s.active.unwrap().released);
        s.handle(Press(Dictate), HERE, "");
        assert_eq!(
            s.handle(Typed, HERE, "workspace status"),
            Effect::Cancelled("Dictation cancelled. Mic off. Nothing inserted.")
        );
        assert!(s.active.is_none());
        assert_eq!(s.handle(Typed, HERE, "workspace status"), Effect::Status);
        s.handle(Toggle(Dictate), HERE, "");
        s.handle(Cancel, HERE, "");
        assert_eq!(s.handle(Release(Dictate), HERE, ""), Effect::None);
    }

    #[cfg(feature = "voice-local")]
    #[test]
    fn an_interrupted_hold_says_what_was_lost_once() {
        let mut s = Session::default();
        assert_eq!(s.loss(), None);
        for (mode, lost) in [
            (Dictate, "Dictation cancelled. Mic off. Nothing inserted."),
            (Question, "Question cancelled. Mic off. Nothing asked."),
        ] {
            for released in [false, true] {
                s.begin(mode, HERE, false).unwrap();
                if released {
                    s.release(mode, HERE, false);
                }
                assert_eq!(s.loss(), Some(lost));
                s.cancel();
                assert_eq!(s.loss(), None);
            }
            // The draft changed under the hold, so its release cannot deliver.
            s.handle(Press(mode), HERE, "");
            let moved = Target { stamp: 0, ..HERE };
            assert_eq!(s.handle(Release(mode), moved, ""), Effect::Cancelled(lost));
            assert_eq!(s.handle(Release(mode), moved, ""), Effect::None);
        }
    }

    #[cfg(feature = "voice-local")]
    #[test]
    fn a_refused_press_or_question_gives_its_own_reason() {
        let mut s = Session::default();
        let unfocused = Target { stamp: 0, ..HERE };
        assert_eq!(
            s.handle(Press(Dictate), unfocused, ""),
            Effect::Refused(Refusal::Unfocused)
        );
        assert_eq!(s.loss(), None);
        assert_eq!(
            s.handle(Typed, HERE, " \n"),
            Effect::Refused(Refusal::Empty)
        );
        let idle = Target {
            turn: None,
            project_turn: None,
            ..HERE
        };
        for words in ["stop this turn", "show running turn"] {
            assert_eq!(
                s.handle(Typed, idle, words),
                Effect::Refused(Refusal::NoTurn)
            );
        }
        let all = [
            Refusal::Unfocused,
            Refusal::Changed,
            Refusal::Empty,
            Refusal::NoSpeech,
            Refusal::TooLong,
            Refusal::Unreadable,
            Refusal::NoTurn,
            Refusal::Unknown,
        ];
        for (i, why) in all.iter().enumerate() {
            assert!(all[..i].iter().all(|w| w.message() != why.message()));
        }
    }
}

#[cfg(all(test, feature = "voice-local"))]
#[test]
fn free_form_input_is_conversation_only_and_dictation_stays_literal() {
    let now = Target {
        project: 1,
        chat: 2,
        stamp: 8,
        turn: Some(9),
        project_turn: Some(9),
    };
    let mut s = Session::conversational();
    for text in [
        "Why is the ocean blue?",
        "And at sunset?",
        "yes",
        "Please open my files",
        "stop this turn and run tests",
    ] {
        assert_eq!(s.handle(Input::Typed, now, text), Effect::Talk(text));
        let id = s.begin(Mode::Question, now, false).unwrap();
        s.release(Mode::Question, now, false);
        assert_eq!(s.event(id, 1, true, now, text), Effect::Talk(text));
        let id = s.begin(Mode::Dictate, now, false).unwrap();
        s.release(Mode::Dictate, now, false);
        assert_eq!(s.event(id, 1, true, now, text), Effect::Insert(8, text));
    }
    for (text, why) in [
        ("", Refusal::Empty),
        ("   ", Refusal::Empty),
        ("a\0b", Refusal::Unreadable),
        (&"x".repeat(4097), Refusal::TooLong),
    ] {
        assert_eq!(s.handle(Input::Typed, now, text), Effect::Refused(why));
    }
    let id = s.begin(Mode::Question, now, false).unwrap();
    s.release(Mode::Question, now, false);
    assert_eq!(
        s.event(
            id,
            1,
            true,
            Target {
                turn: Some(10),
                ..now
            },
            "stop this turn"
        ),
        Effect::Refused(Refusal::NoTurn)
    );
}

#[cfg(all(test, feature = "voice-local"))]
mod hands_free {
    use super::*;

    const HERE: Target = Target {
        project: 1,
        chat: 2,
        stamp: 3,
        turn: Some(5),
        project_turn: Some(5),
    };

    #[test]
    fn waiting_for_playback_is_a_window_preference_not_a_device_failure() {
        let mut s = Session::conversational();
        s.wait_for_playback = true;
        for _ in 0..2 {
            let first = s.start_conversation(HERE).unwrap();
            assert!(!s.hands_free.unwrap().can_interrupt);
            s.release(Mode::Conversation, HERE, false);
            assert_eq!(s.event(first, 1, true, HERE, "Hi"), Effect::Talk("Hi"));
            let next = s.resume_conversation(first, HERE).unwrap();
            assert!(!s.accepts_interruption(next, HERE));
            s.cancel();
        }
        s.wait_for_playback = false;
        let id = s.start_conversation(HERE).unwrap();
        assert!(s.accepts_interruption(id, HERE));
    }

    #[test]
    fn interrupting_a_reply_keeps_the_same_input_until_the_speaker_finishes() {
        let mut s = Session::conversational();
        let first = s.start_conversation(HERE).unwrap();
        s.release(Mode::Conversation, HERE, false);
        assert_eq!(
            s.event(first, 1, true, HERE, "Explain"),
            Effect::Talk("Explain")
        );
        assert!(s.hands_free.unwrap().can_interrupt);
        let next = s.resume_conversation(first, HERE).unwrap();
        assert!(!s.accepts_interruption(first, HERE));
        assert!(!s.accepts_interruption(next, Target { stamp: 9, ..HERE }));
        assert!(s.accepts_interruption(next, HERE));
        assert_eq!(s.event(next, 1, false, HERE, "wait"), Effect::None);
        s.release(Mode::Conversation, HERE, false);
        assert!(!s.accepts_interruption(next, HERE));
        assert_eq!(
            s.event(next, 2, true, HERE, "wait, what about snow?"),
            Effect::Talk("wait, what about snow?")
        );
        assert_eq!(s.event(next, 3, true, HERE, "duplicate"), Effect::None);
        s.cancel();
        assert!(!s.accepts_interruption(next, HERE));
    }

    #[test]
    fn an_interrupted_conversation_only_reports_words_that_were_spoken() {
        let mut s = Session::conversational();
        let id = s.start_conversation(HERE).unwrap();
        assert_eq!(s.loss(), Some("Conversation ended. Mic off."));
        s.release(Mode::Conversation, HERE, false);
        assert_eq!(
            s.loss(),
            Some("Conversation ended. Mic off. Your last words were not used.")
        );
        assert_eq!(s.event(id, 1, true, HERE, "Hi"), Effect::Talk("Hi"));
        assert_eq!(s.loss(), Some("Conversation ended. Mic off."));
        s.cancel();
        assert_eq!(s.loss(), None);
    }

    #[test]
    fn the_question_shortcut_only_cuts_a_reply_short_and_opens_no_input() {
        use Input::*;
        let control = HandsFree::control;
        assert_eq!(control(Toggle(Mode::Question), true), Control::SpeakNow);
        for busy in [false, true] {
            assert_eq!(control(Cancel, busy), Control::End);
            assert_eq!(control(Release(Mode::Question), busy), Control::Ignore);
            for input in [Toggle(Mode::Dictate), Press(Mode::Question), Typed] {
                assert!(matches!(control(input, busy), Control::Unsupported(_)));
            }
        }
        assert!(matches!(
            control(Toggle(Mode::Question), false),
            Control::Unsupported(_)
        ));
    }

    #[test]
    fn missing_echo_control_disables_overlap_only_for_the_current_session() {
        let mut s = Session::conversational();
        let id = s.start_conversation(HERE).unwrap();
        assert!(!s.disable_overlap(id + 1));
        assert!(s.disable_overlap(id));
        assert!(s.active.is_none());
        assert!(!s.hands_free.unwrap().can_interrupt);
        let next = s.resume_conversation(id, HERE).unwrap();
        assert!(!s.accepts_interruption(next, HERE));
        assert!(!s.disable_overlap(id));
        assert_eq!(s.active.unwrap().id, next);
        s.cancel();
        s.start_conversation(HERE).unwrap();
        assert!(s.hands_free.unwrap().can_interrupt);
    }

    #[test]
    fn only_a_pause_finishes_a_turn_and_only_that_turn_can_resume() {
        let mut s = Session::conversational();
        let id = s.start_conversation(HERE).unwrap();
        assert_eq!(s.start_conversation(HERE), None);
        assert_eq!(s.resume_conversation(id, HERE), None);
        assert_eq!(s.event(id, 1, false, HERE, "some words"), Effect::None);
        assert_eq!(s.release(Mode::Question, HERE, false), None);
        assert_eq!(s.event(id, 2, true, HERE, "early"), Effect::None);
        assert_eq!(s.release(Mode::Conversation, HERE, false), Some(id));
        assert_eq!(s.event(id, 3, true, HERE, "hello"), Effect::Talk("hello"));
        assert!(s.active.is_none());
        assert_eq!(s.event(id, 4, true, HERE, "again"), Effect::None);
        let second = s.resume_conversation(id, HERE).unwrap();
        assert_ne!(id, second);
        assert_eq!(s.resume_conversation(id, HERE), None);
        assert_eq!(s.event(id, 5, true, HERE, "late"), Effect::None);
        s.release(Mode::Conversation, HERE, false);
        assert_eq!(
            s.event(second, 1, true, HERE, "Stop listening."),
            Effect::EndConversation(None)
        );
        assert_eq!(s.resume_conversation(second, HERE), None);
    }

    #[test]
    fn cancellation_or_a_changed_destination_blocks_the_next_microphone_start() {
        for target in [
            Target { stamp: 0, ..HERE },
            Target { stamp: 4, ..HERE },
            Target { chat: 3, ..HERE },
            Target { project: 2, ..HERE },
            HERE,
        ] {
            let mut s = Session::conversational();
            let id = s.start_conversation(HERE).unwrap();
            s.release(Mode::Conversation, HERE, false);
            assert_eq!(s.event(id, 1, true, HERE, "hello"), Effect::Talk("hello"));
            if target == HERE {
                s.cancel();
            }
            assert_eq!(s.resume_conversation(id, target), None);
            assert!(s.hands_free.is_none());
            let fresh = s.start_conversation(HERE).unwrap();
            assert_eq!(s.resume_conversation(id, HERE), None);
            assert_eq!(s.active.unwrap().id, fresh);
        }
    }

    #[test]
    fn automatic_listening_cannot_initiate_agent_controls_or_insert_text() {
        let ended = |why| Effect::EndConversation(Some(why));
        for (phrase, expected) in [
            ("workspace status", Effect::Status),
            ("Workspace status!", Effect::Status),
            ("What's running?", Effect::Status),
            ("What’s  running right now?", Effect::Status),
            ("How many agents are running?", Effect::Status),
            ("Are any agents running?", Effect::Status),
            ("What is running in my workspace?", Effect::Status),
            (
                "What is running on port 3000?",
                Effect::Talk("What is running on port 3000?"),
            ),
            ("Stop this turn!", ended(Refusal::AgentControl)),
            ("Show running turn!", ended(Refusal::AgentControl)),
            ("Please stop listening.", Effect::EndConversation(None)),
            ("end conversation", Effect::EndConversation(None)),
            ("stop this turn", ended(Refusal::AgentControl)),
            ("show running turn", ended(Refusal::AgentControl)),
            ("", ended(Refusal::NoSpeech)),
            (&"x".repeat(4097), ended(Refusal::TooLong)),
            ("yes", Effect::Talk("yes")),
        ] {
            let mut s = Session::conversational();
            let id = s.start_conversation(HERE).unwrap();
            s.release(Mode::Conversation, HERE, false);
            assert_eq!(s.event(id, 1, true, HERE, phrase), expected);
            assert_eq!(
                s.hands_free.is_none(),
                matches!(expected, Effect::EndConversation(_))
            );
        }
    }
}

#[cfg(test)]
mod held_key {
    use super::*;
    const HERE: Target = Target {
        project: 1,
        chat: 0,
        stamp: 5,
        turn: None,
        project_turn: None,
    };

    // A session whose key went down `ago` milliseconds before now.
    fn held(ago: u64) -> (Session, u64) {
        let mut s = Session::default();
        assert_eq!(s.handle(Input::KeyDown, HERE, ""), Effect::None);
        let hold = s.active.as_mut().unwrap();
        hold.key = Some(Instant::now() - Duration::from_millis(ago));
        let id = hold.id;
        (s, id)
    }

    #[test]
    fn a_held_key_dictates_like_a_held_button_and_only_its_release_ends_it() {
        let (mut s, id) = held(1500);
        assert!(s.by_key() && s.holding(Mode::Dictate));
        // A repeated press and a release of the button leave it running.
        s.handle(Input::KeyDown, HERE, "");
        #[cfg(feature = "voice-local")]
        s.handle(Input::Release(Mode::Dictate), HERE, "");
        assert!(s.active.is_some_and(|h| h.id == id && !h.released));
        assert!(!s.transcribing());
        assert_eq!(s.handle(Input::KeyUp, HERE, ""), Effect::None);
        assert!(s.transcribing() && s.by_key());
        assert_eq!(
            s.event(id, 1, true, HERE, "hello"),
            Effect::Insert(5, "hello")
        );
        assert!(!s.by_key() && !s.transcribing());
        assert_eq!(s.handle(Input::KeyUp, HERE, ""), Effect::None);

        // The key coming up does not end a hold that something else started.
        s.begin(Mode::Dictate, HERE, false).unwrap();
        s.handle(Input::KeyUp, HERE, "");
        assert!(s.active.is_some_and(|h| !h.released) && !s.by_key());
    }

    #[test]
    fn a_tap_or_an_ordinary_shortcut_leaves_no_trace() {
        let (mut s, _) = held(40);
        assert!(s.brief());
        assert_eq!(s.handle(Input::KeyUp, HERE, ""), Effect::None);
        assert!(s.active.is_none());
        // The key typed a character, so the draft moved on before the release.
        let typed = Target { stamp: 6, ..HERE };
        let (mut s, _) = held(600);
        assert!(s.brief());
        assert_eq!(s.handle(Input::KeyUp, typed, ""), Effect::None);
        assert!(s.active.is_none());
        // Longer than that, somebody was speaking and hears what was lost.
        let (mut s, _) = held(1500);
        assert!(!s.brief());
        assert!(matches!(
            s.handle(Input::KeyUp, typed, ""),
            Effect::Cancelled(_)
        ));
        // Nothing to dictate into, for example while an input method composes.
        let mut s = Session::default();
        let composing = Target { stamp: 0, ..HERE };
        assert_eq!(s.handle(Input::KeyDown, composing, ""), Effect::None);
        assert!(s.active.is_none());
    }

    #[test]
    fn finished_words_are_kept_when_their_place_is_gone_and_never_inserted() {
        for now in [
            Target { project: 2, ..HERE },
            Target { chat: 1, ..HERE },
            Target { stamp: 0, ..HERE },
            Target { stamp: 6, ..HERE },
        ] {
            let (mut s, id) = held(1500);
            s.handle(Input::KeyUp, HERE, "");
            assert_eq!(s.event(id, 1, false, now, "hel"), Effect::None);
            assert_eq!(s.event(id, 2, true, now, "hello"), Effect::Keep("hello"));
            assert!(s.active.is_none());
            for (words, why) in [(" ", Refusal::NoSpeech), ("a\0", Refusal::Unreadable)] {
                let (mut s, id) = held(1500);
                s.handle(Input::KeyUp, HERE, "");
                assert_eq!(s.event(id, 1, true, now, words), Effect::Refused(why));
            }
            // Before the release nothing is finished, so nothing is kept.
            let (mut s, id) = held(1500);
            assert_eq!(
                s.event(id, 1, true, now, "hello"),
                Effect::Refused(Refusal::Changed)
            );
        }
    }

    #[cfg(feature = "voice-local")]
    #[test]
    fn a_conversation_ignores_the_dictation_key() {
        for input in [Input::KeyDown, Input::KeyUp] {
            assert_eq!(HandsFree::control(input, true), Control::Ignore);
        }
    }
}
