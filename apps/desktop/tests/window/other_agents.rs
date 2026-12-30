// A made-up turn of another agent, whose record this trial writes itself. It
// starts no program and reaches no provider.
use super::agents::{asks, ready};
use super::interaction::{FRONT, draw, hold, press_approve, wait_for_answer};
use super::{AsyncApp, Axio, Command, WindowHandle, list_key};
use crate::runner::{drawn, prepare_viewport, press};
use crate::turns;
use serde_json::{Value, json};
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub(super) struct Turn {
    dir: PathBuf,
    record: File,
    engine: File,
}

impl Turn {
    pub(super) fn new(handle: WindowHandle<Axio>, mode: &str, cx: &mut AsyncApp) -> Self {
        let dir = crate::places::data_dir().unwrap().join("runs/000000000002");
        let mut folders = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut folders, 0o700);
        folders.recursive(true).create(&dir).unwrap();
        // One that follows another goes on in its session.
        let (root, session) = handle
            .read_with(cx, |app, _| {
                let session = app.project().chat().agent.session.clone();
                (app.project().root.clone(), session)
            })
            .unwrap();
        let file = |name: &str, text: String| {
            let mut file = crate::disk::create(&dir.join(name)).unwrap();
            file.write_all(text.as_bytes()).unwrap();
            file
        };
        let about = json!({"format":2,"mode":mode,"prompt":"look at the tide","project":root,
            "session":session,"used":"","started":1,"message":"0e7c1a52-5b0e-4a1f-9a55-3f0d2c6b8e11",
            "agent":{"id":"harbour-1","kind":"acp","name":"Harbour","program":"/opt/harbour",
                "command":["harbour"],"model":null,"effort":null}});
        file("about", about.to_string());
        let started = json!({"type":"turn.started","session":"local-two","version":1});
        let record = file("record", format!("{started}\n"));
        let engine = file("lock", "held\n".into());
        engine.lock().unwrap();
        handle
            .update(cx, |app, w, cx| {
                app.project_mut().dock = None;
                app.project_mut().chat_mut().agent.attach(&dir).unwrap();
                app.watch_work(w, cx);
            })
            .unwrap();
        Self {
            dir,
            record,
            engine,
        }
    }

    pub(super) fn says(&mut self, event: Value) {
        writeln!(self.record, "{event}").unwrap();
    }

    /// The turn is over by itself. The app removes its folder, which this gives.
    pub(super) fn ends(mut self) -> PathBuf {
        self.says(json!({"type":"turn.ended","outcome":"completed"}));
        self.engine.unlock().unwrap();
        self.dir
    }

    pub(super) fn answer(&self, request: u64) -> Option<Value> {
        let bytes = std::fs::read(self.dir.join(format!("answer-{request}"))).ok()?;
        Some(serde_json::from_slice(&bytes).unwrap())
    }

    pub(super) fn leave(self, handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
        handle
            .update(cx, |app, _, _| {
                app.project_mut().chat_mut().agent = Default::default();
            })
            .unwrap();
        self.engine.unlock().unwrap();
        std::fs::remove_dir_all(&self.dir).unwrap();
        draw(handle, cx);
    }
}

pub(super) fn act(handle: WindowHandle<Axio>, cx: &mut AsyncApp, command: Command) {
    handle
        .update(cx, |app, w, cx| app.act(command, w, cx))
        .unwrap();
    draw(handle, cx);
}

pub(super) async fn until(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    what: &str,
    done: impl Fn(&Axio) -> bool,
) {
    let end = Instant::now() + Duration::from_secs(8);
    while !handle.read_with(cx, |app, _| done(app)).unwrap() {
        assert!(Instant::now() < end, "{what} did not come");
        cx.background_executor()
            .timer(Duration::from_millis(5))
            .await;
    }
    draw(handle, cx);
}

fn waits(handle: WindowHandle<Axio>, cx: &AsyncApp) -> Option<u64> {
    handle
        .read_with(cx, |app, _| {
            let (_, review) = app.project().chat().agent.pending_review()?;
            Some(review.request)
        })
        .unwrap()
}

