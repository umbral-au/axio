//! Tells someone working in another window that a chat here needs them.

/// What one chat is waiting for the user to do.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Waiting {
    /// The turn and request of a review nobody has decided.
    pub review: Option<(u64, u64)>,
    pub unread: bool,
}

impl Waiting {
    pub fn any(self) -> bool {
        self.review.is_some() || self.unread
    }
}

/// Whether a change in one chat should draw the user back to the window.
pub fn needed(active: bool, before: Waiting, after: Waiting) -> bool {
    let review = after.review.is_some() && after.review != before.review;
    let reply = after.unread && !before.unread;
    !active && (review || reply)
}

/// The count in the window title. It never names a project, chat or action.
#[derive(Default)]
pub struct Badge {
    shown: usize,
}

impl Badge {
    /// The new title, or nothing when the window already shows this count.
    pub fn show(&mut self, count: usize) -> Option<String> {
        if count == self.shown {
            return None;
        }
        self.shown = count;
        Some(match count {
            0 => "Axio".into(),
            _ => format!("Axio ({count})"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDLE: Waiting = Waiting {
        review: None,
        unread: false,
    };
    const REVIEW: Waiting = Waiting {
        review: Some((7, 1)),
        unread: false,
    };
    const UNREAD: Waiting = Waiting {
        review: None,
        unread: true,
    };

    fn signals(active: bool, states: &[Waiting]) -> usize {
        states
            .windows(2)
            .filter(|pair| needed(active, pair[0], pair[1]))
            .count()
    }

    #[test]
    fn a_background_review_signals_once_while_it_waits() {
        assert_eq!(signals(false, &[IDLE, REVIEW, REVIEW, REVIEW]), 1);
        assert_eq!(signals(false, &[IDLE, REVIEW, IDLE]), 1);
    }

    #[test]
    fn a_review_that_replaces_another_signals_again() {
        let next = Waiting {
            review: Some((7, 2)),
            ..IDLE
        };
        let later_turn = Waiting {
            review: Some((8, 1)),
            ..IDLE
        };
        assert_eq!(signals(false, &[IDLE, REVIEW, next, next]), 2);
        assert_eq!(signals(false, &[IDLE, REVIEW, IDLE, later_turn]), 2);
    }

    #[test]
    fn a_background_reply_signals_once_until_it_is_read() {
        assert_eq!(signals(false, &[IDLE, UNREAD, UNREAD]), 1);
        assert_eq!(signals(false, &[IDLE, UNREAD, IDLE, UNREAD]), 2);
        assert_eq!(signals(false, &[REVIEW, UNREAD]), 1);
    }

    #[test]
    fn an_active_window_never_signals_and_leaving_it_repeats_nothing() {
        assert_eq!(signals(true, &[IDLE, REVIEW, IDLE, UNREAD]), 0);
        assert_eq!(signals(false, &[REVIEW, REVIEW]), 0);
        assert_eq!(signals(false, &[UNREAD, UNREAD]), 0);
    }

    #[test]
    fn a_chat_counts_once_even_with_a_review_and_an_unread_reply() {
        let both = Waiting {
            unread: true,
            ..REVIEW
        };
        let counted = [IDLE, REVIEW, UNREAD, both];
        assert_eq!(counted.iter().filter(|w| w.any()).count(), 3);
    }

    #[test]
    fn the_title_changes_only_with_the_count_and_resets_when_clear() {
        let mut badge = Badge::default();
        assert_eq!(badge.show(0), None);
        assert_eq!(badge.show(2).as_deref(), Some("Axio (2)"));
        assert_eq!(badge.show(2), None);
        assert_eq!(badge.show(1).as_deref(), Some("Axio (1)"));
        assert_eq!(badge.show(0).as_deref(), Some("Axio"));
        assert_eq!(badge.show(0), None);
    }
}
