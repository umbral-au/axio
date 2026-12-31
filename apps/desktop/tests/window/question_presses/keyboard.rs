//! Where the keyboard is after a press on an answer that did not count. The next
//! key is meant for that answer. It has to do nothing, neither at once nor when
//! the question can be answered, and what somebody was writing stays.
use super::*;
use crate::project::Dock;
use gpui::{Focusable, MouseDownEvent, MouseUpEvent};

/// Where it was before.
#[derive(Clone, Copy, Debug, PartialEq)]
enum From {
    Draft,
    OwnWords,
    Terminal,
    Interrupt,
    SaveAll,
    Link,
    Review,
}

impl From {
    fn place(self) -> &'static str {
        match self {
            From::Draft | From::Review => "the message box",
            From::OwnWords => "the answer field",
            From::Terminal => "the terminal",
            From::Interrupt | From::SaveAll => "a button",
            From::Link => CONVERSATION,
        }
    }
}

const CONVERSATION: &str = "the conversation";

#[derive(Clone, Copy, Debug, PartialEq)]
enum How {
    Early,
    EarlyWithTheRightButtonBetween,
    EarlyThenTheWindowGoesAway,
    // The others come once the question can be answered.
    ToTheFront,
    SecondOfTwo,
    RightButton,
}

const CASES: [(From, &str, How); 14] = [
    (From::Draft, "approve", How::Early),
    (From::Draft, "approve", How::EarlyWithTheRightButtonBetween),
    (From::Draft, "approve", How::EarlyThenTheWindowGoesAway),
    (From::Draft, "approve", How::ToTheFront),
    (From::Draft, "approve", How::SecondOfTwo),
    (From::Draft, "approve", How::RightButton),
    (From::Draft, "choice", How::Early),
    (From::Draft, "no-answer", How::Early),
    (From::OwnWords, "choice", How::Early),
    (From::Terminal, "approve", How::Early),
    (From::Interrupt, "approve", How::Early),
    (From::SaveAll, "approve", How::Early),
    (From::Link, "approve", How::Early),
    (From::Review, "approve-open", How::Early),
];

/// What none of the keys may change.
#[derive(Debug, PartialEq)]
struct Kept {
    draft: String,
    queued: usize,
    words: String,
    chosen: Vec<bool>,
    // The last line of the terminal. A command that ran writes below it.
    typed: Option<String>,
    unsaved: usize,
    file: bool,
    asks: bool,
}

impl Kept {
    fn now(app: &Axio) -> Self {
        let chat = app.project().chat();
        let questions = chat.agent.questions();
        let chosen = |(_, it): (u64, &crate::agent::Questions)| {
            it.now().options.iter().map(|it| it.chosen).collect()
        };
        let line = |text: String| text.trim_end().lines().last().map(str::to_owned);
        let shell = app.work().shell();
        Self {
            draft: app.editor.text(),
            queued: chat.follow_ups.len(),
            words: app.answer.text(),
            chosen: questions.map_or_else(Vec::new, chosen),
            typed: shell.and_then(|shell| line(shell.parser.screen().contents())),
            unsaved: app
                .project()
                .buffers
                .values()
                .filter(|it| it.dirty())
                .count(),
            file: app.project().editing(),
            asks: app.confirming || app.picker.is_some(),
        }
    }
}

pub async fn run(handle: WindowHandle<Axio>, target: Size<Pixels>, cx: &mut AsyncApp) {
    let mut presses = Presses::new(handle, target, cx).await;
    presses.next_key(cx).await;
    presses.note(cx).await;
    presses.set_draft("", cx);
    presses.turn.leave(handle, cx);
    let wrong = presses.wrong;
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    eprintln!("Keys after early presses passed.");
}

fn screen(app: &Axio) -> String {
    let shell = app.work().shell();
    shell.map_or_else(String::new, |shell| shell.parser.screen().contents())
}

