//! What a held key, a button or Esc does with voice, and where the words go.
use crate::*;
use dictation::Ended;
#[cfg(feature = "voice-local")]
use project::Chat;

pub(crate) const KEPT_WORDS: &str = "The draft changed, so your words weren’t inserted.";
const NOTHING_LEFT: &str = "Nothing left to insert.";

pub(crate) enum VoiceMessage {
    #[cfg(feature = "voice-local")]
    Status,
    Text(String),
    Kept,
    Microphone(dictate::Access),
    // What the speech model needs, or how far it has arrived.
    Model,
}

impl Axio {
    pub(crate) fn voice_chat(&self) -> Option<(usize, usize)> {
        self.voice.active.map(|h| (h.target.project, h.target.chat))
    }

    pub(crate) fn target(&self) -> voice::Target {
        voice::Target {
            project: self.index,
            chat: self.project().selected,
            stamp: self.editor.draft_stamp(),
            turn: self.project().chat().agent.target(),
            project_turn: self.project().visible_turn(),
        }
    }

    pub(crate) fn voice_allowed(&self, window: &Window, cx: &App) -> bool {
        #[cfg(feature = "voice-local")]
        if !self.voice.by_key()
            && (!self.voice_controls
                || self.index == 0
                || self.project().chat().agent.asks().is_some())
        {
            return false;
        }
        self.can_dictate(window, cx)
    }

    // The key edits a draft just as typing does, also in the scratchpad and
    // while an agent waits for an answer. It can't give that answer.
    pub(crate) fn can_dictate(&self, window: &Window, cx: &App) -> bool {
        // The trial's window stays hidden, so it is never the active one.
        (window.is_window_active() || cfg!(feature = "navigation-trial"))
            && !self.decision_pending(window)
            && self.input.is_none()
            && !self.covered()
            && !self.work().expanded
            && (self.project().dock.is_none()
                || !self.compact(window)
                || self.makes_way(window, cx))
    }

    pub(crate) fn voice_input(
        &mut self,
        input: voice::Input,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use voice::Input;
        #[cfg(feature = "voice-local")]
        if self.voice.hands_free.is_some() {
            use voice::Control;
            match voice::HandsFree::control(input, self.replies.busy()) {
                Control::End => {
                    self.notice.settle();
                    self.cancel_voice();
                    self.interrupt_reply();
                    self.voice_message("Conversation ended. Mic off.".into());
                }
                Control::SpeakNow if self.voice_allowed(window, cx) => self.speak_now(window, cx),
                // An announcement could reach the open microphone.
                Control::Unsupported(reason) if self.voice.active.is_some() => {
                    self.notice.confirm(reason.into());
                }
                Control::Unsupported(reason) => self.tell(reason),
                Control::SpeakNow | Control::Ignore => {}
            }
            return;
        }
        let allowed = self.voice_allowed(window, cx)
            || matches!(input, Input::KeyDown) && self.can_dictate(window, cx);
        if !allowed {
            self.drop_voice();
            return;
        }
        #[cfg(feature = "voice-local")]
        if matches!(input, Input::Toggle(_)) && speech::microphone() {
            if self.voice.active.is_some() {
                self.drop_voice();
            } else {
                self.voice_message("Hold a voice button to use the microphone.".into());
            }
            return;
        }
        // A pointer press leaves focus where it was, for example in the
        // transcript. The keyboard route has already returned to the prompt.
        #[cfg(feature = "voice-local")]
        if matches!(input, Input::Press(_))
            && self.voice.active.is_none()
            && self.editor.draft_stamp() == 0
        {
            self.focus_editor(window, cx);
        }
        let previous = self.voice.active;
        #[cfg(feature = "voice-local")]
        if matches!(
            input,
            Input::Press(_) | Input::Toggle(_) | Input::Typed | Input::Cancel | Input::KeyDown
        ) {
            self.interrupt_reply();
        }
        #[cfg(feature = "voice-local")]
        let draft = matches!(input, Input::Typed).then(|| self.editor.text());
        #[cfg(not(feature = "voice-local"))]
        let draft: Option<String> = None;
        let effect = self
            .voice
            .handle(input, self.target(), draft.as_deref().unwrap_or_default());
        match (previous, self.voice.active) {
            (None, Some(h)) => {
                #[cfg(feature = "voice-local")]
                self.listen(h.id, window, cx);
                #[cfg(not(feature = "voice-local"))]
                self.dictate(h.id, window, cx);
            }
            (Some(h), None) => self.end_input(h.id, false),
            (Some(old), Some(h)) if h.released && !old.released => self.end_input(h.id, true),
            _ => {}
        }
        if matches!(input, Input::Cancel) {
            self.cancel_voice();
            self.voice_message("Cancelled.".into());
        } else {
            self.apply_voice(effect, draft.is_some(), Ended::Released, window, cx);
        }
    }

