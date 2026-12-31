//! Hold one key in the prompt to dictate. Another key pressed with it means
//! that it was part of a shortcut or of a character being typed.
use crate::voice::{Input, Mode};
use crate::writing::{SPELLINGS, Style};
use crate::*;
use gpui::{Div, KeyUpEvent, Keystroke, Modifiers, ModifiersChangedEvent};
use std::time::{Duration, Instant};

// A modifier pressed alone can't clash with a system shortcut. Linux doesn't
// report which of the two was pressed, and the left one is used too often.
pub(crate) const ALONE: bool = cfg!(any(axio_apple_voice, windows));

#[cfg(axio_apple_voice)]
unsafe extern "C" {
    fn axio_right_option() -> bool;
    fn axio_control_space_taken() -> bool;
    fn axio_dictation_key_held() -> bool;
}

fn right_key() -> bool {
    #[cfg(axio_apple_voice)]
    // SAFETY: reads the event that AppKit is delivering on the main thread.
    unsafe {
        axio_right_option()
    }
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn GetKeyState(key: i32) -> i16;
        }
        const VK_RCONTROL: i32 = 0xa3;
        // SAFETY: reads this thread's keyboard state and takes no pointer.
        unsafe { GetKeyState(VK_RCONTROL) < 0 }
    }
    #[cfg(not(any(axio_apple_voice, windows)))]
    false
}

// Whether the system acts on Ctrl+Space before Axio can see it.
fn taken_by_system() -> bool {
    #[cfg(axio_apple_voice)]
    // SAFETY: copies the current system shortcuts and takes no pointer.
    unsafe {
        axio_control_space_taken()
    }
    #[cfg(not(axio_apple_voice))]
    false
}

// Whether a key that can end a hold is really down. An event can go to another
// app, and the microphone must not stay on because of it. Linux has no answer.
fn held(space: bool) -> bool {
    if cfg!(feature = "navigation-trial") {
        return true;
    }
    #[cfg(axio_apple_voice)]
    {
        let _ = space;
        // SAFETY: reads the state of the keyboard and takes no pointer.
        unsafe { axio_dictation_key_held() }
    }
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn GetAsyncKeyState(key: i32) -> i16;
        }
        const VK_CONTROL: i32 = 0x11;
        const VK_RCONTROL: i32 = 0xa3;
        let key = if space { VK_CONTROL } else { VK_RCONTROL };
        // SAFETY: reads the state of the keyboard and takes no pointer.
        unsafe { GetAsyncKeyState(key) < 0 }
    }
    #[cfg(not(any(axio_apple_voice, windows)))]
    {
        let _ = space;
        true
    }
}

// GPUI on X11 drops the release of Space when Control comes up with it. The end
// of Control then has to end the hold, and GPUI reports that only if it has said
// here that Control is down.
fn loses_releases(cx: &gpui::App) -> bool {
    cfg!(target_os = "linux") && cx.compositor_name() == "X11"
}

#[derive(Debug, PartialEq)]
enum Change {
    Ignore,
    Press,
    Release,
    // Another modifier joined the key, so this is a shortcut.
    Leave,
}

// What a change of modifiers means for the key. `control` says which modifier
// belongs to it, and `right` whether the key that can be held alone is down.
fn change(before: Modifiers, now: Modifiers, holding: bool, control: bool, right: bool) -> Change {
    let own = if control { now.control } else { now.alt };
    let alone = own && now.number_of_modifiers() == 1;
    let joined = Modifiers {
        control: now.control && !control,
        alt: now.alt && control,
        ..now
    };
    match (holding, alone) {
        (true, true) => Change::Ignore,
        // The key that sends can begin before this one is up, and has to wait
        // for the words. Any other key still makes it a shortcut.
        (true, false) if own && joined == SENDS => Change::Ignore,
        (true, false) if own => Change::Leave,
        (true, false) => Change::Release,
        (false, true) if right && before.number_of_modifiers() == 0 => Change::Press,
        (false, _) => Change::Ignore,
    }
}

// Another modifier can be the first to tell that Control is down already.
fn control_went_down(before: Modifiers, now: Modifiers) -> bool {
    let one_more = now.number_of_modifiers() == before.number_of_modifiers() + 1;
    one_more && now.control && !before.control
}

