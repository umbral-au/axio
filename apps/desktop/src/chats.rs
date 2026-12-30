//! Projects and their chats, also the saved ones.
use super::*;

#[derive(Clone)]
pub enum Command {
    RememberProject(usize),
    Resume(drafts::recent::Entry),
    ResumeAll(Vec<drafts::recent::Entry>),
    ForgetRecent(drafts::recent::Entry),
    Reopen,
    Latest,
    RecentProjects,
    Pick,
    New,
    // In the folder on screen, not in the project's main one.
    NewHere,
    Show(usize, usize),
    Pin,
    ChatOrganization,
    Archive,
    Delete,
    Archived,
    Rename,
    ApplyTitle,
    Search,
    LoadSaved,
    SearchSaved,
    SearchMessages,
    SavedPage(usize, saved::Direction),
    Restore(usize, String),
    Refresh,
    Manage,
    CopyAnswer(usize),
    CopySession,
    Project(usize),
    CloseProject,
    RemoveProject,
    Reveal,
}
