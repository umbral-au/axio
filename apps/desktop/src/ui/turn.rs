use super::*;

const CODE_SIZE: f32 = 12.;

// The width of a question's text. The rest is the column's padding, the
// composer's edge, the card's own and the space beside its code.
pub(super) fn question_width(column: gpui::Pixels) -> gpui::Pixels {
    column.min(px(736.)) - px(40. + 14. + 18. + 12.)
}

// The width that the buttons of a question share. The rest is the column's
// padding, the composer's edge and the row's own.
fn buttons_width(column: gpui::Pixels) -> gpui::Pixels {
    column.min(px(736.)) - px(40. + 14. + 10.)
}

// The width of a button with only a picture, and the gap to the next one: the
// edge, the space at both ends and the picture.
const PICTURE: f32 = 2. * (2. + 7.) + 18. + 4.;

// Letters of the interface font are narrower than this on average. The note
// still grows if they are not.
pub(super) fn note_lines(note: &str, room: gpui::Pixels, scale: f32) -> f32 {
    (px(note.len() as f32 * 12. * 0.56 * scale) / room.max(px(1.)))
        .ceil()
        .max(1.)
}

fn question_height(card: &question::Card, room: gpui::Pixels, scale: f32) -> gpui::Pixels {
    let rows = 1. + (card.path.len() + card.rows.len()) as f32;
    let words = [
        Some(&card.note),
        card.reason.as_ref(),
        card.warning.as_ref(),
        card.adds.as_ref(),
    ];
    let words = words.into_iter().flatten();
    let note: f32 = words.map(|text| note_lines(text, room, scale)).sum();
    // Margins, padding, edges, the composer's gap and a pixel for rounding.
    px(4. + 16. + 2. + 6. + 8. + 2. + 1.) + px((18. * rows + 16. * note) * scale)
}

/// What the row below the draft leaves out when it gets short, each with all
/// before it. Only then may the names of the model and the reasoning shrink.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Without {
    Nothing,
    LongHint,
    LastTurn,
    Hint,
    WorktreeLabel,
}

impl Without {
    const ORDER: [Self; 5] = [
        Self::Nothing,
        Self::LongHint,
        Self::LastTurn,
        Self::Hint,
        Self::WorktreeLabel,
    ];
}

impl Axio {
    /// The row below the draft. It is made once its real width is known, so
    /// there is none behind a page that could keep a press on a button.
    fn agent_controls(&self, width: gpui::Pixels, _window: &Window, cx: &mut Context<Self>) -> Div {
        let view = cx.entity();
        let fitting = gpui::container_query(move |room, window, cx| {
            view.update(cx, |app, cx| app.fitting_row(width, room.width, window, cx))
        });
        div().w_full().h(px(35.)).flex_shrink_0().child(fitting)
    }

    /// The row with as much as there is room for.
    fn fitting_row(
        &self,
        width: gpui::Pixels,
        room: gpui::Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let any = gpui::AvailableSpace::MaxContent;
        let mut row = gpui::Empty.into_any_element();
        for without in Without::ORDER {
            let controls = self.agent_row(without, width, cx);
            row = controls.w_full().into_any_element();
            if row.layout_as_root(size(any, any), window, cx).width <= room {
                break;
            }
        }
        row
    }