    // Whether the user dictates, or talks with Axio or listens to it.
    pub(crate) fn speaks(&self) -> bool {
        #[cfg(feature = "voice-local")]
        if self.replies.busy() {
            return true;
        }
        self.voice.loss().is_some()
    }

    pub(crate) fn cancel_voice(&mut self) {
        #[cfg(feature = "voice-local")]
        if self.voice.hands_free.is_some() {
            self.notice.settle();
        }
        if let Some(h) = self.voice.active {
            self.end_input(h.id, false);
        }
        self.voice.cancel();
    }

    fn end_input(&mut self, id: u64, release: bool) {
        self.recording = false;
        if !self.speech.end(id, release) {
            #[cfg(feature = "voice-local")]
            speech::end(id, release);
        }
    }

    // Stop input that the user did not cancel, and say so. Once it has
    // stopped there is nothing left to report again.
    pub(crate) fn drop_voice(&mut self) {
        if self.voice.transcribing() {
            return;
        }
        self.stop_voice();
    }

    pub(crate) fn stop_voice(&mut self) {
        let Some(lost) = self.voice.loss() else {
            return;
        };
        let shortcut = self.voice.brief();
        self.cancel_voice();
        if shortcut {
            return;
        }
        // This announcement can cut off the one for the review that caused it.
        let review = self.project().chat().agent.asks().is_some();
        self.voice_message(if review {
            format!("An agent needs you. {lost}")
        } else {
            lost.into()
        });
    }