// In a small window with everything open no question has room beside its
// buttons.
pub(super) async fn room(
    handle: WindowHandle<Axio>,
    target: gpui::Size<gpui::Pixels>,
    cx: &mut AsyncApp,
) {
    prepare_viewport(handle.into(), target, cx).await;
    handle
        .update(cx, |app, _, cx| {
            (app.find.surface, app.find.replacement) = (None, None);
            app.manage = false;
            app.work_mut().panel = false;
            app.notice.problem = None;
            app.notice.settle();
            app.set_text_size(crate::theme::TextSize::read(100).unwrap());
            cx.notify();
        })
        .unwrap();
    draw(handle, cx);
}

// The number comes and goes while somebody types or is about to click. Only
// empty room beside the controls gives way to it.
async fn how_full(
    turn: &mut Turn,
    handle: WindowHandle<Axio>,
    target: gpui::Size<gpui::Pixels>,
    cx: &mut AsyncApp,
) {
    use gpui::{px, size};
    let number = |cx: &mut AsyncApp| drawn(handle, cx, &"chat-context".into());
    let beside = |cx: &mut AsyncApp| {
        let hint = drawn(handle, cx, &"recall".into());
        let near = ["draft", "finder"];
        let near = near.map(|id| drawn(handle, cx, &id.into()).expect("it is not drawn"));
        (hint, near)
    };
    // Without the sidebar a display of 1024px has room for it too.
    let shown = handle
        .update(cx, |app, _, _| {
            std::mem::replace(&mut app.layout.sidebar, false)
        })
        .unwrap();
    room(handle, target, cx).await;
    let before = beside(cx);
    assert!(number(cx).is_none(), "a number that nobody reported");
    eprintln!(
        "The hint beside the number is drawn: {}",
        before.0.is_some()
    );
    for (used, high) in [(68_400, false), (199_999, true)] {
        turn.says(json!({"type":"agent.usage","context":{"used":used,"window":200_000}}));
        until(handle, cx, "the number", |app| {
            let last = app.project().chat().agent.fullness();
            last.is_some_and(|it| it.high() == high)
        })
        .await;
        assert!(number(cx).is_some(), "{used} is not shown");
        assert_eq!(beside(cx), before, "{used} moved something");
    }
    prepare_viewport(handle.into(), size(px(730.), px(470.)), cx).await;
    handle
        .update(cx, |app, _, cx| {
            app.set_text_size(crate::theme::TextSize::read(150).unwrap());
            cx.notify();
        })
        .unwrap();
    assert!(number(cx).is_none(), "it takes the room of the controls");
    handle
        .update(cx, |app, _, _| app.layout.sidebar = shown)
        .unwrap();
    room(handle, target, cx).await;
}

// A confirmation that fits the header takes no room from a question in a short
// window, and the time it has been on screen goes on.
async fn confirming(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    place: gpui::ElementId,
    heights: &[u16],
) {
    let before = gpui::AnyWindowHandle::from(handle)
        .update(cx, |_, w, _| w.viewport_size())
        .unwrap();
    let mut seen = 0;
    for &height in heights {
        let short = gpui::size(before.width, gpui::px(height.into()));
        prepare_viewport(handle.into(), short, cx).await;
        let Some(at) = drawn(handle, cx, &place) else {
            continue;
        };
        seen += 1;
        ready(handle, cx).await;
        for text in ["Draft saved", ""] {
            handle
                .update(cx, |app, _, cx| {
                    if text.is_empty() {
                        app.notice.settle();
                    } else {
                        app.tell(text);
                    }
                    cx.notify();
                })
                .unwrap();
            let now = drawn(handle, cx, &place);
            assert_eq!(now, Some(at), "{text:?} moved {place:?} at {height}");
            handle
                .read_with(cx, |app, _| {
                    let read = app.asked.as_ref().is_some_and(|it| it.ready);
                    assert!(read, "{text:?} started the time again at {height}");
                })
                .unwrap();
        }
    }
    assert!(seen > 0, "{place:?} had no room at any height");
    prepare_viewport(handle.into(), before, cx).await;
}

