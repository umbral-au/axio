//! A page fills the main area. What it covers stays as it was, so closing it
//! goes back to the same chat, draft and panes.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Activity,
}

impl Page {
    pub fn title(self) -> &'static str {
        match self {
            Self::Activity => "Activity",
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
        if self.page.as_ref().is_some_and(|open| open.page == page) {
            if self.picker.is_some() {
                self.dismiss_picker(window, cx);
            } else {
                self.close_page(window, cx);
            }
            return;
        }
        let restore = self
            .finish_picker()
            .or_else(|| self.file_browser.keyboard(window, cx))
            .or_else(|| window.focused(cx));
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

// These change nothing in the main area, open a list above the page, or
// close the page themselves once they have something to show.
pub fn keeps_page(cmd: &Command, index: usize) -> bool {
    match cmd {
        // Folds the project whose chat is under the page.
        Command::Chats(chats::Command::Project(i)) => *i == index && *i != 0,
        Command::Activity(activity::Command::List)
        | Command::Activity(activity::Command::Filter(_))
        | Command::Commands
        | Command::Settings(settings::Command::Open)
        | Command::Shortcuts
        | Command::Files(files::Command::QuickOpen)
        | Command::Chats(chats::Command::RecentProjects)
        | Command::Voice(voice::Command::Words) => true,
        Command::Sidebar
        | Command::Narrower
        | Command::Wider
        | Command::Chats(chats::Command::Search)
        | Command::CancelField
        | Command::Chats(chats::Command::SearchSaved)
        | Command::Chats(chats::Command::SearchMessages)
        | Command::Chats(chats::Command::SavedPage(..))
        | Command::Chats(chats::Command::LoadSaved)
        | Command::Chats(chats::Command::Archived)
        | Command::Step(_)
        | Command::Region(_) => true,
        Command::Dismiss
        | Command::Activity(activity::Command::ToggleAttention)
        | Command::Activity(activity::Command::Notify(_))
        | Command::Activity(activity::Command::ChooseNotifications)
        | Command::Settings(settings::Command::SavePreferences)
        | Command::Settings(settings::Command::ClearPreferences)
        | Command::Chats(chats::Command::Reveal)
        | Command::CloseWindow
        | Command::Voice(voice::Command::Input(_)) => true,
        Command::Chats(chats::Command::Pick)
        | Command::Activity(activity::Command::Returned(_))
        | Command::Activity(activity::Command::NextReview)
        | Command::Activity(activity::Command::NextUnread) => true,
        Command::Worktrees(worktrees::Command::SetUpAct(act)) => *act != picker::setup::Act::Start,
        _ => cmd.changes_text_size(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use picker::setup::Act;

    #[test]
    fn the_steps_of_a_set_up_lie_above_a_page() {
        for act in [Act::Hide, Act::Cancel, Act::Again, Act::Leave] {
            assert!(
                keeps_page(&Command::Worktrees(worktrees::Command::SetUpAct(act)), 1),
                "{act:?}"
            );
        }
        // This one shows the chat that the prompt goes to.
        assert!(!keeps_page(
            &Command::Worktrees(worktrees::Command::SetUpAct(Act::Start)),
            1
        ));
    }
}
