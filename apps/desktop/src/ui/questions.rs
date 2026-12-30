//! What another agent wants to know, above the buttons of the message box. The
//! draft in there stays as it is.
use super::turn::note_lines;
use super::*;
use crate::agent::{CHOICES, Choice, Questions};

/// The least height that leaves something of the choices to see.
const LEAST: f32 = 84.;
const FIELD: f32 = 34.;
const GAP: f32 = 6.;

// The lines of a text whose letters are `font` high, beside `less`.
fn lines(text: &str, font: f32, room: gpui::Pixels, less: f32, scale: f32) -> f32 {
    let room = (room - px(less * scale)) * (12. / font);
    text.split('\n')
        .map(|line| note_lines(line, room, scale))
        .sum()
}

fn choice_height(choice: &Choice, room: gpui::Pixels, scale: f32) -> gpui::Pixels {
    let mut height = 18. * lines(&choice.label, 13., room, 52., scale);
    if !choice.detail.is_empty() {
        height += 16. * lines(&choice.detail, 12., room, 52., scale);
    }
    px(height * scale + 17.)
}

/// The height the question on screen takes, unless `space` is too little for
/// it. What is higher than that scrolls.
pub(super) fn height(
    questions: &Questions,
    room: gpui::Pixels,
    space: gpui::Pixels,
    scale: f32,
) -> Option<gpui::Pixels> {
    let asked = questions.now();
    let field = px(if asked.free { FIELD + GAP } else { 0. });
    // Margin, padding, edges, the line above and the gaps.
    let frame = px(4. + 16. + 2. + GAP + 2.) + px(18. * scale) + field;
    let many = if asked.many { 16. } else { 0. };
    let text = px((18. * lines(&asked.text, 13., room, 0., scale) + many) * scale) + px(GAP);
    let choices = asked.options.iter();
    let choices: gpui::Pixels = choices
        .map(|choice| choice_height(choice, room, scale) + px(2.))
        .fold(px(0.), |all, one| all + one);
    let least = px(LEAST) + field;
    (space >= least).then(|| (frame + text + choices).max(least).min(space))
}

impl Axio {
    pub(super) fn questions_form(
        &self,
        height: gpui::Pixels,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let (run, questions) = self.project().chat().agent.questions()?;
        let (request, at, all) = (questions.request, questions.at, questions.all.len());
        let asked = questions.now();
        let count = format!("Question {} of {all}", at + 1);
        let options = asked.options.iter().enumerate().map(|(n, choice)| {
            let mark = match (asked.many, choice.chosen) {
                (false, false) => "○",
                (false, true) => "◉",
                (true, false) => "☐",
                (true, true) => "☑",
            };
            // A press that began on another question chooses nothing here.
            let id = format!("choice-{run}-{request}-{at}-{n}");
            row()
                .id(gpui::ElementId::Name(id.into()))
                .role(if asked.many {
                    Role::CheckBox
                } else {
                    Role::RadioButton
                })
                .aria_label(format!("{}. {}. {}", n + 1, choice.label, choice.detail))
                .aria_toggled(choice.chosen.into())
                .focusable()
                .tab_stop(true)
                .flex_shrink_0()
                .items_start()
                .gap(px(8.))
                .mb(px(2.))
                .px(px(6.))
                .py(px(6.5))
                .rounded(px(7.))
                .border_2()
                .border_color(CLEAR)
                .focus_visible(|s| s.border_color(FOCUS_RING))
                .cursor_pointer()
                .hover(|s| s.bg(SURFACE_HOVER))
                .when(choice.chosen, |s| s.bg(SURFACE_SELECTED))
                .line_height(type_size(18.))
                .text_size(type_size(13.))
                .child(div().w(type_size(14.)).flex_shrink_0().child(mark))
                .child(
                    div()
                        .w(type_size(8.))
                        .flex_shrink_0()
                        .text_color(TEXT_MUTED)
                        .child((n + 1).to_string()),
                )
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .child(choice.label.clone())
                        .when(!choice.detail.is_empty(), |s| {
                            s.child(muted(choice.detail.clone()).line_height(type_size(16.)))
                        }),
                )
                .on_click(cx.listener(move |app, _, window, cx| {
                    app.act(
                        Command::Turns(turns::Command::ChooseOption(run, request, at, n)),
                        window,
                        cx,
                    )
                }))
        });
        let list = column();
        #[cfg(feature = "navigation-trial")]
        let list = list.on_children_prepainted(runner::watch("choices".into()));
        let list = list
            .id("choices")
            .track_focus(&self.choices_focus)
            .role(Role::Group)
            .aria_label(format!("{}. {count}", asked.text))
            .flex_1()
            .min_h_0()
            .mt(px(GAP))
            .overflow_y_scroll()
            .border_1()
            .border_color(CLEAR)
            .focus_visible(|s| s.border_color(FOCUS_RING))
            .on_key_down(
                cx.listener(move |app, event: &gpui::KeyDownEvent, window, cx| {
                    let key = &event.keystroke;
                    if event.is_held || key.modifiers.modified() {
                        return;
                    }
                    let number = key.key.parse::<usize>().ok();
                    match (&*key.key, number) {
                        (_, Some(n)) if (1..=CHOICES).contains(&n) => {
                            app.act(
                                Command::Turns(turns::Command::ChooseOption(
                                    run,
                                    request,
                                    at,
                                    n - 1,
                                )),
                                window,
                                cx,
                            );
                        }
                        ("down", _) => window.focus_next(cx),
                        ("up", _) => window.focus_prev(cx),
                        _ => return,
                    }
                    cx.stop_propagation();
                }),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .mb(px(GAP))
                    .text_size(type_size(13.))
                    .line_height(type_size(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(asked.text.clone()),
            )
            .when(asked.many, |s| {
                s.child(
                    muted("Choose any")
                        .line_height(type_size(16.))
                        .flex_shrink_0(),
                )
            })
            .children(options);
        let form = column()
            .id("questions")
            .role(Role::Group)
            .aria_label(format!("{} asks", questions.who))
            .flex_shrink_0()
            .h(height - px(4. + 2.))
            .mt(px(4.))
            .p(px(8.))
            .border_1()
            .border_color(BORDER_DEFAULT)
            .rounded(px(8.))
            .bg(SURFACE_RAISED)
            // A press in here is none for the message box around it.
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                row()
                    .h(type_size(18.))
                    .flex_shrink_0()
                    .gap(px(8.))
                    .child(
                        muted(format!("{} asks", questions.who))
                            .min_w_0()
                            .truncate(),
                    )
                    .child(div().flex_1())
                    .when(all > 1, |s| s.child(muted(count).flex_shrink_0())),
            )
            .child(list)
            .when(asked.free, |s| {
                s.child(
                    input(1., self.answer.focused(window, cx))
                        .flex_shrink_0()
                        .mt(px(GAP))
                        .h(px(FIELD))
                        .rounded(px(7.))
                        .child(
                            div()
                                .key_context("AnswerField")
                                .size_full()
                                .child(self.answer.view.clone()),
                        ),
                )
            });
        Some(form)
    }

