//! The message box: text, pictures, paths, drafts and queued follow-ups.
use super::*;
use rules::{OnList, Rules};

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
    MoveDraftTo(std::sync::Arc<chats::DraftTarget>),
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

impl areas::Act for Command {
    fn rules(&self, _: &rules::Open) -> Rules {
        Rules {
            list: match self {
                Command::InsertPath
                | Command::PlacePath(_)
                | Command::FollowUps
                | Command::RemoveFollowUp(_)
                | Command::MoveDraft
                | Command::MoveDraftTo(_) => OnList::Stays,
                _ => OnList::Closes,
            },
            #[cfg(any(test, feature = "voice-local"))]
            stops_reply: matches!(self, Command::DraftRecovery | Command::FollowUpRecovery),
            ..Rules::default()
        }
    }

    fn icon(&self) -> ui::Icon {
        match self {
            Command::InsertPath | Command::PlacePath(_) => ui::Icon::File,
            Command::MoveDraft | Command::MoveDraftTo(_) | Command::Draft => ui::Icon::Chat,
            Command::DraftRecovery => ui::Icon::History,
            _ => ui::Icon::Search,
        }
    }

    fn ready(&self, app: &mut Axio, window: &mut Window, cx: &mut Context<Axio>) -> Option<Held> {
        match self {
            Command::DropPaths(paths) => {
                app.drop_paths(paths.clone(), window, cx);
                return None;
            }
            Command::MoveDraftTo(target) if !app.current_transfer(target) => return None,
            Command::MoveDraft | Command::MoveDraftTo(_) if !app.draft_may_move(window) => {
                return None;
            }
            Command::InsertPath
                if !app.project_composer()
                    || app.decision_pending(window)
                    || app.editor.prompt_range().is_none() =>
            {
                app.tell("Finish editing and focus a project prompt to insert a path.");
                cx.notify();
                return None;
            }
            Command::LoadFollowUp(item)
            | Command::MakeNext(item)
            | Command::RemoveFollowUp(item)
                if app.index == 0
                    || !app.project().chat().contains_queued(item)
                    || !app
                        .picker
                        .as_ref()
                        .is_some_and(|p| p.shows_queued(item.index, &app.field.text())) =>
            {
                return None;
            }
            _ => {}
        }
        Some(Held::default())
    }
}

impl Axio {
    /// Whether the words in the prompt can go to another chat now.
    pub fn draft_may_move(&self, window: &Window) -> bool {
        if self.decision_pending(window)
            || !self.project_composer()
            || self.checking.is_some()
            || self.editor.prompt_range().is_none()
        {
            return false;
        }
        if self.voice.active.is_some() {
            return false;
        }
        #[cfg(feature = "voice-local")]
        if self.recording || self.voice.hands_free.is_some() {
            return false;
        }
        true
    }
}

pub struct Here;

impl areas::Area for Here {}

impl Axio {
    pub fn run_prompt(&mut self, cmd: Command, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            Command::MoveDraftTo(target) => self.move_to_chat(&target, window, cx),
            Command::DropPaths(_) => unreachable!(),
            Command::AddPicture => self.choose_pictures(window, cx),
            Command::RemovePicture(digest) => self.remove_picture(&digest, window, cx),
            Command::PlacePath(path) => self.place_path(&path, window, cx),
            Command::FollowUps => self.open_follow_ups(window, cx),
            Command::MoveDraft => self.choose_draft_target(window, cx),
            Command::InsertPath => self.open_picker(crate::Command::Prompt(cmd), window, cx),
            Command::AddSelection => self.add_selection(window, cx),
            Command::QueueFollowUp | Command::NextFollowUp | Command::SendQueued
                if self.index == 0 =>
            {
                self.tell("Open a project first.")
            }
            Command::SendQueued => self.resume_queue(window, cx),
            Command::RemoveFollowUp(item) => self.confirm_removal(item, window, cx),
            Command::MakeNext(item) => {
                if self.project_mut().chat_mut().make_next(&item) {
                    self.tell_queue("Moved to the front of this queue. Nothing sent.");
                }
            }
            Command::QueueFollowUp if self.still_loading() => {}
            Command::QueueFollowUp | Command::NextFollowUp | Command::LoadFollowUp(_) => {
                let queue = matches!(cmd, Command::QueueFollowUp);
                let project = self.project_mut();
                let result = match cmd {
                    Command::LoadFollowUp(item) => project.load_follow_up(Some(&item)),
                    Command::QueueFollowUp => project.chat_mut().queue(),
                    _ => project.load_follow_up(None),
                };
                match result {
                    Err(reason) => self.tell(reason),
                    Ok(()) => {
                        self.editor.forget(&format!(
                            "chat {} {}",
                            self.index,
                            self.project().selected
                        ));
                        self.display_chat(window, cx);
                        if queue {
                            self.tell_queued(window, cx);
                        } else {
                            self.tell_queue("Follow-up loaded for review.");
                        }
                    }
                }
            }
            Command::ReusePrompt(run, true) => {
                match self.project_mut().chat_mut().queue_for_retry(run) {
                    Err(reason) => self.tell(reason),
                    Ok(()) => {
                        self.editor.forget(&format!(
                            "chat {} {}",
                            self.index,
                            self.project().selected
                        ));
                        self.display_chat(window, cx);
                        self.tell_queue(if self.project().queues.is_some() {
                            "Draft queued. Previous prompt ready for review. Nothing sent."
                        } else {
                            "Draft queued in this window only. Previous prompt ready. Nothing sent."
                        });
                    }
                }
            }
            Command::ReusePrompt(run, false) => {
                if let Some(answer) = self.project().chat().retry_target(run)
                    && !self.project().chat().has_draft()
                {
                    let (missing, pictures) = (
                        answer.pictures.len() < answer.shown.len(),
                        answer.pictures.clone(),
                    );
                    self.focus_editor(window, cx);
                    if self
                        .editor
                        .insert(self.editor.draft_stamp(), &answer.prompt)
                    {
                        self.capture_prompt();
                        self.project_mut().chat_mut().pictures.put(pictures);
                        if missing {
                            self.tell(
                                "Axio no longer has the pictures of this prompt. Add them again.",
                            );
                        }
                    } else {
                        self.tell("Focus the empty prompt and try again.");
                    }
                } else {
                    self.tell("The draft or turn changed. Nothing replaced.");
                }
            }
            Command::Draft => {
                self.work_mut().expanded = false;
                if self.compact(window) {
                    self.project_mut().dock = None;
                }
                self.focus_editor(window, cx);
            }
            Command::FollowUpRecovery => self.manage_queues(window, cx),
            Command::DraftRecovery => self.manage_drafts(false, window, cx),
            Command::SaveDraft => self.copy_to(crate::Command::Prompt(cmd), window, cx),
            Command::Recover | Command::RecoverDraft => {
                self.recover_copy(matches!(cmd, Command::Recover), window, cx)
            }
        }
    }
}
