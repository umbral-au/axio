// Where the keyboard is once a question of an agent is answered or gone. The
// turn is made up, see `stand_in`.
use super::agents::link;
use super::interaction::{answer_at, choose, draw, hold, press_approve, wait_for_answer};
use super::{AsyncApp, Axio, Command, WindowHandle, list_key};
use crate::runner::stand_in::{Turn, act, ready, room, until};
use crate::runner::{drawn, prepare_viewport, press};
use crate::turns;
use gpui::{AnyWindowHandle, ElementId, MouseButton, Pixels, PlatformInput, Point, px};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

pub(super) fn command(number: u64) -> Value {
    json!({"type":"desktop.review","request":number,"tool":"agent","kind":"run",
        "title":"Run a command","action":"make low","outside":false,"repeat":false,"note":true})
}

pub(super) fn question(number: u64) -> Value {
    json!({"type":"desktop.question","request":number,"questions":[
        {"text":"Which?","options":[{"label":"High"},{"label":"Low"}]}]})
}

pub(super) fn withdrawn(number: u64) -> Value {
    json!({"type":"request.withdrawn","request":number})
}

pub(super) fn asked(number: Option<u64>) -> impl Fn(&Axio) -> bool {
    move |app| app.project().chat().agent.asks().map(|(_, it)| it) == number
}

// Selects the link in the reply, as Shift+Tab does.
fn select(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, w, cx| {
            w.focus(&gpui::Focusable::focus_handle(&app.transcript.view, cx), cx);
            app.transcript.enter(false);
            #[cfg(axio_appkit)]
            assert!(app.transcript.step(false));
        })
        .unwrap();
    draw(handle, cx);
}

pub(super) fn named(name: &str, run: u64, number: u64) -> ElementId {
    ElementId::Name(format!("{name}-{run}-{number}").into())
}

fn place(handle: WindowHandle<Axio>, cx: &mut AsyncApp, id: &ElementId) -> Point<Pixels> {
    drawn(handle, cx, id).unwrap().center()
}

// Nothing is drawn after this, so more can come before the next frame does.
fn sends(handle: WindowHandle<Axio>, cx: &mut AsyncApp, event: PlatformInput) {
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| w.dispatch_event(event, cx))
        .unwrap();
}

fn mouse(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    button: MouseButton,
    position: Point<Pixels>,
    down: bool,
) {
    let event = if down {
        PlatformInput::MouseDown(gpui::MouseDownEvent {
            button,
            position,
            click_count: 1,
            ..Default::default()
        })
    } else {
        PlatformInput::MouseUp(gpui::MouseUpEvent {
            button,
            position,
            click_count: 1,
            ..Default::default()
        })
    };
    sends(handle, cx, event);
}

pub(super) fn by_reader(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    on: impl Into<ElementId>,
    at: Point<Pixels>,
) {
    let on = on.into();
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| crate::question::reader_click(&on, at, w, cx))
        .unwrap();
}

pub(super) fn enter(handle: WindowHandle<Axio>, cx: &mut AsyncApp, down: bool) {
    let keystroke = gpui::Keystroke::parse("enter").unwrap();
    let event = if down {
        PlatformInput::KeyDown(gpui::KeyDownEvent {
            keystroke,
            is_held: false,
            prefer_character_input: false,
        })
    } else {
        PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke })
    };
    sends(handle, cx, event);
}

// Walks into the row of buttons with Tab, and to the one `after` the first. A
// terminal on the way from elsewhere would keep the Tab.
pub(super) fn walk(handle: WindowHandle<Axio>, cx: &mut AsyncApp, after: usize) {
    handle
        .update(cx, |app, w, cx| {
            w.focus(&gpui::Focusable::focus_handle(&app.transcript.view, cx), cx)
        })
        .unwrap();
    for _ in 0..20 {
        list_key(handle, cx, "tab");
        let there = handle.update(cx, |app, w, cx| app.card.buttons.contains_focused(w, cx));
        if there.unwrap() {
            for _ in 0..after {
                list_key(handle, cx, "tab");
            }
            return;
        }
    }
    panic!("Tab did not reach the buttons");
}

/// What nobody meant to change: the draft and, if they are open, the file and
/// the terminal.
#[derive(Debug, PartialEq)]
pub(super) struct Kept {
    pub(super) draft: String,
    pub(super) file: Option<String>,
    pub(super) shell: Option<String>,
}

impl Kept {
    pub(super) fn now(app: &Axio) -> Self {
        let shell = app.work().shell();
        Self {
            draft: app.editor.text(),
            file: app.project().editing().then(|| app.document.text()),
            shell: shell.map(|shell| shell.parser.screen().contents()),
        }
    }