impl Presses {
    async fn next_key(&mut self, cx: &mut AsyncApp) {
        for (from, name, how) in CASES {
            let what = format!("{name} from {from:?}, {how:?}");
            eprintln!("The next key after {what}");
            self.goes_to(from, cx).await;
            let kind = if name.starts_with("approve") {
                Kind::Action
            } else {
                Kind::Question
            };
            let answers = self.ask(kind, cx).await;
            self.goes_on_to(from, cx);
            let run = self.turn_id(cx);
            let page = match name {
                "choice" => "-0-1",
                "no-answer" => "-0",
                _ => "",
            };
            let id = format!("{name}-{run}-{}{page}", self.asked);
            let id = ElementId::Name(id.into());
            let place = self.place(cx, &id);
            let early = !matches!(how, How::ToTheFront | How::SecondOfTwo | How::RightButton);
            if !early {
                ready(self.handle, cx).await;
            }
            let state = |this: &Self, cx: &mut AsyncApp| {
                let kept = this.handle.read_with(cx, |app, _| Kept::now(app)).unwrap();
                (kept, drawn(this.handle, cx, &id))
            };
            let before = state(self, cx);
            self.has_keyboard(&format!("{what}, before"), from.place(), cx);
            self.presses(&what, how, place, cx);
            // A link opens with the next turn of the event loop.
            wait(cx, Duration::from_millis(30)).await;
            if !self.answered() {
                ready(self.handle, cx).await;
            }
            // On X11 the first one of each can be held since before the window
            // came back.
            let twice = how == How::EarlyThenTheWindowGoesAway;
            for key in ["space", "enter"].repeat(if twice { 2 } else { 1 }) {
                list_key(self.handle, cx, key);
            }
            list_key(self.handle, cx, "a");
            wait(cx, Duration::from_millis(100)).await;
            let after = state(self, cx);
            if before != after {
                self.wrong
                    .push(format!("{what}: {before:?} became {after:?}"));
            }
            let answered = self.answered();
            self.expect(&what, answered, false);
            self.has_keyboard(&format!("{what}, in the end"), CONVERSATION, cx);
            self.leaves(from, cx);
            self.finish(&what, &answers, cx).await;
        }
    }

    fn has_keyboard(&mut self, when: &str, wanted: &str, cx: &mut AsyncApp) {
        let place = |app: &mut Axio, w: &mut Window, cx: &mut Context<Axio>| {
            let places = [
                ("the message box", app.editor.focused(w, cx)),
                ("the answer field", app.answer.focused(w, cx)),
                ("the note", app.field.focused(w, cx)),
                ("the terminal", app.terminal_focus.is_focused(w)),
                (CONVERSATION, app.transcript.focused(w, cx)),
                ("the changes", app.dock_focus.is_focused(w)),
                ("the window", app.focus.is_focused(w)),
                ("a button", w.focused(cx).is_some()),
            ];
            places
                .iter()
                .find(|(_, here)| *here)
                .map_or("nothing", |(it, _)| *it)
        };
        let found = self.handle.update(cx, place).unwrap();
        if found != wanted {
            self.wrong
                .push(format!("{when}: {found} has the keyboard, not {wanted}"));
        }
    }

    // Return comes while the button is down, and again once it is up.
    fn presses(&mut self, what: &str, how: How, place: Point<Pixels>, cx: &mut AsyncApp) {
        let handle = self.handle;
        let press = |cx: &mut AsyncApp, button, down| {
            let click_count = if how == How::SecondOfTwo { 2 } else { 1 };
            let event = if down {
                PlatformInput::MouseDown(MouseDownEvent {
                    button,
                    position: place,
                    click_count,
                    first_mouse: how == How::ToTheFront,
                    ..Default::default()
                })
            } else {
                PlatformInput::MouseUp(MouseUpEvent {
                    button,
                    position: place,
                    click_count,
                    ..Default::default()
                })
            };
            send(handle, cx, event);
        };
        let button = if how == How::RightButton {
            MouseButton::Right
        } else {
            MouseButton::Left
        };
        press(cx, button, true);
        // Before anything else could put it right.
        self.has_keyboard(&format!("{what}, when it goes down"), CONVERSATION, cx);
        if how == How::EarlyWithTheRightButtonBetween {
            press(cx, MouseButton::Right, true);
            press(cx, MouseButton::Right, false);
        }
        if how == How::EarlyThenTheWindowGoesAway {
            press(cx, button, false);
            self.away(cx);
        } else {
            list_key(handle, cx, "enter");
            press(cx, button, false);
        }
        list_key(handle, cx, "enter");
    }

