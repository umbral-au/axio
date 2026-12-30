//! A fixed name for each command, for the tables in this folder.
//!
//! A table never changes because a command gets another name or moves into the
//! enum of its area. Only the two sides on the right of its label change here:
//! what the label means now and, for a command that carries data, one of it.
use crate::picker::{Filter, branches::Purpose, search::replace::Action as Edit, setup::Act};
use crate::{Command, changes::Scope, notify::Kind, project::lines, turn_files};
use crate::{commits, find, search};
#[cfg(test)]
use sample::*;

#[cfg(test)]
macro_rules! sample {
    ([$($same:tt)+]) => { $($same)+ };
    ([$($pattern:tt)+] $sample:expr) => { $sample };
}

macro_rules! labels {
    ($($(#[$only:meta])* $label:literal [$($pattern:tt)+] $(=> $sample:expr)?;)+) => {
        // Without a `_`, so that a new command needs a label.
        pub fn label(command: &Command) -> &'static str {
            match command {
                $($(#[$only])* $($pattern)+ => $label,)+
            }
        }

        #[cfg(test)]
        pub fn samples() -> Vec<(&'static str, Command)> {
            vec![$($(#[$only])* ($label, sample!([$($pattern)+] $($sample)?)),)+]
        }
    };
}

labels! {
    "SavePreferences" [Command::SavePreferences];
    "ClearPreferences" [Command::ClearPreferences];
    "RememberProject" [Command::RememberProject(_)] => Command::RememberProject(1);
    "Resume" [Command::Resume(_)] => Command::Resume(recent::Entry::sample());
    "ResumeAll" [Command::ResumeAll(_)] => Command::ResumeAll(vec![]);
    "ForgetRecent" [Command::ForgetRecent(_)] => Command::ForgetRecent(recent::Entry::sample());
    "KeepPlace" [Command::KeepPlace];
    "Reopen" [Command::Reopen];
    "Latest" [Command::Latest];
    "QuickOpen" [Command::QuickOpen];
    "InsertPath" [Command::InsertPath];
    "PlacePath" [Command::PlacePath(_)] => Command::PlacePath(String::new());
    "DropPaths" [Command::DropPaths(_)] => Command::DropPaths(vec![]);
    "AddPicture" [Command::AddPicture];
    "RemovePicture" [Command::RemovePicture(_)] => Command::RemovePicture(String::new());
    "ProjectSearch" [Command::ProjectSearch(search::Command::Open)];
    "NextResult" [Command::ProjectSearch(search::Command::Next)];
    "PreviousResult" [Command::ProjectSearch(search::Command::Previous)];
    "OpenHit" [Command::ProjectSearch(search::Command::Hit(_))] => Command::ProjectSearch(search::Command::Hit(hit()));
    "ProjectEdit.Start" [Command::ProjectEdit(Edit::Start(_))] => Command::ProjectEdit(Edit::Start(Arc::new(Location::sample())));
    "ProjectEdit.Toggle" [Command::ProjectEdit(Edit::Toggle(..))] => Command::ProjectEdit(Edit::Toggle(Arc::default(), 0));
    "ProjectEdit.All" [Command::ProjectEdit(Edit::All(_))] => Command::ProjectEdit(Edit::All(Arc::default()));
    "ProjectEdit.Back" [Command::ProjectEdit(Edit::Back(_))] => Command::ProjectEdit(Edit::Back(Arc::default()));
    "ProjectEdit.Review" [Command::ProjectEdit(Edit::Review(_))] => Command::ProjectEdit(Edit::Review(Arc::default()));
    "ProjectEdit.Apply" [Command::ProjectEdit(Edit::Apply(_))] => Command::ProjectEdit(Edit::Apply(Arc::default()));
    "ProjectEdit.Undo" [Command::ProjectEdit(Edit::Undo(_))] => Command::ProjectEdit(Edit::Undo(Arc::new(Batch::sample())));
    "Commands" [Command::Commands];
    "Settings" [Command::Settings];
    "Shortcuts" [Command::Shortcuts];
    "RecentProjects" [Command::RecentProjects];
    "SwitchWorktree" [Command::SwitchWorktree];
    "VisitWorktree" [Command::VisitWorktree(_)] => Command::VisitWorktree(Arc::new(Destination::sample()));
    "RemoveWorktree" [Command::RemoveWorktree];
    "ReviewRemoval" [Command::ReviewRemoval(_)] => Command::ReviewRemoval(Arc::new(Destination::sample()));
    "RemoveThisWorktree" [Command::RemoveThisWorktree];
    "GetWorktreeBack" [Command::GetWorktreeBack];
    "SetUpWorktrees" [Command::SetUpWorktrees];
    "ChangeSetUp" [Command::ChangeSetUp(_)] => Command::ChangeSetUp(setup::Change::Forget);
    "ShowSetUp" [Command::ShowSetUp];
    "SetUpAct.Hide" [Command::SetUpAct(Act::Hide)];
    "SetUpAct.Cancel" [Command::SetUpAct(Act::Cancel)];
    "SetUpAct.Again" [Command::SetUpAct(Act::Again)];
    "SetUpAct.Start" [Command::SetUpAct(Act::Start)];
    "SetUpAct.Leave" [Command::SetUpAct(Act::Leave)];
    "Branches.NewTask" [Command::Branches(Purpose::NewTask)];
    "Branches.Compare" [Command::Branches(Purpose::Compare)];
    "Branches.History" [Command::Commits(commits::Command::Open)];
    "PickBase" [Command::PickBase(_) | Command::Commits(commits::Command::Pick(_))] => Command::PickBase(Arc::new(Choice::sample()));
    "IndexFile" [Command::IndexFile(_)] => Command::IndexFile(Arc::new(IndexTarget::sample()));
    "CommitStaged" [Command::CommitStaged];
    "ReviewCommit" [Command::ReviewCommit(_)] => Command::ReviewCommit(String::new());
    "ReviewTask" [Command::ReviewTask(..)] => Command::ReviewTask(Arc::new(Choice::sample()), String::new());
    "NewFile" [Command::NewFile];
    "CreateFile" [Command::CreateFile(..)] => Command::CreateFile(1, String::new());
    "NewFolder" [Command::NewFolder];
    "CreateFolder" [Command::CreateFolder(..)] => Command::CreateFolder(1, String::new());
    "MoveFile" [Command::MoveFile];
    "MoveRow" [Command::MoveRow(_)] => Command::MoveRow(String::new());
    "MoveTo" [Command::MoveTo(..)] => Command::MoveTo(1, project::Target::sample(), String::new());
    "DeleteFile" [Command::DeleteFile];
    "DeleteRow" [Command::DeleteRow(_)] => Command::DeleteRow(String::new());
    "NextReview" [Command::NextReview];
    "NextUnread" [Command::NextUnread];
    "LargerText" [Command::LargerText];
    "SmallerText" [Command::SmallerText];
    "DefaultText" [Command::DefaultText];
    "ResetLayout" [Command::ResetLayout];
    "Voice" [Command::Voice(_)] => Command::Voice(voice::Input::Cancel);
    "KeptWords" [Command::KeptWords(_)] => Command::KeptWords(true);
    "AllowMicrophone" [Command::AllowMicrophone(_)] => Command::AllowMicrophone(dictate::Access::Denied);
    "SpeechModel" [Command::SpeechModel];
    "FetchModel" [Command::FetchModel(_)] => Command::FetchModel(true);
    "ToggleDictationKey" [Command::ToggleDictationKey];
    "ToggleDictationStyle" [Command::ToggleDictationStyle];
    "NextSpelling" [Command::NextSpelling];
    "DictationWords" [Command::DictationWords];
    "AddWord" [Command::AddWord(_)] => Command::AddWord(word());
    "EditWord" [Command::EditWord(_)] => Command::EditWord(word());
    "RemoveWord" [Command::RemoveWord(_)] => Command::RemoveWord(word());
    #[cfg(feature = "voice-local")] "VoiceSetup" [Command::VoiceSetup];
    #[cfg(feature = "voice-local")] "ToggleVoice" [Command::ToggleVoice];
    #[cfg(feature = "voice-local")] "ToggleInterruption" [Command::ToggleInterruption];
    #[cfg(feature = "voice-local")] "ToggleShortReplies" [Command::ToggleShortReplies];
    #[cfg(feature = "voice-local")] "ToggleReplies" [Command::ToggleReplies];
    #[cfg(feature = "voice-local")] "StartConversation" [Command::StartConversation];
    #[cfg(feature = "voice-local")] "SpeakNow" [Command::SpeakNow];
    "FindOutput" [Command::Find(find::Command::Output)];
    "SelectOutput" [Command::Find(find::Command::SelectOutput)];
    "ShowReplace" [Command::Find(find::Command::ShowReplace)];
    "ReplaceOne" [Command::Find(find::Command::ReplaceOne)];
    "ReplaceAll" [Command::Find(find::Command::ReplaceAll)];
    "ShowFind" [Command::Find(find::Command::Show)];
    "MatchCase" [Command::Find(find::Command::MatchCase)];
    "WholeWord" [Command::Find(find::Command::WholeWord)];
    "FindSelection" [Command::Find(find::Command::Selection)];
    "EditLines.Up" [Command::EditLines(lines::Action::Up, _)] => Command::EditLines(lines::Action::Up, lines());
    "EditLines.Down" [Command::EditLines(lines::Action::Down, _)] => Command::EditLines(lines::Action::Down, lines());
    "EditLines.Duplicate" [Command::EditLines(lines::Action::Duplicate, _)] => Command::EditLines(lines::Action::Duplicate, lines());
    "EditLines.Comment" [Command::EditLines(lines::Action::Comment, _)] => Command::EditLines(lines::Action::Comment, lines());
    "FindNext" [Command::Find(find::Command::Next)];
    "FindPrevious" [Command::Find(find::Command::Previous)];
    "CloseFind" [Command::Find(find::Command::Close)];
    "Pick" [Command::Pick];
    "Terminal" [Command::Terminal];
    "TallerTerminal" [Command::TallerTerminal];
    "ShorterTerminal" [Command::ShorterTerminal];
    "ResetTerminal" [Command::ResetTerminal];
    "Expand" [Command::Expand];
    "NewTerminal" [Command::NewTerminal(..)] => Command::NewTerminal(1, None);
    "TurnFiles.Review" [Command::TurnFiles(turn_files::Action::Review, _)] => Command::TurnFiles(turn_files::Action::Review, 1);
    "TurnFiles.Hide" [Command::TurnFiles(turn_files::Action::Hide, _)] => Command::TurnFiles(turn_files::Action::Hide, 1);
    "TurnFiles.Undo" [Command::TurnFiles(turn_files::Action::Undo, _)] => Command::TurnFiles(turn_files::Action::Undo, 1);
    "SelectTerminal" [Command::SelectTerminal(_)] => Command::SelectTerminal(1);
    "SplitTerminal" [Command::SplitTerminal(..)] => Command::SplitTerminal(1, None);
    "SingleTerminal" [Command::SingleTerminal(..)] => Command::SingleTerminal(1, 1);
    "RenameTerminal" [Command::RenameTerminal(_)] => Command::RenameTerminal(1);
    "SetTerminalName" [Command::SetTerminalName(..)] => Command::SetTerminalName(1, String::new());
    "CloseTerminal" [Command::CloseTerminal(_)] => Command::CloseTerminal(1);
    "Interrupt" [Command::Interrupt(_)] => Command::Interrupt(1);
    "Restart" [Command::Restart(_)] => Command::Restart(1);
    "Ask" [Command::Ask];
    "AddSelection" [Command::AddSelection];
    "AddOutput" [Command::AddOutput(_)] => Command::AddOutput(OutputTarget::sample());
    "OpenOutput" [Command::OpenOutput(_)] => Command::OpenOutput(OutputTarget::sample());
    "OpenOutputAt" [Command::OpenOutputAt(..)] => Command::OpenOutputAt(OutputTarget::sample(), String::new());
    "AddPatch" [Command::AddPatch(_)] => Command::AddPatch(PatchTarget::sample());
    "CommentLine" [Command::CommentLine(_)] => Command::CommentLine(CommentTarget::sample());
    "ReviewAction" [Command::ReviewAction(..)] => Command::ReviewAction(1, 1, true);
    "DecideAction" [Command::DecideAction(..)] => Command::DecideAction(1, 1, true);
    "AllowInChat" [Command::AllowInChat(..)] => Command::AllowInChat(1, 1);
    "ForgetAllowed" [Command::ForgetAllowed];
    "ApiKey" [Command::ApiKey(_)] => Command::ApiKey(PROVIDERS[0]);
    "MissingKey" [Command::MissingKey];
    "SignIn" [Command::SignIn];
    "StopSignIn" [Command::StopSignIn];
    "DeclineNote" [Command::DeclineNote(..)] => Command::DeclineNote(1, 1);
    "SendDecline" [Command::SendDecline(..)] => Command::SendDecline(1, 1);
    "Stop" [Command::Stop];
    "Model" [Command::Model];
    "Access" [Command::Access];
    "WebSearch" [Command::WebSearch];
    "Choose" [Command::Choose(_)] => Command::Choose(choice::Pick::Levels);
    "NewChat" [Command::NewChat];
    "NewChatHere" [Command::NewChatHere];
    "Chat" [Command::Chat(..)] => Command::Chat(1, 1);
    "Returned" [Command::Returned(_)] => Command::Returned(1);
    "GoOn" [Command::GoOn(_)] => Command::GoOn(1);
    "Pin" [Command::Pin];
    "ChatOrganization" [Command::ChatOrganization];
    "Archive" [Command::Archive];
    "DeleteChat" [Command::DeleteChat];
    "Archived" [Command::Archived];
    "Rename" [Command::Rename];
    "ApplyTitle" [Command::ApplyTitle];
    "Search" [Command::Search];
    "CancelField" [Command::CancelField];
    "PullRequest" [Command::PullRequest(_)] => Command::PullRequest(pull_request::Action::Look);
    "LoadSaved" [Command::LoadSaved];
    "SearchSaved" [Command::SearchSaved];
    "SearchMessages" [Command::SearchMessages];
    "SavedPage" [Command::SavedPage(..)] => Command::SavedPage(1, saved::Direction::Newer);
    "Restore" [Command::Restore(..)] => Command::Restore(1, String::new());
    "RefreshChat" [Command::RefreshChat];
    "Files" [Command::Files];
    "Changes" [Command::Changes];
    "Compare" [Command::Compare];
    "CompareScope.All" [Command::CompareScope(Scope::All)];
    "CompareScope.Tracked" [Command::CompareScope(Scope::Tracked)];
    "CompareScope.Staged" [Command::CompareScope(Scope::Staged)];
    "CompareScope.Unstaged" [Command::CompareScope(Scope::Unstaged)];
    "CompareScope.Untracked" [Command::CompareScope(Scope::Untracked)];
    "ChangedLines" [Command::ChangedLines];
    "OpenChange" [Command::OpenChange(..)] => Command::OpenChange(1, location());
    "Patch" [Command::Patch(_)] => Command::Patch(1);
    "PatchPage" [Command::PatchPage(_)] => Command::PatchPage(PageTarget::sample());
    "ReviewDraft" [Command::ReviewDraft(_)] => Command::ReviewDraft(String::new());
    "HideDock" [Command::HideDock];
    "Editor" [Command::Editor];
    "Manage" [Command::Manage];
    "CopyAnswer" [Command::CopyAnswer(_)] => Command::CopyAnswer(1);
    "ReusePrompt" [Command::ReusePrompt(..)] => Command::ReusePrompt(1, true);
    "QueueFollowUp" [Command::QueueFollowUp];
    "NextFollowUp" [Command::NextFollowUp];
    "SendQueued" [Command::SendQueued];
    "FollowUps" [Command::FollowUps];
    "MoveDraft" [Command::MoveDraft];
    "SendInWorktree" [Command::SendInWorktree];
    "MoveDraftTo" [Command::MoveDraftTo(_)] => Command::MoveDraftTo(Arc::new(DraftTarget::sample()));
    "LoadFollowUp" [Command::LoadFollowUp(_)] => Command::LoadFollowUp(queued());
    "MakeNext" [Command::MakeNext(_)] => Command::MakeNext(queued());
    "RemoveFollowUp" [Command::RemoveFollowUp(_)] => Command::RemoveFollowUp(queued());
    "FollowUpRecovery" [Command::FollowUpRecovery];
    "CopySession" [Command::CopySession];
    "Doctor" [Command::Doctor];
    "Dismiss" [Command::Dismiss];
    "Sample" [Command::Sample];
    "Project.Scratchpad" [Command::Project(0)];
    "Project" [Command::Project(_)] => Command::Project(1);
    "File" [Command::File(_)] => Command::File(String::new());
    "FileAt" [Command::FileAt(..)] => Command::FileAt(String::new(), 1, 1);
    "Folder" [Command::Folder(_)] => Command::Folder(String::new());
    "Save" [Command::Save];
    "SaveAll" [Command::SaveAll];
    "CloseOtherSaved" [Command::CloseOtherSaved];
    "ToggleWrap" [Command::ToggleWrap];
    "ToggleAttention" [Command::ToggleAttention];
    "Notify.Needs" [Command::Notify(Kind::Needs)];
    "Notify.Failed" [Command::Notify(Kind::Failed)];
    "Notify.Done" [Command::Notify(Kind::Done)];
    "ChooseNotifications" [Command::ChooseNotifications];
    #[cfg(unix)] "ToggleStartup" [Command::ToggleStartup];
    "CopyTo" [Command::CopyTo];
    "ActivityList" [Command::ActivityList];
    "ActivityFilter.All" [Command::ActivityFilter(Filter::All)];
    "ActivityFilter.Running" [Command::ActivityFilter(Filter::Running)];
    "ActivityFilter.Review" [Command::ActivityFilter(Filter::Review)];
    "ActivityFilter.Unread" [Command::ActivityFilter(Filter::Unread)];
    "ActivityFilter.Failed" [Command::ActivityFilter(Filter::Failed)];
    "ActivityFilter.Queued" [Command::ActivityFilter(Filter::Queued)];
    "DraftRecovery" [Command::DraftRecovery];
    "CloseProject" [Command::CloseProject];
    "RemoveProject" [Command::RemoveProject];
    "SaveDraft" [Command::SaveDraft];
    "RecoverDraft" [Command::RecoverDraft];
    "Recover" [Command::Recover];
    "GoToLine" [Command::GoToLine];
    "JumpTo" [Command::JumpTo(..)] => Command::JumpTo(1, String::new(), 1, 1);
    "GoToSymbol" [Command::GoToSymbol];
    "JumpToSymbol" [Command::JumpToSymbol(_)] => Command::JumpToSymbol(SymbolJump::sample(lines()));
    "LocationBack" [Command::LocationBack];
    "LocationForward" [Command::LocationForward];
    "NextFile" [Command::NextFile];
    "PreviousFile" [Command::PreviousFile];
    "CloseFile" [Command::CloseFile];
    "ResolveUnavailable" [Command::ResolveUnavailable(..)] => Command::ResolveUnavailable(1, String::new());
    "ReopenFile" [Command::ReopenFile];
    "Review" [Command::Review];
    "CombineEdits" [Command::CombineEdits(..)] => Command::CombineEdits(1, String::new());
    "Draft" [Command::Draft];
    "Sidebar" [Command::Sidebar];
    "Narrower" [Command::Narrower];
    "Wider" [Command::Wider];
    "Close" [Command::Close];
    "CloseWindow" [Command::CloseWindow];
    "FocusFile" [Command::FocusFile];
    "Step" [Command::Step(_)] => Command::Step(true);
    "Region" [Command::Region(_)] => Command::Region(true);
    "Reveal" [Command::Reveal];
    "Refresh" [Command::Refresh];
    "Reload" [Command::Reload];
}

#[cfg(test)]
mod sample {
    pub(super) use crate::api_key::PROVIDERS;
    pub(super) use crate::changes::review::IndexTarget;
    pub(super) use crate::changes::{CommentTarget, PageTarget, PatchTarget, pull_request};
    pub(super) use crate::drafts::recent;
    pub(super) use crate::picker::branches::Choice;
    pub(super) use crate::picker::search::replace::Batch;
    pub(super) use crate::picker::worktrees::Destination;
    pub(super) use crate::picker::{DraftTarget, SymbolJump, setup};
    pub(super) use crate::search::Location;
    pub(super) use crate::work::OutputTarget;
    pub(super) use crate::{choice, dictate, project, saved, voice};
    pub(super) use std::sync::Arc;

    pub fn word() -> dictation::text::Entry {
        crate::drafts::dictionary::typed("tide").unwrap()
    }

    pub fn queued() -> project::Queued {
        project::Chat::default().queued(0)
    }

    pub fn lines() -> project::lines::Target {
        project::lines::Target {
            project: 1,
            path: "wave.txt".into(),
            revision: 0,
            selection: project::Selection {
                anchor: 0,
                caret: 0,
            },
        }
    }

    pub fn location() -> crate::changes::Location {
        crate::changes::Location {
            path: "wave.txt".into(),
            stamp: String::new(),
            line: 1,
        }
    }

    pub fn hit() -> crate::search::Hit {
        crate::search::Hit {
            at: Arc::new(Location::sample()),
            preview: String::new(),
        }
    }
}

#[test]
fn each_sample_gives_its_own_label() {
    for (name, command) in samples() {
        assert_eq!(label(&command), name);
    }
}
