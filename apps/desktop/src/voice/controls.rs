//! Controls of the trial build that can converse on this device.
use crate::ui::*;
use crate::voice::{Input, Mode};
use crate::*;
use gpui::MouseButton::Left;
use gpui::{Div, FontWeight, Pixels, Role, Stateful, div};

fn source() -> &'static str {
    if speech::microphone() {
        if speech::allowed() { "Mic" } else { "Mic off" }
    } else {
        "Sample"
    }
}

pub(crate) fn live_status(
    recording: bool,
    speaking: bool,
    paused: bool,
) -> Option<(&'static str, &'static str)> {
    recording.then_some((
        "Listening",
        if paused {
            "Keep talking"
        } else if speaking {
            "Speak to interrupt"
        } else {
            "Pause for a reply"
        },
    ))
}

fn hold(
    id: &'static str,
    label: &'static str,
    mode: Mode,
    active: bool,
    cx: &mut Context<Axio>,
) -> Stateful<Div> {
    row()
        .id(id)
        .role(Role::Button)
        .aria_label(format!("{label} · {}", source()))
        .focusable()
        .tab_stop(true)
        .h(px(32.))
        .px(px(6.))
        .rounded(px(7.))
        .border_2()
        .border_color(CLEAR)
        .focus_visible(|s| s.border_color(FOCUS_RING))
        .cursor_pointer()
        .hover(move |s| s.bg(if active { PRIMARY.hover } else { SURFACE_HOVER }))
        .text_color(TEXT_SECONDARY)
        .when(active, |s| {
            s.bg(ACTION_PRIMARY).text_color(ACTION_PRIMARY_TEXT)
        })
        .child(label)
        .on_mouse_down(
            Left,
            cx.listener(move |app, _, window, cx| {
                window.prevent_default();
                app.act(
                    Command::Voice(voice::Command::Input(Input::Press(mode))),
                    window,
                    cx,
                );
            }),
        )
        .on_mouse_up(
            Left,
            cx.listener(move |app, _, window, cx| {
                app.act(
                    Command::Voice(voice::Command::Input(Input::Release(mode))),
                    window,
                    cx,
                );
            }),
        )
        .on_mouse_up_out(
            Left,
            cx.listener(move |app, _, window, cx| {
                if app.voice.pointer_held(mode) {
                    app.act(
                        Command::Voice(voice::Command::Input(Input::Cancel)),
                        window,
                        cx,
                    );
                }
            }),
        )
        .on_click(
            cx.listener(move |app, event: &gpui::ClickEvent, window, cx| {
                if event.is_keyboard() {
                    // Keyboard activation returns to the prompt, where
                    // the shortcut can finish the sample or Escape cancels.
                    app.act(Command::Prompt(prompt::Command::Draft), window, cx);
                    app.act(
                        Command::Voice(voice::Command::Input(Input::Toggle(mode))),
                        window,
                        cx,
                    );
                }
            }),
        )
}

impl Axio {
    pub(crate) fn compact_prompt(&self, window: &Window) -> bool {
        self.narrow_prompt(window) || work::scripted()
    }

