//! The row under the prompt while dictation has something to say.
use crate::ui::*;
use crate::voice::{Input, input::KEPT_WORDS};
use crate::*;
use gpui::MouseButton::Left;
use gpui::{Div, Pixels, Role, Stateful};

impl Axio {
    pub(crate) fn dictation_status(&self) -> Option<&'static str> {
        let hold = self.voice.active?;
        Some(if hold.released {
            "Transcribing on this device · Esc to cancel"
        } else if !self.recording {
            "Starting microphone · Keep holding"
        } else if self.voice.by_key() && !cfg!(target_os = "macos") {
            "● Recording · Release to finish · Any other key cancels"
        } else {
            "● Recording · Release to finish · Esc to cancel"
        })
    }

    pub(crate) fn voice_text(&self) -> Option<String> {
        Some(match self.voice_message.as_ref()? {
            #[cfg(feature = "voice-local")]
            VoiceMessage::Status => super::input::workspace_status(&self.projects, self.index),
            VoiceMessage::Text(text) => text.clone(),
            VoiceMessage::Kept => KEPT_WORDS.into(),
            VoiceMessage::Microphone(access) => access.message().into(),
            VoiceMessage::Model => self.model_message(),
        })
    }

    /// What an empty chat suggests.
    pub(crate) fn start_hint(&self) -> String {
        #[cfg(feature = "voice-local")]
        if self.voice_controls {
            return self.conversation_hint().into();
        }
        if self.index == 0 {
            "Ask about your code or open a file to edit it.".into()
        } else {
            let key = self.dictation_key();
            format!("Ask about your code, or hold {key} to dictate.")
        }
    }

    /// What dictation or a sign-in says, or `otherwise`. The words start at
    /// `left`, where the text of the box above starts.
    pub(crate) fn dictation_row(
        &self,
        otherwise: Div,
        left: Pixels,
        cx: &mut Context<Self>,
    ) -> Div {
        let status = self.dictation_status().map(str::to_owned);
        match status.or_else(|| self.voice_text()) {
            Some(text) => self
                .voice_feedback(&text, left)
                .children(self.voice_actions(cx)),
            None if self.signing_in.is_some() => self.sign_in_row(left, cx),
            None => otherwise,
        }
    }

    fn sign_in_row(&self, left: Pixels, cx: &mut Context<Self>) -> Div {
        let waiting = self.signing_in.as_ref().is_some_and(|a| a.waiting());
        let text = if waiting {
            sign_in::WAITING
        } else {
            "Cancelling the sign-in…"
        };
        self.voice_feedback(text, left).when(waiting, |s| {
            s.child(leaves_keyboard(button(
                "stop-sign-in",
                "Cancel sign-in",
                None,
                Command::Settings(settings::Command::StopSignIn),
                cx,
            )))
        })
    }

    // The row keeps its height, since a hold ends if its button moves from
    // under the pointer. Two lines of text fit at the default size.
    pub(crate) fn voice_feedback(&self, text: &str, left: Pixels) -> Div {
        let row = row().h(px(33.)).pl(left).flex_shrink_0();
        #[cfg(feature = "navigation-trial")]
        let row = row.on_children_prepainted(runner::watch("voice-feedback".into()));
        row.child(
            muted(text.to_owned())
                .id("voice-feedback")
                .role(Role::Status)
                .aria_label(text.to_owned())
                .flex_1()
                .min_w_0()
                .map(|s| {
                    if self.text_size.factor() > 1. {
                        s.truncate()
                    } else {
                        s.line_height(px(16.)).line_clamp(2).text_ellipsis()
                    }
                })
                .when(text.starts_with("●"), |s| s.text_color(STATUS_DANGER_FG)),
        )
    }

    pub(crate) fn voice_actions(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let one = |id, label: Option<_>, command, cx: &mut Context<Self>| {
            label
                .map(|label: &'static str| {
                    button(id, label, None, command, cx)
                        .on_mouse_down(Left, |_, window, _| window.prevent_default())
                })
                .into_iter()
                .collect()
        };
        match self.voice_message {
            Some(VoiceMessage::Kept) => vec![
                button(
                    "copy-words",
                    "Copy words",
                    Icon::Copy,
                    Command::Voice(voice::Command::KeptWords(true)),
                    cx,
                ),
                button(
                    "dismiss-words",
                    "Dismiss",
                    None,
                    Command::Voice(voice::Command::KeptWords(false)),
                    cx,
                ),
            ],
            Some(VoiceMessage::Microphone(access)) => one(
                "microphone",
                access.action(),
                Command::Voice(voice::Command::AllowMicrophone(access)),
                cx,
            ),
            Some(VoiceMessage::Model) => {
                let (label, fetch) = self.model_action();
                one(
                    "speech-model",
                    label,
                    Command::Voice(voice::Command::FetchModel(fetch)),
                    cx,
                )
            }
            _ => vec![],
        }
    }

    #[cfg(not(feature = "voice-local"))]
    pub(crate) fn voice_prompt(&self, view: Div, cx: &mut Context<Self>) -> Div {
        self.agent_prompt(view, self.project_composer(), cx)
    }

    // The prompt that writes to an agent. The scratchpad has no paths to
    // insert, but it takes dictation all the same.
    pub(crate) fn agent_prompt(&self, view: Div, paths: bool, cx: &mut Context<Self>) -> Div {
        let base = if paths { "AgentComposer" } else { "Prompt" };
        let holding = if self.voice.active.is_some() {
            " Holding"
        } else {
            ""
        };
        self.hear_return(self.hold_to_dictate(view, cx), cx)
            .key_context(
                format!(
                    "{base}{}{holding}{}",
                    self.key_context(),
                    self.return_context()
                )
                .as_str(),
            )
            .on_action(cx.listener(|app, _: &CancelVoice, window, cx| {
                app.act(
                    Command::Voice(voice::Command::Input(Input::Cancel)),
                    window,
                    cx,
                );
            }))
    }
}