pub async fn run(handle: WindowHandle<Axio>, target: gpui::Size<gpui::Pixels>, cx: &mut AsyncApp) {
    room(handle, target, cx).await;
    second_try(handle, cx).await;
    let mut turn = Turn::new(handle, "review", cx);
    how_full(&mut turn, handle, target, cx).await;
    let plan = |state: &str| json!({"type":"agent.plan","steps":[{"text":"Look","state":"done"},{"text":"Write","state":state},{"text":"Check","state":"pending"}]});
    turn.says(plan("active"));
    until(handle, cx, "the plan", |app| {
        let last = app.project().chat().agent.history.last();
        last.and_then(|answer| answer.other.as_ref())
            .is_some_and(|other| other.progress() == Some((1, 3)))
    })
    .await;
    act(handle, cx, Command::Turns(turns::Command::TogglePlan));
    act(handle, cx, Command::Turns(turns::Command::TogglePlan));

    let ask = |n: u64, action: &str| json!({"type":"desktop.review","request":n,"tool":"agent","kind":"run","title":"Run a command","action":action,"outside":false,"repeat":false,"note":true,"why":"To see the tide."});
    // Typing goes on where it was when a question comes.
    handle
        .update(cx, |app, w, cx| app.focus_editor(w, cx))
        .unwrap();
    turn.says(ask(1, "make low\nmake high"));
    asks(handle, cx).await;
    draw(handle, cx);
    handle
        .update(cx, |app, w, cx| {
            assert!(app.editor.focused(w, cx), "the question took the keyboard");
        })
        .unwrap();
    let click = |cx: &mut AsyncApp| {
        press_approve(handle, cx, true, 1);
        press_approve(handle, cx, false, 1);
    };
    click(cx);
    assert_eq!(turn.answer(1), None, "allowed before anybody read it");
    let opened = |app: &Axio| {
        let waits = app.project().chat().agent.pending_review();
        waits.is_some_and(|(_, review)| review.open)
    };
    assert!(
        !handle.read_with(cx, |app, _| opened(app)).unwrap(),
        "the question had no room beside its buttons"
    );
    let id = handle
        .read_with(cx, |app, _| {
            app.project().chat().agent.pending_review().unwrap().0
        })
        .unwrap();
    let approve = gpui::ElementId::Name(format!("approve-{id}-1").into());
    confirming(handle, cx, approve, &[470, 480, 490, 500, 510, 520, 530]).await;
    ready(handle, cx).await;
    click(cx);
    assert_eq!(turn.answer(1), Some(json!({"request":1,"allow":true})));

    // The agent takes a question back while the button is down.
    list_key(handle, cx, crate::keys::hint("cmd-,", "ctrl-,"));
    turn.says(ask(2, "make low"));
    asks(handle, cx).await;
    still_searching(handle, cx);
    assert_eq!(turn.answer(2), None);
    list_key(handle, cx, "escape");
    draw(handle, cx);
    click(cx);
    assert_eq!(turn.answer(2), None, "the time behind Settings counted");
    ready(handle, cx).await;
    press_approve(handle, cx, true, 1);
    turn.says(json!({"type":"request.withdrawn","request":2}));
    turn.says(ask(3, "make low"));
    until(handle, cx, "the next question", |app| {
        let waits = app.project().chat().agent.pending_review();
        waits.is_some_and(|(_, review)| review.request == 3)
    })
    .await;
    ready(handle, cx).await;
    press_approve(handle, cx, false, 1);
    assert_eq!((turn.answer(2), turn.answer(3)), (None, None));
    assert_eq!(waits(handle, cx), Some(3), "an old press allowed it");
    act(
        handle,
        cx,
        Command::Turns(turns::Command::DecideAction(id, 3, false)),
    );
    assert_eq!(turn.answer(3), Some(json!({"request":3,"allow":false})));

    // What was cut has no button that allows it.
    let mut cut = ask(4, "");
    cut.as_object_mut().unwrap().remove("action");
    cut["part"] = "make low".into();
    cut["omitted"] = 9.into();
    turn.says(cut);
    asks(handle, cx).await;
    act(
        handle,
        cx,
        Command::Turns(turns::Command::ReviewAction(id, 4, true)),
    );
    ready(handle, cx).await;
    act(
        handle,
        cx,
        Command::Turns(turns::Command::DecideAction(id, 4, true)),
    );
    assert_eq!(turn.answer(4), None);
    act(
        handle,
        cx,
        Command::Turns(turns::Command::DecideAction(id, 4, false)),
    );
    assert_eq!(turn.answer(4), Some(json!({"request":4,"allow":false})));

    // From the full view a command takes a second question.
    turn.says(ask(5, "make high"));
    asks(handle, cx).await;
    act(
        handle,
        cx,
        Command::Turns(turns::Command::ReviewAction(id, 5, true)),
    );
    for yes in [false, true] {
        ready(handle, cx).await;
        click(cx);
        draw(handle, cx);
        handle
            .update(cx, |app, w, cx| {
                assert!(app.confirming && w.has_active_prompt(), "asked once only");
                assert_eq!(crate::decision::latest_title(cx), "Run this command once?");
            })
            .unwrap();
        assert_eq!(turn.answer(5), None, "allowed before the second yes");
        if yes {
            list_key(handle, cx, "tab");
        }
        list_key(handle, cx, "enter");
        wait_for_answer(handle, cx).await;
        let allowed = yes.then(|| json!({"request":5,"allow":true}));
        assert_eq!(turn.answer(5), allowed);
    }

    questions(handle, cx, &mut turn).await;
    keyboard(handle, cx, &mut turn).await;
    stopping(handle, cx, &mut turn).await;
    turn.leave(handle, cx);
    eprintln!("Another agent passed.");
}

