//! The chat that is open, with its messages, a question, the plan and the
//! message box. It joins several areas, so it is with none of them.
use super::*;
use turn::question_width;

// The empty conversation has a title and a hint, plus a mark on tall layouts.
fn greeting(room: gpui::Pixels, panel: bool, scale: f32) -> (bool, bool) {
    let room = room / scale.max(1.);
    (room >= px(110.), !panel && room >= px(162.))
}

// The row has a maximum width even on a wide screen. Give the controls
// and the project name their space before adding an optional label.
fn context_fits(width: gpui::Pixels, scale: f32, compact: bool) -> bool {
    !compact && width >= px(720.) && width.min(px(736.)) >= px(600.) * scale
}

impl Axio {
    pub(super) fn conversation(
        &self,
        editor_height: gpui::Pixels,
        gpui::Size {
            width,
            height: room,
        }: gpui::Size<gpui::Pixels>,
        (margin, pictures): (gpui::Pixels, gpui::Pixels),
        (card, form, said, plan): (
            Option<&question::Card>,
            Option<gpui::Pixels>,
            Option<Said>,
            Option<bool>,
        ),
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let work = self.work();
        let p = self.project();
        let empty = !p.chat().has_messages();
        let (show_greeting, show_mark) = greeting(room, work.panel, self.text_size.factor());
        let messages = if empty && !show_greeting {
            column()
        } else if empty {
            column()
                .w_full()
                .justify_center()
                .items_center()
                .gap(px(14.))
                .pt(px(20.))
                .pb(px(14.))
                .when(show_mark, |s| s.child(mark(40.)))
                .child(
                    div()
                        .text_center()
                        .text_size(type_size(26.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(if self.local_composer() {
                            "What’s on your mind?"
                        } else {
                            "What should we work on?"
                        }),
                )
                .child(muted(self.start_hint()))
        } else {
            let agent = &p.chat().agent;
            let question = card.is_some()
                || form.is_some()
                || agent
                    .pending_review()
                    .is_some_and(|(_, review)| review.open);
            self.transcript.events.question(agent.asks(), question);
            let latest = self.transcript.events.latest().filter(|_| {
                !question
                    && transcript::latest_strip(f32::from(room - px(12.)), self.text_size.factor())
                        > 0
                    && self.find.surface.is_none()
                    && !self.decision_pending(window)
            });
            let view = column();
            #[cfg(feature = "navigation-trial")]
            let view = view.on_children_prepainted(runner::watch("conversation".into()));
            // Return follows the link that Tab has selected in here.
            view.relative()
                .key_context("Transcript")
                .w_full()
                .mb(px(8.))
                .border_2()
                .border_color(if self.transcript.focused(window, cx) {
                    FOCUS_RING
                } else {
                    CLEAR
                })
                .on_action(cx.listener(|app, _: &ActivateLink, window, cx| {
                    app.once(prompt::send_key::Once::Follow, window, cx);
                }))
                .child(self.transcript.view.clone())
                .when_some(latest, |s, new| {
                    let status = if agent.asks().is_some() {
                        Some("Needs you")
                    } else {
                        new.then_some("New below")
                    };
                    // Mask only the lower edge. Reflow here would move the
                    // scroll limit that decides whether to show the button.
                    s.child(
                        row()
                            .absolute()
                            .bottom_0()
                            .w_full()
                            .justify_end()
                            .bg(SURFACE_PANEL)
                            .block_mouse_except_scroll()
                            .pr(px(16.))
                            .gap(px(8.))
                            .when_some(status, |s, label| {
                                s.child(
                                    muted(label)
                                        .id("latest-status")
                                        .role(Role::Status)
                                        .aria_label(label),
                                )
                            })
                            .child(
                                button(
                                    "latest-reply",
                                    "Latest",
                                    Icon::Down,
                                    Command::Chats(chats::Command::Latest),
                                    cx,
                                )
                                .bg(SURFACE_RAISED)
                                .aria_label("Jump to latest reply")
                                .on_mouse_down(gpui::MouseButton::Left, |_, w, _| {
                                    w.prevent_default()
                                }),
                            ),
                    )
                })
        };
        let label = project_label(&self.projects, self.index);
        let compared = match &p.changes.snapshot {
            Some(Ok(s)) if !p.changes.stale && !s.branch.is_empty() => Some(&s.branch),
            Some(Ok(s)) if !p.changes.stale && !s.base.is_empty() => Some(&s.base),
            _ => None,
        };
        let root = p.root.display();
        // A chat that doesn't work in the project's own folder says where. The
        // branch comes alone, as the end of a longer label may not fit.
        let (location, glyph, place) = match (group::branch(&self.projects, self.index), compared) {
            (Some(branch), _) => (branch.into(), Icon::Branch, format!("{label} · {root}")),
            (None, Some(at)) => (format!("{label} · {at}"), Icon::Folder, root.to_string()),
            (None, None) => (label, Icon::Folder, root.to_string()),
        };
        let narrow = self.narrow_prompt(window);
        let fullness = p.chat().agent.fullness().filter(|_| {
            context_fits(
                width,
                self.text_size.factor(),
                narrow || self.local_composer(),
            )
        });
        let context = row()
            .gap(px(7.))
            .h(px(33.))
            .flex_shrink_0()
            .child(
                button(
                    "finder",
                    location,
                    glyph,
                    Command::Chats(chats::Command::Reveal),
                    cx,
                )
                .aria_label(format!(
                    "{} · {place}",
                    keys::hint("Show in Finder", "Show project folder")
                ))
                .text_size(type_size(12.))
                .min_w_0()
                .flex_shrink(1.),
            )
            .child(div().flex_1())
            // First, so that nothing beside it moves when it comes or grows.
            .when_some(fullness, |s, value| {
                let label = muted(value.label());
                #[cfg(feature = "navigation-trial")]
                let label = label.on_children_prepainted(runner::watch("chat-context".into()));
                s.child(
                    label
                        .id("chat-context")
                        .role(gpui::Role::Label)
                        .aria_label(value.description())
                        .whitespace_nowrap()
                        .flex_shrink_0()
                        .mr(px(8.))
                        .when(value.high(), |s| s.text_color(STATUS_WARNING_FG)),
                )
            })
            .when(
                !empty
                    && p.chat().note.is_empty()
                    && p.dock.is_none()
                    && window.viewport_size().width > px(840.) * self.text_size.factor(),
                |s| {
                    let hint = muted("↑  Recall prompt");
                    #[cfg(feature = "navigation-trial")]
                    let hint = hint.on_children_prepainted(runner::watch("recall".into()));
                    s.child(hint.mr(px(8.)))
                },
            )
            .children(self.web_status(narrow, cx))
            .child(self.access_status(cx));
        // The box has an edge of 1 and 6 of room around its text view.
        let left = px(7. + editor::TEXT_LEFT);
        #[cfg(not(feature = "voice-local"))]
        let context = self.dictation_row(context, left, cx);
        #[cfg(feature = "voice-local")]
        let send = self.voice_controls && self.agent_draft_ready() && !work::scripted();
        #[cfg(feature = "voice-local")]
        let context = {
            let beside = send && !self.compact_prompt(window);
            self.conversation_row(context, if beside { px(0.) } else { left }, cx)
        };
        #[cfg(feature = "voice-local")]
        let context = if send {
            // An eligible draft is idle, so a voice message is what `context` shows.
            let feedback = self.voice_message.is_some();
            row()
                .h(px(33.))
                .flex_shrink_0()
                .gap(px(8.))
                .when(!feedback || !self.compact_prompt(window), |s| {
                    s.child(
                        self.choice_controls(true, cx)
                            .when(feedback, |s| s.max_w(px(280.)).overflow_hidden()),
                    )
                })
                .child(if feedback {
                    context.flex_1().min_w_0()
                } else {
                    div().flex_1()
                })
                .child(
                    button(
                        "agent-send",
                        "Send to agent…",
                        Icon::Up,
                        Command::Turns(turns::Command::Ask),
                        cx,
                    )
                    .aria_label(keys::hint(
                        "Send draft to agent for confirmation, Command Return",
                        "Send draft to agent for confirmation, Control Enter",
                    )),
                )
        } else {
            context
        };
        let prompt = div()
            .w_full()
            .h(editor_height)
            .child(self.editor.view.clone());
        #[cfg(feature = "navigation-trial")]
        let prompt = prompt.on_children_prepainted(runner::watch("draft".into()));
        let prompt = self.voice_prompt(prompt, cx);
        let prompt = prompt.when(self.project_composer(), |p| self.file_drop_target(p, cx));
        let composer = input(6., self.editor.focused(window, cx))
            .rounded(px(13.))
            .gap(px(2.))
            .flex_shrink_0()
            .w_full()
            .when(!p.chat().pictures.is_empty() && pictures > px(0.), |s| {
                let tray = &p.chat().pictures;
                s.child(pictures::row(tray, &self.shelf, pictures, window, cx))
            })
            .child(prompt)
            .when(self.queue_row(), |s| {
                let count = p.chat().follow_ups.len();
                let empty = p.chat().note.is_empty();
                let state = p.chat().queue_state();
                let narrow = width < px(285. + 240. * self.text_size.factor());
                let summary = waiting_draft(p);
                s.child(
                    row()
                        .pl(px(8.))
                        .justify_between()
                        .when(count == 0, |s| s.child(muted(summary)))
                        .when(count > 0, |s| {
                            s.child(
                                button(
                                    "review-queue",
                                    format!("{count} queued"),
                                    Icon::History,
                                    Command::Prompt(prompt::Command::FollowUps),
                                    cx,
                                )
                                .aria_label(format!(
                                    "Review {count} queued follow-ups in this window. {state}"
                                )),
                            )
                            .when(!narrow, |s| s.child(muted(state)))
                            .child(div().flex_1())
                        })
                        .when(count > 0 && empty && p.chat().queue_paused(), |s| {
                            let running = p.chat().agent.running();
                            s.child(
                                button(
                                    "send-queued",
                                    if running { "Resume" } else { "Send next" },
                                    Icon::Up,
                                    Command::Prompt(prompt::Command::SendQueued),
                                    cx,
                                )
                                .aria_label(if running {
                                    "Let the queue go on after this turn"
                                } else {
                                    "Send the next follow-up, then the rest in order"
                                }),
                            )
                        })
                        .when(
                            count > 0 && !p.chat().queue_paused() && !p.chat().agent.running(),
                            |s| {
                                s.child(
                                    button(
                                        "pause-queue",
                                        "Pause",
                                        Icon::Stop,
                                        Command::Turns(turns::Command::Stop),
                                        cx,
                                    )
                                    .aria_label("Keep the next follow-up from sending"),
                                )
                            },
                        )
                        .child(if empty {
                            button(
                                "load-next",
                                "Load next",
                                Icon::History,
                                Command::Prompt(prompt::Command::NextFollowUp),
                                cx,
                            )
                            .aria_label("Load next follow-up into the draft for review")
                        } else {
                            button(
                                "queue",
                                "Queue",
                                Icon::Chat,
                                Command::Prompt(prompt::Command::QueueFollowUp),
                                cx,
                            )
                            .aria_label("Queue this follow-up to send after the turns before it")
                        }),
                )
            })
            .when_some(card, |s, card| {
                s.child(self.question_card(card, question_width(width), cx))
            })
            .children(form.and_then(|height| self.questions_form(height, window, cx)))
            .child({
                let shown = (card.is_some(), form.is_some());
                let buttons = self.composer_actions(width, shown, window, cx);
                self.card_buttons(buttons, cx)
            })
            // The box looks like one field, so a press beside the text or
            // between the buttons goes to the text. A button keeps its press.
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|app, _, window, cx| {
                    if !window.default_prevented() {
                        window.prevent_default();
                        app.focus_editor(window, cx);
                    }
                }),
            );
        #[cfg(feature = "window-trial")]
        let composer = composer.on_children_prepainted(window_trial::interaction::measure_composer);
        // The conversation spans the pane so its scroller sits at the edge.
        // It keeps its own text in the same column as the composer.
        let column_width = |d: Div| d.w_full().max_w(px(736.)).flex_shrink_0();
        column()
            .flex_1()
            .items_center()
            .pb(margin)
            .when(empty && !work.panel, |s| s.justify_center())
            .child(if empty {
                messages
                    .max_w(px(736.))
                    .px(px(20.))
                    .overflow_hidden()
                    .when(work.panel, |s| s.flex_1())
                    .when(!work.panel, |s| s.h(px(162.)))
            } else {
                messages.flex_1()
            })
            .children(said.map(|said| {
                let said = column()
                    .w_full()
                    .px(px(20.))
                    .children(said.problem)
                    .children(said.notice);
                #[cfg(feature = "window-trial")]
                let said = said.on_children_prepainted(window_trial::interaction::measure_said);
                if empty && !work.panel {
                    // Laid over the greeting, whose height keeps the composer
                    // in the middle.
                    column_width(column().h(px(0.)).relative())
                        .child(said.absolute().bottom_0().left_0())
                } else {
                    column_width(said)
                }
            }))
            .child(column_width(
                column()
                    .px(px(20.))
                    .children(plan.and_then(|open| self.plan_strip(open, cx)))
                    .child(composer)
                    .child(context),
            ))
            .into_any_element()
    }
}

