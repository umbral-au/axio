//! A page fills the main area. What it covers stays as it was, so closing it
//! goes back to the same chat, draft and panes.
use super::*;
use std::time::Instant;

pub enum Page {
    Activity,
    Settings(Box<settings::SettingsPage>),
}

impl Page {
    pub fn title(&self) -> &'static str {
        match self {
            Self::Activity => "Activity",
            Self::Settings(_) => "Settings",
        }
    }
}

/// The page on screen.
pub struct Open {
    pub page: Page,
    /// Its list, which starts at the top each time.
    pub list: ui::Browser,
    // Where the keyboard was.
    restore: Option<gpui::FocusHandle>,
}

impl Open {
    /// What to focus again once a list over the page has closed.
    pub fn keyboard(&self, window: &Window, cx: &App) -> Option<gpui::FocusHandle> {
        let sections = match &self.page {
            Page::Settings(state) => state.sections.keyboard(window, cx),
            Page::Activity => None,
        };
        self.list.keyboard(window, cx).or(sections)
    }
}

impl Axio {
    /// Whether something else is on screen in place of the chat.
    pub fn covered(&self) -> bool {
        self.picker.is_some() || self.page.is_some()
    }

    /// Opens a page, or closes it if it is what the user sees.
    pub fn toggle_page(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        if self.confirming {
            return;
        }
        if self
            .page
            .as_ref()
            .is_some_and(|open| std::mem::discriminant(&open.page) == std::mem::discriminant(&page))
        {
            if self.picker.is_some() {
                self.dismiss_picker(window, cx);
            } else {
                self.close_page(window, cx);
            }
            return;
        }
        let picker = self.finish_picker();
        // Switching pages still returns to the original chat or pane.
        let restore = match self.page.take() {
            Some(open) => open.restore,
            None => picker
                .or_else(|| self.file_browser.keyboard(window, cx))
                .or_else(|| window.focused(cx)),
        };
        self.page = Some(Open {
            page,
            list: ui::Browser::new(cx),
            restore,
        });
        self.focus_surface(window, cx);
        cx.notify();
    }

    pub fn close_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.page.take() else {
            return;
        };
        if let Some(restore) = open.restore {
            window.focus(&restore, cx);
        } else {
            self.focus_surface(window, cx);
        }
        cx.notify();
    }

    /// Closes the page for a command that needs what it covers. Returns whether
    /// that is all the command does, because it would act on something the user
    /// could not see, or close a pane that only now is on screen again.
    pub fn uncover(
        &mut self,
        rule: rules::OnPage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.page.is_none() || matches!(rule, rules::OnPage::Stays) {
            return false;
        }
        self.close_page(window, cx);
        let pane = match rule {
            rules::OnPage::Closes | rules::OnPage::Stays => return false,
            rules::OnPage::Ends => return true,
            rules::OnPage::Focuses(pane) => pane,
        };
        self.focus_region(pane, window, cx);
        true
    }
}

// A shortcut that only uncovered a draft must come up before it can send. The
// menu runs the same action without a key, and then only the time counts.
#[derive(Default)]
struct AfterPage {
    closed: Option<Instant>,
    down: bool,
    up: Option<Instant>,
    /// The key that closed the page has been down ever since.
    held: bool,
    /// When the window changed places with another one, until Return goes down
    /// or comes up. It may have been down there already.
    switched: Option<Instant>,
}

impl gpui::Global for AfterPage {}

impl AfterPage {
    // X11 can insert a release immediately before each repeat.
    fn follow(&mut self, at: Instant) {
        if !self.down && self.up.is_none_or(|up| at - up >= question::TAP / 4) {
            self.held = false;
        }
    }

    fn began_elsewhere(&mut self, at: Instant) {
        let switched = self.switched.take();
        self.held |= switched.is_some_and(|since| at - since < question::LOST);
    }

    fn pressed(&mut self, at: Instant) {
        self.follow(at);
        self.began_elsewhere(at);
        self.down = true;
    }

    fn released(&mut self, at: Instant) {
        self.began_elsewhere(at);
        self.down = false;
        self.up = Some(at);
    }

    fn closed(&mut self, at: Instant) {
        self.closed = Some(at);
        self.held = self.down;
    }