// A turn that works without asking allows a first try itself and leaves a
// second one to the user, who sees why.
async fn second_try(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let mut turn = Turn::new(handle, "alone", cx);
    let id = handle
        .read_with(cx, |app, _| app.project().chat().agent.held().unwrap())
        .unwrap();
    act(handle, cx, Command::Turns(turns::Command::GoOn(id)));
    let ask = |n: u64| json!({"type":"desktop.review","request":n,"tool":"agent","kind":"run","title":"Run a command","action":"make low","outside":false,"repeat":false,"note":false});
    let yes = |n: u64| Some(json!({"request":n,"allow":true}));
    turn.says(ask(1));
    until(handle, cx, "a yes without a question", |_| {
        turn.answer(1).is_some()
    })
    .await;
    assert_eq!(turn.answer(1), yes(1));

    let mut second = ask(2);
    second["tried"] = true.into();
    turn.says(second);
    asks(handle, cx).await;
    // Longer than the window takes between two looks at a turn.
    cx.background_executor()
        .timer(Duration::from_millis(500))
        .await;
    assert_eq!(turn.answer(2), None, "a second try was allowed unasked");
    assert_eq!(waits(handle, cx), Some(2));
    act(
        handle,
        cx,
        Command::Turns(turns::Command::ReviewAction(id, 2, true)),
    );
    handle
        .read_with(cx, |app, _| {
            let shown = &app.transcript.raw.borrow().text;
            assert!(shown.contains("This may already have run in part."));
        })
        .unwrap();
    act(
        handle,
        cx,
        Command::Turns(turns::Command::ReviewAction(id, 2, false)),
    );
    ready(handle, cx).await;
    press_approve(handle, cx, true, 1);
    press_approve(handle, cx, false, 1);
    assert_eq!(turn.answer(2), yes(2));
    turn.leave(handle, cx);
    eprintln!("A second try passed.");
}