    // Return does nothing where the keyboard went.
    async fn harmless(&self, handle: WindowHandle<Axio>, cx: &mut AsyncApp, after: &str) {
        for pressed in [false, true] {
            if pressed {
                list_key(handle, cx, "enter");
                // A link opens with the next turn of the event loop.
                let turn = Duration::from_millis(30);
                cx.background_executor().timer(turn).await;
                draw(handle, cx);
            }
            handle
                .update(cx, |app, w, cx| {
                    let place = [
                        ("draft", app.editor.focused(w, cx)),
                        ("file", app.document.focused(w, cx)),
                        ("terminal", app.terminal_focus.is_focused(w)),
                        ("conversation", app.transcript.focused(w, cx)),
                        ("window", app.focus.is_focused(w)),
                    ];
                    let place = place.iter().find(|(_, here)| *here).map(|(name, _)| *name);
                    let hidden = app.project().dock.is_some() && app.compact(w);
                    let safe = if hidden { "window" } else { "conversation" };
                    assert_eq!(place, Some(safe), "{after}, {pressed}");
                    assert!(!app.confirming, "{after}");
                })
                .unwrap();
            self.stays(handle, cx, after, pressed).await;
        }
    }

    // The shell writes its line again whenever the terminal gets another height,
    // and the line is gone for a moment. Only that is waited for, and after Return
    // also what a command would say late.
    async fn stays(
        &self,
        handle: WindowHandle<Axio>,
        cx: &mut AsyncApp,
        after: &str,
        pressed: bool,
    ) {
        let mut now = handle.read_with(cx, |app, _| Self::now(app)).unwrap();
        assert_eq!(now.draft, self.draft, "{after}");
        assert_eq!(now.file, self.file, "{after}");
        if now.shell != self.shell || pressed && now.shell.is_some() {
            now = settled(handle, cx).await;
        }
        assert_eq!(&now, self, "{after}");
    }

    // Whoever clicks goes on writing.
    async fn writes_on(&self, handle: WindowHandle<Axio>, cx: &mut AsyncApp, after: &str) {
        handle
            .update(cx, |app, w, cx| {
                assert!(!app.document.focused(w, cx), "{after}: in the file");
                assert!(app.editor.focused(w, cx), "{after}");
            })
            .unwrap();
        self.stays(handle, cx, after, false).await;
    }
}

// The buttons go with their request. The next Return must not send a draft,
// change a file, follow a link selected before or answer the request that came
// instead. That takes a while, so two starts share the steps.
pub async fn run(
    handle: WindowHandle<Axio>,
    option: &str,
    target: gpui::Size<Pixels>,
    cx: &mut AsyncApp,
) {
    let start = Instant::now();
    room(handle, target, cx).await;
    let mut turn = Turn::new(handle, "review", cx);
    turn.says(json!({"type":"item.completed","id":1,"stop":null,
        "item":{"type":"message","text":"See [the tide](wave.txt)."}}));
    until(handle, cx, "the reply", |app| {
        let last = app.project().chat().agent.history.last();
        last.is_some_and(|answer| answer.text.contains("the tide"))
    })
    .await;
    select(handle, cx);
    list_key(handle, cx, "enter");
    until(handle, cx, "the file of the link", |app| {
        app.project().editing()
    })
    .await;
    handle
        .update(cx, |app, w, cx| {
            app.project_mut().dock = None;
            app.focus_editor(w, cx);
            app.editor.raw.borrow_mut().insert("not to be sent");
            app.capture();
        })
        .unwrap();
    // The requests of a turn are numbered from one, without a gap.
    let mut number = 1;
    let first = option == "--test-keyboard";
    if first {
        number = answers(handle, cx, &mut turn, number).await;
    }
    // The file beside the chat would be the next place for the keyboard.
    let sidebar = handle
        .update(cx, |app, _, _| std::mem::take(&mut app.layout.sidebar))
        .unwrap();
    act(
        handle,
        cx,
        Command::Files(crate::files::Command::Open("wave.txt".into())),
    );
    if first {
        number = answers(handle, cx, &mut turn, number).await;
        lists(handle, cx, &mut turn, number).await;
    } else {
        number = presses(handle, cx, &mut turn, number).await;
        number = quick(handle, cx, &mut turn, number).await;
        number = used(handle, cx, &mut turn, number).await;
        number = at_once(handle, cx, &mut turn, number).await;
        number = asked_again(handle, cx, &mut turn, number).await;
        number = narrow(handle, target, cx, &mut turn, number).await;
        for clicks in [true, false] {
            number = narrows(handle, target, cx, &mut turn, number, clicks).await;
        }
        shell(handle, cx, &mut turn, number).await;
    }
    turn.leave(handle, cx);
    handle
        .update(cx, |app, w, cx| {
            app.layout.sidebar = sidebar;
            app.project_mut().dock = None;
            app.editor.set("", (3, "Agent prompt"), 0, "", cx);
            app.capture();
            app.focus_editor(w, cx);
        })
        .unwrap();
    draw(handle, cx);
    eprintln!("{} s in all.", start.elapsed().as_secs());
    eprintln!("Keyboard after questions passed.");
}