// The dictation key repeats while it is held, and Escape has its own binding
// that cancels. The key that sends waits for what is said, unless it began as
// a shortcut with the same modifier. Every other key makes the hold a shortcut.
fn another(pressed: &Keystroke, space: bool, brief: bool) -> bool {
    let own = space && pressed.key == "space";
    let sends = pressed.key == "enter" && pressed.modifiers == SENDS && (space || !brief);
    !own && !sends && pressed.key != "escape" && !pressed.is_modifier_key()
}

const SENDS: Modifiers = Modifiers {
    control: !cfg!(target_os = "macos"),
    platform: cfg!(target_os = "macos"),
    alt: false,
    shift: false,
    function: false,
};

// X11 reports the repeats of a held key as releases and presses. GPUI joins
// each pair, but not when the two arrive apart, so a release counts only when
// no press follows it.
const REPEATS_COME_APART: bool = cfg!(target_os = "linux");
const APART: Duration = Duration::from_millis(30);
// Once Control is up, a Space that was silent for longer than it takes to
// start repeating, or to go on, is a new one.
const FIRST_REPEAT: Duration = Duration::from_secs(1);
const NEXT_REPEAT: Duration = Duration::from_millis(250);

#[derive(Debug, PartialEq)]
enum Press {
    First,
    Repeat,
    // Space on its own, which belongs in the draft.
    Typed,
}

/// Space, from the press that made it part of the dictation key until it
/// comes up. On X11 GPUI drops its release if Control comes up right after.
#[derive(Default)]
pub struct Space {
    pressed: Option<Instant>,
    repeats: bool,
    control_up: bool,
    // Control went down here, not before the prompt had the keyboard.
    control_seen: bool,
    // Counts releases, so that a later press can take back the last one.
    releases: u64,
    rising: bool,
}

impl Space {
    pub fn down(&self) -> bool {
        self.pressed.is_some()
    }

    fn press(&mut self, control: bool, now: Instant) -> Press {
        let silence = if self.repeats {
            NEXT_REPEAT
        } else {
            FIRST_REPEAT
        };
        let held = self
            .pressed
            .is_some_and(|at| !self.control_up || !control && now - at < silence);
        if held {
            self.pressed = Some(now);
            self.repeats = true;
            self.rising = false;
            return Press::Repeat;
        }
        self.reset();
        if !control {
            return Press::Typed;
        }
        self.pressed = Some(now);
        Press::First
    }

    // It began no hold, but it is down and repeats once Control is up. X11 may
    // tell neither when that is nor when both came up, so only the silence can.
    fn refuse(&mut self, now: Instant) {
        let repeats = self.down();
        self.reset();
        self.repeats = repeats;
        self.control_up = true;
        self.pressed = Some(now);
    }

    fn release(&mut self) -> u64 {
        self.releases += 1;
        self.rising = true;
        self.releases
    }

    // Whether no press has taken back the release.
    fn came_up(&mut self, release: u64) -> bool {
        let up = self.down() && self.rising && self.releases == release;
        if up {
            self.reset();
        }
        up
    }

    pub fn reset(&mut self) {
        *self = Self {
            releases: self.releases,
            control_seen: self.control_seen,
            ..Self::default()
        };
    }
}

impl Axio {
    pub fn uses_space(&self) -> bool {
        self.space_key || !ALONE
    }