// The second press of a double click, whose first one was for something else.
pub(super) fn press_again(handle: WindowHandle<Axio>, cx: &mut AsyncApp, id: gpui::ElementId) {
    let position = drawn(handle, cx, &id).unwrap().center();
    let events = [
        gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
            position,
            click_count: 2,
            ..Default::default()
        }),
        gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
            position,
            click_count: 2,
            ..Default::default()
        }),
    ];
    gpui::AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| {
            for event in events {
                w.dispatch_event(event, cx);
            }
        })
        .unwrap();
    draw(handle, cx);
}

fn still_searching(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    draw(handle, cx);
    handle
        .update(cx, |app, w, cx| {
            assert!(app.settings_open());
            assert!(app.settings_page().unwrap().search.focused(w, cx));
            assert!(!app.shows_chat(w));
        })
        .unwrap();
}

// Two questions with choices and words of the user's own.
async fn questions(handle: WindowHandle<Axio>, cx: &mut AsyncApp, turn: &mut Turn) {
    let id = |name: &str, run: u64, at: usize| {
        gpui::ElementId::Name(format!("{name}-{run}-6-{at}").into())
    };
    handle
        .update(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            app.editor.raw.borrow_mut().insert("a later thought");
        })
        .unwrap();
    list_key(handle, cx, crate::keys::hint("cmd-,", "ctrl-,"));
    turn.says(json!({"type":"desktop.question","request":6,"questions":[
        {"text":"Which table should stay?","free":true,"options":[
            {"label":"The long one","detail":"It has every harbour"},{"label":"The short one"}]},
        {"text":"Which checks?","many":true,"options":[{"label":"Tides"},{"label":"Boats"}]}]}));
    until(handle, cx, "the questions", |app| {
        app.project().chat().agent.questions().is_some()
    })
    .await;
    still_searching(handle, cx);
    assert_eq!(turn.answer(6), None);
    list_key(handle, cx, "escape");
    draw(handle, cx);
    let run = handle
        .update(cx, |app, w, cx| {
            assert!(app.editor.focused(w, cx), "the question took the keyboard");
            // As after a launch that found this turn.
            app.capture();
            let run = app.project().chat().agent.questions().unwrap().0;
            app.arrivals = Some(crate::meanwhile::Arrivals::of(run));
            app.show_arrivals(false, w, cx);
            assert!(app.arrivals.is_none(), "nothing was said about the turn");
            assert!(!app.covered(), "a page hid the questions");
            app.notice.settle();
            run
        })
        .unwrap();
    let refusal = |cx: &mut AsyncApp, at| {
        drawn(handle, cx, &id("no-answer", run, at))
            .unwrap()
            .center()
            .x
    };
    let left = refusal(cx, 0);
    press(handle, cx, id("no-answer", run, 0));
    assert_eq!(turn.answer(6), None, "refused before anybody read it");
    confirming(handle, cx, "choices".into(), &[500, 540, 580, 620, 660]).await;
    ready(handle, cx).await;
    press_again(handle, cx, id("no-answer", run, 0));
    assert_eq!(turn.answer(6), None, "a double click refused to answer");
    // A number chooses only while the choices have the keyboard.
    crate::runner::list_key(handle, cx, "2");
    let chosen = |cx: &AsyncApp, at: usize| {
        handle
            .read_with(cx, |app, _| {
                let (_, asked) = app.project().chat().agent.questions().unwrap();
                asked.now().options[at].chosen
            })
            .unwrap()
    };
    assert!(!chosen(cx, 1), "a number in the draft chose something");
    handle
        .update(cx, |app, w, cx| w.focus(&app.card.choices, cx))
        .unwrap();
    crate::runner::list_key(handle, cx, "2");
    assert!(chosen(cx, 1) && !chosen(cx, 0));
    let pause = Duration::from_millis(150);
    let away = |cx: &mut AsyncApp| {
        FRONT.set(false);
        draw(handle, cx);
        FRONT.set(true);
        handle
            .update(cx, |app, w, cx| app.switched_window(w, cx))
            .unwrap();
    };
    // An option keeps the keyboard while another window is in front.
    for key in ["enter", "space"] {
        ready(handle, cx).await;
        handle
            .update(cx, |app, w, cx| {
                w.focus(&app.card.choices, cx);
                w.focus_next(cx);
            })
            .unwrap();
        away(cx);
        cx.background_executor().timer(pause).await;
        hold(handle, cx, key, 0);
        assert_eq!(turn.answer(6), None, "{key} on an option answered");
        eprintln!("An option right after coming back: {}", chosen(cx, 0));
        if !chosen(cx, 1) {
            crate::runner::list_key(handle, cx, "2");
        }
        assert!(chosen(cx, 1) && !chosen(cx, 0));
    }
    handle
        .update(cx, |app, w, cx| {
            let field = gpui::Focusable::focus_handle(&app.answer.view, cx);
            w.focus(&field, cx);
            app.answer.raw.borrow_mut().insert("the blue one");
        })
        .unwrap();
    press(handle, cx, id("next-question", run, 0));
    // Back can disappear, but a second press there must never refuse.
    assert_eq!(refusal(cx, 1), left);
    let back = drawn(handle, cx, &id("last-question", run, 1))
        .unwrap()
        .center();
    // Refusing the last page after a change of page does nothing.
    act(
        handle,
        cx,
        Command::Turns(turns::Command::AnswerQuestions(run, 6, 0, false)),
    );
    assert_eq!(turn.answer(6), None);
    // What was written comes back with its question.
    press(handle, cx, id("last-question", run, 1));
    assert!(
        !drawn(handle, cx, &id("no-answer", run, 0))
            .unwrap()
            .contains(&back)
    );
    handle
        .read_with(cx, |app, _| assert_eq!(app.answer.text(), "the blue one"))
        .unwrap();
    press(handle, cx, id("next-question", run, 0));
    crate::runner::list_key(handle, cx, "1");
    press(handle, cx, id("send-answers", run, 1));
    assert_eq!(turn.answer(6), None, "sent before anybody read it");
    // That press left the keyboard on the button.
    for key in ["enter", "space"] {
        ready(handle, cx).await;
        away(cx);
        cx.background_executor().timer(pause).await;
        hold(handle, cx, key, 0);
        assert_eq!(turn.answer(6), None, "{key} right after coming back sent");
    }
    ready(handle, cx).await;
    cx.background_executor().timer(pause).await;
    hold(handle, cx, "enter", 0);
    assert_eq!(
        turn.answer(6),
        Some(
            json!({"request":6,"answers":[{"options":[1],"text":"the blue one"},{"options":[0]}]})
        )
    );
    handle
        .update(cx, |app, w, cx| {
            // Sent with a key, so the next one must not reach the draft.
            assert!(app.transcript.focused(w, cx));
            let draft = app.editor.text();
            assert!(draft.starts_with("a later thought"), "{draft}");
            app.editor.set("", (3, "Agent prompt"), 0, "", cx);
            app.capture();
        })
        .unwrap();
}