async fn answers(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    turn: &mut Turn,
    mut number: u64,
) -> u64 {
    let kept = handle.read_with(cx, |app, _| Kept::now(app)).unwrap();
    // Taken back, or another one in its place, for both kinds of card.
    for next in [None, Some(false), Some(true)] {
        for asks in [false, true] {
            let says = |asks: bool, number| {
                if asks {
                    question(number)
                } else {
                    command(number)
                }
            };
            select(handle, cx);
            turn.says(says(asks, number));
            until(handle, cx, "the card", asked(Some(number))).await;
            walk(handle, cx, 0);
            turn.says(withdrawn(number));
            let then = next.map(|asks| {
                number += 1;
                turn.says(says(asks, number));
                number
            });
            until(handle, cx, "the change of cards", asked(then)).await;
            kept.harmless(handle, cx, "a card went away").await;
            if let Some(then) = then {
                // Reading takes a while, so where the kind of card stays the same
                // only once, for a command that takes the place of another.
                let commands = !asks && next == Some(false);
                if next != Some(asks) || commands && kept.file.is_none() {
                    ready(handle, cx).await;
                    kept.harmless(handle, cx, "another card could be answered")
                        .await;
                }
                assert_eq!(turn.answer(then), None);
                turn.says(withdrawn(then));
                until(handle, cx, "no card", asked(None)).await;
            }
            number += 1;
        }
    }
    // One's own answer. Decline is the third button and Allow the fourth.
    for (tabs, allow) in [(Some(2), false), (Some(3), true), (None, true)] {
        select(handle, cx);
        turn.says(command(number));
        until(handle, cx, "the command", asked(Some(number))).await;
        ready(handle, cx).await;
        if let Some(tabs) = tabs {
            walk(handle, cx, tabs);
            hold(handle, cx, "enter", 0);
        } else {
            press_approve(handle, cx, true, 1);
            press_approve(handle, cx, false, 1);
        }
        until(handle, cx, "the answer", asked(None)).await;
        assert_eq!(
            turn.answer(number),
            Some(json!({"request":number,"allow":allow}))
        );
        if tabs.is_some() {
            kept.harmless(handle, cx, "answered with a key").await;
        } else {
            kept.writes_on(handle, cx, "answered with a click").await;
        }
        number += 1;
    }
    // The same for a question. Don’t answer is the second button, and with one
    // page Send answers is the third.
    for (name, tabs, reply) in [
        ("no-answer", 1, json!({"allow":false})),
        ("send-answers", 2, json!({"answers":[{"options":[1]}]})),
    ] {
        for key in [true, false] {
            select(handle, cx);
            turn.says(question(number));
            until(handle, cx, "the question", asked(Some(number))).await;
            let run = handle
                .update(cx, |app, w, cx| {
                    w.focus(&app.card.choices, cx);
                    app.project().chat().agent.questions().unwrap().0
                })
                .unwrap();
            ready(handle, cx).await;
            list_key(handle, cx, "2");
            if key {
                walk(handle, cx, tabs);
                hold(handle, cx, "enter", 0);
            } else {
                let id = format!("{name}-{run}-{number}-0");
                press(handle, cx, gpui::ElementId::Name(id.into()));
            }
            until(handle, cx, "the reply to the question", asked(None)).await;
            let mut reply = reply.clone();
            reply["request"] = number.into();
            assert_eq!(turn.answer(number), Some(reply), "{name}");
            if key {
                kept.harmless(handle, cx, name).await;
            } else {
                kept.writes_on(handle, cx, name).await;
            }
            number += 1;
        }
    }
    number
}

// A list or a page in front of the card keeps the keyboard. Closing it gives
// it back to a button, which can be gone by then or belong to another request.
async fn lists(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    turn: &mut Turn,
    mut number: u64,
) -> u64 {
    let kept = handle.read_with(cx, |app, _| Kept::now(app)).unwrap();
    for (page, choices, replaced) in [
        (false, false, false),
        (false, false, true),
        (false, true, false),
        (true, false, false),
        (true, false, true),
    ] {
        let front = if page {
            "the activity page"
        } else {
            "the commands"
        };
        let from = if choices { "a choice" } else { "a button" };
        let change = if replaced { "replaced" } else { "gone" };
        let case = format!("{front} from {from}, its request {change}");
        select(handle, cx);
        turn.says(if choices {
            question(number)
        } else {
            command(number)
        });
        until(handle, cx, "the card", asked(Some(number))).await;
        if choices {
            handle
                .update(cx, |app, w, cx| w.focus(&app.card.choices, cx))
                .unwrap();
            draw(handle, cx);
        } else {
            walk(handle, cx, 2);
        }
        act(
            handle,
            cx,
            if page {
                Command::Activity(crate::activity::Command::List)
            } else {
                Command::Commands
            },
        );
        turn.says(withdrawn(number));
        let then = replaced.then(|| {
            number += 1;
            turn.says(command(number));
            number
        });
        until(handle, cx, "the change behind the list", asked(then)).await;
        handle
            .update(cx, |app, w, cx| {
                let list = match &app.page {
                    Some(page) => page.list.focus.contains_focused(w, cx),
                    None => app.field.focused(w, cx),
                };
                assert!(app.covered() && list, "{case}: lost the keyboard");
            })
            .unwrap();
        list_key(handle, cx, "escape");
        draw(handle, cx);
        assert!(!handle.read_with(cx, |app, _| app.covered()).unwrap());
        kept.harmless(handle, cx, &case).await;
        if let Some(then) = then {
            ready(handle, cx).await;
            kept.harmless(handle, cx, &format!("{case}, once that is ready"))
                .await;
            assert_eq!(turn.answer(then), None);
            turn.says(withdrawn(then));
            until(handle, cx, "no card", asked(None)).await;
        }
        number += 1;
    }
    number
}

