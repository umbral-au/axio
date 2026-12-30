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
}

impl gpui::Global for AfterPage {}

impl AfterPage {
    // X11 can insert a release immediately before each repeat.
    fn follow(&mut self, at: Instant) {
        if !self.down && self.up.is_none_or(|up| at - up >= question::TAP / 4) {
            self.held = false;
        }
    }

    fn pressed(&mut self, at: Instant) {
        self.follow(at);
        self.down = true;
    }

    fn released(&mut self, at: Instant) {
        self.down = false;
        self.up = Some(at);
    }

    fn closed(&mut self, at: Instant) {
        self.closed = Some(at);
        self.held = self.down;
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
    }
}