// A question can go away or be replaced in the middle of a sentence.
async fn keyboard(handle: WindowHandle<Axio>, cx: &mut AsyncApp, turn: &mut Turn) {
    let ask = |number| {
        json!({"type":"desktop.question","request":number,"questions":[
        {"text":"Which?","free":true,"options":[{"label":"High"},{"label":"Low"}]},
        {"text":"Why?","free":true} ]})
    };
    let shown = |number| {
        move |app: &Axio| {
            app.project()
                .chat()
                .agent
                .questions()
                .is_some_and(|(_, it)| it.request == number)
        }
    };
    let sidebar = handle
        .update(cx, |app, _, _| std::mem::take(&mut app.layout.sidebar))
        .unwrap();
    act(
        handle,
        cx,
        Command::Files(crate::files::Command::Open("wave.txt".into())),
    );
    turn.says(ask(7));
    until(handle, cx, "a field to write in", shown(7)).await;
    let before = handle
        .update(cx, |app, w, cx| {
            assert!(app.project().editing());
            w.focus(&gpui::Focusable::focus_handle(&app.answer.view, cx), cx);
            app.answer.raw.borrow_mut().insert("an unfinished answer");
            (app.editor.text(), app.document.text())
        })
        .unwrap();
    list_key(handle, cx, "enter");
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.project().chat().agent.questions().unwrap().1.at, 0);
        })
        .unwrap();
    turn.says(json!({"type":"request.withdrawn","request":7}));
    turn.says(ask(8));
    until(handle, cx, "the replacement question", shown(8)).await;
    list_key(handle, cx, "1");
    handle
        .update(cx, |app, w, cx| {
            assert!(app.transcript.focused(w, cx));
            assert!(app.answer.text().is_empty());
            assert!(app.notice.text.contains("not sent"));
            assert!(
                !app.project()
                    .chat()
                    .agent
                    .questions()
                    .unwrap()
                    .1
                    .now()
                    .options[0]
                    .chosen
            );
            w.focus(&app.card.choices, cx);
        })
        .unwrap();
    turn.says(json!({"type":"request.withdrawn","request":8}));
    until(handle, cx, "the withdrawal", |app| {
        app.project().chat().agent.questions().is_none()
    })
    .await;
    list_key(handle, cx, "x");
    handle
        .update(cx, |app, w, cx| {
            assert!(app.transcript.focused(w, cx));
            assert_eq!((app.editor.text(), app.document.text()), before);
            app.layout.sidebar = sidebar;
            app.project_mut().dock = None;
            app.notice.settle();
            app.focus_editor(w, cx);
        })
        .unwrap();
    assert!(turn.answer(7).is_none() && turn.answer(8).is_none());
}

