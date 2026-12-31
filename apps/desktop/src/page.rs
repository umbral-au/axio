//! A page fills the main area. What it covers stays as it was, so closing it
//! goes back to the same chat, draft and panes.
use super::*;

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
    pub fn restore(&self) -> Option<&gpui::FocusHandle> {
        self.restore.as_ref()
    }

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

    /// Gives the keyboard to the page. What has it there keeps it, for after a
    /// question the list no longer knows its row. In Settings the keyboard
    /// never goes to a row that nobody chose.
    pub fn focus_page(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &self.page else {
            return;
        };
        if open.list.focus.contains_focused(window, cx) {
            return;
        }
        match &open.page {
            Page::Activity => window.focus(&open.list.focus, cx),
            Page::Settings(state) if state.sections.focus.contains_focused(window, cx) => {}
            Page::Settings(_) => self.focus_settings_search(window, cx),
        }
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
        let mut list = ui::Browser::new(cx);
        if let Page::Settings(state) = &page {
            list.otherwise = Some(state.search.view.focus_handle(cx));
        }
        self.page = Some(Open {
            page,
            list,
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
            rules::OnPage::Focuses(keys::Region::Dock) if self.work().expanded => return false,
            rules::OnPage::Focuses(pane) => pane,
        };
        self.focus_region(pane, window, cx);
        true
    }
}
