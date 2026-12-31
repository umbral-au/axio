//! Whether Return was meant for the list that is open. A second press right
//! after the one that opened it would choose a row that nobody has seen.
use crate::{keys, question};
use gpui::App;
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

/// For a list that opens because somebody asked for it right now.
pub fn asked_for(cx: &App) -> Lifts {
    if keys::opens(cx) {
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

    // It can end while the list is open, and then the prompt goes out.
    #[test]
    fn an_arrow_to_cancel_counts_at_once_in_steps_that_came_by_themselves() {
        use crate::Command;
        use crate::picker::{Entry, Picker, Rows};
        use crate::worktrees::{self, setup::Act, steps::Steps};
        let acts = [Act::Hide, Act::Cancel, Act::Again, Act::Start, Act::Leave];
        let row = |act: &Act| {
            let command = Command::Worktrees(worktrees::Command::SetUpAct(*act));
            Entry::new(format!("{act:?}"), "", command)
        };
        let open = || {
            let rows = Rows {
                entries: acts.iter().map(row).collect(),
                ..Rows::default()
            };
            let mut list = Picker::with(Steps, rows);
            list.search("");
            list.drawn();
            list
        };
        let mut list = open();
        assert!(!list.takes_return(0), "no arrow");
        for act in &acts[1..] {
            list.step(true);
            let cancels = *act == Act::Cancel;
            assert_eq!(list.takes_return(0), cancels, "an arrow to {act:?}");
        }
        let mut list = open();
        list.search("cancel");
        assert_eq!(list.matches.len(), 1);
        assert!(!list.takes_return(1), "letters alone");
    }
}
