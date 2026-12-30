//! What happens to the things that are open when a command comes: the list, the
//! page and Find close, the text field clears and a spoken reply goes on. Here is
//! what each command does differently.
use crate::changes::{self, pull_request::Action};
use crate::keys::Region;
use crate::project::Dock;
use crate::worktrees::{self, setup::Act};
use crate::{Axio, Command, prompt, settings, terminal, turns, voice};

/// The defaults are what most commands do.
#[derive(Default)]
pub struct Rules {
    pub list: OnList,
    pub page: OnPage,
    #[cfg(any(test, feature = "voice-local"))]
    pub stops_reply: bool,
    pub before: Before,
    pub keeps_find: bool,
    pub field: OnField,
    pub keeps_manage: bool,
    /// Goes somewhere else in the files, so Back returns from there.
    pub records_place: bool,
    /// Can show a file again that changed meanwhile.
    pub reveals_editor: bool,
    /// The second click of a double click does not count. Another button can be
    /// in the same place by then.
    pub once: bool,
}

#[derive(Default, PartialEq)]
pub enum OnList {
    #[default]
    Closes,
    /// The list closes, and that is all the command does.
    Ends,
    Stays,
    /// Settings stay open and show the change.
    Refreshes,
}

/// A page covers the chat and the panes.
#[derive(Default)]
pub enum OnPage {
    #[default]
    Closes,
    /// The page closes, and that is all the command does.
    Ends,
    /// The page closes and this region gets the keyboard instead.
    Focuses(Region),
    Stays,
}

/// What ends before the command runs.
#[derive(Default, PartialEq)]
pub enum Before {
    /// Dictation, Find, the text field, the menu of the chats and the last message.
    #[default]
    All,
    Dictation,
    Nothing,
}

#[derive(Default)]
pub enum OnField {
    #[default]
    Clears,
    /// It clears, but the search in it goes on until the command is done.
    KeepsSearch,
    Stays,
}

/// What is open, as far as a rule asks for it.
pub struct Open {
    pub settings: bool,
    pub project: usize,
    pub dock: Option<Dock>,
    pub terminal: bool,
    /// Find looks through the text of a terminal.
    pub reader: bool,
    pub editing: bool,
    pub review: bool,
}

impl Open {
    pub fn now(app: &Axio) -> Self {
        let project = app.project();
        Self {
            settings: app.settings_open(),
            project: app.index,
            dock: project.dock,
            terminal: app.work().panel,
            reader: app.find.output.is_some(),
            editing: project.editing(),
            review: project.review,
        }
    }
}

impl Command {
    /// Whether it stops something that runs. A row for it never waits for a
    /// second click, not even with the one that brings the window to the front.
    pub fn stops(&self) -> bool {
        matches!(
            self,
            Command::Turns(turns::Command::Stop)
                | Command::Worktrees(worktrees::Command::SetUpAct(Act::Cancel))
                | Command::Changes(changes::Command::PullRequest(Action::Stop))
                | Command::Settings(settings::Command::StopSignIn)
                | Command::Terminal(terminal::Command::Interrupt(_))
                | Command::Voice(
                    voice::Command::Input(voice::Input::Cancel) | voice::Command::FetchModel(false)
                )
        )
    }

    /// Whether its button does something at once that nobody can take back. The
    /// buttons that send are known to `send_key`.
    pub fn lasts(&self) -> bool {
        matches!(
            self,
            Command::Terminal(
                terminal::Command::Interrupt(_)
                    | terminal::Command::Restart(_)
                    | terminal::Command::Close(_)
            ) | Command::Changes(changes::Command::PullRequest(Action::Send))
                | Command::Prompt(prompt::Command::RemovePicture(_))
                | Command::Voice(voice::Command::KeptWords(false))
        )
    }

    pub fn rules(&self, open: &Open) -> Rules {
        if let Some(own) = self.of() {
            return own.rules(open);
        }
        // These leave everything as it is.
        if self.changes_text_size() {
            return Rules {
                list: OnList::Stays,
                page: OnPage::Stays,
                before: Before::Nothing,
                ..Rules::default()
            };
        }
        Rules {
            list: match self {
                Command::CancelField | Command::Close => OnList::Ends,
                Command::Commands | Command::Shortcuts => OnList::Stays,
                _ => OnList::Closes,
            },
            page: match self {
                Command::Close => OnPage::Ends,
                Command::Commands
                | Command::Shortcuts
                | Command::Sidebar
                | Command::Narrower
                | Command::Wider
                | Command::CancelField
                | Command::Step(_)
                | Command::Region(_)
                | Command::Dismiss
                | Command::CloseWindow => OnPage::Stays,
                _ => OnPage::Closes,
            },
            #[cfg(any(test, feature = "voice-local"))]
            stops_reply: matches!(self, Command::Sample | Command::CloseWindow),
            keeps_find: matches!(self, Command::Sidebar),
            field: match self {
                // It uses what the text field in the sidebar holds.
                Command::CancelField => OnField::Stays,
                _ => OnField::Clears,
            },
            ..Rules::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_ends_running_work_stops_something() {
        let set_up = |act| Command::Worktrees(worktrees::Command::SetUpAct(act));
        let pull = |action| Command::Changes(changes::Command::PullRequest(action));
        for stops in [
            Command::Turns(turns::Command::Stop),
            set_up(Act::Cancel),
            pull(Action::Stop),
            Command::Settings(settings::Command::StopSignIn),
            Command::Terminal(terminal::Command::Interrupt(1)),
            Command::Voice(voice::Command::Input(voice::Input::Cancel)),
            Command::Voice(voice::Command::FetchModel(false)),
        ] {
            assert!(stops.stops());
        }
        for other in [
            set_up(Act::Hide),
            set_up(Act::Again),
            set_up(Act::Start),
            set_up(Act::Leave),
            pull(Action::Look),
            pull(Action::Send),
            pull(Action::Cancel),
            Command::Terminal(terminal::Command::Restart(1)),
            Command::Voice(voice::Command::FetchModel(true)),
            Command::CancelField,
        ] {
            assert!(!other.stops());
        }
    }

    #[test]
    fn a_button_that_nobody_can_take_back_wants_a_new_key() {
        let pull = |action| Command::Changes(changes::Command::PullRequest(action));
        for lasts in [
            Command::Terminal(terminal::Command::Interrupt(1)),
            Command::Terminal(terminal::Command::Restart(1)),
            Command::Terminal(terminal::Command::Close(1)),
            pull(Action::Send),
            Command::Prompt(prompt::Command::RemovePicture("a".into())),
            Command::Voice(voice::Command::KeptWords(false)),
        ] {
            assert!(lasts.lasts());
        }
        for other in [
            // It asks first, and never waits.
            Command::Turns(turns::Command::Stop),
            pull(Action::Cancel),
            pull(Action::Stop),
            Command::Terminal(terminal::Command::Expand),
            Command::Voice(voice::Command::KeptWords(true)),
            Command::CancelField,
        ] {
            assert!(!other.lasts());
        }
    }
}
