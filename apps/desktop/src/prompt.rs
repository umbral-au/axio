//! The message box: text, pictures, paths, drafts and queued follow-ups.
use super::*;
use rules::{On, OnList, Rules};
pub mod send_key;
mod view;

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
            acts: match self {
                Command::SendQueued => Some(On::Chat),
                Command::RemovePicture(digest) => Some(On::This(digest.clone())),
                _ => None,
            },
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
            Command::InsertPath => self.open_paths(window, cx),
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
                let names = match &cmd {
                    Command::LoadFollowUp(item) => project.chat().queued_for(item.index),
                    Command::NextFollowUp => project.chat().queued_for(0),
                    _ => None,
                };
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
                        } else if let Some(names) = names {
                            self.tell_queue(&format!("{names}. Draft loaded. Nothing sent."));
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

    pub(crate) fn capture_prompt(&mut self) {
        let cursor = self.editor.cursor();
        let note = self.editor.text();
        let chat = self.project_mut().chat_mut();
        chat.note = note;
        chat.cursor = cursor;
        if chat.note.is_empty() {
            chat.drop_draft();
        }
    }

    pub fn focus_editor(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.page.is_some() {
            return self.focus_surface(window, cx);
        }
        window.focus(&self.editor.view.focus_handle(cx), cx);
        self.editor.focus_text();
    }

    pub fn add_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let p = self.project();
        if self.index == 0 || !p.editing() || p.review || self.confirming || self.work().expanded {
            self.tell("Open a project file to add a selection.");
            return;
        }
        let Some(range) = self.document.selection() else {
            self.tell("Select the text to include in your draft first.");
            return;
        };
        let path = p.active.as_deref().unwrap();
        let block = excerpt(path, &p.buffers[path].text, range, p.chat().note.len());
        self.append_to_draft(block, "Selection added", window, cx);
    }

    pub fn append_to_draft(
        &mut self,
        block: Result<String, &'static str>,
        message: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let text = match block {
            Err(message) => {
                self.fail(message);
                return false;
            }
            Ok(text) => text,
        };
        if !self.editor.append_context(&text) {
            self.fail("Finish editing the draft before adding a selection.");
            return false;
        }
        self.show_draft(window, cx);
        self.tell(format!("{message} to the draft. Check it before sending."));
        true
    }

    pub fn show_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.capture_prompt();
        self.work_mut().expanded = false;
        if self.compact(window) {
            self.project_mut().dock = None;
        }
        self.focus_editor(window, cx);
        #[cfg(axio_appkit)]
        {
            let this = cx.weak_entity();
            window.on_next_frame(move |window, cx| {
                let _ = this.update(cx, |app, cx| {
                    if app.editor.focused(window, cx) {
                        app.editor.focus_text();
                    }
                });
            });
        }
    }
}

pub(super) fn sendable(prompt: &str) -> Result<(), &'static str> {
    if prompt.trim().is_empty() {
        Err("Write a prompt first.")
    } else if prompt.len() > 65536 {
        Err("This prompt is over 64 KiB. Shorten it, or save the text in a file and name that.")
    } else if prompt.contains('\0') {
        Err("This prompt has a character that cannot be sent. Remove it, or type the text again.")
    } else {
        Ok(())
    }
}

fn excerpt(
    path: &str,
    source: &str,
    range: std::ops::Range<usize>,
    draft: usize,
) -> Result<String, &'static str> {
    let text = source
        .get(range.clone())
        .filter(|s| !s.is_empty())
        .ok_or("Select some text first.")?;
    let line = source[..range.start]
        .replace("\r\n", "\n")
        .matches(['\n', '\r'])
        .count()
        + 1;
    context_block(path, text, &format!(":{line}"), "", draft)
}

pub(super) fn context_block(
    path: &str,
    text: &str,
    suffix: &str,
    language: &str,
    draft: usize,
) -> Result<String, &'static str> {
    if text.len() > 65536 {
        return Err("Select a smaller excerpt to fit the 64 KiB prompt limit.");
    }
    let normalized = text.replace('\r', "\n");
    // A selection can start in the middle of a literal. Never infer Rust
    // syntax from a fragment or relax prompt screening for a file type.
    if drafts::sensitive_path(&path.replace('\\', "/"))
        || drafts::sensitive("prompt", text)
        || path.chars().any(char::is_control)
        || markdown::clean(path) != path
        || markdown::clean(&normalized) != normalized
    {
        return Err(
            "The selection may contain credentials or hidden characters. Review it before copying manually.",
        );
    }
    let ticks = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat((ticks + 1).max(3));
    let gap = if draft == 0 { "" } else { "\n\n" };
    let end = if text.ends_with('\n') { "" } else { "\n" };
    let chunk = format!("{gap}{path}{suffix}\n{fence}{language}\n{text}{end}{fence}\n");
    if draft + chunk.len() > 65536 {
        return Err("Select a smaller excerpt to fit the 64 KiB prompt limit.");
    }
    Ok(chunk)
}

#[test]
fn excerpt_is_literal_bounded_and_only_contains_the_selected_text() {
    let src = "private\r\n🌊\n~~~\nmore";
    assert_eq!(
        excerpt("tide.rs", src, 9..13, 3).unwrap(),
        "\n\ntide.rs:2\n```\n🌊\n```\n"
    );
    assert_eq!(
        excerpt("a.md", "```", 0..3, 0).unwrap(),
        "a.md:1\n````\n```\n````\n"
    );
    assert!(excerpt("a.txt", src, 10..13, 0).is_err());
    assert!(excerpt("a.txt", src, 0..0, 0).is_err());
    assert!(excerpt("a.txt", src, 9..13, 65530).is_err());
    assert!(excerpt("secrets.json", src, 9..13, 0).is_err());
    assert!(excerpt("a.txt", "password=private", 0..16, 0).is_err());
    let suspicious = "let password = private;";
    assert!(excerpt("a.rs", suspicious, 0..suspicious.len(), 0).is_err());
}
