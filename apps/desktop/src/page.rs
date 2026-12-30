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

// A shortcut that only uncovered a draft must come up before it can
// send. X11 can insert a release immediately before each repeat.
#[derive(Default)]
struct AfterPage {
    closed: Option<Instant>,
    released: Option<Instant>,
}

impl gpui::Global for AfterPage {}

impl AfterPage {
    fn closed(&mut self, at: Instant) {
        self.closed = Some(at);
        self.released = None;
    }

    fn released(&mut self, at: Instant) {
        self.released = Some(at);
    }

    fn allows(&mut self, at: Instant) -> bool {
        let Some(closed) = self.closed else {
            return true;
        };
        let fresh = self
            .released
            .take()
            .is_some_and(|up| at - up >= question::TAP / 4);
        if !fresh || at - closed < question::READ {
            return false;
        }
        self.closed = None;
        true
    }
}

pub fn send_released(cx: &mut App) {
    if cx.has_global::<AfterPage>() {
        cx.global_mut::<AfterPage>().released(Instant::now());
    }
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
        let mut key = AfterPage::default();
        assert!(key.allows(at(0)));
        key.closed(at(0));
        assert!(!key.allows(at(1000)), "a held key sent the draft");
        for ms in (1100..2000).step_by(30) {
            key.released(at(ms));
            assert!(!key.allows(at(ms)), "an X11 repeat sent the draft");
        }
        key.released(at(2000));
        assert!(key.allows(at(2130)));
        key.closed(at(3000));
        key.released(at(3050));
        assert!(!key.allows(at(3699)));
        key.closed(at(4000));
        key.released(at(4050));
        assert!(key.allows(at(4700)));
    }
}