    pub(super) fn questions_actions(
        &self,
        width: gpui::Pixels,
        shown: bool,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let (run, questions) = self.project().chat().agent.questions()?;
        let (request, at) = (questions.request, questions.at);
        let compact = width < px(285. + 240. * self.text_size.factor());
        // Each question has buttons of its own, so that a press which began on
        // the one before ends nowhere.
        let own = |name: &str| gpui::ElementId::Name(format!("{name}-{run}-{request}-{at}").into());
        let ready = self.asked.as_ref().is_some_and(|asked| asked.ready);
        let answer = |button: Stateful<Div>, send: bool, cx: &mut Context<Self>| {
            if !ready {
                return button.opacity(0.6);
            }
            button.on_click(
                cx.listener(move |app, event: &gpui::ClickEvent, window, cx| {
                    let held = event.is_keyboard() && !question::tapped(cx);
                    if event.click_count() == 1 && !held {
                        let reply = turns::Command::AnswerQuestions(run, request, at, send);
                        app.act(Command::Turns(reply), window, cx);
                    }
                }),
            )
        };
        let primary = if !shown {
            button_in(
                PRIMARY,
                own("answer"),
                "Answer…",
                Icon::Chat,
                Command::Turns(turns::Command::MakeRoom),
                cx,
            )
            .aria_label("Make room for the question")
        } else if !questions.last() {
            let next = Command::Turns(turns::Command::TurnQuestion(run, request, at, true));
            button_in(PRIMARY, own("next-question"), "Next", Icon::Right, next, cx)
                .aria_label("Next question")
        } else {
            let send = if compact { "Send" } else { "Send answers" };
            let face =
                face(own("send-answers"), send, Icon::Up, Some(PRIMARY)).aria_label("Send answers");
            answer(face, true, cx)
        };
        Some(
            row()
                .h(px(35.))
                .px(px(5.))
                .gap(px(4.))
                .child(
                    button(
                        "stop",
                        "",
                        Icon::Stop,
                        Command::Turns(turns::Command::Stop),
                        cx,
                    )
                    .aria_label("Stop turn"),
                )
                .when(shown, |s| {
                    let refuse = face(own("no-answer"), "Don’t answer", None, None);
                    s.child(answer(refuse, false, cx))
                })
                .child(div().flex_1())
                .when(shown && at > 0, |s| {
                    let back =
                        Command::Turns(turns::Command::TurnQuestion(run, request, at, false));
                    s.child(
                        button(own("last-question"), "Back", None, back, cx)
                            .aria_label("Previous question"),
                    )
                })
                .child(primary),
        )
    }
}

