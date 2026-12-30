//! What happens to the things that are open when a command comes: the list, the
//! page and Find close, the text field clears and a spoken reply goes on. Here is
//! what each command does differently.
use crate::keys::Region;
use crate::project::Dock;
use crate::{Axio, Command, picker};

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
            settings: app.picker.as_ref().is_some_and(|p| p.settings),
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
                Command::Commands | Command::Shortcuts | Command::ProjectEdit(_) => OnList::Stays,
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
            once: matches!(
                self,
                Command::ProjectEdit(picker::search::replace::Action::Apply(_))
            ),
            ..Rules::default()
        }
    }
}