    fn agent_row(&self, without: Without, width: gpui::Pixels, cx: &mut Context<Self>) -> Div {
        let p = self.project();
        let a = &p.chat().agent;
        let work = self.work();
        let scale = self.text_size.factor();
        let mut controls = row().pb(px(3.)).px(px(5.)).gap(px(6.));
        if self.project_composer() {
            #[cfg(feature = "navigation-trial")]
            {
                controls = controls.on_children_prepainted(runner::prompt_controls);
            }
            controls = controls.child(named_button(
                "insert-path",
                "@",
                "Insert file path",
                None,
                Command::Prompt(prompt::Command::InsertPath),
                cx,
            ));
            let (label, name) = match p.chat().pictures.len() {
                0 => ("+".to_owned(), "Add picture".to_owned()),
                n => (format!("+ {n}"), format!("Add picture, {n} added")),
            };
            controls = controls.child(
                button(
                    "add-picture",
                    label,
                    None,
                    Command::Prompt(prompt::Command::AddPicture),
                    cx,
                )
                .aria_label(name),
            );
        }
        #[cfg(feature = "voice-local")]
        if cfg!(feature = "voice-integrated") {
            controls = controls.child(
                button(
                    "voice-mode",
                    "Voice",
                    Icon::Wave,
                    Command::Voice(voice::Command::Toggle),
                    cx,
                )
                .aria_label("Show local voice controls without recording"),
            );
        }
        let can_send = p.allows_turn(agent::Mode::ReadOnly);
        let empty = p.chat().note.trim().is_empty();
        let hint = (without < Without::Hint)
            .then(|| self.send_hint(empty, without < Without::LongHint))
            .flatten()
            .filter(|_| can_send || a.running());
        let told = hint.is_some() && without < Without::LongHint;
        controls = controls
            .child(self.choice_controls(without < Without::LastTurn, cx))
            .child(div().flex_1())
            .children(hint.map(|hint| {
                let hint = muted(hint).flex_shrink_0().mr(px(4.));
                #[cfg(feature = "navigation-trial")]
                let hint = hint.on_children_prepainted(runner::watch("send-hint".into()));
                hint
            }))
            .when(
                p.git && self.can_move_draft() && width >= px(240.) + px(260.) * scale,
                |s| {
                    let label = if without < Without::WorktreeLabel {
                        "New worktree…"
                    } else {
                        ""
                    };
                    s.child(named_button(
                        "send-worktree",
                        label,
                        "Send in a new worktree",
                        Icon::Branch,
                        Command::Worktrees(worktrees::Command::Send),
                        cx,
                    ))
                },
            )
            .child(if a.running() {
                let stop = Command::Turns(turns::Command::Stop);
                keys_tip(stop_button(DANGER, "stop", "Stop", cx), "Stop", &stop, cx)
            } else if work.active_count() > 1 {
                let list = Command::Activity(crate::activity::Command::List);
                let label = "Activity";
                let glyph = Icon::History;
                let control = button_in(RUNNING, "running", label, glyph, list.clone(), cx);
                keys_tip(control, label, &list, cx)
            } else if let Some(i) = work.chats.iter().position(|chat| chat.agent.running())
                && (!can_send || p.chat().note.trim().is_empty())
            {
                button_in(
                    RUNNING,
                    "running",
                    "View run",
                    Icon::Chat,
                    Command::Chats(chats::Command::Show(self.index, i)),
                    cx,
                )
            } else if p.chat().note.trim().is_empty() {
                let label = row();
                #[cfg(feature = "navigation-trial")]
                let label = label.on_children_prepainted(runner::watch("send-empty".into()));
                let label = label
                    .id("send-empty")
                    .aria_label("Send · type a prompt first")
                    .h(px(32.))
                    .px(px(10.))
                    .gap(px(6.))
                    .rounded(px(8.))
                    .bg(SURFACE_DISABLED)
                    .text_color(TEXT_MUTED)
                    .child(icon(Icon::Up))
                    .child("Send");
                if told {
                    // The words of the tip stand right beside it.
                    label.role(Role::Label).aria_description(self.send_tip())
                } else {
                    label_tip(label, self.send_tip(), cx)
                }
            } else {
                button_in(
                    PRIMARY,
                    "send",
                    "Send",
                    Icon::Up,
                    Command::Turns(turns::Command::Ask),
                    cx,
                )
                .on_mouse_down(gpui::MouseButton::Left, |event, _, cx| {
                    turns::stop::mouse_down(false, event, cx);
                })
                .aria_label(format!(
                    "{}, {}",
                    if a.consent.is_some() {
                        "Send"
                    } else {
                        "Send for confirmation"
                    },
                    self.send_said()
                ))
                // Only read aloud. A tip would cover the end of the draft just before it goes.
                .aria_description(self.send_tip())
            });
        controls
    }

