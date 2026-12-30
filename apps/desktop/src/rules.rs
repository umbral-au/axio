//! What happens to the things that are open when a command comes: the list, the
//! page and Find close, the text field clears and a spoken reply goes on. Here is
//! what each command does differently.
use crate::keys::Region;
use crate::project::Dock;
use crate::{Axio, Command, page, picker};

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
        let refreshes = open.settings && keeps_settings(self);
        let words = keeps_words(self);
        Rules {
            list: if refreshes {
                OnList::Refreshes
            } else if words || self.changes_text_size() || keeps_list(self) {
                OnList::Stays
            } else if matches!(self, Command::CancelField | Command::Close) {
                OnList::Ends
            } else {
                OnList::Closes
            },
            page: if refreshes || words || page::keeps_page(self, open.project) {
                OnPage::Stays
            } else {
                uncovers(self, open)
            },
            #[cfg(any(test, feature = "voice-local"))]
            stops_reply: stops_reply(self),
            before: if quiet(self) {
                Before::Nothing
            } else if is_find(self) {
                Before::Dictation
            } else {
                Before::All
            },
            keeps_find: keeps_find(self, open),
            field: if keeps_field(self) {
                OnField::Stays
            } else if matches!(self, Command::Chat(..) | Command::Restore(..)) {
                OnField::KeepsSearch
            } else {
                OnField::Clears
            },
            keeps_manage: matches!(self, Command::Manage | Command::Pin),
            records_place: records_place(self),
            reveals_editor: matches!(
                self,
                Command::Editor | Command::FocusFile | Command::CloseFile
            ),
            once: once(self),
        }
    }
}

/// Settings stay open to show the change, and so does a page below them.
fn keeps_settings(cmd: &Command) -> bool {
    match cmd {
        Command::ToggleWrap | Command::ToggleAttention | Command::Notify(_) => true,
        #[cfg(unix)]
        Command::ToggleStartup => true,
        Command::ToggleDictationKey | Command::ToggleDictationStyle | Command::NextSpelling => true,
        #[cfg(feature = "voice-local")]
        Command::ToggleReplies | Command::ToggleInterruption | Command::ToggleShortReplies => true,
        _ => false,
    }
}

/// These work on the list of dictation words, which stays with a page below it.
fn keeps_words(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::DictationWords
            | Command::AddWord(_)
            | Command::EditWord(_)
            | Command::RemoveWord(_)
    )
}

/// These open another list, work on this one or close it themselves.
fn keeps_list(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::Commands
            | Command::DeclineNote(..)
            | Command::ChangedLines
            | Command::NewFile
            | Command::CreateFile(..)
            | Command::NewFolder
            | Command::CreateFolder(..)
            | Command::MoveTo(..)
            | Command::JumpTo(..)
            | Command::GoToLine
            | Command::GoToSymbol
            | Command::JumpToSymbol(_)
            | Command::Settings
            | Command::Shortcuts
            | Command::FollowUps
            | Command::MoveDraft
            | Command::MoveDraftTo(_)
            | Command::MatchCase
            | Command::WholeWord
            | Command::ProjectEdit(_)
            | Command::RemoveFollowUp(_)
            | Command::SwitchWorktree
            | Command::RemoveWorktree
            | Command::SetUpWorktrees
            | Command::ChangeSetUp(_)
            | Command::SetUpAct(_)
            | Command::RenameTerminal(_)
            | Command::CommitStaged
            | Command::Branches(_)
            | Command::RecentProjects
            | Command::QuickOpen
            | Command::InsertPath
            | Command::PlacePath(_)
            | Command::ProjectSearch
            | Command::ActivityList
            | Command::ActivityFilter(_)
    )
}

fn uncovers(cmd: &Command, open: &Open) -> OnPage {
    match cmd {
        Command::Close | Command::Ask | Command::CloseFile => OnPage::Ends,
        Command::Terminal if open.terminal => OnPage::Focuses(Region::Terminal),
        Command::Files if open.dock == Some(Dock::Files) => OnPage::Focuses(Region::Dock),
        Command::Changes if open.dock == Some(Dock::Changes) => OnPage::Focuses(Region::Dock),
        _ => OnPage::Closes,
    }
}

/// The first ones leave everything as it is. The others handle the spoken reply
/// and the recording themselves.
fn quiet(cmd: &Command) -> bool {
    cmd.changes_text_size()
        || match cmd {
            Command::MatchCase | Command::WholeWord | Command::Voice(_) => true,
            #[cfg(feature = "voice-local")]
            Command::ToggleReplies | Command::StartConversation | Command::SpeakNow => true,
            _ => false,
        }
}

#[cfg(any(test, feature = "voice-local"))]
fn stops_reply(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::Chat(..)
            | Command::NewChat
            | Command::NewChatHere
            | Command::Archive
            | Command::DeleteChat
            | Command::Sample
            | Command::Project(_)
            | Command::CloseProject
            | Command::RemoveProject
            | Command::DraftRecovery
            | Command::ChatOrganization
            | Command::FollowUpRecovery
            | Command::Pick
            | Command::Restore(..)
            | Command::CloseWindow
            | Command::Ask
            | Command::Stop
    )
}

/// These belong to Find itself.
fn is_find(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::FindOutput
            | Command::SelectOutput
            | Command::ShowReplace
            | Command::ReplaceOne
            | Command::ReplaceAll
            | Command::ShowFind
            | Command::FindSelection
            | Command::FindNext
            | Command::FindPrevious
            | Command::CloseFind
    )
}

fn keeps_find(cmd: &Command, open: &Open) -> bool {
    match cmd {
        Command::Sidebar | Command::EditLines(..) => true,
        Command::AddOutput(_) | Command::OpenOutput(_) => open.reader,
        Command::Save | Command::SaveAll => open.editing && !open.review,
        _ => false,
    }
}

/// These use what the text field in the sidebar holds.
fn keeps_field(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::Ask
            | Command::SearchSaved
            | Command::SearchMessages
            | Command::SavedPage(..)
            | Command::ApplyTitle
            | Command::Search
            | Command::CancelField
            | Command::Rename
    )
}

fn records_place(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::File(_)
            | Command::ReopenFile
            | Command::FileAt(..)
            | Command::OpenOutput(_)
            | Command::OpenOutputAt(..)
            | Command::JumpTo(..)
            | Command::JumpToSymbol(_)
            | Command::CreateFile(..)
            | Command::OpenChange(..)
            | Command::OpenHit(_)
            | Command::NextResult
            | Command::PreviousResult
    )
}

fn once(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::DecideAction(..)
            | Command::AllowInChat(..)
            | Command::ReviewAction(..)
            | Command::Stop
            | Command::ProjectEdit(picker::search::replace::Action::Apply(_))
            | Command::NewTerminal(..)
            | Command::CloseTerminal(_)
            | Command::Restart(_)
            | Command::Interrupt(_)
            | Command::PullRequest(_)
    )
}