// A press that comes to nothing, and buttons that take the place of others.
async fn presses(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    turn: &mut Turn,
    mut number: u64,
) -> u64 {
    let kept = handle.read_with(cx, |app, _| Kept::now(app)).unwrap();
    select(handle, cx);
    turn.says(command(number));
    until(handle, cx, "the command", asked(Some(number))).await;
    ready(handle, cx).await;
    press_approve(handle, cx, true, 1);
    turn.says(withdrawn(number));
    until(handle, cx, "no command", asked(None)).await;
    press_approve(handle, cx, false, 1);
    kept.harmless(handle, cx, "gone under the pointer").await;
    assert_eq!(turn.answer(number), None);
    number += 1;
    // Too long to allow at once, so the first button only opens it.
    let mut long = command(number);
    long["action"] = "make low\n".repeat(30).trim_end().into();
    turn.says(long);
    until(handle, cx, "the long command", asked(Some(number))).await;
    let open = |app: &Axio| {
        let review = app.project().chat().agent.pending_review();
        review.is_some_and(|(_, review)| review.open)
    };
    walk(handle, cx, 3);
    hold(handle, cx, "enter", 0);
    until(handle, cx, "the whole command", open).await;
    kept.harmless(handle, cx, "opened with a key").await;
    press(handle, cx, "back-chat");
    until(handle, cx, "the chat", |app| !open(app)).await;
    kept.harmless(handle, cx, "back with a click").await;
    press(handle, cx, "review-action");
    until(handle, cx, "the whole command", open).await;
    kept.harmless(handle, cx, "opened with a click").await;
    assert_eq!(turn.answer(number), None);
    turn.says(withdrawn(number));
    until(handle, cx, "no long command", asked(None)).await;
    number + 1
}

// Both halves of a click can come before the next frame, as they do from a
// screen reader. What the button opens then has the keyboard before anything
// was drawn with the keyboard on the button.
async fn quick(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    turn: &mut Turn,
    mut number: u64,
) -> u64 {
    let kept = handle.read_with(cx, |app, _| Kept::now(app)).unwrap();
    let run = handle.read_with(cx, |app, _| app.project().chat().agent.target());
    let run = run.unwrap().unwrap();
    for question in [false, true] {
        select(handle, cx);
        let mut asks = command(number);
        if question {
            asks["action"] = "make low\n".repeat(30).trim_end().into();
        }
        turn.says(asks);
        until(handle, cx, "the command", asked(Some(number))).await;
        let name = if question {
            press(handle, cx, "review-action");
            select(handle, cx);
            "approve-open"
        } else {
            "decline-note"
        };
        ready(handle, cx).await;
        let at = place(handle, cx, &named(name, run, number));
        for down in [true, false] {
            mouse(handle, cx, MouseButton::Left, at, down);
        }
        let opened = handle.update(cx, |app, w, _| {
            (app.picker.is_some(), w.has_active_prompt())
        });
        assert_eq!(opened.unwrap(), (!question, question));
        turn.says(withdrawn(number));
        until(handle, cx, "no command", asked(None)).await;
        list_key(handle, cx, "escape");
        wait_for_answer(handle, cx).await;
        draw(handle, cx);
        kept.harmless(handle, cx, "behind what a quick click opened")
            .await;
        assert_eq!(turn.answer(number), None);
        number += 1;
    }
    number
}

