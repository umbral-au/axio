//! When a press of a key or the mouse began, and whether it is a new one.
use gpui::{App, ClickEvent, Global, InteractiveElement, KeyDownEvent, KeyUpEvent, MouseButton};
use std::time::{Duration, Instant};

mod mouse;
mod reader;
mod since;
pub use mouse::{began, mouse_went_down};
pub use reader::*;
pub use since::Since;

/// The longest press of a key that is not a hold.
const TAP: Duration = Duration::from_millis(400);

/// macOS and Windows never wait this long before a key repeats, so a press that
/// comes later is a new one, and the release went to a dialog of the system.
/// Linux can wait longer, and shows Axio's own dialogs.
const LOST: Duration = Duration::from_secs(3);

/// What is known about the Return that goes down now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Down {
    New,
    /// It repeats, or it never came up.
    #[default]
    Held,
    /// The window came back, or two Enter keys were down, and nobody can tell
    /// which of the two it is.
    Unsure,
}

/// Follows Space, Return and the mouse through the app, for the questions and
/// for all that sends. A key is new again only when that key itself came up.
/// Most other keys, or a change of the field with the keyboard, say nothing
/// about it.
///
/// A key that is held down arrives as repeated presses. X11 does not mark them,
/// and quick releases can come in between. GPUI loses the release of a key
/// there if another one comes up in the same moment, such as Shift. So for what
/// sends, a key is new too once X11 repeats another one instead.
#[derive(Default)]
struct Press {
    // Whether repeats arrive without a mark.
    x11: bool,
    // When Space and Return last went down, until they come up.
    held: [Option<Instant>; 2],
    // When they last came up.
    came_up: [Option<Instant>; 2],
    // When the window came back, until it is known that the key came up there.
    back: [Option<Instant>; 2],
    // Whether another key has ended the repeats since the key went down last,
    // or since the window came back. Only what sends goes by it. An answer has
    // to know that the key came up.
    ended: [bool; 2],
    // When Return last went down while it was down already, until another key
    // ends the repeats. The number pad's Enter has the same name, and can be
    // down still when one of the two came up.
    twice: Option<Instant>,
    began: Option<Began>,
    // Whether the last Return that went down is a new one.
    down: Down,
    // Whether the key that came up last had been pressed anew, without a repeat.
    pressed: bool,
    // When the key went down that was tapped last.
    tap: Option<Instant>,
    mouse: mouse::Mouse,
    // When Tab last went down, until it comes up, and whether it only repeats.
    tab: Option<Instant>,
    tab_repeats: bool,
    // When Tab last came up.
    tab_up: Option<Instant>,
    // Whether the window came back on X11, until it is known that no Tab from
    // before that repeats here.
    tab_back: bool,
    // Whether a button got a whole click, with nothing pressed since.
    clicked: bool,
    // What a screen reader presses now, if it is made `for_readers`.
    reader: Option<gpui::ElementId>,
    // What had the keyboard, if the mouse went down in the update that goes on now. If it comes up in the
    // same one, that was a screen reader: GPUI hands over each event of a real mouse in an update of its own.
    one_go: Option<Option<gpui::FocusHandle>>,
    long: Long,
}

/// One press of Return over all its repeats, with Command too. A menu can act
/// for each of them and has no press to look at.
#[derive(Default)]
struct Long {
    /// Nothing if it can have been down since before the window came back.
    began: Option<Instant>,
    down: bool,
    up: Option<Instant>,
    back: Option<Instant>,
}

impl Long {
    // X11 can send a release right before each repeat.
    fn goes_on(&self, at: Instant) -> bool {
        self.down || self.up.is_some_and(|up| at - up < TAP / 4)
    }

    fn began_elsewhere(&mut self, at: Instant) -> bool {
        self.back.take().is_some_and(|back| at - back < LOST)
    }

    fn down(&mut self, at: Instant) {
        if self.began_elsewhere(at) {
            self.began = None;
        } else if !self.goes_on(at) {
            self.began = Some(at);
        }
        self.down = true;
    }

    fn up(&mut self, at: Instant) {
        if self.began_elsewhere(at) {
            self.began = None;
        }
        self.down = false;
        self.up = Some(at);
    }

