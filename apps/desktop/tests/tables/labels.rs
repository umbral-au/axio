//! A fixed name for each command, for the tables in this folder.
//!
//! A table never changes because a command gets another name or moves into the
//! enum of its area. Only the two sides on the right of its label change here:
//! what the label means now and, for a command that carries data, one of it.
use crate::activity::Filter;
use crate::search::replace::Action as Edit;
use crate::worktrees::{branches::Purpose, setup::Act};
use crate::{
    Command, activity, changes, changes::Scope, chats, files, models, notify::Kind, project::lines,
    prompt, settings, terminal, turn_files, turns, voice, worktrees,
};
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
    "SavePreferences" [Command::Settings(settings::Command::SavePreferences)];
    "ClearPreferences" [Command::Settings(settings::Command::ClearPreferences)];
    "RememberProject" [Command::Chats(chats::Command::RememberProject(_))] => Command::Chats(chats::Command::RememberProject(1));
    "Resume" [Command::Chats(chats::Command::Resume(_))] => Command::Chats(chats::Command::Resume(recent::Entry::sample()));
    "ResumeAll" [Command::Chats(chats::Command::ResumeAll(_))] => Command::Chats(chats::Command::ResumeAll(vec![]));
    "ForgetRecent" [Command::Chats(chats::Command::ForgetRecent(_))] => Command::Chats(chats::Command::ForgetRecent(recent::Entry::sample()));
    "KeepPlace" [Command::Settings(settings::Command::KeepPlace)];
    "Reopen" [Command::Chats(chats::Command::Reopen)];
    "Latest" [Command::Chats(chats::Command::Latest)];
    "QuickOpen" [Command::Files(files::Command::QuickOpen)];
    "InsertPath" [Command::Prompt(prompt::Command::InsertPath)];
    "PlacePath" [Command::Prompt(prompt::Command::PlacePath(_))] => Command::Prompt(prompt::Command::PlacePath(String::new()));
    "DropPaths" [Command::Prompt(prompt::Command::DropPaths(_))] => Command::Prompt(prompt::Command::DropPaths(vec![]));
    "AddPicture" [Command::Prompt(prompt::Command::AddPicture)];
    "RemovePicture" [Command::Prompt(prompt::Command::RemovePicture(_))] => Command::Prompt(prompt::Command::RemovePicture(String::new()));
    "ProjectSearch" [Command::ProjectSearch(search::Command::Open)];
    "NextResult" [Command::ProjectSearch(search::Command::Next)];
    "PreviousResult" [Command::ProjectSearch(search::Command::Previous)];
    "OpenHit" [Command::ProjectSearch(search::Command::Hit(_))] => Command::ProjectSearch(search::Command::Hit(hit()));
    "ProjectEdit.Start" [Command::ProjectSearch(search::Command::Edit(Edit::Start(_)))] => Command::ProjectSearch(search::Command::Edit(Edit::Start(Arc::new(Location::sample()))));
    "ProjectEdit.Toggle" [Command::ProjectSearch(search::Command::Edit(Edit::Toggle(..)))] => Command::ProjectSearch(search::Command::Edit(Edit::Toggle(Arc::default(), 0)));
    "ProjectEdit.All" [Command::ProjectSearch(search::Command::Edit(Edit::All(_)))] => Command::ProjectSearch(search::Command::Edit(Edit::All(Arc::default())));
    "ProjectEdit.Back" [Command::ProjectSearch(search::Command::Edit(Edit::Back(_)))] => Command::ProjectSearch(search::Command::Edit(Edit::Back(Arc::default())));
    "ProjectEdit.Review" [Command::ProjectSearch(search::Command::Edit(Edit::Review(_)))] => Command::ProjectSearch(search::Command::Edit(Edit::Review(Arc::default())));
    "ProjectEdit.Apply" [Command::ProjectSearch(search::Command::Edit(Edit::Apply(_)))] => Command::ProjectSearch(search::Command::Edit(Edit::Apply(Arc::default())));
    "ProjectEdit.Undo" [Command::ProjectSearch(search::Command::Edit(Edit::Undo(_)))] => Command::ProjectSearch(search::Command::Edit(Edit::Undo(Arc::new(Batch::sample()))));
    "Commands" [Command::Commands];
    "Settings" [Command::Settings(settings::Command::Open)];
    "VisitSetting" [Command::Settings(settings::Command::Visit(_))] => Command::Settings(settings::Command::Visit("Wrap editor lines".into()));
    "SettingsSection" [Command::Settings(settings::Command::Section(_))] => Command::Settings(settings::Command::Section("Look"));
    "Shortcuts" [Command::Shortcuts];
    "RecentProjects" [Command::Chats(chats::Command::RecentProjects)];
    "SwitchWorktree" [Command::Worktrees(worktrees::Command::Switch)];
    "VisitWorktree" [Command::Worktrees(worktrees::Command::Visit(_))] => Command::Worktrees(worktrees::Command::Visit(Arc::new(Destination::sample())));
    "RemoveWorktree" [Command::Worktrees(worktrees::Command::Remove)];
    "ReviewRemoval" [Command::Worktrees(worktrees::Command::ReviewRemoval(_))] => Command::Worktrees(worktrees::Command::ReviewRemoval(Arc::new(Destination::sample())));
    "RemoveThisWorktree" [Command::Worktrees(worktrees::Command::RemoveThis)];
    "GetWorktreeBack" [Command::Worktrees(worktrees::Command::GetBack)];
    "SetUpWorktrees" [Command::Worktrees(worktrees::Command::SetUp)];
    "ChangeSetUp" [Command::Worktrees(worktrees::Command::ChangeSetUp(_))] => Command::Worktrees(worktrees::Command::ChangeSetUp(setup::Change::Forget));
    "ShowSetUp" [Command::Worktrees(worktrees::Command::ShowSetUp)];
    "SetUpAct.Hide" [Command::Worktrees(worktrees::Command::SetUpAct(Act::Hide))];
    "SetUpAct.Cancel" [Command::Worktrees(worktrees::Command::SetUpAct(Act::Cancel))];
    "SetUpAct.Again" [Command::Worktrees(worktrees::Command::SetUpAct(Act::Again))];
    "SetUpAct.Start" [Command::Worktrees(worktrees::Command::SetUpAct(Act::Start))];
    "SetUpAct.Leave" [Command::Worktrees(worktrees::Command::SetUpAct(Act::Leave))];
    "Branches.NewTask" [Command::Worktrees(worktrees::Command::Branches(Purpose::NewTask))];
    "Branches.Compare" [Command::Worktrees(worktrees::Command::Branches(Purpose::Compare))];
    "Branches.History" [Command::Commits(commits::Command::Open)];
    "PickBase" [Command::Worktrees(worktrees::Command::PickBase(_)) | Command::Commits(commits::Command::Pick(_))] => Command::Worktrees(worktrees::Command::PickBase(Arc::new(Choice::sample())));
    "IndexFile" [Command::Changes(changes::Command::IndexFile(_))] => Command::Changes(changes::Command::IndexFile(Arc::new(IndexTarget::sample())));
    "CommitStaged" [Command::Changes(changes::Command::CommitStaged)];
    "ReviewCommit" [Command::Changes(changes::Command::ReviewCommit(_))] => Command::Changes(changes::Command::ReviewCommit(String::new()));
    "ReviewTask" [Command::Worktrees(worktrees::Command::ReviewTask(..))] => Command::Worktrees(worktrees::Command::ReviewTask(Arc::new(Choice::sample()), String::new()));
    "NewFile" [Command::Files(files::Command::New)];
    "CreateFile" [Command::Files(files::Command::Create(..))] => Command::Files(files::Command::Create(1, String::new()));
    "NewFolder" [Command::Files(files::Command::NewFolder)];
    "CreateFolder" [Command::Files(files::Command::CreateFolder(..))] => Command::Files(files::Command::CreateFolder(1, String::new()));
    "MoveFile" [Command::Files(files::Command::Move)];
    "MoveRow" [Command::Files(files::Command::MoveRow(_))] => Command::Files(files::Command::MoveRow(String::new()));
    "MoveTo" [Command::Files(files::Command::MoveTo(..))] => Command::Files(files::Command::MoveTo(1, project::Target::sample(), String::new()));
    "DeleteFile" [Command::Files(files::Command::Delete)];
    "DeleteRow" [Command::Files(files::Command::DeleteRow(_))] => Command::Files(files::Command::DeleteRow(String::new()));
    "NextReview" [Command::Activity(activity::Command::NextReview)];
    "NextUnread" [Command::Activity(activity::Command::NextUnread)];
    "LargerText" [Command::LargerText];
    "SmallerText" [Command::SmallerText];
    "DefaultText" [Command::DefaultText];
    "ResetLayout" [Command::ResetLayout];
    "Voice" [Command::Voice(voice::Command::Input(_))] => Command::Voice(voice::Command::Input(voice::Input::Cancel));
    "KeptWords" [Command::Voice(voice::Command::KeptWords(_))] => Command::Voice(voice::Command::KeptWords(true));
    "AllowMicrophone" [Command::Voice(voice::Command::AllowMicrophone(_))] => Command::Voice(voice::Command::AllowMicrophone(dictate::Access::Denied));
    "SpeechModel" [Command::Voice(voice::Command::Model)];
    "FetchModel" [Command::Voice(voice::Command::FetchModel(_))] => Command::Voice(voice::Command::FetchModel(true));
    "ToggleDictationKey" [Command::Voice(voice::Command::ToggleKey)];
    "ToggleDictationStyle" [Command::Voice(voice::Command::ToggleStyle)];
    "NextSpelling" [Command::Voice(voice::Command::NextSpelling)];
    "DictationWords" [Command::Voice(voice::Command::Words)];
    "AddWord" [Command::Voice(voice::Command::AddWord(_))] => Command::Voice(voice::Command::AddWord(word()));
    "EditWord" [Command::Voice(voice::Command::EditWord(_))] => Command::Voice(voice::Command::EditWord(word()));
    "RemoveWord" [Command::Voice(voice::Command::RemoveWord(_))] => Command::Voice(voice::Command::RemoveWord(word()));
    #[cfg(feature = "voice-local")] "VoiceSetup" [Command::Voice(voice::Command::Setup)];
    #[cfg(feature = "voice-local")] "ToggleVoice" [Command::Voice(voice::Command::Toggle)];
    #[cfg(feature = "voice-local")] "ToggleInterruption" [Command::Voice(voice::Command::ToggleInterruption)];
    #[cfg(feature = "voice-local")] "ToggleShortReplies" [Command::Voice(voice::Command::ToggleShortReplies)];
    #[cfg(feature = "voice-local")] "ToggleReplies" [Command::Voice(voice::Command::ToggleReplies)];
    #[cfg(feature = "voice-local")] "StartConversation" [Command::Voice(voice::Command::StartConversation)];
    #[cfg(feature = "voice-local")] "SpeakNow" [Command::Voice(voice::Command::SpeakNow)];
    "FindOutput" [Command::Find(find::Command::Output)];
    "SelectOutput" [Command::Find(find::Command::SelectOutput)];
    "ShowReplace" [Command::Find(find::Command::ShowReplace)];
    "ReplaceOne" [Command::Find(find::Command::ReplaceOne)];
    "ReplaceAll" [Command::Find(find::Command::ReplaceAll)];
    "ShowFind" [Command::Find(find::Command::Show)];
    "MatchCase" [Command::Find(find::Command::MatchCase)];
    "WholeWord" [Command::Find(find::Command::WholeWord)];
    "FindSelection" [Command::Find(find::Command::Selection)];
    "EditLines.Up" [Command::Files(files::Command::EditLines(lines::Action::Up, _))] => Command::Files(files::Command::EditLines(lines::Action::Up, lines()));
    "EditLines.Down" [Command::Files(files::Command::EditLines(lines::Action::Down, _))] => Command::Files(files::Command::EditLines(lines::Action::Down, lines()));
    "EditLines.Duplicate" [Command::Files(files::Command::EditLines(lines::Action::Duplicate, _))] => Command::Files(files::Command::EditLines(lines::Action::Duplicate, lines()));
    "EditLines.Comment" [Command::Files(files::Command::EditLines(lines::Action::Comment, _))] => Command::Files(files::Command::EditLines(lines::Action::Comment, lines()));
    "FindNext" [Command::Find(find::Command::Next)];
    "FindPrevious" [Command::Find(find::Command::Previous)];
    "CloseFind" [Command::Find(find::Command::Close)];
    "Pick" [Command::Chats(chats::Command::Pick)];
    "Terminal" [Command::Terminal(terminal::Command::Toggle)];
    "TallerTerminal" [Command::Terminal(terminal::Command::Taller)];
    "ShorterTerminal" [Command::Terminal(terminal::Command::Shorter)];
    "ResetTerminal" [Command::Terminal(terminal::Command::Reset)];
    "Expand" [Command::Terminal(terminal::Command::Expand)];
    "NewTerminal" [Command::Terminal(terminal::Command::New(..))] => Command::Terminal(terminal::Command::New(1, None));
    "TurnFiles.Review" [Command::Turns(turns::Command::Files(turn_files::Action::Review, _))] => Command::Turns(turns::Command::Files(turn_files::Action::Review, 1));
    "TurnFiles.Hide" [Command::Turns(turns::Command::Files(turn_files::Action::Hide, _))] => Command::Turns(turns::Command::Files(turn_files::Action::Hide, 1));
    "TurnFiles.Undo" [Command::Turns(turns::Command::Files(turn_files::Action::Undo, _))] => Command::Turns(turns::Command::Files(turn_files::Action::Undo, 1));
    "SelectTerminal" [Command::Terminal(terminal::Command::Select(_))] => Command::Terminal(terminal::Command::Select(1));
    "SplitTerminal" [Command::Terminal(terminal::Command::Split(..))] => Command::Terminal(terminal::Command::Split(1, None));
    "SingleTerminal" [Command::Terminal(terminal::Command::Single(..))] => Command::Terminal(terminal::Command::Single(1, 1));
    "RenameTerminal" [Command::Terminal(terminal::Command::Rename(_))] => Command::Terminal(terminal::Command::Rename(1));
    "SetTerminalName" [Command::Terminal(terminal::Command::SetName(..))] => Command::Terminal(terminal::Command::SetName(1, String::new()));
    "CloseTerminal" [Command::Terminal(terminal::Command::Close(_))] => Command::Terminal(terminal::Command::Close(1));
    "Interrupt" [Command::Terminal(terminal::Command::Interrupt(_))] => Command::Terminal(terminal::Command::Interrupt(1));
    "Restart" [Command::Terminal(terminal::Command::Restart(_))] => Command::Terminal(terminal::Command::Restart(1));
    "Ask" [Command::Turns(turns::Command::Ask)];
    "AddSelection" [Command::Prompt(prompt::Command::AddSelection)];
    "AddOutput" [Command::Terminal(terminal::Command::AddOutput(_))] => Command::Terminal(terminal::Command::AddOutput(OutputTarget::sample()));
    "OpenOutput" [Command::Terminal(terminal::Command::OpenOutput(_))] => Command::Terminal(terminal::Command::OpenOutput(OutputTarget::sample()));
    "OpenOutputAt" [Command::Terminal(terminal::Command::OpenOutputAt(..))] => Command::Terminal(terminal::Command::OpenOutputAt(OutputTarget::sample(), String::new()));
    "AddPatch" [Command::Changes(changes::Command::AddPatch(_))] => Command::Changes(changes::Command::AddPatch(PatchTarget::sample()));
    "CommentLine" [Command::Changes(changes::Command::CommentLine(_))] => Command::Changes(changes::Command::CommentLine(CommentTarget::sample()));
    "ReviewAction" [Command::Turns(turns::Command::ReviewAction(..))] => Command::Turns(turns::Command::ReviewAction(1, 1, true));
    "DecideAction" [Command::Turns(turns::Command::DecideAction(..))] => Command::Turns(turns::Command::DecideAction(1, 1, true));
    "AllowInChat" [Command::Turns(turns::Command::AllowInChat(..))] => Command::Turns(turns::Command::AllowInChat(1, 1));
    "ChooseOption" [Command::Turns(turns::Command::ChooseOption(..))] => Command::Turns(turns::Command::ChooseOption(1, 1, 0, 0));
    "TurnQuestion" [Command::Turns(turns::Command::TurnQuestion(..))] => Command::Turns(turns::Command::TurnQuestion(1, 1, 0, true));
    "AnswerQuestions" [Command::Turns(turns::Command::AnswerQuestions(..))] => Command::Turns(turns::Command::AnswerQuestions(1, 1, 0, true));
    "MakeRoom" [Command::Turns(turns::Command::MakeRoom)];
    "ForgetAllowed" [Command::Turns(turns::Command::ForgetAllowed)];
    "TogglePlan" [Command::Turns(turns::Command::TogglePlan)];
    "ApiKey" [Command::Settings(settings::Command::ApiKey(_))] => Command::Settings(settings::Command::ApiKey(PROVIDERS[0]));
    "MissingKey" [Command::Settings(settings::Command::MissingKey)];
    "ReturnKey" [Command::Settings(settings::Command::ReturnKey)];
    "SignIn" [Command::Settings(settings::Command::SignIn)];
    "StopSignIn" [Command::Settings(settings::Command::StopSignIn)];
    "DeclineNote" [Command::Turns(turns::Command::DeclineNote(..))] => Command::Turns(turns::Command::DeclineNote(1, 1));
    "SendDecline" [Command::Turns(turns::Command::SendDecline(..))] => Command::Turns(turns::Command::SendDecline(1, 1));
    "Stop" [Command::Turns(turns::Command::Stop)];
    "StopNow" [Command::Turns(turns::Command::StopNow)];
    "Model" [Command::Models(models::Command::Open)];
    "Access" [Command::Turns(turns::Command::Access)];
    "WebSearch" [Command::Turns(turns::Command::WebSearch)];
    "Choose" [Command::Models(models::Command::Choose(_))] => Command::Models(models::Command::Choose(choice::Pick::Levels));
    "CheckAgents" [Command::Models(models::Command::CheckAgents)];
    "SignInAgent" [Command::Models(models::Command::SignInAgent(..))] => Command::Models(models::Command::SignInAgent(crate::agents::Other { id: String::new(), name: String::new() }));
    "NewChat" [Command::Chats(chats::Command::New)];
    "NewChatHere" [Command::Chats(chats::Command::NewHere)];
    "Chat" [Command::Chats(chats::Command::Show(..))] => Command::Chats(chats::Command::Show(1, 1));
    "Returned" [Command::Activity(activity::Command::Returned(_))] => Command::Activity(activity::Command::Returned(1));
    "GoOn" [Command::Turns(turns::Command::GoOn(_))] => Command::Turns(turns::Command::GoOn(1));
    "Pin" [Command::Chats(chats::Command::Pin)];
    "ChatOrganization" [Command::Chats(chats::Command::ChatOrganization)];
    "Archive" [Command::Chats(chats::Command::Archive)];
    "DeleteChat" [Command::Chats(chats::Command::Delete)];
    "Archived" [Command::Chats(chats::Command::Archived)];
    "Rename" [Command::Chats(chats::Command::Rename)];
    "ApplyTitle" [Command::Chats(chats::Command::ApplyTitle)];
    "Search" [Command::Chats(chats::Command::Search)];
    "CancelField" [Command::CancelField];
    "PullRequest" [Command::Changes(changes::Command::PullRequest(_))] => Command::Changes(changes::Command::PullRequest(pull_request::Action::Look));
    "LoadSaved" [Command::Chats(chats::Command::LoadSaved(_))] => Command::Chats(chats::Command::LoadSaved(1));
    "ShowMore" [Command::Chats(chats::Command::ShowMore(..))] => Command::Chats(chats::Command::ShowMore(1, String::new()));
    "SearchSaved" [Command::Chats(chats::Command::SearchSaved)];
    "SearchMessages" [Command::Chats(chats::Command::SearchMessages)];
    "SavedPage" [Command::Chats(chats::Command::SavedPage(..))] => Command::Chats(chats::Command::SavedPage(1, saved::Direction::Newer));
    "Restore" [Command::Chats(chats::Command::Restore(..))] => Command::Chats(chats::Command::Restore(1, String::new()));
    "RefreshChat" [Command::Chats(chats::Command::Refresh)];
    "Files" [Command::Files(files::Command::Toggle)];
    "Changes" [Command::Changes(changes::Command::Toggle)];
    "Compare" [Command::Changes(changes::Command::Compare)];
    "CompareScope.All" [Command::Changes(changes::Command::CompareScope(Scope::All))];
    "CompareScope.Tracked" [Command::Changes(changes::Command::CompareScope(Scope::Tracked))];
    "CompareScope.Staged" [Command::Changes(changes::Command::CompareScope(Scope::Staged))];
    "CompareScope.Unstaged" [Command::Changes(changes::Command::CompareScope(Scope::Unstaged))];
    "CompareScope.Untracked" [Command::Changes(changes::Command::CompareScope(Scope::Untracked))];
    "ChangedLines" [Command::Changes(changes::Command::Lines)];
    "OpenChange" [Command::Changes(changes::Command::Open(..))] => Command::Changes(changes::Command::Open(1, location()));
    "Patch" [Command::Changes(changes::Command::Patch(_))] => Command::Changes(changes::Command::Patch(1));
    "PatchPage" [Command::Changes(changes::Command::PatchPage(_))] => Command::Changes(changes::Command::PatchPage(PageTarget::sample()));
    "ReviewDraft" [Command::Changes(changes::Command::ReviewDraft(_))] => Command::Changes(changes::Command::ReviewDraft(String::new()));
    "HideDock" [Command::HideDock];
    "Editor" [Command::Files(files::Command::Editor)];
    "Manage" [Command::Chats(chats::Command::Manage)];
    "CopyAnswer" [Command::Chats(chats::Command::CopyAnswer(_))] => Command::Chats(chats::Command::CopyAnswer(1));
    "ReusePrompt" [Command::Prompt(prompt::Command::ReusePrompt(..))] => Command::Prompt(prompt::Command::ReusePrompt(1, true));
    "QueueFollowUp" [Command::Prompt(prompt::Command::QueueFollowUp)];
    "NextFollowUp" [Command::Prompt(prompt::Command::NextFollowUp)];
    "SendQueued" [Command::Prompt(prompt::Command::SendQueued)];
    "FollowUps" [Command::Prompt(prompt::Command::FollowUps)];
    "MoveDraft" [Command::Prompt(prompt::Command::MoveDraft)];
    "SendInWorktree" [Command::Worktrees(worktrees::Command::Send)];
    "MoveDraftTo" [Command::Prompt(prompt::Command::MoveDraftTo(_))] => Command::Prompt(prompt::Command::MoveDraftTo(Arc::new(DraftTarget::sample())));
    "LoadFollowUp" [Command::Prompt(prompt::Command::LoadFollowUp(_))] => Command::Prompt(prompt::Command::LoadFollowUp(queued()));
    "MakeNext" [Command::Prompt(prompt::Command::MakeNext(_))] => Command::Prompt(prompt::Command::MakeNext(queued()));
    "RemoveFollowUp" [Command::Prompt(prompt::Command::RemoveFollowUp(_))] => Command::Prompt(prompt::Command::RemoveFollowUp(queued()));
    "FollowUpRecovery" [Command::Prompt(prompt::Command::FollowUpRecovery)];
    "CopySession" [Command::Chats(chats::Command::CopySession)];
    "Doctor" [Command::Terminal(terminal::Command::Doctor)];
    "Dismiss" [Command::Dismiss];
    "Sample" [Command::Sample];
    "Project.Scratchpad" [Command::Chats(chats::Command::Project(0))];
    "Project" [Command::Chats(chats::Command::Project(_))] => Command::Chats(chats::Command::Project(1));
    "File" [Command::Files(files::Command::Open(_))] => Command::Files(files::Command::Open(String::new()));
    "FileAt" [Command::Files(files::Command::OpenAt(..))] => Command::Files(files::Command::OpenAt(String::new(), 1, 1));
    "Folder" [Command::Files(files::Command::Folder(_))] => Command::Files(files::Command::Folder(String::new()));
    "Save" [Command::Files(files::Command::Save)];
    "SaveAll" [Command::Files(files::Command::SaveAll)];
    "CloseOtherSaved" [Command::Files(files::Command::CloseOtherSaved)];
    "ToggleWrap" [Command::Files(files::Command::ToggleWrap)];
    "ToggleAttention" [Command::Activity(activity::Command::ToggleAttention)];
    "Notify.Needs" [Command::Activity(activity::Command::Notify(Kind::Needs))];
    "Notify.Failed" [Command::Activity(activity::Command::Notify(Kind::Failed))];
    "Notify.Done" [Command::Activity(activity::Command::Notify(Kind::Done))];
    "ChooseNotifications" [Command::Activity(activity::Command::ChooseNotifications)];
    #[cfg(unix)] "ToggleStartup" [Command::Terminal(terminal::Command::ToggleStartup)];
    "CopyTo" [Command::Files(files::Command::CopyTo)];
    "ActivityList" [Command::Activity(activity::Command::List)];
    "ActivityFilter.All" [Command::Activity(activity::Command::Filter(Filter::All))];
    "ActivityFilter.Running" [Command::Activity(activity::Command::Filter(Filter::Running))];
    "ActivityFilter.Review" [Command::Activity(activity::Command::Filter(Filter::Review))];
    "ActivityFilter.Unread" [Command::Activity(activity::Command::Filter(Filter::Unread))];
    "ActivityFilter.Failed" [Command::Activity(activity::Command::Filter(Filter::Failed))];
    "ActivityFilter.Queued" [Command::Activity(activity::Command::Filter(Filter::Queued))];
    "DraftRecovery" [Command::Prompt(prompt::Command::DraftRecovery)];
    "CloseProject" [Command::Chats(chats::Command::CloseProject)];
    "RemoveProject" [Command::Chats(chats::Command::RemoveProject)];
    "SaveDraft" [Command::Prompt(prompt::Command::SaveDraft)];
    "RecoverDraft" [Command::Prompt(prompt::Command::RecoverDraft)];
    "Recover" [Command::Prompt(prompt::Command::Recover)];
    "GoToLine" [Command::Files(files::Command::GoToLine)];
    "JumpTo" [Command::Files(files::Command::JumpTo(..))] => Command::Files(files::Command::JumpTo(1, String::new(), 1, 1));
    "GoToSymbol" [Command::Files(files::Command::GoToSymbol)];
    "JumpToSymbol" [Command::Files(files::Command::JumpToSymbol(_))] => Command::Files(files::Command::JumpToSymbol(SymbolJump::sample(lines())));
    "LocationBack" [Command::Files(files::Command::LocationBack)];
    "LocationForward" [Command::Files(files::Command::LocationForward)];
    "NextFile" [Command::Files(files::Command::Next)];
    "PreviousFile" [Command::Files(files::Command::Previous)];
    "CloseFile" [Command::Files(files::Command::Close)];
    "ResolveUnavailable" [Command::Files(files::Command::ResolveUnavailable(..))] => Command::Files(files::Command::ResolveUnavailable(1, String::new()));
    "ReopenFile" [Command::Files(files::Command::Reopen)];
    "Review" [Command::Files(files::Command::Review)];
    "CombineEdits" [Command::Files(files::Command::CombineEdits(..))] => Command::Files(files::Command::CombineEdits(1, String::new()));
    "Draft" [Command::Prompt(prompt::Command::Draft)];
    "Sidebar" [Command::Sidebar];
    "Narrower" [Command::Narrower];
    "Wider" [Command::Wider];
    "Close" [Command::Close];
    "CloseWindow" [Command::CloseWindow];
    "FocusFile" [Command::Files(files::Command::Focus)];
    "Step" [Command::Step(_)] => Command::Step(true);
    "Region" [Command::Region(_)] => Command::Region(true);
    "Reveal" [Command::Chats(chats::Command::Reveal)];
    "Refresh" [Command::Refresh];
    "Reload" [Command::Files(files::Command::Reload)];
}

#[cfg(test)]
mod sample {
    pub(super) use crate::api_key::PROVIDERS;
    pub(super) use crate::changes::review::IndexTarget;
    pub(super) use crate::changes::{CommentTarget, PageTarget, PatchTarget, pull_request};
    pub(super) use crate::chats::DraftTarget;
    pub(super) use crate::drafts::recent;
    pub(super) use crate::files::SymbolJump;
    pub(super) use crate::search::Location;
    pub(super) use crate::search::replace::Batch;
    pub(super) use crate::terminal::OutputTarget;
    pub(super) use crate::worktrees::branches::Choice;
    pub(super) use crate::worktrees::setup;
    pub(super) use crate::worktrees::switch::Destination;
    pub(super) use crate::{choice, dictate, project, saved};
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
