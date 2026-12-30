//! What a press may do that comes right after something else was on screen.
use super::{Press, tapped_at};
use crate::question::READ;
use gpui::App;
use std::time::Instant;

/// Since when a setting has the keyboard, or the draft that a page covered is
/// on screen again. Somebody has to see it first, so a press that began before
/// or right after was meant for something else. How long it lasts makes no
/// difference.
#[derive(Default)]
pub struct Since {
    at: Option<Instant>,
    /// Something is over it.
    under: bool,
}

impl Since {
    pub fn now() -> Self {
        Self {
            at: Some(Instant::now()),
            under: false,
        }
    }

    /// Every frame says whether something is over it. That gives the keyboard
    /// back when it closes, and its key can come once more.
    pub fn covered(&mut self, under: bool) {
        if std::mem::replace(&mut self.under, under) && !under {
            *self = Self::now();
        }
    }

    fn meant(&self, began: Instant) -> bool {
        !self.under
            && self
                .at
                .is_none_or(|at| began.saturating_duration_since(at) >= READ)
    }

    /// Whether a new press that goes down now is meant for it.
    pub fn takes(&self) -> bool {
        self.meant(Instant::now())
    }

    /// Whether the Space or Return that came up last chose it.
    pub fn chosen(&self, cx: &App) -> bool {
        tapped_at(cx).is_some_and(|began| self.meant(began))
    }

    /// Whether a menu may act on it, which has no press to look at. It can
    /// stand for a key that is held.
    pub fn takes_menu(&self, cx: &App) -> bool {
        self.lets_menu(cx.try_global(), Instant::now())
    }

    fn lets_menu(&self, press: Option<&Press>, at: Instant) -> bool {
        let held = |since| press.is_some_and(|press| press.long.held_since(since, at));
        self.meant(at) && !self.at.is_some_and(held)
    }
}

#[cfg(test)]
mod tests {
    use super::super::Down;
    use super::*;
    use std::time::Duration;

    fn since(at: Instant) -> Since {
        Since {
            at: Some(at),
            under: false,
        }
    }

    // What the key that sends may do right after it closed a page, and a menu.
    fn may_send(keys: &Press, page: &Since, at: Instant) -> (bool, bool) {
        let new = keys.down == Down::New;
        (new && page.meant(at), page.lets_menu(Some(keys), at))
    }

    #[test]
    fn a_key_that_only_uncovered_a_draft_cannot_send_it() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        // Only X11 doesn't mark the repeats.
        for x11 in [true, false] {
            let mut keys = Press {
                x11,
                ..Press::default()
            };
            let press = |keys: &mut Press, page: &Since, ms, repeats: bool| {
                keys.long.down(at(ms));
                keys.down("enter", at(ms));
                if repeats && !x11 {
                    keys.repeated();
                }
                may_send(keys, page, at(ms))
            };
            assert_eq!(press(&mut keys, &Since::default(), 0, false), (true, true));
            let page = since(at(0));
            let held = press(&mut keys, &page, 1000, true);
            assert_eq!(held, (false, false), "a held key sent the draft");
            for ms in (1100..2000).step_by(30) {
                keys.up("enter", at(ms));
                let held = press(&mut keys, &page, ms, true);
                assert_eq!(held, (false, false), "an X11 repeat sent the draft");
            }
            keys.up("enter", at(2000));
            assert_eq!(press(&mut keys, &page, 2130, false), (true, true));
            let page = since(at(3000));
            keys.up("enter", at(3050));
            assert_eq!(press(&mut keys, &page, 3699, false), (false, false));
            keys.up("enter", at(3750));
            let own = press(&mut keys, &page, 3900, false);
            assert_eq!(own, (true, true), "a press of its own did nothing");
            let page = since(at(4000));
            keys.up("enter", at(4050));
            assert_eq!(press(&mut keys, &page, 4700, false), (true, true));
        }
    }

    #[test]
    fn a_key_held_while_the_window_was_behind_another_cannot_send_the_draft() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        // Down when the page closed, or only since the other window.
        for ours in [true, false] {
            // X11 can insert a release before each repeat.
            for (x11, releases) in [(true, false), (true, true), (false, false)] {
                let what = format!("{ours}, X11: {x11}, {releases}");
                let mut keys = Press {
                    x11,
                    ..Press::default()
                };
                let page = since(at(0));
                let press = |keys: &mut Press, ms| {
                    keys.long.down(at(ms));
                    keys.down("enter", at(ms));
                };
                if ours {
                    press(&mut keys, 0);
                }
                keys.comes_back(at(5000));
                for ms in (5030..6000).step_by(30) {
                    if releases {
                        keys.up("enter", at(ms));
                    }
                    press(&mut keys, ms);
                    if !x11 {
                        keys.repeated();
                    }
                    let sent = may_send(&keys, &page, at(ms));
                    assert_eq!(sent, (false, false), "sent after {ms}: {what}");
                }
                keys.up("enter", at(6000));
                press(&mut keys, 6200);
                // The number pad's Enter can still be down.
                let waits = x11 && !releases;
                let sent = may_send(&keys, &page, at(6200));
                assert_eq!(sent, (!waits, true), "a new press: {what}");
                keys.up("enter", at(6260));
                press(&mut keys, 6700);
                let sent = may_send(&keys, &page, at(6700));
                assert_eq!(sent, (true, true), "a new press did nothing: {what}");
            }
        }
    }

    #[test]
    fn the_menu_sends_without_waiting_for_a_key() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let menu = |keys: &Press, page, ms| since(at(page)).lets_menu(Some(keys), at(ms));
        let mut keys = Press::default();
        for ms in [0, 5000] {
            assert!(!menu(&keys, ms, ms + 300), "a second quick click sent it");
            assert!(menu(&keys, ms, ms + 700), "the menu waited for a key");
            // A key that is long up again is not waited for either.
            keys.long.down(at(ms + 1000));
            keys.up("enter", at(ms + 1050));
        }

        // The key closed the page and came up, and then the menu is used.
        keys.long.down(at(9000));
        assert!(!menu(&keys, 9000, 9900), "the key is still down");
        keys.up("enter", at(9950));
        assert!(menu(&keys, 9000, 10_100), "the menu waited for another key");

        // The key came up in another app, before the page closed or after.
        for page in [0, 5100] {
            let mut keys = Press::default();
            keys.long.down(at(0));
            keys.comes_back(at(5000));
            assert!(
                menu(&keys, page, 5800),
                "the menu waited for a lost release"
            );
        }
        // No key and no page yet.
        assert!(Since::default().lets_menu(None, at(0)));
    }

    #[test]
    fn a_press_counts_from_when_it_went_down() {
        let came = Instant::now();
        for (began, counts) in [(0, false), (500, false), (699, false), (700, true)] {
            let began = came + Duration::from_millis(began);
            assert_eq!(since(came).meant(began), counts);
            assert!(Since::default().meant(began));
        }
        let before = came.checked_sub(Duration::from_millis(5)).unwrap_or(came);
        assert!(!since(came).meant(before));
    }

    #[test]
    fn whatever_was_over_a_setting_has_to_be_gone_for_a_moment() {
        let before = Instant::now();
        let later = before + Duration::from_secs(60);
        let mut row = Since::default();
        for _ in 0..2 {
            row.covered(false);
            assert!(row.at.is_none(), "nothing was over it");
        }
        for _ in 0..2 {
            row.covered(true);
            assert!(!row.meant(later), "it was chosen under a list");
        }
        row.covered(false);
        assert!(row.at.is_some_and(|at| at >= before), "it starts again");
        assert!(!row.meant(before) && row.meant(later));
    }
}