    fn held_since(&self, before: Instant, at: Instant) -> bool {
        self.goes_on(at) && self.began.is_none_or(|began| began <= before)
    }
}

struct Began {
    key: usize,
    at: Instant,
    /// Whether a question may take it, which trusts less.
    answers: bool,
    sends: bool,
}

impl Global for Press {}

impl Press {
    const RETURN: usize = 1;

    fn key(name: &str) -> Option<usize> {
        ["space", "enter"].iter().position(|key| *key == name)
    }

    // X11 repeats only the key that went down last, and none once that one came
    // up. Modifiers don't repeat, and the key before them goes on. Others do end
    // it too, such as Escape, but nobody needs them here.
    fn ends_repeats(name: &str) -> bool {
        const NAMED: [&str; 8] = [
            "space",
            "enter",
            "tab",
            "backspace",
            "up",
            "down",
            "left",
            "right",
        ];
        name.chars().count() == 1 || NAMED.contains(&name)
    }

    // Whether a key that went down `before` is down still.
    fn still_down(&self, before: Option<Instant>, at: Instant) -> bool {
        before.is_some_and(|before| self.x11 || cfg!(target_os = "linux") || at - before < LOST)
    }

    fn down(&mut self, name: &str, at: Instant) {
        let mouse = self.mouse.meets_key();
        let just_now = |last: Option<Instant>| last.is_some_and(|last| at - last < TAP / 4);
        if name == "tab" {
            let before = self.tab.replace(at);
            let back = std::mem::take(&mut self.tab_back);
            let soon = self.x11 && just_now(self.tab_up);
            self.tab_repeats = back || soon || self.still_down(before, at);
        }
        let key = Self::key(name);
        if Self::ends_repeats(name) {
            self.tab_back = false;
            if key != Some(Self::RETURN) {
                self.twice = None;
            }
            for other in (0..2).filter(|other| Some(*other) != key) {
                let back = self.back[other].take().is_some();
                self.ended[other] |= back || self.held[other].is_some();
            }
        }
        let Some(key) = key else { return };
        let before = self.held[key].replace(at);
        let again = self.still_down(before, at);
        let back = self.back[key].take();
        let ended = std::mem::take(&mut self.ended[key]);
        let twice = self.twice.filter(|_| key == Self::RETURN);
        if again && key == Self::RETURN {
            self.twice = Some(at);
        }
        let down = if !self.x11 {
            // The mark says it.
            Down::New
        } else if back.is_some() {
            Down::Unsure
        } else if again && !ended || just_now(self.came_up[key]) {
            Down::Held
        } else if !again && twice.is_some_and(|last| at - last < super::READ) {
            Down::Unsure
        } else {
            Down::New
        };
        if key == Self::RETURN {
            self.down = down;
        }
        let waits = back.is_some_and(|back| self.x11 || at - back < LOST);
        // One of the two can still be coming up when the other goes down.
        let close = just_now(self.held[1 - key]) || self.came_up.into_iter().any(just_now);
        self.began = Some(Began {
            key,
            at,
            answers: !again && !waits && !close && !mouse && down != Down::Unsure,
            sends: down == Down::New,
        });
    }

    // The press that came down last is marked as a repeat.
    fn repeated(&mut self) {
        self.began = None;
        self.down = Down::Held;
    }

    fn up(&mut self, name: &str, at: Instant) {
        if name == "tab" {
            self.tab = None;
            self.tab_up = Some(at);
            self.tab_back = false;
        }
        let Some(key) = Self::key(name) else { return };
        self.mouse.meets_key();
        if key == Self::RETURN {
            self.long.up(at);
        }
        self.came_up[key] = Some(at);
        self.held[key] = None;
        self.back[key] = None;
        self.ended[key] = false;
        let began = self.began.take().filter(|began| began.key == key);
        self.pressed = began.as_ref().is_some_and(|began| began.sends);
        self.tap = began
            .filter(|began| began.answers && at - began.at < TAP)
            .map(|began| began.at);
    }

    // The window came back, maybe with a key down that repeats from now on, or
    // after one came up elsewhere.
    fn comes_back(&mut self, at: Instant) {
        self.back = [Some(at); 2];
        self.ended = [false; 2];
        self.began = None;
        self.mouse = Default::default();
        self.tab_back = self.x11;
        // Another app can get the release, so nothing is known to be down.
        self.long = Long {
            back: Some(at),
            ..Long::default()
        };
    }