// A failed send explains itself. The next draw must not report a lost draft too.
async fn stopping(handle: WindowHandle<Axio>, cx: &mut AsyncApp, turn: &mut Turn) {
    turn.says(json!({"type":"desktop.question","request":9,"questions":[
        {"text":"Which harbour?","free":true}]}));
    until(handle, cx, "the final question", |app| {
        app.project().chat().agent.questions().is_some()
    })
    .await;
    ready(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            let (run, request, page) = app.answer_for.unwrap();
            w.focus(&gpui::Focusable::focus_handle(&app.answer.view, cx), cx);
            app.answer.raw.borrow_mut().insert("the north harbour");
            std::fs::write(turn.dir.join("stop"), "").unwrap();
            app.answer_questions((run, request, page), true, w, cx);
        })
        .unwrap();
    draw(handle, cx);
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(
                app.notice.problem.as_deref(),
                Some("This turn has to stop. Nothing was sent.")
            );
            assert!(!app.notice.text.contains("not sent"));
            assert!(app.answer_for.is_none() && app.answer.text().is_empty());
            assert!(app.transcript.focused(w, cx));
            app.notice.problem = None;
        })
        .unwrap();
    assert!(turn.answer(9).is_none());

    // The turn's process is gone and left no result.
    turn.says(json!({"type":"agent.starting","name":"Harbour"}));
    turn.engine.unlock().unwrap();
    until(handle, cx, "the end", |app| {
        !app.project().chat().agent.running()
    })
    .await;
    handle
        .read_with(cx, |app, _| {
            let shown = &app.transcript.raw.borrow().text;
            let outlives = shown.contains("A command of this agent may still be running.");
            assert_eq!(outlives, cfg!(unix), "{shown}");
        })
        .unwrap();
    // The app has removed the folder by now. `run` still has to find one, with
    // a lock that is held: Windows refuses to unlock a file twice.
    std::fs::create_dir_all(&turn.dir).unwrap();
    turn.engine = crate::disk::create(&turn.dir.join("held")).unwrap();
    turn.engine.lock().unwrap();
    eprintln!("What may still run passed.");
}