    pub fn dictation_key(&self) -> &'static str {
        if self.uses_space() {
            "Ctrl+Space"
        } else {
            keys::hint("right Option", "right Ctrl")
        }
    }

    // Appended to the key context of the prompt that has the key.
    pub fn key_context(&self) -> &'static str {
        match (self.uses_space(), self.space.down()) {
            (true, true) => " SpaceKey SpaceDown",
            (true, false) => " SpaceKey",
            _ => "",
        }
    }

    /// Whether the chosen key is one that the system takes first. macOS needs
    /// 2 ms to answer.
    pub fn space_taken(&self) -> bool {
        self.uses_space() && taken_by_system()
    }

    pub fn add_dictation_key(&self, taken: bool, add: &mut impl FnMut(&str, &str, Command)) {
        if ALONE {
            add(
                "Dictation key",
                match self.uses_space() {
                    true if taken => "Ctrl+Space, used by macOS",
                    true => "Ctrl+Space",
                    false => keys::hint("Right Option", "Right Ctrl"),
                },
                Command::Voice(voice::Command::ToggleKey),
            );
        }
    }

    pub fn toggle_dictation_key(&mut self) {
        self.space_key = !self.space_key;
        self.space.reset();
        self.look_outside();
        let key = self.dictation_key();
        if self.space_key && taken_by_system() {
            self.tell("macOS already uses Ctrl+Space, often to switch the input source, so Axio may not receive it. Change it in System Settings → Keyboard → Keyboard Shortcuts, or use right Option.");
        } else {
            self.tell(format!("Hold {key} in the prompt to dictate."));
        }
        self.keep(&["space_key"]);
    }

    pub fn toggle_dictation_style(&mut self) {
        let symbols = self.writing.style == Style::Sentences;
        self.writing.style = if symbols {
            Style::Symbols
        } else {
            Style::Sentences
        };
        self.tell(if symbols {
            "Dictation writes commands and code. Say symbols by name, such as “dash dash all”."
        } else {
            "Dictation writes sentences."
        });
        self.keep(&["symbols"]);
    }

    pub fn next_spelling(&mut self) {
        let at = SPELLINGS
            .iter()
            .position(|(spelling, _)| *spelling == self.writing.spelling)
            .unwrap_or(0);
        let (spelling, name) = SPELLINGS[(at + 1) % SPELLINGS.len()];
        self.writing.spelling = spelling;
        self.tell(format!("Dictation uses {name} spelling."));
        self.keep(&["spelling"]);
    }

    pub fn key_held(&self) -> bool {
        held(self.uses_space())
    }

    fn holding_key(&self) -> bool {
        self.voice.by_key() && self.voice.holding(Mode::Dictate)
    }

    fn modifiers_changed(&mut self, now: Modifiers, window: &mut Window, cx: &mut Context<Self>) {
        let before = std::mem::replace(&mut self.modifiers, now);
        self.space.control_up |= before.control && !now.control;
        self.space.control_seen |= control_went_down(before, now);
        let space = self.uses_space();
        let control = space || !cfg!(target_os = "macos");
        let right = !space && right_key();
        match change(before, now, self.holding_key(), control, right) {
            Change::Ignore => {}
            Change::Press => self.key_goes_down(window, cx),
            Change::Release => self.act(
                Command::Voice(voice::Command::Input(Input::KeyUp)),
                window,
                cx,
            ),
            Change::Leave => self.leave_key(cx),
        }
    }

    // The key can be the first part of a shortcut that sends. A command drops
    // the file that is still being looked at, and the message would go without.
    fn key_goes_down(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.path_drop.is_some() {
            self.tell("Still adding the file.");
            cx.notify();
        } else {
            self.act(
                Command::Voice(voice::Command::Input(Input::KeyDown)),
                window,
                cx,
            );
        }
    }

    fn leave_key(&mut self, cx: &mut Context<Self>) {
        self.drop_voice();
        cx.notify();
    }

    /// The keyboard went somewhere else, where these keys can come up.
    pub fn leave_keys(&mut self) {
        self.space.reset();
        self.space.control_seen = false;
        self.modifiers = Modifiers::default();
    }

    /// The prompt lost the keyboard, for example to a click. On Linux nothing
    /// tells whether a key is still down, and only the prompt hears it come up.
    /// So a hold ends here, or the next one would pass for a part of it.
    pub fn leave_prompt(&mut self, cx: &mut Context<Self>) {
        if cfg!(target_os = "linux") {
            if self.holding_key() {
                self.leave_key(cx);
            }
            self.leave_keys();
        }
    }

    // A listener would never hear of a key that is bound to a shortcut, and the
    // microphone would stay on.
    pub fn end_with_other_keys(prompt: &Editor, window: &mut Window, cx: &mut Context<Self>) {
        let focus = prompt.view.focus_handle(cx);
        cx.on_blur(&focus, window, |app, _, cx| app.leave_prompt(cx))
            .detach();
        let this = cx.weak_entity();
        cx.intercept_keystrokes(move |event, _, cx| {
            let _ = this.update(cx, |app, cx| {
                // Once it records, the draft waits for what is said.
                let brief = app.voice.brief() && !app.recording;
                if app.holding_key() && another(&event.keystroke, app.uses_space(), brief) {
                    app.leave_key(cx);
                }
            });
        })
        .detach();
    }

    pub fn hold_to_dictate(&self, prompt: Div, cx: &mut Context<Self>) -> Div {
        prompt
            .on_modifiers_changed(
                cx.listener(|app, event: &ModifiersChangedEvent, window, cx| {
                    app.modifiers_changed(event.modifiers, window, cx);
                }),
            )
            // A held key repeats. Only its first press starts a recording.
            .on_action(cx.listener(|app, _: &HoldDictate, window, cx| {
                if loses_releases(cx) && !app.space.control_seen {
                    // A repeat can still arrive after the window went back.
                    if app.can_dictate(window, cx) {
                        app.space.refuse(Instant::now());
                        app.tell("Let go and press Ctrl+Space again.");
                        cx.notify();
                    }
                    return;
                }
                if app.space.press(true, Instant::now()) == Press::First {
                    app.key_goes_down(window, cx);
                }
            }))
            .on_action(cx.listener(|app, _: &HeldSpace, _, cx| {
                if app.space.press(false, Instant::now()) == Press::Typed {
                    cx.notify();
                    cx.propagate();
                }
            }))
            .on_key_up(cx.listener(|app, event: &KeyUpEvent, window, cx| {
                if event.keystroke.key != "space" || !app.space.down() {
                    return;
                }
                let release = app.space.release();
                if !REPEATS_COME_APART {
                    app.space_up(release, Duration::ZERO, window, cx);
                    return;
                }
                cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(APART).await;
                    let _ = this.update_in(cx, |app, window, cx| {
                        app.space_up(release, APART, window, cx)
                    });
                })
                .detach();
            }))
    }

    fn space_up(
        &mut self,
        release: u64,
        waited: Duration,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.space.came_up(release) {
            return;
        }
        if self.holding_key() {
            self.voice.held_until(waited);
            self.act(
                Command::Voice(voice::Command::Input(Input::KeyUp)),
                window,
                cx,
            );
        } else {
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shortcut_ends_a_hold_but_the_key_itself_and_escape_do_not() {
        let another =
            |key: &'static str, space| another(&Keystroke::parse(key).unwrap(), space, true);
        for key in ["ctrl-a", "ctrl-s", "ctrl-shift-enter", "alt-left", "x"] {
            assert!(another(key, true) && another(key, false), "{key}");
        }
        for key in ["escape", "ctrl-escape", "alt-escape", "shift", "control"] {
            assert!(!another(key, true) && !another(key, false), "{key}");
        }
        for key in ["ctrl-space", "space"] {
            assert!(!another(key, true) && another(key, false), "{key}");
        }
    }

    #[test]
    fn the_key_that_sends_waits_for_what_is_said() {
        let send = Keystroke::parse(keys::hint("cmd-enter", "ctrl-enter")).unwrap();
        assert!(!another(&send, true, true) && !another(&send, true, false));
        // The right Ctrl key alone also begins Ctrl+Enter.
        assert!(another(&send, false, true) && !another(&send, false, false));
    }

    #[test]
    fn a_repeat_that_arrives_in_two_parts_does_not_let_go() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut space = Space::default();
        assert_eq!(space.press(true, at(0)), Press::First);
        let early = space.release();
        assert_eq!(space.press(true, at(660)), Press::Repeat);
        assert!(!space.came_up(early) && space.down());
        let again = space.release();
        assert!(!space.came_up(early) && space.came_up(again) && !space.down());
        // Nothing is left to come up twice, and the next hold is a new one.
        assert!(!space.came_up(again));
        assert_eq!(space.press(true, at(700)), Press::First);
    }

    #[test]
    fn a_lost_release_neither_ignores_the_next_hold_nor_eats_a_typed_space() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let held = || {
            let mut space = Space::default();
            assert_eq!(space.press(true, at(0)), Press::First);
            assert_eq!(space.press(true, at(660)), Press::Repeat);
            space.control_up = true;
            space
        };
        // Space can still be down when Control comes up.
        assert_eq!(held().press(false, at(700)), Press::Repeat);
        assert_eq!(held().press(true, at(700)), Press::First);
        let mut space = held();
        assert_eq!(space.press(false, at(1200)), Press::Typed);
        assert!(!space.down());
        // It had not begun to repeat, so its first repeat may be on its way.
        let mut space = Space::default();
        assert_eq!(space.press(true, at(0)), Press::First);
        space.control_up = true;
        assert_eq!(space.press(false, at(600)), Press::Repeat);
        // After a shortcut the key is still held, and must not start again.
        let mut space = Space::default();
        assert_eq!(space.press(true, at(0)), Press::First);
        assert_eq!(space.press(true, at(700)), Press::Repeat);
        assert_eq!(space.press(true, at(740)), Press::Repeat);
        assert_eq!(space.press(true, at(3000)), Press::Repeat);
    }

    #[test]
    fn the_space_of_a_refused_hold_writes_nothing_and_ends_no_later_one() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        // Control comes up first, before Space repeats or after.
        for refused in [&[0][..], &[0, 500, 530]] {
            let mut space = Space::default();
            for ms in refused {
                space.refuse(at(*ms));
            }
            let last = refused.last().unwrap();
            for ms in [last + 30, last + 60] {
                assert_eq!(space.press(false, at(ms)), Press::Repeat, "{ms}");
            }
            let release = space.release();
            assert!(space.came_up(release) && !space.down());
            assert_eq!(space.press(false, at(last + 200)), Press::Typed);
        }
        // X11 lost the release of Space.
        let mut space = Space::default();
        space.refuse(at(0));
        assert_eq!(space.press(true, at(90)), Press::First, "a hold was lost");
        for repeats in [false, true] {
            let mut space = Space::default();
            space.refuse(at(0));
            if repeats {
                space.refuse(at(30));
            }
            let later = if repeats { 300 } else { 1100 };
            assert_eq!(space.press(false, at(later)), Press::Typed);
        }
    }

    #[test]
    fn control_counts_as_pressed_here_only_if_it_went_down_itself() {
        let none = Modifiers::default();
        let control = Modifiers::control();
        let shift = Modifiers::shift();
        let both = Modifiers {
            shift: true,
            ..control
        };
        assert!(control_went_down(none, control) && control_went_down(shift, both));
        for (before, now) in [
            (none, both),
            (control, both),
            (both, control),
            (none, shift),
        ] {
            assert!(!control_went_down(before, now), "{before:?} to {now:?}");
        }
    }

    #[test]
    fn the_key_must_be_pressed_alone_and_ends_with_its_own_release() {
        let none = Modifiers::default();
        let alt = Modifiers::alt();
        let control = Modifiers::control();
        let shifted = Modifiers { shift: true, ..alt };
        for (own, is_control) in [(alt, false), (control, true)] {
            let change =
                |before, now, holding, right| change(before, now, holding, is_control, right);
            assert_eq!(change(none, own, false, true), Change::Press);
            // The other key of the pair, or no key of its own on this system.
            assert_eq!(change(none, own, false, false), Change::Ignore);
            assert_eq!(change(own, none, true, false), Change::Release);
            assert_eq!(change(own, none, false, false), Change::Ignore);
            assert_eq!(change(own, own, true, true), Change::Ignore);
        }
        let sends = Modifiers {
            platform: true,
            ..alt
        };
        let joins = change(alt, sends, true, false, true);
        assert_eq!(joins == Change::Ignore, cfg!(target_os = "macos"));
        let command = Modifiers {
            platform: true,
            ..none
        };
        let up = change(sends, command, true, false, true);
        assert_eq!(up, Change::Release, "what was said is lost");
        let shift = Modifiers {
            shift: true,
            ..sends
        };
        assert_eq!(change(alt, shift, true, false, true), Change::Leave);
        assert_eq!(change(none, shifted, false, false, true), Change::Ignore);
        assert_eq!(change(alt, shifted, true, false, true), Change::Leave);
        // Letting go of Shift must not turn a shortcut into a recording.
        assert_eq!(change(shifted, alt, false, false, true), Change::Ignore);
        // Control and Alt together type characters on some layouts.
        let typing = Modifiers {
            control: true,
            ..alt
        };
        assert_eq!(change(none, typing, false, true, true), Change::Ignore);
    }
}
