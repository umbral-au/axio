//! What happens to the things that are open when a command comes: the list, the
//! page and Find close, the text field clears and a spoken reply goes on. Here is
//! what each command does differently.
use crate::keys::Region;
use crate::project::Dock;
use crate::{
    Axio, Command, activity, changes, chats, files, page, picker, prompt, settings, terminal,
    turns, voice, worktrees,
};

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
            } else {
                Before::All
            },
            keeps_find: keeps_find(self, open),
            field: if keeps_field(self) {
                OnField::Stays
            } else if matches!(
                self,
                Command::Chats(chats::Command::Show(..))
                    | Command::Chats(chats::Command::Restore(..))
            ) {
                OnField::KeepsSearch
            } else {
                OnField::Clears
            },
            keeps_manage: matches!(
                self,
                Command::Chats(chats::Command::Manage) | Command::Chats(chats::Command::Pin)
            ),
            records_place: records_place(self),
            reveals_editor: matches!(
                self,
                Command::Files(files::Command::Editor)
                    | Command::Files(files::Command::Focus)
                    | Command::Files(files::Command::Close)
            ),
            once: once(self),
        }
    }
}

/// Settings stay open to show the change, and so does a page below them.
fn keeps_settings(cmd: &Command) -> bool {
    match cmd {
        Command::Files(files::Command::ToggleWrap)
        | Command::Activity(activity::Command::ToggleAttention)
        | Command::Activity(activity::Command::Notify(_)) => true,
        #[cfg(unix)]
        Command::Terminal(terminal::Command::ToggleStartup) => true,
        Command::Voice(voice::Command::ToggleKey)
        | Command::Voice(voice::Command::ToggleStyle)
        | Command::Voice(voice::Command::NextSpelling) => true,
        #[cfg(feature = "voice-local")]
        Command::Voice(voice::Command::ToggleReplies)
        | Command::Voice(voice::Command::ToggleInterruption)
        | Command::Voice(voice::Command::ToggleShortReplies) => true,
        _ => false,
    }
}

/// These work on the list of dictation words, which stays with a page below it.
fn keeps_words(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::Voice(voice::Command::Words)
            | Command::Voice(voice::Command::AddWord(_))
            | Command::Voice(voice::Command::EditWord(_))
            | Command::Voice(voice::Command::RemoveWord(_))
    )
}

/// These open another list, work on this one or close it themselves.
fn keeps_list(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::Commands
            | Command::Turns(turns::Command::DeclineNote(..))
            | Command::Changes(changes::Command::Lines)
            | Command::Files(files::Command::New)
            | Command::Files(files::Command::Create(..))
            | Command::Files(files::Command::NewFolder)
            | Command::Files(files::Command::CreateFolder(..))
            | Command::Files(files::Command::MoveTo(..))
            | Command::Files(files::Command::JumpTo(..))
            | Command::Files(files::Command::GoToLine)
            | Command::Files(files::Command::GoToSymbol)
            | Command::Files(files::Command::JumpToSymbol(_))
            | Command::Settings(settings::Command::Open)
            | Command::Shortcuts
            | Command::Prompt(prompt::Command::FollowUps)
            | Command::Prompt(prompt::Command::MoveDraft)
            | Command::Prompt(prompt::Command::MoveDraftTo(_))
            | Command::ProjectEdit(_)
            | Command::Prompt(prompt::Command::RemoveFollowUp(_))
            | Command::Worktrees(worktrees::Command::Switch)
            | Command::Worktrees(worktrees::Command::Remove)
            | Command::Worktrees(worktrees::Command::SetUp)
            | Command::Worktrees(worktrees::Command::ChangeSetUp(_))
            | Command::Worktrees(worktrees::Command::SetUpAct(_))
            | Command::Terminal(terminal::Command::Rename(_))
            | Command::Changes(changes::Command::CommitStaged)
            | Command::Worktrees(worktrees::Command::Branches(_))
            | Command::Chats(chats::Command::RecentProjects)
            | Command::Files(files::Command::QuickOpen)
            | Command::Prompt(prompt::Command::InsertPath)
            | Command::Prompt(prompt::Command::PlacePath(_))
            | Command::Activity(activity::Command::List)
            | Command::Activity(activity::Command::Filter(_))
    )
}

