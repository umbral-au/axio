//! What happens to the things that are open when a command comes: the list, the
//! page and Find close, the text field clears and a spoken reply goes on. Here is
//! what each command does differently.
use crate::changes::{self, pull_request::Action};
use crate::keys::Region;
use crate::project::Dock;
use crate::worktrees::{self, setup::Act};
use crate::{Axio, Command, chats, models, picker, settings, terminal, turns, voice};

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
    /// What a click on a button for it changes at once, if it does. Such a click counts only if the
    /// button had been there for a moment and meant the same.
    pub acts: Option<On>,
}

/// What such a command is about.
#[derive(Clone, PartialEq)]
pub enum On {
    Chat,
    /// The open one.
    File,
    /// The command names it.
    This(String),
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
#[derive(Default)]
pub struct Open {
    pub settings: bool,
    /// The command is a row of Settings that was just pressed.
    pub row: bool,
    /// The command comes from a list that such a row opened over Settings.
    pub over: bool,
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
        let settings = app.settings_page();
        let commands = |list: &picker::Picker| list.shown::<picker::Commands>().is_some();
        Self {
            settings: app.settings_open(),
            row: settings.is_some_and(|page| page.pressed),
            over: settings.is_some() && app.picker.as_ref().is_some_and(|list| !commands(list)),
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

    pub fn rules(&self, open: &Open) -> Rules {
        let mut rules = self.usual(open);
        if self.leads_back(open) {
            rules.page = OnPage::Stays;
        }
        rules
    }

    /// Whether Settings stay open because the choice was made there. Shortcuts,
    /// menus and Commands go by the rule of each area, also over Settings.
    fn leads_back(&self, open: &Open) -> bool {
        if open.row {
            // This one shows the project.
            return !matches!(self, Command::Chats(chats::Command::Resume(_)));
        }
        open.over
            && matches!(
                self,
                Command::Models(models::Command::Choose(_) | models::Command::CheckAgents)
                    | Command::Settings(settings::Command::SignIn | settings::Command::ApiKey(_))
                    | Command::Worktrees(worktrees::Command::ChangeSetUp(_))
            )
    }

    fn usual(&self, open: &Open) -> Rules {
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
                Command::Commands | Command::Shortcuts | Command::Dismiss => OnList::Stays,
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
            keeps_find: matches!(self, Command::Sidebar | Command::Dismiss | Command::Step(_)),
            field: match self {
                // It uses what the text field in the sidebar holds.
                Command::CancelField => OnField::Stays,
                // It is only about the message.
                Command::Dismiss => OnField::Stays,
                // Its own buttons come next.
                Command::Step(_) => OnField::Stays,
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
    fn tab_leaves_find_and_a_text_field_open() {
        // Closed, they would hand the keyboard and the next letters to the file,
        // and a name that was typed would be gone.
        for forward in [true, false] {
            let rules = Command::Step(forward).rules(&Open::default());
            assert!(rules.keeps_find && matches!(rules.field, OnField::Stays));
        }
    }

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
}
