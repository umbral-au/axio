//! The message box: text, pictures, paths, drafts and queued follow-ups.
use super::*;

#[derive(Clone)]
pub enum Command {
    InsertPath,
    PlacePath(String),
    DropPaths(Vec<PathBuf>),
    AddPicture,
    RemovePicture(String),
    AddSelection,
    ReusePrompt(u64, bool),
    QueueFollowUp,
    NextFollowUp,
    SendQueued,
    FollowUps,
    MoveDraft,
    MoveDraftTo(std::sync::Arc<picker::DraftTarget>),
    LoadFollowUp(project::Queued),
    MakeNext(project::Queued),
    RemoveFollowUp(project::Queued),
    FollowUpRecovery,
    DraftRecovery,
    SaveDraft,
    RecoverDraft,
    Recover,
    Draft,
}