    fn set_draft(&self, text: &str, cx: &mut AsyncApp) {
        self.handle
            .update(cx, |app, w, cx| {
                app.editor
                    .set(text, (3, "Agent prompt"), text.len(), "", cx);
                app.capture();
                app.focus_editor(w, cx);
            })
            .unwrap();
        draw(self.handle, cx);
    }

    // What has to be there before the agent asks.
    async fn goes_to(&mut self, from: From, cx: &mut AsyncApp) {
        let handle = self.handle;
        self.set_draft("Low tide at nine", cx);
        match from {
            From::Terminal => self.types(cx).await,
            From::Interrupt => {
                self.types(cx).await;
                self.only_focuses("int", cx);
            }
            From::SaveAll => {
                let open = crate::files::Command::Open("wave.txt".into());
                act(handle, cx, Command::Files(open));
                handle
                    .update(cx, |app, _, _| {
                        // A window of 1024px has no room for all three.
                        app.layout.sidebar = false;
                        let project = app.project_mut();
                        project.dock = Some(Dock::Changes);
                        let file = project.buffers.get_mut("wave.txt").unwrap();
                        file.text.push_str("not to be saved");
                    })
                    .unwrap();
                draw(handle, cx);
                self.only_focuses("save-all", cx);
            }
            From::Link => {
                self.said += 1;
                self.turn
                    .says(json!({"type":"item.completed","id":self.said,
                    "item":{"type":"message","text":"See [the tide](wave.txt)."}}));
                until(handle, cx, "the link", |app| {
                    let last = app.project().chat().agent.history.last();
                    last.is_some_and(|answer| answer.text.contains("the tide"))
                })
                .await;
                handle
                    .update(cx, |app, w, cx| {
                        w.focus(&app.transcript.view.focus_handle(cx), cx);
                        app.transcript.enter(false);
                    })
                    .unwrap();
                draw(handle, cx);
            }
            From::Draft | From::OwnWords | From::Review => {}
        }
    }

    // What is there only with the question.
    fn goes_on_to(&self, from: From, cx: &mut AsyncApp) {
        let (run, n) = (self.turn_id(cx), self.asked);
        match from {
            From::OwnWords => {
                let writes = |app: &mut Axio, w: &mut Window, cx: &mut Context<Axio>| {
                    let agent = &mut app.project_mut().chat_mut().agent;
                    agent.questions_mut(run, n).unwrap().all[0].free = true;
                    let words = "The round one";
                    app.answer
                        .set(words, (36, "Your own words"), words.len(), "", cx);
                    app.keep_answer();
                    w.focus(&app.answer.view.focus_handle(cx), cx);
                };
                self.handle.update(cx, writes).unwrap();
                draw(self.handle, cx);
            }
            From::Review => {
                let open = turns::Command::ReviewAction(run, n, true);
                act(self.handle, cx, Command::Turns(open));
            }
            _ => {}
        }
    }

    fn leaves(&self, from: From, cx: &mut AsyncApp) {
        match from {
            From::Terminal | From::Interrupt => self.without_terminal(cx),
            From::SaveAll => self
                .handle
                .update(cx, |app, _, _| {
                    app.layout.sidebar = true;
                    let project = app.project_mut();
                    (project.dock, project.active) = (None, None);
                    project.tabs.clear();
                    project.buffers.clear();
                })
                .unwrap(),
            From::Review => {
                let run = self.turn_id(cx);
                let close = turns::Command::ReviewAction(run, self.asked, false);
                act(self.handle, cx, Command::Turns(close));
            }
            _ => {}
        }
        draw(self.handle, cx);
    }

