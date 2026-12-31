//! Whether Return was meant for the list that is open. A second press right
//! after the one that opened it would choose a row that nobody has seen.
use crate::question;
use gpui::{App, Global};
use std::{cell::Cell, time::Instant};

/// What lets Return count before the list has been on screen for a moment.
#[derive(Clone, Copy, Default)]
pub enum Lifts {
    /// It opened with its own shortcut, and many people press Return right after.
    Shortcut,
    /// Typing or moving to a row, in a list that somebody just asked for.
    Use,
    /// It came by itself, and a key can have been meant for what was there before.
    #[default]
    Nothing,
}

#[derive(Default)]
pub struct Early {
    lifts: Lifts,
    /// Which text the field had when the list opened.
    text: u64,
    /// When a frame showed the list first.
    seen: Cell<Option<Instant>>,
}

impl Early {
    pub fn new(lifts: Lifts, text: u64) -> Self {
        Self {
            lifts,
            text,
            seen: Cell::default(),
        }
    }

    pub fn drawn(&self, at: Instant) {
        self.seen.set(self.seen.get().or(Some(at)));
    }

    #[cfg(feature = "navigation-trial")]
    pub fn read(&self) {
        self.seen.set(Instant::now().checked_sub(question::READ));
    }

    /// Whether Return counts now, for the text in the field and after a person
    /// `moved` to a row or not.
    pub fn over(&self, text: u64, moved: bool, at: Instant) -> bool {
        let lifted = match self.lifts {
            Lifts::Shortcut => true,
            Lifts::Use => moved || text != self.text,
            Lifts::Nothing => false,
        };
        lifted
            || self
                .seen
                .get()
                .is_some_and(|seen| question::counts(at, seen))
    }
}

/// Whether the key that goes down now can be the shortcut of a list. A second
/// Return or Space can follow the first by accident.
#[derive(Default)]
struct Shortcut(bool);

impl Global for Shortcut {}

/// Sees each key before what it opens. A menu, the mouse and an answer that
/// arrives later come without one.
pub fn follow_shortcuts(cx: &mut App) {
    cx.intercept_keystrokes(|event, _, cx| {
        let key = &*event.keystroke.key;
        cx.default_global::<Shortcut>().0 = !matches!(key, "enter" | "space");
        // Runs once this key is dealt with, whatever became of it.
        cx.defer(|cx| cx.default_global::<Shortcut>().0 = false);
    })
    .detach();
}

/// For a list that opens because somebody asked for it right now.
pub fn asked_for(cx: &App) -> Lifts {
    if cx.try_global::<Shortcut>().is_some_and(|key| key.0) {
        Lifts::Shortcut
    } else {
        Lifts::Use
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn return_waits_until_a_list_has_been_on_screen() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        for lifts in [Lifts::Use, Lifts::Nothing] {
            let list = Early::new(lifts, 4);
            assert!(!list.over(4, false, at(5000)), "no frame has shown it");
            list.drawn(at(5000));
            list.drawn(at(5600));
            assert!(!list.over(4, false, at(5699)));
            assert!(
                list.over(4, false, at(5700)),
                "a later frame began it again"
            );
        }
    }

    #[test]
    fn using_a_list_lets_return_count_at_once_unless_it_came_by_itself() {
        let now = Instant::now();
        for (lifts, untouched, used) in [
            (Lifts::Shortcut, true, true),
            (Lifts::Use, false, true),
            (Lifts::Nothing, false, false),
        ] {
            let list = Early::new(lifts, 4);
            list.drawn(now);
            assert_eq!(list.over(4, false, now), untouched);
            assert_eq!(list.over(4, true, now), used, "moved to a row");
            assert_eq!(list.over(5, false, now), used, "typed");
        }
    }
}