    // Another app can get the release, so nothing is known to be down.
    fn switched(&mut self, at: Instant) {
        (self.down, self.held) = (false, false);
        self.switched = Some(at);
    }

    fn allows(&mut self, at: Instant) -> bool {
        self.follow(at);
        let early = |closed| self.held || at - closed < question::READ;
        if self.closed.is_some_and(early) {
            return false;
        }
        self.closed = None;
        true
    }
}

pub fn send_pressed(cx: &mut App) {
    cx.default_global::<AfterPage>().pressed(Instant::now());
}

pub fn send_released(cx: &mut App) {
    cx.default_global::<AfterPage>().released(Instant::now());
}

impl Axio {
    /// The window came to the front or went behind another one.
    pub(crate) fn keys_start_again(&mut self, cx: &mut Context<Self>) {
        cx.default_global::<AfterPage>().switched(Instant::now());
        self.settings_start_again(cx);
    }

    pub(crate) fn ask_from_key(
        &mut self,
        _: &AskAgent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let covered = self.page.is_some();
        if !covered && !cx.default_global::<AfterPage>().allows(Instant::now()) {
            return;
        }
        self.act(Command::Turns(turns::Command::Ask), window, cx);
        if covered && self.page.is_none() {
            cx.default_global::<AfterPage>().closed(Instant::now());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_key_that_only_uncovered_a_draft_cannot_send_it() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let press = |key: &mut AfterPage, ms| {
            key.pressed(at(ms));
            key.allows(at(ms))
        };
        let mut key = AfterPage::default();
        assert!(press(&mut key, 0));
        key.closed(at(0));
        assert!(!press(&mut key, 1000), "a held key sent the draft");
        for ms in (1100..2000).step_by(30) {
            key.released(at(ms));
            assert!(!press(&mut key, ms), "an X11 repeat sent the draft");
        }
        key.released(at(2000));
        assert!(press(&mut key, 2130));
        key.closed(at(3000));
        key.released(at(3050));
        assert!(!press(&mut key, 3699));
        key.released(at(3750));
        assert!(press(&mut key, 3900), "a press of its own did nothing");
        key.closed(at(4000));
        key.released(at(4050));
        assert!(press(&mut key, 4700));
    }

    #[test]
    fn a_key_held_while_the_window_was_behind_another_cannot_send_the_draft() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        // Down when the page closed, or only since the other window.
        for ours in [true, false] {
            // X11 can insert a release before each repeat.
            for releases in [false, true] {
                let mut key = AfterPage::default();
                if ours {
                    key.pressed(at(0));
                }
                key.closed(at(0));
                key.switched(at(1000));
                key.switched(at(5000));
                for ms in (5030..6000).step_by(30) {
                    if releases {
                        key.released(at(ms));
                    }
                    key.pressed(at(ms));
                    assert!(!key.allows(at(ms)), "{ours} {releases} sent after {ms}");
                }
                key.released(at(6000));
                key.pressed(at(6200));
                assert!(key.allows(at(6200)), "a new press did nothing");
            }
        }
    }

    #[test]
    fn the_menu_sends_without_waiting_for_a_key() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut menu = AfterPage::default();
        for ms in [0, 5000] {
            menu.closed(at(ms));
            assert!(!menu.allows(at(ms + 300)), "a second quick click sent it");
            assert!(menu.allows(at(ms + 700)), "the menu waited for a key");
            // A key that is long up again is not waited for either.
            menu.pressed(at(ms + 1000));
            menu.released(at(ms + 1050));
        }

        // The key closed the page and came up, and then the menu is used.
        menu.pressed(at(9000));
        menu.closed(at(9000));
        assert!(!menu.allows(at(9900)), "the key is still down");
        menu.released(at(9950));
        assert!(menu.allows(at(10_100)), "the menu waited for another key");

        // The key came up in another app, before the page closed or after.
        for page_first in [true, false] {
            let mut menu = AfterPage::default();
            menu.pressed(at(0));
            if page_first {
                menu.closed(at(0));
            }
            menu.switched(at(1000));
            menu.switched(at(5000));
            if !page_first {
                menu.closed(at(5100));
            }
            assert!(menu.allows(at(5800)), "the menu waited for a lost release");
        }
    }
}
