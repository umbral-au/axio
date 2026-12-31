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

    /// Whether somebody typed or `moved` to a row since the list opened.
    pub fn used(&self, text: u64, moved: bool) -> bool {
        moved || text != self.text
    }

    /// Whether Return counts now, for the text in the field and after a person
    /// `moved` to a row or not.
    pub fn over(&self, text: u64, moved: bool, at: Instant) -> bool {
        let lifted = match self.lifts {
            Lifts::Shortcut => true,
            Lifts::Use => self.used(text, moved),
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
    use crate::Command;
    use crate::picker::{Entry, Picker, Rows};
    use crate::worktrees::{self, setup::Act, steps::Steps};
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

    fn steps(acts: &[(&str, Act)]) -> Rows {
        let row = |(label, act): &(&str, Act)| {
            let command = Command::Worktrees(worktrees::Command::SetUpAct(*act));
            Entry::new((*label).into(), "", command)
        };
        Rows {
            entries: acts.iter().map(row).collect(),
            ..Rows::default()
        }
    }

    /// As it opens by itself, with a first frame at `seen`.
    fn open(acts: &[(&str, Act)], seen: Instant) -> Picker {
        let mut list = Picker::with(Steps, steps(acts));
        list.search("");
        list.early.drawn(seen);
        list
    }

    fn chosen(list: &Picker) -> &str {
        &list.entries[list.matches[list.selected]].label
    }

    const WORKS: [(&str, Act); 2] = [
        ("Go on working", Act::Hide),
        ("Cancel the set-up", Act::Cancel),
    ];
    const FAILED: [(&str, Act); 4] = [
        ("Decide later", Act::Hide),
        ("Try again", Act::Again),
        ("Start the agent anyway", Act::Start),
        ("Leave it as it is", Act::Leave),
    ];

    // The set-up can end while the list is open, and then the prompt goes out.
    #[test]
    fn cancel_counts_as_soon_as_somebody_used_the_steps() {
        let now = Instant::now();
        assert!(!open(&WORKS, now).takes_return(0), "not used");
        let mut list = open(&WORKS, now);
        list.step(true);
        assert_eq!(chosen(&list), "Cancel the set-up");
        assert!(list.takes_return(0), "an arrow");
        let mut list = open(&WORKS, now);
        list.search("c");
        assert_eq!(chosen(&list), "Cancel the set-up");
        assert!(list.takes_return(1), "a letter");
    }

    #[test]
    fn the_other_steps_wait_also_after_an_arrow_or_letters() {
        let now = Instant::now();
        let mut list = open(&FAILED, now);
        for (label, _) in &FAILED[1..] {
            list.step(true);
            assert_eq!(chosen(&list), *label);
            assert!(!list.takes_return(0), "an arrow to {label}");
            let mut typed = open(&FAILED, now);
            typed.search(label);
            assert_eq!(chosen(&typed), *label);
            assert!(!typed.takes_return(1), "letters for {label}");
        }
    }

    // Copying ends and the command starts, which can still be cancelled.
    #[test]
    fn cancel_stays_chosen_while_the_set_up_goes_on() {
        let now = Instant::now();
        let mut list = open(&WORKS, now);
        list.step(true);
        list.show_others(steps(&WORKS), "", 0);
        assert_eq!(chosen(&list), "Cancel the set-up");
        assert!(list.takes_return(0), "after an arrow");
        // The list has not heard of the letter yet.
        let mut list = open(&WORKS, now);
        list.show_others(steps(&WORKS), "c", 1);
        assert_eq!(chosen(&list), "Cancel the set-up");
        assert!(list.takes_return(1), "after a letter");
    }

    // The same letters find another row then, and that one sends the prompt.
    #[test]
    fn return_waits_again_when_the_chosen_step_is_gone() {
        let long_ago = Instant::now().checked_sub(question::READ * 2).unwrap();
        let mut list = open(&WORKS, long_ago);
        list.search("an");
        assert_eq!(chosen(&list), "Cancel the set-up");
        list.show_others(steps(&FAILED), "an", 2);
        assert_eq!(chosen(&list), "Start the agent anyway");
        assert!(!list.takes_return(2), "it was meant for Cancel");
        let mut list = open(&WORKS, long_ago);
        list.step(true);
        list.show_others(steps(&FAILED), "", 0);
        assert_eq!(chosen(&list), "Decide later");
        assert!(!list.takes_return(0));
    }
}