fn uncovers(cmd: &Command, open: &Open) -> OnPage {
    match cmd {
        Command::Close
        | Command::Turns(turns::Command::Ask)
        | Command::Files(files::Command::Close) => OnPage::Ends,
        Command::Terminal(terminal::Command::Toggle) if open.terminal => {
            OnPage::Focuses(Region::Terminal)
        }
        Command::Files(files::Command::Toggle) if open.dock == Some(Dock::Files) => {
            OnPage::Focuses(Region::Dock)
        }
        Command::Changes(changes::Command::Toggle) if open.dock == Some(Dock::Changes) => {
            OnPage::Focuses(Region::Dock)
        }
        _ => OnPage::Closes,
    }
}

/// The first ones leave everything as it is. The others handle the spoken reply
/// and the recording themselves.
fn quiet(cmd: &Command) -> bool {
    cmd.changes_text_size()
        || match cmd {
            Command::Voice(voice::Command::Input(_)) => true,
            #[cfg(feature = "voice-local")]
            Command::Voice(voice::Command::ToggleReplies)
            | Command::Voice(voice::Command::StartConversation)
            | Command::Voice(voice::Command::SpeakNow) => true,
            _ => false,
        }
}

#[cfg(any(test, feature = "voice-local"))]
fn stops_reply(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::Chats(chats::Command::Show(..))
            | Command::Chats(chats::Command::New)
            | Command::Chats(chats::Command::NewHere)
            | Command::Chats(chats::Command::Archive)
            | Command::Chats(chats::Command::Delete)
            | Command::Sample
            | Command::Chats(chats::Command::Project(_))
            | Command::Chats(chats::Command::CloseProject)
            | Command::Chats(chats::Command::RemoveProject)
            | Command::Prompt(prompt::Command::DraftRecovery)
            | Command::Chats(chats::Command::ChatOrganization)
            | Command::Prompt(prompt::Command::FollowUpRecovery)
            | Command::Chats(chats::Command::Pick)
            | Command::Chats(chats::Command::Restore(..))
            | Command::CloseWindow
            | Command::Turns(turns::Command::Ask)
            | Command::Turns(turns::Command::Stop)
    )
}

fn keeps_find(cmd: &Command, open: &Open) -> bool {
    match cmd {
        Command::Sidebar | Command::Files(files::Command::EditLines(..)) => true,
        Command::Terminal(terminal::Command::AddOutput(_))
        | Command::Terminal(terminal::Command::OpenOutput(_)) => open.reader,
        Command::Files(files::Command::Save) | Command::Files(files::Command::SaveAll) => {
            open.editing && !open.review
        }
        _ => false,
    }
}

/// These use what the text field in the sidebar holds.
fn keeps_field(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::Turns(turns::Command::Ask)
            | Command::Chats(chats::Command::SearchSaved)
            | Command::Chats(chats::Command::SearchMessages)
            | Command::Chats(chats::Command::SavedPage(..))
            | Command::Chats(chats::Command::ApplyTitle)
            | Command::Chats(chats::Command::Search)
            | Command::CancelField
            | Command::Chats(chats::Command::Rename)
    )
}

fn records_place(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::Files(files::Command::Open(_))
            | Command::Files(files::Command::Reopen)
            | Command::Files(files::Command::OpenAt(..))
            | Command::Terminal(terminal::Command::OpenOutput(_))
            | Command::Terminal(terminal::Command::OpenOutputAt(..))
            | Command::Files(files::Command::JumpTo(..))
            | Command::Files(files::Command::JumpToSymbol(_))
            | Command::Files(files::Command::Create(..))
            | Command::Changes(changes::Command::Open(..))
    )
}

fn once(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::Turns(turns::Command::DecideAction(..))
            | Command::Turns(turns::Command::AllowInChat(..))
            | Command::Turns(turns::Command::ReviewAction(..))
            | Command::Turns(turns::Command::Stop)
            | Command::ProjectEdit(picker::search::replace::Action::Apply(_))
            | Command::Terminal(terminal::Command::New(..))
            | Command::Terminal(terminal::Command::Close(_))
            | Command::Terminal(terminal::Command::Restart(_))
            | Command::Terminal(terminal::Command::Interrupt(_))
            | Command::Changes(changes::Command::PullRequest(_))
    )
}