    // Down on the button and up beside it.
    fn only_focuses(&self, id: &'static str, cx: &mut AsyncApp) {
        let place = self.place(cx, &id.into());
        crate::runner::look();
        mouse(self.handle, cx, place, true, 1);
        mouse(self.handle, cx, point(px(4.), px(4.)), false, 1);
        draw(self.handle, cx);
    }

    // A command without Return. What is typed before the shell reads it can be
    // on screen twice, so another one runs first.
    async fn types(&self, cx: &mut AsyncApp) {
        let handle = self.handle;
        let send = |cx: &mut AsyncApp, keys: &str| {
            handle
                .update(cx, |app, w, cx| app.send_keys(keys.as_bytes(), w, cx))
                .unwrap()
        };
        handle
            .update(cx, |app, w, cx| app.show_terminal(w, cx))
            .unwrap();
        send(cx, "echo low-tide\r");
        until(handle, cx, "the shell", |app| {
            screen(app).lines().any(|line| line.trim() == "low-tide")
        })
        .await;
        self.shell_settles(cx).await;
        send(cx, "echo high-tide");
        until(handle, cx, "the typed command", |app| {
            screen(app).trim_end().ends_with("echo high-tide")
        })
        .await;
        self.shell_settles(cx).await;
    }

    // Until it writes nothing more. A prompt can come late.
    async fn shell_settles(&self, cx: &mut AsyncApp) {
        let end = Instant::now() + Duration::from_secs(8);
        let (mut last, mut since) = (String::new(), Instant::now());
        while since.elapsed() < Duration::from_millis(250) {
            assert!(Instant::now() < end, "the shell went on writing");
            wait(cx, Duration::from_millis(20)).await;
            draw(self.handle, cx);
            let now = self.handle.read_with(cx, |app, _| screen(app)).unwrap();
            if now != last {
                (last, since) = (now, Instant::now());
            }
        }
    }

    // The note stands in front of the question, so a press where the answer was
    // is none. It leaves the note as it is. The window takes the keyboard after
    // any click beside the field, and no key does anything there.
    async fn note(&mut self, cx: &mut AsyncApp) {
        let what = "A press where the answer was behind the note";
        eprintln!("{what}");
        let id = self.ask(Kind::Action, cx).await;
        let place = self.place(cx, &id);
        let note = turns::Command::DeclineNote(self.turn_id(cx), self.asked);
        act(self.handle, cx, Command::Turns(note));
        let writes = |app: &mut Axio, _: &mut Window, cx: &mut Context<Axio>| {
            let field = (25, "Note for the agent");
            app.field.set("Wait for the ebb", field, 16, "", cx);
        };
        self.handle.update(cx, writes).unwrap();
        draw(self.handle, cx);
        self.has_keyboard(&format!("{what}, before"), "the note", cx);
        self.click_at(cx, place);
        draw(self.handle, cx);
        std::thread::sleep(READ);
        self.click_at(cx, place);
        draw(self.handle, cx);
        self.has_keyboard(&format!("{what}, after it"), "the window", cx);
        for key in ["space", "enter", "a"] {
            list_key(self.handle, cx, key);
        }
        self.has_note(what, "Wait for the ebb", cx);
        let back = |app: &mut Axio, w: &mut Window, cx: &mut Context<Axio>| {
            w.focus(&app.field.view.focus_handle(cx), cx);
        };
        self.handle.update(cx, back).unwrap();
        draw(self.handle, cx);
        list_key(self.handle, cx, "s");
        self.has_note(what, "Wait for the ebbs", cx);
        let answered = self.answered();
        self.expect(what, answered, false);
        act(self.handle, cx, Command::CancelField);
        self.finish(what, &id, cx).await;
    }

    fn has_note(&mut self, what: &str, wanted: &str, cx: &mut AsyncApp) {
        let note = |app: &Axio, _: &gpui::App| {
            let open = app.picker.is_some() && !app.confirming;
            open.then(|| app.field.text())
        };
        let found = self.handle.read_with(cx, note).unwrap();
        if found.as_deref() != Some(wanted) {
            self.wrong
                .push(format!("{what}: the note is {found:?}, not {wanted:?}"));
        }
    }
}