// Only a whole click on the button that answers leaves the message box with
// the keyboard, not whatever the mouse does meanwhile.
async fn used(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    turn: &mut Turn,
    mut number: u64,
) -> u64 {
    let kept = handle.read_with(cx, |app, _| Kept::now(app)).unwrap();
    let run = handle.read_with(cx, |app, _| app.project().chat().agent.target());
    let run = run.unwrap().unwrap();
    for how in ["pulled away", "right click", "key down", "screen reader"] {
        select(handle, cx);
        turn.says(command(number));
        until(handle, cx, "the command", asked(Some(number))).await;
        let at = place(handle, cx, &named("decline", run, number));
        match how {
            "pulled away" => {
                // Decline has only just come, and it must take the keyboard along.
                crate::runner::look();
                mouse(handle, cx, MouseButton::Left, at, true);
                let away = gpui::point(at.x, at.y - px(150.));
                mouse(handle, cx, MouseButton::Left, away, false);
                turn.says(withdrawn(number));
            }
            "right click" => {
                walk(handle, cx, 2);
                enter(handle, cx, true);
                crate::runner::look();
                for down in [true, false] {
                    mouse(handle, cx, MouseButton::Right, at, down);
                }
                enter(handle, cx, false);
            }
            "screen reader" => by_reader(handle, cx, named("decline", run, number), at),
            _ => {
                handle
                    .update(cx, |app, w, cx| w.focus(&app.focus, cx))
                    .unwrap();
                draw(handle, cx);
                enter(handle, cx, true);
                crate::runner::look();
                for down in [true, false] {
                    mouse(handle, cx, MouseButton::Left, at, down);
                }
            }
        }
        until(handle, cx, "no command", asked(None)).await;
        let no = json!({"request":number,"allow":false});
        assert_eq!(turn.answer(number), (how != "pulled away").then_some(no));
        kept.harmless(handle, cx, how).await;
        enter(handle, cx, false);
        number += 1;
    }
    // A press on Stop that ends beside it, while another command comes. It
    // leaves the keyboard where it is, on Decline.
    select(handle, cx);
    turn.says(command(number));
    until(handle, cx, "the command", asked(Some(number))).await;
    walk(handle, cx, 2);
    let at = place(handle, cx, &"stop".into());
    mouse(handle, cx, MouseButton::Left, at, true);
    let away = gpui::point(at.x, at.y - px(150.));
    mouse(handle, cx, MouseButton::Left, away, false);
    turn.says(withdrawn(number));
    number += 1;
    turn.says(command(number));
    until(handle, cx, "the next command", asked(Some(number))).await;
    list_key(handle, cx, "a");
    kept.harmless(handle, cx, "pulled away from Stop").await;
    assert_eq!(turn.answer(number), None);
    turn.says(withdrawn(number));
    until(handle, cx, "no command", asked(None)).await;
    number + 1
}

// Return can come before the frame after a click. That frame is drawn right
// before the key goes on, and the message box has the keyboard only since then.
async fn at_once(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    turn: &mut Turn,
    mut number: u64,
) -> u64 {
    let kept = handle.read_with(cx, |app, _| Kept::now(app)).unwrap();
    let run = handle.read_with(cx, |app, _| app.project().chat().agent.target());
    let run = run.unwrap().unwrap();
    for asks in [false, true] {
        handle
            .update(cx, |app, w, cx| app.focus_editor(w, cx))
            .unwrap();
        turn.says(if asks {
            question(number)
        } else {
            command(number)
        });
        until(handle, cx, "the card", asked(Some(number))).await;
        ready(handle, cx).await;
        let id = if asks {
            ElementId::Name(format!("no-answer-{run}-{number}-0").into())
        } else {
            named("decline", run, number)
        };
        let at = place(handle, cx, &id);
        // By now the message box has had the keyboard for long enough.
        handle
            .update(cx, |app, w, cx| assert!(app.editor.focused(w, cx)))
            .unwrap();
        let long = crate::question::READ + Duration::from_millis(100);
        cx.background_executor().timer(long).await;
        for down in [true, false] {
            mouse(handle, cx, MouseButton::Left, at, down);
        }
        for down in [true, false] {
            enter(handle, cx, down);
        }
        let after = format!("Return right after a click, a question: {asks}");
        kept.writes_on(handle, cx, &after).await;
        until(handle, cx, "no card", asked(None)).await;
        let no = json!({"request":number,"allow":false});
        assert_eq!(turn.answer(number), Some(no));
        number += 1;
    }
    number
}

