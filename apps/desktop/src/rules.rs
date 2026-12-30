//! Which commands are exceptions to what happens before every command: the list,
//! the page and Find close, the text field clears and a spoken reply stops.
use crate::project::Dock;
use crate::{Command, keys, picker};

/// What happens to a page that covers the rest when a command needs that rest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Covered {
    /// The page closes and the command runs.
    Runs,
    /// The page closes, and that is all the command does.
    Ends,
    /// The page closes and this region gets the keyboard instead.
    Focuses(keys::Region),
}

/// Settings stay open to show the change, and so does a page below them.
pub fn keeps_settings(cmd: &Command) -> bool {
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
pub fn keeps_words(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::DictationWords
            | Command::AddWord(_)
            | Command::EditWord(_)
            | Command::RemoveWord(_)
    )
}

/// These open another list, work on this one or close it themselves.
pub fn keeps_list(cmd: &Command) -> bool {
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

/// With a list open, these close it and do nothing else.
pub fn only_closes(cmd: &Command) -> bool {
    matches!(cmd, Command::CancelField | Command::Close)
}

/// `dock` and `panel` are the side pane and the terminal that the page covers.
pub fn uncovers(cmd: &Command, dock: Option<Dock>, panel: bool) -> Covered {
    match cmd {
        Command::Close | Command::Ask | Command::CloseFile => Covered::Ends,
        Command::Terminal if panel => Covered::Focuses(keys::Region::Terminal),
        Command::Files if dock == Some(Dock::Files) => Covered::Focuses(keys::Region::Dock),
        Command::Changes if dock == Some(Dock::Changes) => Covered::Focuses(keys::Region::Dock),
        _ => Covered::Runs,
    }
}

/// These leave everything as it is.
pub fn quiet(cmd: &Command) -> bool {
    cmd.changes_text_size() || matches!(cmd, Command::MatchCase | Command::WholeWord)
}

/// These handle the spoken reply and the recording themselves.
#[cfg(feature = "voice-local")]
pub fn own_voice(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::ToggleReplies | Command::StartConversation | Command::SpeakNow
    )
}

#[cfg(any(test, feature = "voice-local"))]
pub fn stops_reply(cmd: &Command) -> bool {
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
pub fn is_find(cmd: &Command) -> bool {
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

/// `reader` is the text of a terminal, `editing` a file that is not in `review`.
pub fn keeps_find(cmd: &Command, reader: bool, editing: bool, review: bool) -> bool {
    matches!(cmd, Command::Sidebar | Command::EditLines(..))
        || (matches!(cmd, Command::AddOutput(_) | Command::OpenOutput(_)) && reader)
        || (matches!(cmd, Command::Save | Command::SaveAll) && editing && !review)
}

/// These use what the text field in the sidebar holds.
pub fn keeps_field(cmd: &Command) -> bool {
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

/// These clear the field, but the search in it goes on until they are done.
pub fn keeps_search(cmd: &Command) -> bool {
    matches!(cmd, Command::Chat(..) | Command::Restore(..))
}

pub fn keeps_manage(cmd: &Command) -> bool {
    matches!(cmd, Command::Manage | Command::Pin)
}

/// These go somewhere else in the files, so Back returns from there.
pub fn records_place(cmd: &Command) -> bool {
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

/// These can show a file again that changed meanwhile.
pub fn reveals_editor(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::Editor | Command::FocusFile | Command::CloseFile
    )
}

/// The second click of a double click does not count for these. Another button
/// can be in the same place by then.
pub fn once(cmd: &Command) -> bool {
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