    #[cfg(feature = "voice-local")]
    pub(crate) fn speak_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.voice.hands_free.is_some() && self.replies.busy() {
            self.notice.settle();
            self.interrupt_reply();
            self.focus_editor(window, cx);
        }
    }

    pub(crate) fn voice_message(&mut self, message: String) {
        #[cfg(axio_appkit)]
        transcript::announce(&message);
        self.voice_message = Some(VoiceMessage::Text(message));
    }

    fn keep_words(&mut self, heard: &str) {
        let words = self.writing.write(heard, "", 0..0);
        if words.is_empty() {
            self.voice_message(NOTHING_LEFT.into());
            return;
        }
        self.kept_words = Some(words);
        #[cfg(axio_appkit)]
        transcript::announce(KEPT_WORDS);
        self.voice_message = Some(VoiceMessage::Kept);
    }

    pub(crate) fn apply_voice(
        &mut self,
        effect: voice::Effect<'_>,
        _typed: bool,
        ended: Ended,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        use voice::Effect;
        let message = match effect {
            Effect::None => return,
            Effect::Insert(target, heard) => {
                let words = self
                    .editor
                    .prompt_range()
                    .map(|at| self.writing.write(heard, &self.editor.text(), at));
                match words {
                    Some(words) if words.is_empty() => NOTHING_LEFT.into(),
                    Some(words) if self.editor.insert(target, &words) => {
                        self.send_key.came();
                        self.capture_prompt();
                        voice::insert_feedback(ended)
                    }
                    _ => {
                        self.keep_words(heard);
                        return;
                    }
                }
            }
            Effect::Keep(heard) => {
                self.keep_words(heard);
                return;
            }
            #[cfg(feature = "voice-local")]
            Effect::EndConversation(why) => {
                self.notice.settle();
                match why {
                    Some(why) => format!("Conversation ended. Mic off. {}", why.message()),
                    None => "Conversation ended. Mic off.".into(),
                }
            }
            #[cfg(feature = "voice-local")]
            Effect::Talk(question) => {
                self.converse(question, _typed, _window, _cx);
                return;
            }
            #[cfg(feature = "voice-local")]
            Effect::Status => {
                let status = workspace_status(&self.projects, self.index);
                self.read_aloud(&status.replace(" · ", ". "), _window, _cx);
                #[cfg(axio_appkit)]
                transcript::announce(&status);
                self.voice_message = Some(VoiceMessage::Status);
                return;
            }
            #[cfg(feature = "voice-local")]
            Effect::ViewRun(id) => {
                if let Some(chat) = self
                    .work()
                    .chats
                    .iter()
                    .position(|c| c.agent.target() == Some(id))
                {
                    self.act(
                        Command::Chats(chats::Command::Show(self.index, chat)),
                        _window,
                        _cx,
                    );
                }
                return;
            }
            #[cfg(feature = "voice-local")]
            Effect::ConfirmStop(id) => {
                self.voice_message = None;
                self.confirm_stop(id, _window, _cx);
                return;
            }
            Effect::Cancelled(lost) => lost.into(),
            Effect::Refused(why) => why.message().into(),
        };
        self.voice_message(message);
    }

    #[cfg(feature = "voice-local")]
    pub fn agent_draft_ready(&self) -> bool {
        self.index != 0
            && self.project().allows_turn(agent::Mode::ReadOnly)
            && !self.confirming
            && self.voice.active.is_none()
            && !self.recording
            && self.voice.hands_free.is_none()
            && !self.replies.busy()
            && !self.project().chat().note.trim().is_empty()
            && std::env::var_os("AXIO_VOICE_AGENT").as_deref() == Some(std::ffi::OsStr::new("1"))
    }
}

#[cfg(feature = "voice-local")]
pub fn workspace_status(projects: &[Project], selected: usize) -> String {
    let works = |c: &&Chat| state::turn(c).is_some_and(state::State::works);
    let chats = projects.iter().flat_map(|p| &p.work.chats);
    let running = chats.filter(works).count();
    let chat = projects[selected].chat();
    let state = if chat.agent.running() && chat.agent.target().is_none() {
        "Stopping".into()
    } else {
        state::turn(chat).map_or("idle".into(), state::State::word)
    };
    format!("Window · {running} running · This chat · {state}")
}

#[cfg(feature = "voice-local")]
#[test]
fn status_counts_only_this_window_and_reports_the_selected_turn() {
    let data = project::fixture();
    let mut projects = [Project::default(), Project::default()];
    assert_eq!(
        workspace_status(&projects, 1),
        "Window · 0 running · This chat · idle"
    );
    let mut answer = agent::Answer::default();
    answer.status = "Stopped";
    projects[1].chat_mut().agent.history.push(answer);
    assert_eq!(
        workspace_status(&projects, 1),
        "Window · 0 running · This chat · Stopped"
    );
    for (status, word) in [
        ("Complete", "Done"),
        ("Incomplete reply", "Failed"),
        ("From another version of Axio", "Can’t tell"),
    ] {
        projects[1].chat_mut().agent.history[0].status = status;
        assert_eq!(
            workspace_status(&projects, 1),
            format!("Window · 0 running · This chat · {word}")
        );
    }
    projects[1].new_chat();
    assert_eq!(
        workspace_status(&projects, 1),
        "Window · 0 running · This chat · idle"
    );
    let (chat, engine) = state::tests::at_work(&data, None, false);
    assert!(chat.agent.running());
    *projects[1].chat_mut() = chat;
    assert_eq!(
        workspace_status(&projects, 1),
        "Window · 0 running · This chat · Can’t tell"
    );
    engine.unlock().unwrap();
}