    /// What the chat's turns may do. It is a button while that can change.
    pub(super) fn access_status(&self, cx: &mut Context<Self>) -> Div {
        let agent = &self.project().chat().agent;
        let color = if agent.alone() || agent.access == Some(agent::Mode::Alone) {
            STATUS_WARNING_FG
        } else {
            STATUS_INFO_FG
        };
        let fixed = if agent.alone() {
            Some(agent::Mode::Alone.label())
        } else if agent.held().is_some() {
            Some("Waits before its next change")
        } else if agent.reviewing() {
            Some(agent::Mode::Review.label())
        } else if agent.running() {
            Some(agent::Mode::ReadOnly.label())
        } else if self.local_composer() {
            Some("On this device")
        } else if self.index == 0 {
            Some("Read only by default")
        } else {
            None
        };
        let status = row().flex_shrink_0().child(dot(color));
        match fixed {
            Some(text) => status
                .gap(px(7.))
                .child(muted(text).text_color(color).flex_shrink_0()),
            None => {
                let label = agent
                    .access
                    .map_or("Asks when you send", agent::Mode::label);
                status.child(
                    button(
                        "access",
                        label,
                        None,
                        Command::Turns(turns::Command::Access),
                        cx,
                    )
                    .child(icon(Icon::Down))
                    .text_size(type_size(12.))
                    .text_color(color)
                    .aria_label(format!("What this chat may do, {label}")),
                )
            }
        }
    }

    /// Whether the chat may search the web, next to what else it may do. It
    /// always shows while that is on.
    pub(super) fn web_status(&self, compact: bool, cx: &mut Context<Self>) -> Option<Div> {
        let agent = &self.project().chat().agent;
        let on = agent.web_search();
        if self.index == 0 || self.local_composer() || compact && !on {
            return None;
        }
        let label = if on {
            "Web search on"
        } else {
            "Web search off"
        };
        let status = row().flex_shrink_0().mr(px(8.));
        if !agent.offers_web_search() {
            return on.then(|| status.child(muted(label)));
        }
        let search = button(
            "web-search",
            label,
            Icon::Search,
            Command::Turns(turns::Command::WebSearch),
            cx,
        );
        Some(
            status.child(
                search
                    .text_size(type_size(12.))
                    .when(on, |s| s.text_color(STATUS_INFO_FG)),
            ),
        )
    }

    pub(super) fn question(
        &self,
        width: gpui::Pixels,
        cx: &App,
    ) -> Option<(question::Card, gpui::Pixels)> {
        let (_, review) = self.project().chat().agent.pending_review()?;
        if review.open {
            return None;
        }
        let scale = self.text_size.factor();
        let room = question_width(width);
        let cell = terminal_cell(cx, scale * CODE_SIZE / 13.).width;
        let folder = project_label(&self.projects, self.index);
        let card = question::Card::new(review, &folder, (room / cell).max(0.) as usize)?;
        let height = question_height(&card, room, scale);
        Some((card, height))
    }