/// What the user writes and does about these questions.
impl Axio {
    /// Keeps the words in the field with the question they are for.
    pub(crate) fn keep_answer(&mut self) {
        let Some((run, request, at)) = self.answer_for else {
            return;
        };
        let words = self.answer.text();
        for chat in self.chats_mut() {
            if let Some(questions) = chat.agent.questions_mut(run, request)
                && let Some(asked) = questions.all.get_mut(at)
                && asked.free
            {
                asked.write(words);
                return;
            }
        }
    }

    fn leave_question(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.answer.focused(window, cx) || self.choices_focus.contains_focused(window, cx) {
            let chat = !self.covered()
                && !self.work().expanded
                && (self.project().dock.is_none() || !self.compact(window));
            if chat {
                window.focus(&self.transcript.view.focus_handle(cx), cx);
            } else {
                window.focus(&self.focus, cx);
            }
        }
    }

    /// The field and the choices share their focus handles across requests.
    /// A replacement must not take the rest of a sentence or a held key.
    pub(super) fn show_words(&mut self, shown: bool, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.project().chat().agent.questions();
        let now = now
            .filter(|_| shown)
            .map(|(run, it)| (run, it.request, it.at));
        if now == self.answer_for {
            return;
        }
        self.keep_answer();
        if let Some((run, request, _)) = self.answer_for
            && now.is_none_or(|(id, n, _)| (id, n) != (run, request))
        {
            self.leave_question(window, cx);
            if !self.answer.text().is_empty()
                && !self
                    .chats()
                    .any(|chat| chat.agent.asks() == Some((run, request)))
            {
                self.tell("The question closed. Your draft answer was discarded and not sent.");
                cx.notify();
            }
        }
        self.answer_for = now;
        let questions = self.project().chat().agent.questions();
        let words = questions
            .filter(|_| shown)
            .map_or("", |(_, it)| it.now().words());
        let end = words.encode_utf16().count();
        self.answer.set(words, (36, "Your own words"), end, "", cx);
    }

    pub(crate) fn choose_option(&mut self, run: u64, request: u64, page: usize, at: usize) {
        self.keep_answer();
        let agent = &mut self.project_mut().chat_mut().agent;
        if let Some(questions) = agent.questions_mut(run, request)
            && questions.at == page
        {
            questions.choose(at);
        }
    }

    pub(crate) fn turn_question(
        &mut self,
        (run, request, page): (u64, u64, usize),
        next: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.keep_answer();
        let agent = &mut self.project_mut().chat_mut().agent;
        let Some(questions) = agent.questions_mut(run, request) else {
            return;
        };
        if questions.at != page {
            return;
        }
        match questions.go(next) {
            // Whoever goes on is at the questions already.
            Ok(()) => {
                self.asked = None;
                window.focus(&self.choices_focus, cx);
            }
            Err(problem) => self.fail(problem),
        }
    }

    pub(crate) fn answer_questions(
        &mut self,
        (run, request, page): (u64, u64, usize),
        send: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.decision_pending(window) || !in_front(window) || !self.has_read(run, request) {
            return;
        }
        let current = self.project().chat().agent.questions();
        if !current.is_some_and(|(id, it)| (id, it.request, it.at) == (run, request, page)) {
            return;
        }
        self.keep_answer();
        let agent = &mut self.project_mut().chat_mut().agent;
        let result = agent.reply(run, request, send);
        // A stop can overtake an answer already written. Only a question
        // still waiting for a correction has a draft after a reply.
        if agent.asks() != Some((run, request)) {
            if result.is_err() {
                self.leave_question(window, cx);
            }
            self.answer_for = None;
            self.answer.set("", (36, "Your own words"), 0, "", cx);
        }
        match result {
            Ok(()) => {
                self.heard();
                self.follow_reply();
                self.focus_editor(window, cx);
            }
            Err(problem) => {
                if !self.say_unheard() {
                    self.fail(problem);
                }
            }
        }
    }

    /// Closes what stands in the way of a question.
    pub(crate) fn make_room(&mut self) {
        let open = self.work().panel || self.find.surface.is_some() || self.manage;
        self.work_mut().panel = false;
        self.manage = false;
        self.close_find();
        if !open {
            self.tell("Make the window taller to see the question.");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_never_takes_more_than_there_is_and_keeps_its_field() {
        for scale in [0.85, 1., 1.5] {
            for free in [false, true] {
                for choices in [0, 1, CHOICES] {
                    let questions = Questions::sample(choices, free);
                    let room = px(400.);
                    let least = px(LEAST + if free { FIELD + GAP } else { 0. });
                    assert_eq!(height(&questions, room, least - px(1.), scale), None);
                    for space in [least, px(200.), px(2000.)] {
                        let height = height(&questions, room, space, scale).unwrap();
                        assert!(least <= height && height <= space);
                    }
                    let whole = |n| height(&Questions::sample(n, free), room, px(9000.), scale);
                    assert!(choices == 0 || whole(choices) > whole(choices - 1));
                }
            }
        }
    }
}