    pub(crate) fn conversation_hint(&self) -> &'static str {
        if self.voice.hands_free.is_some() {
            "Pause when you finish. Say “stop listening” to end."
        } else if !speech::microphone() {
            keys::hint(
                "Try the audio sample or type a question with ⇧⌘Return.",
                "Try the audio sample or type a question with Ctrl+Shift+Enter.",
            )
        } else if self.replies.muted {
            "Start a hands-free conversation. Replies are muted."
        } else if speech::has_echo_control() && !self.voice.wait_for_playback {
            "Talk hands-free or type a question. You can interrupt by speaking."
        } else {
            "Talk hands-free. Listening resumes after each reply."
        }
    }

    pub(crate) fn conversation_row(
        &self,
        context: Div,
        left: Pixels,
        cx: &mut Context<Self>,
    ) -> Div {
        let text = self.voice_text();
        let feedback = text.as_deref();
        let message = if let Some(session) = self.voice.hands_free {
            Some(if self.voice.active.is_some_and(|h| h.released) {
                "Transcribing · Mic off · Esc to end"
            } else if self.voice.active.is_some() && speech::microphone() {
                "Starting microphone · Esc to end"
            } else if self.voice.active.is_some() && self.replies.speaking {
                "Speaking · Generated interruption · Mic off"
            } else if self.voice.active.is_some() {
                "Generated speech · Mic off · Esc to end"
            } else if self.replies.speaking
                && (!session.can_interrupt || !speech::has_echo_control())
            {
                keys::question_hint(
                    "Speaking · Mic off · ⇧⌘U or Speak now to interrupt",
                    "Speaking · Mic off · Ctrl+Shift+U or Speak now to interrupt",
                    "Speaking · Mic off · Ctrl+Shift+Y or Speak now to interrupt",
                )
            } else if self.replies.speaking {
                feedback.unwrap_or("Speaking · Mic off · Esc to end")
            } else if self.replies.busy() {
                "Thinking · Mic off · Esc to end"
            } else {
                feedback.unwrap_or("Getting ready to listen · Esc to end")
            })
        } else if self.voice.active.is_some() && !self.voice.by_key() && !speech::microphone() {
            Some("Generated audio · Release or repeat shortcut · Esc to cancel")
        } else if self.voice.active.is_some() {
            self.dictation_status()
        } else if self.replies.speaking {
            Some(feedback.unwrap_or("Speaking · Esc to stop"))
        } else if self.replies.busy() {
            Some("Replying on this device · Esc to stop")
        } else {
            feedback
        };
        let live = self
            .voice
            .hands_free
            .and_then(|_| live_status(self.recording, self.replies.speaking, self.replies.paused));
        let bar = live.map(|(state, hint)| {
            row()
                .h(px(33.))
                .flex_shrink_0()
                .gap(px(9.))
                .child(
                    row()
                        .id("voice-state")
                        .role(Role::Status)
                        .aria_label(format!("{state}. {hint}. Escape ends the conversation."))
                        .gap(px(6.))
                        .rounded(px(9.))
                        .px(px(8.))
                        .py(px(2.))
                        .bg(STATUS_DANGER_BG)
                        .child(dot(STATUS_DANGER_FG))
                        .child(
                            muted(state)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(STATUS_DANGER_FG),
                        ),
                )
                .child(muted(hint).text_color(TEXT_PRIMARY))
                .when(
                    matches!(self.voice_message, Some(VoiceMessage::Status)),
                    |s| {
                        s.child(
                            muted(super::input::workspace_status(&self.projects, self.index))
                                .truncate(),
                        )
                    },
                )
                .child(div().flex_1())
                .child(muted("Esc to end"))
        });
        bar.unwrap_or_else(|| match message {
            Some(text) => self
                .voice_feedback(text, left)
                .children(self.voice_actions(cx)),
            None => context,
        })
    }

    pub(crate) fn prompt_controls(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let compact = self.compact_prompt(window);
        let typed = !self.project().chat().note.trim().is_empty();
        let controls = row().h(px(35.)).gap(px(3.)).text_size(type_size(12.));
        let controls = controls.when(
            cfg!(feature = "voice-integrated") && self.voice.hands_free.is_none(),
            |s| {
                s.child(
                    button(
                        "agent-mode",
                        if compact { "" } else { "Agent" },
                        Icon::Chat,
                        Command::Voice(voice::Command::Toggle),
                        cx,
                    )
                    .aria_label("Leave local voice and return to the agent composer"),
                )
            },
        );
        let (controls, mute) = {
            let mute = button(
                "reply-voice",
                if compact {
                    ""
                } else if self.replies.muted {
                    "Unmute"
                } else {
                    "Mute"
                },
                if self.replies.muted {
                    Icon::Muted
                } else {
                    Icon::Speaker
                },
                Command::Voice(voice::Command::ToggleReplies),
                cx,
            )
            .on_mouse_down(Left, |_, window, _| window.prevent_default())
            .aria_label(if self.replies.muted {
                "Unmute spoken replies"
            } else {
                "Mute spoken replies"
            });
            if self.voice.hands_free.is_some() {
                return controls
                    .child(
                        button_in(
                            DANGER,
                            "end-conversation",
                            if compact { "End" } else { "End conversation" },
                            Icon::Stop,
                            Command::Voice(voice::Command::Input(Input::Cancel)),
                            cx,
                        )
                        .on_mouse_down(Left, |_, window, _| window.prevent_default())
                        .aria_label("End conversation"),
                    )
                    .child(div().flex_1())
                    .when(self.replies.busy(), |s| {
                        s.child(
                            button(
                                "speak-now",
                                "Speak now",
                                Icon::Wave,
                                Command::Voice(voice::Command::SpeakNow),
                                cx,
                            )
                            .on_mouse_down(Left, |_, window, _| window.prevent_default())
                            .when(!compact, |s| {
                                s.child(div().child(keys::question_hint(
                                    "⇧⌘U",
                                    "Ctrl+Shift+U",
                                    "Ctrl+Shift+Y",
                                )))
                            })
                            .aria_label(keys::question_hint(
                                "Speak now · Command Shift U",
                                "Speak now · Control Shift U",
                                "Speak now · Control Shift Y",
                            )),
                        )
                    })
                    .child(mute);
            }
            let available = speech::microphone() || speech::conversation_sample();
            let controls = controls.when(available, |s| {
                s.child(
                    button_in(
                        (!typed).then_some(PRIMARY),
                        "start-conversation",
                        if compact {
                            "Talk"
                        } else {
                            "Start conversation"
                        },
                        Icon::Wave,
                        Command::Voice(voice::Command::StartConversation),
                        cx,
                    )
                    .aria_label("Start conversation")
                    .on_mouse_down(Left, |_, window, _| window.prevent_default())
                    .when(typed, |s| s.bg(ACTION_SECONDARY)),
                )
            });
            (controls, mute)
        };
        let controls = controls
            .when(!compact, |s| {
                s.child(
                    muted(if self.voice.active.is_some() {
                        "Esc"
                    } else {
                        source()
                    })
                    .w(px(46.))
                    .ml(px(6.))
                    .flex_shrink_0(),
                )
            })
            .child(hold(
                "dictate",
                "Hold to dictate",
                Mode::Dictate,
                self.voice.holding(Mode::Dictate),
                cx,
            ))
            .child(hold(
                "question",
                "Hold to ask",
                Mode::Question,
                self.voice.holding(Mode::Question),
                cx,
            ))
            .child(div().flex_1());
        let controls = controls
            .when(self.replies.busy(), |s| {
                s.child(
                    button(
                        "silence",
                        if compact || speech::microphone() || speech::conversation_sample() {
                            ""
                        } else {
                            "Stop reply"
                        },
                        Icon::Stop,
                        Command::Voice(voice::Command::Input(Input::Cancel)),
                        cx,
                    )
                    .on_mouse_down(Left, |_, window, _| window.prevent_default())
                    .aria_label("Stop reply"),
                )
            })
            .child(mute);
        controls
            .when(self.project().chat().agent.running(), |s| {
                s.child(button(
                    "stop",
                    "Stop",
                    Icon::Stop,
                    Command::Turns(turns::Command::Stop),
                    cx,
                ))
            })
            .when(
                work::scripted()
                    && self.project().allows_turn(agent::Mode::ReadOnly)
                    && !self.project().chat().note.trim().is_empty(),
                |s| {
                    s.child(button(
                        "fixture",
                        "Run fixture",
                        Icon::Up,
                        Command::Turns(turns::Command::Ask),
                        cx,
                    ))
                },
            )
            .child(
                button_in(
                    typed.then_some(PRIMARY),
                    "ask-text",
                    if compact { "" } else { "Ask text" },
                    if typed { Icon::Up } else { Icon::Chat },
                    Command::Voice(voice::Command::Input(Input::Typed)),
                    cx,
                )
                .when(!compact && typed, |s| {
                    s.child(div().child(keys::hint("⇧⌘↩", "Ctrl+Shift+Enter")))
                })
                .aria_label(keys::hint(
                    "Ask text · Command Shift Return",
                    "Ask text · Control Shift Enter",
                )),
            )
    }

    pub(crate) fn voice_prompt(&self, view: Div, cx: &mut Context<Self>) -> Div {
        if !self.voice_controls {
            return self.agent_prompt(view, true, cx);
        }
        let busy =
            self.voice.active.is_some() || self.replies.busy() || self.voice.hands_free.is_some();
        let context = if busy {
            "VoicePrompt Holding"
        } else if self.agent_draft_ready() {
            "VoicePrompt AgentDraft"
        } else {
            "VoicePrompt"
        };
        self.hear_return(self.hold_to_dictate(view, cx), cx)
            .key_context(format!("{context}{}", self.key_context()).as_str())
            .on_action(cx.listener(|app, _: &DemoDictate, window, cx| {
                app.act(
                    Command::Voice(voice::Command::Input(Input::Toggle(Mode::Dictate))),
                    window,
                    cx,
                );
            }))
            .on_action(cx.listener(|app, _: &DemoQuestion, window, cx| {
                app.act(
                    Command::Voice(voice::Command::Input(Input::Toggle(Mode::Question))),
                    window,
                    cx,
                );
            }))
            .on_action(cx.listener(|app, _: &DemoStatus, window, cx| {
                app.act(
                    Command::Voice(voice::Command::Input(Input::Typed)),
                    window,
                    cx,
                );
            }))
            .on_action(cx.listener(|app, _: &CancelVoice, window, cx| {
                app.act(
                    Command::Voice(voice::Command::Input(Input::Cancel)),
                    window,
                    cx,
                );
            }))
    }
}

#[cfg(test)]
#[test]
fn voice_indicator_distinguishes_playback_from_a_live_mic_and_a_pause() {
    assert_eq!(
        live_status(true, true, true),
        Some(("Listening", "Keep talking"))
    );
    assert_eq!(
        live_status(true, true, false),
        Some(("Listening", "Speak to interrupt"))
    );
    assert_eq!(
        live_status(true, false, false),
        Some(("Listening", "Pause for a reply"))
    );
    assert_eq!(live_status(false, true, false), None);
    assert_eq!(live_status(false, true, true), None);
}