// Only a click that answers the request goes on in the message box. One that
// takes back what another button asked does not, whatever became of the request
// meanwhile.
async fn asked_again(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    turn: &mut Turn,
    mut number: u64,
) -> u64 {
    let kept = handle.read_with(cx, |app, _| Kept::now(app)).unwrap();
    let run = handle.read_with(cx, |app, _| app.project().chat().agent.target());
    let run = run.unwrap().unwrap();
    // Stop asks from the conversation, where it is a link while the agent waits
    // for its own work, and when it is said. That leaves the keyboard on Decline.
    let waits = |titles: Value| json!({"type":"agent.waiting","for":titles});
    turn.says(waits(json!([{"title":"make tide"}])));
    // The conversation shows it with the next frame, and on macOS and Windows a
    // hidden window gets none by itself.
    let works_on = |app: &Axio| {
        let last = app.project().chat().agent.history.last();
        let other = last.and_then(|answer| answer.other.as_ref());
        other.is_some_and(|other| !other.waits.is_empty())
    };
    let offers = |cx: &AsyncApp| {
        let shown = |app: &Axio| app.transcript.raw.borrow().text.contains("make tide");
        handle.read_with(cx, |app, _| shown(app)).unwrap()
    };
    until(handle, cx, "the agent’s own work", works_on).await;
    assert!(offers(cx), "the link for Stop did not come");
    for said in [false, true] {
        select(handle, cx);
        turn.says(command(number));
        until(handle, cx, "the command", asked(Some(number))).await;
        if said {
            walk(handle, cx, 2);
            act(handle, cx, Command::Turns(turns::Command::Stop));
        } else {
            let at = link(handle, cx, "Stop");
            for down in [true, false] {
                mouse(handle, cx, MouseButton::Left, at, down);
            }
        }
        // A link is followed a moment later.
        until(handle, cx, "the question before a stop", |app| {
            app.confirming
        })
        .await;
        turn.says(withdrawn(number));
        number += 1;
        turn.says(command(number));
        until(handle, cx, "the next command", asked(Some(number))).await;
        draw(handle, cx);
        choose(handle, cx, "Cancel");
        wait_for_answer(handle, cx).await;
        draw(handle, cx);
        cx.background_executor().timer(crate::question::READ).await;
        let after = format!("a stop that was taken back, said: {said}");
        kept.harmless(handle, cx, &after).await;
        assert_eq!(turn.answer(number), None);
        turn.says(withdrawn(number));
        until(handle, cx, "no command", asked(None)).await;
        number += 1;
    }
    turn.says(waits(json!([])));
    until(handle, cx, "its work to end", |app| !works_on(app)).await;
    assert!(!offers(cx), "the link for Stop did not go");

    for reader in [false, true] {
        let mut long = command(number);
        long["action"] = "make low\n".repeat(30).trim_end().into();
        turn.says(long);
        until(handle, cx, "the long command", asked(Some(number))).await;
        press(handle, cx, "review-action");
        ready(handle, cx).await;
        press(handle, cx, named("approve-open", run, number));
        if reader {
            let at = answer_at(handle, cx, "Run once");
            cx.background_executor().timer(crate::question::READ).await;
            by_reader(handle, cx, ("decision-button", 1_usize), at);
        } else {
            choose(handle, cx, "Run once");
        }
        until(handle, cx, "the answer", asked(None)).await;
        wait_for_answer(handle, cx).await;
        draw(handle, cx);
        if reader {
            kept.harmless(handle, cx, "allowed with a screen reader")
                .await;
        } else {
            kept.writes_on(handle, cx, "allowed with a second click")
                .await;
        }
        let yes = json!({"request":number,"allow":true});
        assert_eq!(turn.answer(number), Some(yes));
        number += 1;
    }
    number
}

// A file that opens in a narrow window covers the chat, and with it the message
// box. A note that is sent then cannot leave the keyboard there.
async fn narrow(
    handle: WindowHandle<Axio>,
    target: gpui::Size<Pixels>,
    cx: &mut AsyncApp,
    turn: &mut Turn,
    number: u64,
) -> u64 {
    // No window gets narrower than this.
    let small = gpui::size(px(730.), target.height);
    prepare_viewport(handle.into(), small, cx).await;
    let open = crate::files::Command::Open("wave.txt".into());
    act(handle, cx, Command::Files(open));
    // Behind a list such as the note the chat never counts as on screen.
    let covers = |cx: &mut AsyncApp| {
        let chat = handle.update(cx, |app, w, _| app.picker.is_some() || app.has_chat(w));
        assert!(!chat.unwrap(), "the file does not cover the chat");
    };
    covers(cx);
    let kept = handle.read_with(cx, |app, _| Kept::now(app)).unwrap();
    select(handle, cx);
    turn.says(command(number));
    until(handle, cx, "the command", asked(Some(number))).await;
    write_note(handle, cx, number);
    handle
        .update(cx, |app, w, cx| {
            assert!(app.project().editing() && app.compact(w));
            app.choose(w, cx);
            assert!(app.confirming);
        })
        .unwrap();
    choose(handle, cx, "Decline and send");
    until(handle, cx, "the note", asked(None)).await;
    wait_for_answer(handle, cx).await;
    draw(handle, cx);
    covers(cx);
    kept.harmless(handle, cx, "a note from behind a file").await;
    prepare_viewport(handle.into(), target, cx).await;
    draw(handle, cx);
    number + 1
}