#[test]
fn short_transcripts_drop_the_empty_greeting_before_it_clips() {
    assert_eq!(greeting(px(32.), false, 1.), (false, false));
    assert_eq!(greeting(px(110.), true, 1.), (true, false));
    assert_eq!(greeting(px(130.), false, 1.), (true, false));
    assert_eq!(greeting(px(162.), false, 1.), (true, true));
    assert_eq!(greeting(px(900.), true, 1.), (true, false));
    assert_eq!(greeting(px(150.), false, 1.5), (false, false));
    assert_eq!(greeting(px(210.), false, 1.5), (true, false));
    assert_eq!(greeting(px(310.), false, 1.5), (true, true));
}

fn waiting_draft(p: &crate::project::Project) -> &'static str {
    if p.chat().agent.choice.agent.is_none() && p.allows_turn(agent::Mode::ReadOnly) {
        "Read only available"
    } else {
        "Draft kept"
    }
}

#[test]
fn a_kept_draft_does_not_offer_read_only_to_codex() {
    let data = crate::project::fixture();
    let mut p = crate::project::Project::open(&data).unwrap();
    assert_eq!(waiting_draft(&p), "Read only available");
    p.chat_mut().agent.choice.agent =
        Some(crate::agents::tests::found("codex", "Codex", "ready").agent);
    assert_eq!(waiting_draft(&p), "Draft kept");
}

#[test]
fn the_context_label_gives_way_before_controls_or_the_prompt_move() {
    assert!(context_fits(px(920.), 1., false));
    assert!(!context_fits(px(710.), 1., false));
    assert!(!context_fits(px(920.), 1.5, false));
    assert!(!context_fits(px(920.), 1., true));
}