    // A key that is still down would go on where the click takes the keyboard.
    fn used(&mut self, click: bool, at: Instant) {
        let down = |since: &Instant| at - *since < LOST;
        self.clicked = click && self.reader.is_none() && !self.held.iter().flatten().any(down);
    }
}

/// Sees each press before a shortcut can take it. One that opens a question
/// may still be down when the question has the keyboard.
pub fn follow_keys(cx: &mut App) {
    cx.default_global::<Press>().x11 = cx.compositor_name() == "X11";
    cx.intercept_keystrokes(|event, _, cx| {
        cx.default_global::<Press>().clicked = false;
        if event.keystroke.key == "enter" {
            cx.default_global::<Press>().long.down(Instant::now());
        }
        // AppKit keeps the release to itself while Command is down.
        if cfg!(target_os = "macos") && event.keystroke.modifiers.platform {
            return;
        }
        cx.default_global::<Press>()
            .down(&event.keystroke.key, Instant::now());
    })
    .detach();
}

/// Goes on everything that fills the window, for what `follow_keys` cannot
/// see: the mouse, releases, and which presses are marked as repeats.
pub fn followed<E: InteractiveElement>(view: E) -> E {
    followed_mouse(view)
        .capture_key_down(|event: &KeyDownEvent, _, cx| {
            let press = cx.default_global::<Press>();
            // `follow_keys` does not see the shortcuts with Command.
            press.mouse.meets_key();
            if event.is_held {
                press.repeated();
            }
        })
        .capture_key_up(|event: &KeyUpEvent, _, cx| {
            cx.default_global::<Press>()
                .up(&event.keystroke.key, Instant::now());
        })
        .on_modifiers_changed(|event, _, cx| {
            // So this has to do for the Return that was down with it.
            if cfg!(target_os = "macos") && !event.modifiers.platform {
                cx.default_global::<Press>().long.up(Instant::now());
            }
        })
}

/// The part for the mouse. A layer that keeps the pointer from what is below it
/// also keeps it from the window's own, so such a layer needs this too.
pub fn followed_mouse<E: InteractiveElement>(view: E) -> E {
    view.capture_any_mouse_down(|event, window, cx| {
        let to_front = crate::ui::brings_to_front(event, window);
        let had = window.focused(cx);
        let press = cx.default_global::<Press>();
        press.clicked = false;
        press.meets_mouse();
        press.mouse.down(event, to_front, Instant::now());
        press.one_go = Some(had);
        cx.defer(|cx| cx.default_global::<Press>().one_go = None);
    })
    .capture_any_mouse_up(mouse::came_up)
    // After a key, GPUI says that the pointer is over nothing.
    .on_mouse_up_out(MouseButton::Left, mouse::came_up)
}

/// Remembers how a button was used, right before it does anything. A mouse that
/// only came up somewhere has used none.
pub fn used(event: &ClickEvent, cx: &mut App) {
    let click = !event.is_keyboard() && event.standard_click();
    cx.default_global::<Press>().used(click, Instant::now());
}

/// Whether the button that was used last got a whole click, rather than a key.
pub fn clicked(cx: &App) -> bool {
    cx.try_global::<Press>().is_some_and(|press| press.clicked)
}

/// Whether the Return that goes down now is a new press.
pub fn went_down(event: &KeyDownEvent, cx: &App) -> Down {
    taken(event.is_held, cx.try_global())
}

fn taken(marked: bool, press: Option<&Press>) -> Down {
    match press {
        _ if marked => Down::Held,
        Some(press) if press.x11 => press.down,
        _ => Down::New,
    }
}

/// Whether the Space or Return that came up last was pressed anew and did not
/// repeat, for a button that sends.
pub fn pressed(cx: &App) -> bool {
    cx.try_global::<Press>().is_some_and(|press| press.pressed)
}

/// Whether the Tab that goes down now has been down since before.
pub fn tab_repeats(cx: &App) -> bool {
    cx.try_global::<Press>()
        .is_some_and(|press| press.tab_repeats)
}