// With room for both at first, the file makes way for the note, which belongs
// to the chat. It comes back with the room, and without the keyboard. Whoever
// clicks on the answer goes on in the message box, as with every answer.
async fn narrows(
    handle: WindowHandle<Axio>,
    target: gpui::Size<Pixels>,
    cx: &mut AsyncApp,
    turn: &mut Turn,
    number: u64,
    clicks: bool,
) -> u64 {
    let beside = |app: &Axio, w: &gpui::Window| app.project().editing() && app.has_chat(w);
    let both = handle.update(cx, |app, w, _| beside(app, w)).unwrap();
    assert!(both, "the file is not beside the chat");
    let kept = handle.read_with(cx, |app, _| Kept::now(app)).unwrap();
    select(handle, cx);
    turn.says(command(number));
    until(handle, cx, "the command", asked(Some(number))).await;
    write_note(handle, cx, number);
    let small = gpui::size(px(730.), target.height);
    prepare_viewport(handle.into(), small, cx).await;
    let writes = |cx: &mut AsyncApp, when: &str| {
        handle
            .update(cx, |app, w, cx| {
                assert!(app.project().dock.is_none(), "the file stays, {when}");
                assert!(app.picker.is_some(), "{when}");
                assert_eq!(app.field.text(), "Wait for the ebb", "{when}");
                assert!(app.field.focused(w, cx), "{when}");
            })
            .unwrap();
        handle.read_with(cx, |app, _| Kept::now(app)).unwrap()
    };
    let away = writes(cx, "in a narrow window");
    for (n, answer) in ["Cancel", "Decline and send"].into_iter().enumerate() {
        handle
            .update(cx, |app, w, cx| {
                app.choose(w, cx);
                assert!(app.confirming);
            })
            .unwrap();
        if clicks {
            choose(handle, cx, answer);
        } else {
            draw(handle, cx);
            super::access::choose(handle, cx, n);
        }
        wait_for_answer(handle, cx).await;
        draw(handle, cx);
        if answer == "Cancel" {
            assert_eq!(writes(cx, "after Cancel"), away);
            let waits = handle.read_with(cx, |app, _| asked(Some(number))(app));
            assert!(waits.unwrap() && turn.answer(number).is_none());
        }
    }
    until(handle, cx, "the note", asked(None)).await;
    let sent = json!({"request":number,"allow":false,"note":"Wait for the ebb"});
    assert_eq!(turn.answer(number), Some(sent));
    let chat = handle.update(cx, |app, w, _| app.has_chat(w)).unwrap();
    assert!(chat, "the chat is not on screen after the note");
    let after = format!("a note after a file made way, a click: {clicks}");
    if clicks {
        away.writes_on(handle, cx, &after).await;
    } else {
        away.harmless(handle, cx, &after).await;
    }
    prepare_viewport(handle.into(), target, cx).await;
    draw(handle, cx);
    let both = handle.update(cx, |app, w, _| beside(app, w)).unwrap();
    assert!(both, "the file did not come back");
    list_key(handle, cx, "t");
    let after = format!("a letter once the file is back, a click: {clicks}");
    if clicks {
        let now = handle.read_with(cx, |app, _| Kept::now(app)).unwrap();
        assert!(now.file == kept.file && now.draft != kept.draft, "{after}");
        list_key(handle, cx, "backspace");
        kept.writes_on(handle, cx, &after).await;
    } else {
        kept.harmless(handle, cx, &after).await;
    }
    number + 1
}

fn write_note(handle: WindowHandle<Axio>, cx: &mut AsyncApp, number: u64) {
    let run = handle.read_with(cx, |app, _| app.project().chat().agent.target());
    let note = turns::Command::DeclineNote(run.unwrap().unwrap(), number);
    act(handle, cx, Command::Turns(note));
    handle
        .update(cx, |app, _, cx| {
            let field = (25, "Note for the agent");
            app.field.set("Wait for the ebb", field, 0, "", cx);
        })
        .unwrap();
}