    pub(super) fn question_card(
        &self,
        card: &question::Card,
        room: gpui::Pixels,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let placed = placed(question::Part::Text, cx);
        let scale = self.text_size.factor();
        let line = |text: &str| {
            div()
                .h(type_size(18.))
                .flex_shrink_0()
                .whitespace_nowrap()
                .child(text.to_owned())
        };
        let words = |text: &String| {
            muted(text.clone())
                .min_h(type_size(16. * note_lines(text, room, scale)))
                .line_height(type_size(16.))
                .flex_shrink_0()
        };
        let code = |text: &str| line(text).px(px(6.));
        column()
            .on_children_prepainted(move |items, window, cx| {
                placed(&items, window, cx);
                #[cfg(feature = "window-trial")]
                window_trial::interaction::measure_question(items, window, cx);
            })
            .id("question")
            .role(Role::Group)
            .aria_label(card.heard())
            .flex_shrink_0()
            .mt(px(4.))
            .p(px(8.))
            .border_1()
            .border_color(BORDER_DEFAULT)
            .rounded(px(8.))
            .bg(SURFACE_RAISED)
            .child(
                line(card.title)
                    .text_size(type_size(13.))
                    .line_height(type_size(18.))
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(words(&card.note))
            .children(
                card.warning
                    .as_ref()
                    .map(|text| words(text).text_color(STATUS_WARNING_FG)),
            )
            .children(card.reason.as_ref().map(words))
            .children(
                card.adds
                    .as_ref()
                    .map(|text| words(text).text_color(STATUS_WARNING_FG)),
            )
            .child(
                column()
                    .flex_shrink_0()
                    .mt(px(6.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .bg(DIFF_CONTEXT_BG)
                    .font_family(mono_family())
                    .text_size(type_size(CODE_SIZE))
                    .line_height(type_size(18.))
                    .children(
                        card.path
                            .iter()
                            .map(|row| code(row).font_weight(FontWeight::SEMIBOLD)),
                    )
                    .children(card.rows.iter().enumerate().map(|(at, row)| {
                        if let Some(number) = card.numbers.get(at) {
                            let number = div().text_color(TEXT_MUTED).child(number.clone());
                            return line("").px(px(6.)).flex().child(number).child(row.clone());
                        }
                        let (fg, bg) = if card.path.is_empty() {
                            (TEXT_PRIMARY, DIFF_CONTEXT_BG)
                        } else {
                            diff_colors(row)
                        };
                        code(row).text_color(fg).bg(bg)
                    })),
            )
    }

    pub(super) fn composer_actions(
        &self,
        width: gpui::Pixels,
        (shown, form): (bool, bool),
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        if let Some(actions) = self.questions_actions(width, form, cx) {
            return actions;
        }
        let Some((run, r)) = self.project().chat().agent.pending_review() else {
            #[cfg(feature = "voice-local")]
            if !self.voice_controls {
                return self.agent_controls(width, window, cx);
            }
            #[cfg(feature = "voice-local")]
            return self.prompt_controls(window, cx);
            #[cfg(not(feature = "voice-local"))]
            return self.agent_controls(width, window, cx);
        };
        let request = r.request;
        let compact = width < px(285. + 240. * self.text_size.factor());
        let part = r.missing().is_some();
        let foreign = r.other.is_some();
        let review = if part {
            "Review part"
        } else if r.shell() {
            "Review command"
        } else if foreign && !r.changes() {
            "Review request"
        } else {
            "Review change"
        };
        let opened = r.open;
        let (approvable, takes_note) = (r.approvable(), r.takes_note());
        let ready = self.asked.as_ref().is_some_and(|asked| asked.ready);
        let answer = |face: Stateful<Div>, answer, cx: &mut Context<Self>| {
            answers(face, ready, (run, request), answer, cx)
        };
        // Each question has buttons of its own, so that a press which began on
        // the one before ends nowhere.
        let own = |name: &str| gpui::ElementId::Name(format!("{name}-{run}-{request}").into());
        // A turn that can search the web asks about every command.
        let searching = self.project().chat().agent.web_search();
        let allow = (r.repeats() && !searching && (r.open || shown)).then(|| {
            let label = if compact { "" } else { "Allow in chat…" };
            let face = face(own("allow-command"), label, Icon::Reload, None)
                .aria_label("Allow this command in this chat");
            answer(face, turns::Command::AllowInChat(run, request), cx)
        });
        let decides = r.open || shown;
        // What it says in full, and what stands on it.
        let (says, primary) = if decides {
            let (once, short) = match (r.shell(), r.open) {
                (false, true) if foreign && r.twice() => ("Allow…", "Allow…"),
                (false, _) if foreign => ("Allow once", "Allow"),
                (true, true) => ("Run…", "Run…"),
                (true, false) => ("Run once", "Run"),
                (false, _) if part => ("Apply…", "Apply…"),
                (false, _) => ("Apply once", "Apply"),
            };
            (once, if compact { short } else { once })
        } else {
            (review, if compact { "Review" } else { review })
        };
        // The longest words go first. Everything else keeps its place then.
        let note = "Decline with note…";
        let last = if opened || shown {
            "Allow once"
        } else {
            review
        };
        let mut words = vec!["Stop", note, "Decline", last];
        words.extend(opened.then_some("Chat"));
        words.extend(allow.is_some().then_some("Allow in chat…"));
        let words = words
            .iter()
            .map(|it| button_width(it, 13., window) + px(4.));
        let noted = !compact && words.sum::<gpui::Pixels>() <= question_width(width);
        // Then the square goes without its word, if the others need the room.
        let approves = approvable || !opened;
        let long = |label: &'static str| if compact { "" } else { label };
        let mut drawn = vec!["Stop", "Decline"];
        drawn.extend(opened.then(|| long("Chat")));
        drawn.extend(takes_note.then_some(if noted { note } else { "" }));
        drawn.extend(allow.is_some().then(|| long("Allow in chat…")));
        drawn.extend(approves.then_some(primary));
        let drawn = drawn.iter().map(|it| match *it {
            "" => px(PICTURE),
            it => button_width(it, 13., window) + px(4.),
        });
        // Decline has no picture then, and no gap after it.
        let bare = px(if compact { 18. + 8. } else { 0. });
        let whole = drawn.sum::<gpui::Pixels>() - bare;
        let spelled = whole <= buttons_width(width);
        // The pictures beside the words of Decline and of the last button go
        // last. The words stay whole and inside.
        let square = whole - button_width("Stop", 13., window) - px(4.) + px(PICTURE);
        let pictured = square <= buttons_width(width);
        let glyph = match (decides, r.shell()) {
            (true, _) => Icon::Check,
            (false, true) => Icon::Terminal,
            (false, false) => Icon::Diff,
        };
        let glyph = pictured.then_some(glyph);
        let primary_action = if decides {
            let id = own(if r.open { "approve-open" } else { "approve" });
            let face = face(id, primary, glyph, Some(PRIMARY)).aria_label(says);
            let decide = turns::Command::DecideAction(run, request, true);
            answer(face, decide, cx)
        } else {
            button_in(
                PRIMARY,
                "review-action",
                primary,
                glyph,
                Command::Turns(turns::Command::ReviewAction(run, request, true)),
                cx,
            )
            .aria_label(says)
        };
        let placed = placed(question::Part::Buttons, cx);
        row()
            .on_children_prepainted(move |items, window, cx| {
                placed(&items, window, cx);
                #[cfg(feature = "window-trial")]
                window_trial::interaction::measure_review(items, window, cx);
            })
            .h(px(35.))
            .px(px(5.))
            .gap(px(4.))
            .child(
                stop_button(None, "stop", if spelled { "Stop" } else { "" }, cx)
                    .aria_label("Stop turn"),
            )
            .when(r.open, |s| {
                s.child(
                    button(
                        "back-chat",
                        if compact { "" } else { "Chat" },
                        Icon::Chat,
                        Command::Turns(turns::Command::ReviewAction(run, request, false)),
                        cx,
                    )
                    .aria_label("Back to chat"),
                )
            })
            .child(div().flex_1())
            .children(takes_note.then(|| {
                button(
                    own("decline-note"),
                    if noted { note } else { "" },
                    Icon::Pen,
                    Command::Turns(turns::Command::DeclineNote(run, request)),
                    cx,
                )
                .aria_label("Decline with note")
            }))
            .child(button(
                own("decline"),
                "Decline",
                (!compact && pictured).then_some(Icon::Close),
                Command::Turns(turns::Command::DecideAction(run, request, false)),
                cx,
            ))
            .children(allow)
            // What nobody can see in full, nobody can allow.
            .children(approves.then_some(primary_action))
    }

    pub(super) fn queue_row(&self) -> bool {
        let chat = self.project().chat();
        !chat.follow_ups.is_empty()
            || (!chat.note.is_empty()
                && (self.work().running()
                    || chat.agent.history.last().is_some_and(|a| !a.complete())))
    }
}