/// Whether the Space or Return that came up last was tapped, not held. What
/// answers a question asks `began`.
pub fn tapped(cx: &App) -> bool {
    tapped_at(cx).is_some()
}

// When it went down, if it was tapped.
fn tapped_at(cx: &App) -> Option<Instant> {
    cx.try_global::<Press>()?.tap
}

/// The window came to the front, maybe with a key down that repeats from now
/// on. X11 does not say so, neither then nor with the repeats.
pub fn came_back(cx: &mut App) {
    cx.default_global::<Press>().comes_back(Instant::now());
}

#[cfg(test)]
pub(crate) fn simulated_presses(x11: bool) -> impl FnMut(&str, bool) -> Down {
    let mut press = Press {
        x11,
        ..Press::default()
    };
    move |key, came_back| {
        if came_back {
            press.comes_back(Instant::now());
        }
        press.down(key, Instant::now());
        taken(false, Some(&press))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_that_is_held_down_is_no_answer() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut keys = Press::default();
        let down = |keys: &mut Press, key: &str, repeated: bool, ms: u64| {
            keys.down(key, at(ms));
            if repeated {
                keys.repeated();
            }
        };
        let up = |keys: &mut Press, key: &str, ms: u64| {
            keys.up(key, at(ms));
            keys.tap.is_some()
        };
        down(&mut keys, "space", false, 0);
        assert!(up(&mut keys, "space", 90), "a tap was lost");
        assert!(!up(&mut keys, "space", 95), "a release alone counted");

        // Most systems mark the presses that repeat.
        down(&mut keys, "space", false, 1000);
        for ms in (1250..1400).step_by(30) {
            down(&mut keys, "space", true, ms);
        }
        assert!(!up(&mut keys, "space", 1390));
        // A press that began before the button had the keyboard.
        down(&mut keys, "enter", true, 2000);
        assert!(!up(&mut keys, "enter", 2010));

        // X11 does not, and the first repeat takes half a second to come.
        for (start, repeats) in [(3000, 1), (4000, 10)] {
            down(&mut keys, "space", false, start);
            for n in 0..repeats {
                down(&mut keys, "space", false, start + 500 + n * 30);
            }
            let end = start + 500 + repeats * 30;
            assert!(!up(&mut keys, "space", end), "{repeats} repeats counted");
        }
        // Another key is a press of its own.
        down(&mut keys, "space", false, 4900);
        down(&mut keys, "enter", false, 4950 + 100);
        assert!(up(&mut keys, "enter", 5100));
        assert!(!up(&mut keys, "space", 5110));
        down(&mut keys, "space", false, 5300);
        assert!(up(&mut keys, "space", 5380), "the next tap was lost");
        // Some send a release and a press for each repeat.
        down(&mut keys, "space", false, 6000);
        for ms in (6500..6800).step_by(30) {
            assert!(!up(&mut keys, "space", ms), "a repeat counted at {ms}");
            down(&mut keys, "space", false, ms);
        }
        assert!(!up(&mut keys, "space", 6810));
        down(&mut keys, "space", false, 7000);
        assert!(up(&mut keys, "space", 7100), "the next tap was lost");
        // Another key in between doesn't make one that follows so soon new.
        down(&mut keys, "enter", false, 7300);
        assert!(up(&mut keys, "enter", 7320));
        down(&mut keys, "tab", false, 7340);
        down(&mut keys, "enter", false, 7360);
        assert!(!up(&mut keys, "enter", 7380), "a repeat counted after Tab");
        // A dialog of the system can take the release. X11 has none, can wait
        // longer before a key repeats and does not mark that.
        down(&mut keys, "enter", false, 8000);
        down(&mut keys, "enter", false, 8000 + LOST.as_millis() as u64);
        let taken = up(&mut keys, "enter", 8080 + LOST.as_millis() as u64);
        assert_eq!(taken, !cfg!(target_os = "linux"));
    }

    fn x11() -> Press {
        Press {
            x11: true,
            ..Press::default()
        }
    }

    #[test]
    fn a_marked_repeat_neither_sends_nor_answers() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        assert_eq!(taken(true, None), Down::Held);
        for x11 in [true, false] {
            for (key, back) in [("enter", false), ("space", false), ("enter", true)] {
                let what = format!("{key}, X11: {x11}, back: {back}");
                let mut keys = Press {
                    x11,
                    ..Press::default()
                };
                keys.down(key, at(0));
                keys.up(key, at(50));
                if back {
                    keys.comes_back(at(100));
                }
                // The first one that is seen here can be a repeat already.
                for ms in [1000, 1030, 1060] {
                    keys.down(key, at(ms));
                    keys.repeated();
                    assert_eq!(taken(true, Some(&keys)), Down::Held, "it sent: {what}");
                }
                keys.up(key, at(1070));
                assert!(keys.tap.is_none(), "it answered: {what}");
                assert!(!keys.pressed, "its button sent: {what}");
                keys.down("enter", at(1800));
                assert_eq!(taken(false, Some(&keys)), Down::New, "lost: {what}");
            }
        }
    }

    /// Unlike a tap, it counts as it goes down, before anybody knows how long
    /// it stays there.
    #[test]
    fn only_the_first_press_of_a_held_return_is_new() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut keys = x11();
        assert_eq!(keys.down, Down::Held);
        let mut down = |key: &str, ms: u64| {
            keys.down(key, at(ms));
            keys.down
        };
        assert_eq!(down("enter", 0), Down::New);
        for ms in (500..700).step_by(30) {
            assert_eq!(down("enter", ms), Down::Held, "a repeat counted at {ms}");
        }
        // Some send a release before each.
        for ms in (700..900).step_by(30) {
            keys.up("enter", at(ms));
            keys.down("enter", at(ms));
            assert_eq!(keys.down, Down::Held, "a repeat counted at {ms}");
        }
        keys.up("enter", at(1000));
        keys.down("enter", at(1600));
        assert_eq!(keys.down, Down::New, "the next press was lost");
        keys.repeated();
        assert_eq!(keys.down, Down::Held, "a marked repeat counted");
        keys.up("enter", at(1620));
        // A space ends many sentences, and Return can come right after it.
        keys.down("space", at(2000));
        keys.down("enter", at(2040));
        assert_eq!(keys.down, Down::New, "Return was lost while Space came up");
        keys.up("space", at(2060));
        keys.up("enter", at(2090));
        keys.down("space", at(3000));
        keys.up("space", at(3050));
        keys.down("enter", at(3080));
        assert_eq!(keys.down, Down::New, "Return was lost right after Space");
        // A question waits until nothing is still coming up.
        keys.up("enter", at(3100));
        assert_eq!(keys.tap, None);
    }

    /// Those that prove nothing about a held key, and those that X11 repeats in
    /// its place.
    const SILENT: [&str; 9] = [
        "shift",
        "control",
        "alt",
        "platform",
        "function",
        "capslock",
        "xf86audioraisevolume",
        "escape",
        "f5",
    ];
    const REPEATING: [&str; 9] = [
        "a",
        "7",
        "é",
        ",",
        "tab",
        "up",
        "left",
        "backspace",
        "space",
    ];

    /// Only its own release makes a key new again for a question. For what sends
    /// on X11, one that X11 repeats does too. Return can't repeat after that.
    #[test]
    fn a_held_key_stays_held_until_x11_repeats_another() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let others = || SILENT.into_iter().chain(REPEATING).chain(["enter"]);
        for marks in [false, true] {
            for key in ["space", "enter"] {
                for other in others().filter(|other| *other != key) {
                    // A modifier shows only as a press, and others can stay down.
                    for comes_up in [true, false] {
                        let what = format!("{key}, {other} up: {comes_up}, marks: {marks}");
                        let mut keys = Press {
                            x11: !marks,
                            ..Press::default()
                        };
                        keys.down(key, at(0));
                        keys.down(other, at(50));
                        if comes_up {
                            keys.up(other, at(80));
                        }
                        let ended = !marks && !SILENT.contains(&other);
                        for (ms, new) in [(900, ended), (930, false)] {
                            keys.down(key, at(ms));
                            if marks {
                                keys.repeated();
                            }
                            if key == "enter" {
                                let down = if new { Down::New } else { Down::Held };
                                assert_eq!(keys.down, down, "at {ms}: {what}");
                            }
                        }
                        keys.up(key, at(940));
                        assert_eq!(keys.tap, None, "it answered: {what}");
                        assert!(!keys.pressed, "its button sent: {what}");
                        // The next press counts, whatever is pressed before it.
                        keys.down(other, at(1200));
                        keys.down(key, at(1700));
                        if key == "enter" {
                            assert_eq!(keys.down, Down::New, "lost: {what}");
                        }
                        keys.up(key, at(1780));
                        assert_eq!(keys.tap, Some(at(1700)), "lost: {what}");
                        assert!(keys.pressed, "lost: {what}");
                    }
                }
            }
        }
    }

    /// The release of Return is lost if Shift comes up in the same moment.
    #[test]
    fn return_sends_after_a_new_line_whose_release_was_lost() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut keys = x11();
        let mut both = |typed: &[&str], ms: u64| {
            keys.down("shift", at(ms));
            keys.down("enter", at(ms + 60));
            // Only Shift is heard to come up.
            keys.down("shift", at(ms + 140));
            for (n, key) in (1..).zip(typed) {
                keys.down(key, at(ms + 200 * n));
                keys.up(key, at(ms + 200 * n + 60));
            }
            keys.down("enter", at(ms + 900));
            let down = keys.down;
            keys.up("enter", at(ms + 980));
            (down, keys.pressed, keys.tap)
        };
        assert_eq!(both(&["a"], 0), (Down::New, true, None));
        assert_eq!(both(&["o", "k"], 2000), (Down::New, true, None));
        // It can be a repeat as long as nothing else was pressed.
        assert_eq!(both(&[], 4000), (Down::Held, false, None));
        // One that did come up counts no sooner than before.
        keys.down("enter", at(6000));
        keys.up("enter", at(6050));
        keys.down("a", at(6060));
        keys.down("enter", at(6100));
        assert_eq!(keys.down, Down::Held);
    }

    /// Return and the number pad's Enter have one name. If both are down and one
    /// comes up, the other can begin to repeat only later.
    #[test]
    fn a_second_enter_that_is_still_down_sends_nothing() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let both = |typed: Option<&str>| {
            let mut keys = x11();
            keys.down("shift", at(0));
            keys.down("enter", at(50));
            keys.down("enter", at(400));
            keys.up("enter", at(450));
            keys.down("shift", at(460));
            if let Some(typed) = typed {
                keys.down(typed, at(470));
            }
            keys
        };
        for ms in [600, 900, 1060, 1099] {
            let mut keys = both(None);
            keys.down("enter", at(ms));
            assert_eq!(keys.down, Down::Unsure, "it sent at {ms}");
            keys.down("enter", at(ms + 30));
            assert_eq!(keys.down, Down::Held, "it sent at {}", ms + 30);
            keys.up("enter", at(ms + 40));
            assert!(!keys.pressed, "its button sent at {ms}");
        }
        for silent in SILENT {
            let mut keys = both(Some(silent));
            keys.down("enter", at(900));
            assert_eq!(keys.down, Down::Unsure, "it sent after {silent}");
        }
        let mut keys = both(None);
        keys.down("enter", at(1100));
        assert_eq!(keys.down, Down::New, "the next was lost");
        for other in REPEATING {
            let mut keys = both(Some(other));
            keys.down("enter", at(900));
            assert_eq!(keys.down, Down::New, "lost after {other}");
        }
        // Somebody who tries again and again waits no longer for that.
        let mut keys = both(None);
        for (ms, down) in [
            (600, Down::Unsure),
            (900, Down::Unsure),
            (1200, Down::New),
            (1500, Down::New),
        ] {
            keys.down("enter", at(ms));
            assert_eq!(keys.down, down, "at {ms}");
            keys.up("enter", at(ms + 60));
        }
        // One press alone leaves nothing behind.
        let mut keys = x11();
        keys.down("enter", at(0));
        keys.up("enter", at(60));
        keys.down("enter", at(200));
        assert_eq!(keys.down, Down::New);
    }

    /// The other of the two went down before what it would answer. It repeats only
    /// once the first came up, and can come up right after that.
    #[test]
    fn a_second_enter_that_is_still_down_answers_nothing() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut keys = x11();
        keys.down("enter", at(0));
        keys.down("enter", at(300));
        // A click opens the question.
        keys.meets_mouse();
        keys.up("enter", at(400));
        assert_eq!(keys.tap, None, "the first of the two answered");
        keys.down("enter", at(800));
        assert_eq!(keys.down, Down::Unsure);
        keys.up("enter", at(810));
        assert_eq!(keys.tap, None, "a repeat of the second one answered");
        assert!(!keys.pressed);
        // The next press is new, and so is one with nothing before it.
        for mut keys in [keys, x11()] {
            keys.down("enter", at(3000));
            keys.up("enter", at(3080));
            assert_eq!(keys.tap, Some(at(3000)), "a new press was lost");
        }
    }

    /// X11 doesn't tell a key that was down before from a new press.
    #[test]
    fn a_return_after_the_window_came_back_waits_for_proof() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        // One that came up elsewhere looks as if it were down still.
        for lost in [false, true] {
            let back = || {
                let mut keys = x11();
                if lost {
                    keys.down("enter", at(0));
                }
                keys.comes_back(at(1000));
                keys
            };
            // How long a system waits before a key repeats is the user's choice.
            for first in [1030, 1850, 4100, 60_000] {
                for other in SILENT.into_iter().map(Some).chain([None]) {
                    let what = format!("at {first} after {other:?}, lost: {lost}");
                    let mut keys = back();
                    if let Some(other) = other {
                        keys.down(other, at(1010));
                        keys.up(other, at(1020));
                    }
                    keys.down("enter", at(first));
                    assert_eq!(keys.down, Down::Unsure, "{what}");
                    keys.down("enter", at(first + 30));
                    assert_eq!(keys.down, Down::Held, "{what}");
                    keys.up("enter", at(first + 40));
                    assert!(keys.tap.is_none() && !keys.pressed, "{what}");
                    keys.down("enter", at(first + 750));
                    assert_eq!(keys.down, Down::New, "the next was lost, {what}");
                    keys.up("enter", at(first + 800));
                    assert!(keys.tap.is_some() && keys.pressed, "{what}");

                    // Neither does the first press, if it was one.
                    let mut keys = back();
                    keys.down("enter", at(first));
                    keys.up("enter", at(first + 80));
                    assert!(keys.tap.is_none() && !keys.pressed, "{what}");
                }
            }
            // One that X11 repeats has ended the repeats of Return.
            for other in REPEATING {
                let mut keys = back();
                keys.down(other, at(1200));
                keys.up(other, at(1250));
                keys.down("enter", at(1500));
                assert_eq!(keys.down, Down::New, "lost after {other}, lost: {lost}");
                keys.up("enter", at(1550));
                assert!(keys.pressed, "lost after {other}, lost: {lost}");
                // An answer has to know that it came up.
                assert_eq!(keys.tap.is_some(), !lost, "after {other}");
            }
            // It came up here, so it isn't down.
            let mut keys = back();
            keys.up("enter", at(1200));
            keys.down("enter", at(1500));
            assert_eq!(keys.down, Down::New);
        }
    }

    /// On every system. Where repeats are marked, what sends goes by the mark.
    #[test]
    fn the_first_press_after_the_window_came_back_answers_nothing() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        for x11 in [true, false] {
            for key in ["space", "enter"] {
                for silent in SILENT {
                    let mut keys = Press {
                        x11,
                        ..Press::default()
                    };
                    keys.comes_back(at(0));
                    keys.down(silent, at(100));
                    keys.up(silent, at(150));
                    keys.down(key, at(900));
                    keys.up(key, at(980));
                    let what = format!("{key} after {silent}, X11: {x11}");
                    assert_eq!(keys.tap, None, "{what}");
                    assert_eq!(keys.pressed, !x11, "{what}");
                    keys.down(key, at(1300));
                    keys.up(key, at(1380));
                    assert_eq!(keys.tap, Some(at(1300)), "the next was lost, {what}");
                }
                // The Tab that moves to an answer shows that the key is new.
                let mut keys = Press {
                    x11,
                    ..Press::default()
                };
                keys.comes_back(at(0));
                keys.down("tab", at(900));
                keys.up("tab", at(950));
                keys.down(key, at(1300));
                keys.up(key, at(1380));
                assert_eq!(keys.tap, Some(at(1300)), "{key} was lost after Tab");
            }
        }
        // One that went down before, and comes up only after the return.
        let mut keys = Press::default();
        keys.down("enter", at(0));
        keys.comes_back(at(100));
        keys.up("enter", at(200));
        assert!(keys.tap.is_none() && !keys.pressed);
    }

    /// One that is held in another window goes on here, and X11 doesn't say so.
    #[test]
    fn the_first_tab_after_the_window_came_back_moves_nothing() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let back = |x11| {
            let mut keys = Press {
                x11,
                ..Press::default()
            };
            keys.comes_back(at(0));
            keys
        };
        // How long a system waits before a key repeats is the user's choice.
        for first in [30, 850, 60_000] {
            for silent in SILENT.into_iter().map(Some).chain([None]) {
                let what = format!("at {first} after {silent:?}");
                let mut keys = back(true);
                if let Some(silent) = silent {
                    keys.down(silent, at(10));
                    keys.up(silent, at(20));
                }
                for ms in [first, first + 30, first + 60] {
                    keys.down("tab", at(ms));
                    assert!(keys.tab_repeats, "it moved {what}");
                }
                keys.up("tab", at(first + 70));
                keys.down("tab", at(first + 300));
                assert!(!keys.tab_repeats, "the next was lost {what}");
            }
        }
        // Another key has ended its repeats, or it came up here.
        for other in REPEATING.into_iter().filter(|other| *other != "tab") {
            let mut keys = back(true);
            keys.down(other, at(100));
            keys.up(other, at(150));
            keys.down("tab", at(400));
            assert!(!keys.tab_repeats, "lost after {other}");
        }
        let mut keys = back(true);
        keys.up("tab", at(100));
        keys.down("tab", at(400));
        assert!(!keys.tab_repeats, "lost after its release");
        // Every other system marks the presses that repeat.
        let mut keys = back(false);
        keys.down("tab", at(100));
        assert!(!keys.tab_repeats, "lost where repeats are marked");
    }

    /// Quick releases can come between the repeats, and each in a batch of its
    /// own.
    #[test]
    fn a_tab_right_after_its_release_only_repeats() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        for (gap, back) in [(0, true), (20, true), (0, false), (99, false)] {
            let mut keys = x11();
            if back {
                keys.comes_back(at(0));
            } else {
                keys.down("tab", at(0));
            }
            for ms in [500, 630, 760] {
                keys.up("tab", at(ms));
                keys.down("tab", at(ms + gap));
                assert!(keys.tab_repeats, "it moved after {gap} ms, back: {back}");
            }
            keys.up("tab", at(900));
            keys.down("tab", at(1000));
            assert!(!keys.tab_repeats, "lost after {gap} ms, back: {back}");
        }
    }

    #[test]
    fn only_a_whole_click_with_no_key_down_counts_as_one() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut keys = Press::default();
        keys.used(true, at(0));
        assert!(keys.clicked);
        keys.used(false, at(10));
        assert!(!keys.clicked);
        // It would go on in the message box.
        keys.down("enter", at(100));
        keys.used(true, at(200));
        assert!(!keys.clicked);
        keys.down("enter", at(3000));
        keys.used(true, at(3100));
        assert!(!keys.clicked, "it repeats");
        keys.up("enter", at(3200));
        keys.used(true, at(3300));
        assert!(keys.clicked);
        // A dialog of the system took the release.
        keys.down("space", at(4000));
        keys.used(true, at(4000) + LOST);
        assert!(keys.clicked);
        // Whoever has a screen reader goes on with the keyboard.
        keys.reader = Some("run".into());
        keys.used(true, at(9000));
        assert!(!keys.clicked);
    }

    #[test]
    fn a_tab_repeats_until_it_comes_up() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut keys = Press::default();
        keys.down("tab", at(0));
        assert!(!keys.tab_repeats);
        for ms in [500, 530, 560] {
            keys.down("tab", at(ms));
            assert!(keys.tab_repeats, "at {ms}");
        }
        keys.up("tab", at(570));
        for ms in [600, 640] {
            keys.down("tab", at(ms));
            assert!(!keys.tab_repeats, "a new press at {ms}");
            keys.up("tab", at(ms + 20));
        }
    }
}