// Waits until the shell writes nothing more, and gives what is there.
pub(super) async fn settled(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> Kept {
    let end = Instant::now() + Duration::from_secs(10);
    let (mut last, mut since) = (None, Instant::now());
    loop {
        draw(handle, cx);
        let now = handle.read_with(cx, |app, _| Kept::now(app)).unwrap();
        if last.as_ref() != Some(&now) {
            (last, since) = (Some(now), Instant::now());
        } else if since.elapsed() > Duration::from_millis(250) {
            return now;
        }
        assert!(Instant::now() < end, "the shell went on writing");
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
    }
}

// Return in the terminal runs what is typed there. A question that goes must
// not give it the keyboard, whether it was used last, is all that is open or
// fills the window. Only who is writing there stays.
async fn shell(handle: WindowHandle<Axio>, cx: &mut AsyncApp, turn: &mut Turn, mut number: u64) {
    let terminal = |cx: &mut AsyncApp| {
        handle
            .update(cx, |app, w, _| app.terminal_focus.is_focused(w))
            .unwrap()
    };
    handle
        .update(cx, |app, w, cx| app.show_terminal(w, cx))
        .unwrap();
    // What is typed before the shell reads it is on screen twice for a while,
    // and some shells say something long before that. So one command runs first.
    let types = |cx: &mut AsyncApp, keys: &[u8]| {
        handle
            .update(cx, |app, w, cx| app.send_keys(keys, w, cx))
            .unwrap()
    };
    types(cx, b"echo low-tide\r");
    until(handle, cx, "the shell", |app| {
        let shell = Kept::now(app).shell;
        shell.is_some_and(|text| text.lines().any(|line| line.trim() == "low-tide"))
    })
    .await;
    settled(handle, cx).await;
    types(cx, b"echo high-tide");
    let run = handle.read_with(cx, |app, _| app.project().chat().agent.target());
    let run = run.unwrap().unwrap();
    until(handle, cx, "the typed command", |app| {
        let shell = Kept::now(app).shell;
        shell.is_some_and(|text| text.contains("high-tide"))
    })
    .await;
    for file in [true, false] {
        if !file {
            handle
                .update(cx, |app, _, _| app.project_mut().dock = None)
                .unwrap();
        }
        let kept = settled(handle, cx).await;
        assert_eq!(kept.file.is_some(), file);
        for how in ["taken back", "behind a list", "a key", "a click"] {
            handle
                .update(cx, |app, w, cx| w.focus(&app.terminal_focus, cx))
                .unwrap();
            turn.says(command(number));
            until(handle, cx, "the command", asked(Some(number))).await;
            assert!(terminal(cx), "a question took the keyboard");
            if how == "a click" {
                let id = format!("decline-{run}-{number}");
                press(handle, cx, gpui::ElementId::Name(id.into()));
            } else {
                walk(handle, cx, 2);
            }
            match how {
                "a key" => hold(handle, cx, "enter", 0),
                "a click" => {}
                _ => {
                    if how == "behind a list" {
                        act(handle, cx, Command::Commands);
                    }
                    turn.says(withdrawn(number));
                }
            }
            until(handle, cx, "no command", asked(None)).await;
            if how == "behind a list" {
                list_key(handle, cx, "escape");
                draw(handle, cx);
            }
            let after = format!("{how} beside a terminal");
            if how == "a click" {
                kept.writes_on(handle, cx, &after).await;
            } else {
                kept.harmless(handle, cx, &after).await;
            }
            assert_eq!(settled(handle, cx).await, kept, "{after}");
            number += 1;
        }
    }
    let expand = Command::Terminal(crate::terminal::Command::Expand);
    let on_card = |cx: &mut AsyncApp| {
        handle
            .update(cx, |app, w, cx| {
                app.card.buttons.contains_focused(w, cx)
                    || app.card.choices.contains_focused(w, cx)
                    || app.answer.focused(w, cx)
            })
            .unwrap()
    };
    // Whoever makes the terminal large wants to write there. That takes the
    // keyboard from a button, before its request goes and not because of it.
    for goes_first in [false, true] {
        let kept = settled(handle, cx).await;
        turn.says(command(number));
        until(handle, cx, "the command", asked(Some(number))).await;
        walk(handle, cx, 2);
        assert!(on_card(cx));
        if goes_first {
            turn.says(withdrawn(number));
            until(handle, cx, "no command", asked(None)).await;
            assert!(!terminal(cx) && !on_card(cx));
        }
        act(handle, cx, expand.clone());
        assert!(terminal(cx) && !on_card(cx));
        if !goes_first {
            turn.says(withdrawn(number));
            until(handle, cx, "no command", asked(None)).await;
        }
        assert!(terminal(cx), "it left the terminal, {goes_first}");
        assert_eq!(settled(handle, cx).await.draft, kept.draft);
        act(handle, cx, expand.clone());
        number += 1;
    }
    act(handle, cx, expand.clone());
    turn.says(command(number));
    until(handle, cx, "the command", asked(Some(number))).await;
    assert!(!on_card(cx), "a card that nobody sees has the keyboard");
    turn.says(withdrawn(number));
    until(handle, cx, "no command", asked(None)).await;
    assert!(terminal(cx), "who writes in the terminal lost the keyboard");
    number += 1;
    // The list of commands offers this one also over a large terminal.
    turn.says(command(number));
    until(handle, cx, "the command", asked(Some(number))).await;
    let kept = settled(handle, cx).await;
    write_note(handle, cx, number);
    handle
        .update(cx, |app, w, cx| {
            app.choose(w, cx);
            assert!(app.confirming);
        })
        .unwrap();
    draw(handle, cx);
    super::access::answer(handle, cx, 1).await;
    until(handle, cx, "the note", asked(None)).await;
    assert_eq!(
        turn.answer(number),
        Some(json!({"request":number,"allow":false,"note":"Wait for the ebb"}))
    );
    assert!(!terminal(cx), "a sent note gave the terminal the keyboard");
    list_key(handle, cx, "enter");
    assert_eq!(settled(handle, cx).await, kept, "after a sent note");
    act(handle, cx, expand);
    let id = handle
        .read_with(cx, |app, _| app.work().terminals.current().unwrap())
        .unwrap();
    act(
        handle,
        cx,
        Command::Terminal(crate::terminal::Command::Close(id)),
    );
    if handle.read_with(cx, |app, _| app.confirming).unwrap() {
        super::access::answer(handle, cx, 1).await;
    }
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.work().terminals.list().count(), 0);
            app.work_mut().panel = false;
        })
        .unwrap();
}
