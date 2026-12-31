// These trials dispatch only to the disposable workspace.
use super::list_key;
pub use crate::runner::front::{FRONT, LOOKED};
use crate::runner::stand_in::mouse;
use crate::theme::TextSize;
use crate::{Axio, Command, changes, chats, decision, files, find, prompt, terminal};
use gpui::{
    AnyWindowHandle, AsyncApp, Bounds, Pixels, PlatformInput, ScrollDelta, ScrollEvent,
    WindowHandle, point, px,
};

/// What a question was answered with, once it was. Nothing is the button that
/// does nothing.
pub type Answer = std::pin::Pin<Box<dyn Future<Output = Option<usize>>>>;

pub fn question(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    keep: &'static str,
    title: &str,
    detail: &str,
    answers: Vec<(&'static str, usize)>,
) -> Answer {
    let ask = |app: &mut Axio, w: &mut gpui::Window, cx: &mut gpui::Context<Axio>| {
        app.focus_editor(w, cx);
        Box::pin(decision::ask_or(keep, title, detail, answers, w, cx)) as Answer
    };
    handle.update(cx, ask).unwrap()
}

pub fn answered(answer: &mut Answer) -> Option<Option<usize>> {
    use std::task::{Context, Poll, Waker};
    match answer
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(answer) => Some(answer),
        Poll::Pending => None,
    }
}

pub fn draw(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
}

pub fn decisions(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let detail = "Check this proposed local edit.\n".repeat(200);
    let alternatives: &[(&[&str], Option<usize>)] = &[
        (&["escape"], None),
        (&["enter"], None),
        (&["space"], None),
        (&["tab", "enter"], Some(1)),
        (&["shift-tab", "space"], Some(2)),
        (&["tab", "tab", "tab", "enter"], None),
        (&["tab", "shift-tab", "space"], None),
        (&["tab", "pagedown", "escape"], None),
    ];
    for &(keys, expected) in alternatives {
        let title = "Review proposed action?";
        let answers = vec![("Review", 1), ("Continue once", 2)];
        let mut answer = question(handle, cx, "Cancel", title, &detail, answers);
        draw(handle, cx);
        handle
            .update(cx, |app, w, cx| {
                assert!(
                    !app.may_close(w, cx),
                    "a close attempt bypassed a pending decision"
                );
                assert!(w.has_active_prompt());
                // A late load may try to focus the editor behind this decision.
                app.focus_editor(w, cx);
            })
            .unwrap();
        draw(handle, cx);
        handle
            .update(cx, |app, w, cx| {
                assert!(!app.editor.focused(w, cx), "prompt lost keyboard focus");
            })
            .unwrap();
        for &key in keys {
            list_key(handle, cx, key);
        }
        assert_eq!(answered(&mut answer), Some(expected), "keys {keys:?}");
        handle
            .update(cx, |app, w, cx| {
                assert!(!w.has_active_prompt());
                assert!(app.editor.focused(w, cx));
                assert!(app.editor.text().is_empty());
            })
            .unwrap();
    }
    typing(handle, cx);
    hasty(handle, cx);
    // On X11 the first Tab after coming back moves nothing, so not after the next one.
    by_readers(handle, cx);
    from_another_app(handle, cx);
    held_tab(handle, cx);
    early_tab(handle, cx);
    chosen_before(handle, cx);
    eprintln!("Keyboard decisions passed.");
}

// A Tab that is still down from before moves nothing, so the Return after it
// chooses nothing either.
fn held_tab(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let down = |cx: &mut AsyncApp, key, is_held| {
        let event = gpui::KeyDownEvent {
            keystroke: gpui::Keystroke::parse(key).unwrap(),
            is_held,
            prefer_character_input: false,
        };
        let event = PlatformInput::KeyDown(event);
        AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
        draw(handle, cx);
    };
    for key in ["tab", "shift-tab"] {
        // Not every system marks a press that repeats.
        for marked in [true, false] {
            if !marked {
                down(cx, key, false);
            }
            let answers = vec![("Discard and close", 1)];
            let mut answer = question(handle, cx, "Keep open", "Close it?", "", answers);
            draw(handle, cx);
            for _ in 0..3 {
                down(cx, key, marked);
            }
            crate::runner::up(handle, cx, key);
            list_key(handle, cx, "enter");
            let why = format!("a held {key} moved the keyboard, marked {marked}");
            assert_eq!(answered(&mut answer), Some(None), "{why}");
        }
        let answers = vec![("Discard and close", 1)];
        let mut answer = question(handle, cx, "Keep open", "Close it?", "", answers);
        draw(handle, cx);
        list_key(handle, cx, key);
        list_key(handle, cx, "enter");
        assert_eq!(answered(&mut answer), Some(Some(1)), "a fresh {key}");

        // Two quick presses can look like one that is held on X11. They went
        // round to where the keyboard was, and the Return after them came too
        // soon to give another answer, however long it was down.
        for (from, to) in [(350, 410), (550, 900)] {
            let answers = vec![("Discard and close", 1)];
            let mut answer = question(handle, cx, "Keep open", "Close it?", "", answers);
            draw(handle, cx);
            let keys = [(key, 0, 60), (key, 120, 180), ("enter", from, to)];
            crate::runner::timed(handle, cx, &keys, |n, cx| {
                draw(handle, cx);
                if n == 0 {
                    let state = AnyWindowHandle::from(handle)
                        .update(cx, |_, w, cx| crate::decision::latest_state(w, cx))
                        .unwrap();
                    assert!(state.contains("Discard and close"), "{state}");
                }
            });
            let why = format!("two quick {key}, and Return after {from} ms");
            let mut given = answered(&mut answer);
            if given.is_none() {
                assert_eq!(cx.update(|cx| cx.compositor_name()), "X11", "{why}");
                list_key(handle, cx, "escape");
                given = answered(&mut answer);
            }
            assert_eq!(given, Some(None), "{why}");
        }

        // Held in another window since before this one came back, which X11
        // doesn't say. The first repeat can take longer than reading does.
        if cx.update(|cx| cx.compositor_name()) != "X11" {
            continue;
        }
        for (split, next) in [(false, false), (true, false), (false, true)] {
            let answers = vec![("Discard and close", 1)];
            let mut answer = question(handle, cx, "Keep open", "Close it?", "", answers);
            draw(handle, cx);
            FRONT.set(false);
            draw(handle, cx);
            FRONT.set(true);
            draw(handle, cx);
            std::thread::sleep(crate::question::READ);
            for _ in 0..3 {
                // A release can come before each repeat, on its own.
                if split {
                    crate::runner::up(handle, cx, key);
                }
                down(cx, key, false);
            }
            crate::runner::up(handle, cx, key);
            let why = format!("a {key} held in another window, split {split}, next {next}");
            if next {
                // Whoever counted two presses is one ahead of the keyboard.
                list_key(handle, cx, key);
                list_key(handle, cx, "enter");
                assert_eq!(answered(&mut answer), None, "answered at once after {why}");
                std::thread::sleep(crate::question::READ);
            }
            list_key(handle, cx, "enter");
            let expected = next.then_some(1);
            assert_eq!(answered(&mut answer), Some(expected), "{why}");
        }
    }
}

// Tab and then Return, before anybody could read the question, answer nothing.
fn early_tab(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    LOOKED.set(false);
    let read = || std::thread::sleep(crate::question::READ);
    let ask = |cx: &mut AsyncApp| {
        let answers = vec![("Discard and close", 1)];
        let answer = question(handle, cx, "Keep open", "Close it?", "", answers);
        draw(handle, cx);
        answer
    };
    for key in ["tab", "shift-tab"] {
        for back in [false, true] {
            let mut answer = ask(cx);
            if back {
                read();
                FRONT.set(false);
                draw(handle, cx);
                FRONT.set(true);
                draw(handle, cx);
            }
            list_key(handle, cx, key);
            list_key(handle, cx, "enter");
            let why = format!("after an early {key}, back {back}");
            assert_eq!(answered(&mut answer), None, "answered {why}");
            // Once it could be read, Return is on the button that does nothing.
            read();
            list_key(handle, cx, "enter");
            assert_eq!(answered(&mut answer), Some(None), "moved {why}");
        }
        let mut answer = ask(cx);
        list_key(handle, cx, key);
        read();
        list_key(handle, cx, key);
        list_key(handle, cx, "enter");
        assert_eq!(answered(&mut answer), Some(Some(1)), "a later {key}");
    }
    LOOKED.set(true);
}

// The keyboard was on a real answer when the window went behind another one. A
// Return that comes right after it is back may be the end of something else. It
// doesn't send the draft behind the question either.
fn chosen_before(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    LOOKED.set(false);
    let draft = |cx: &mut AsyncApp, text: &str| {
        let set = |app: &mut Axio, _: &mut gpui::Window, cx: &mut gpui::Context<Axio>| {
            let field = (3, "Agent prompt");
            app.editor.set(text, field, text.len(), "behind", cx);
            app.capture();
            assert!(app.return_sends(), "Return doesn't send here");
        };
        handle.update(cx, set).unwrap();
    };
    let kept = |cx: &mut AsyncApp, key: &str| {
        let look = |app: &Axio, _: &gpui::App| {
            assert!(app.checking.is_none(), "{key} sent the draft");
            assert_eq!(app.editor.text(), "Not yet", "{key} changed the draft");
        };
        handle.read_with(cx, look).unwrap();
    };
    draft(cx, "Not yet");
    let read = || std::thread::sleep(crate::question::READ);
    let ask = |cx: &mut AsyncApp| {
        let answers = vec![("Discard and close", 1)];
        let answer = question(handle, cx, "Keep open", "Close it?", "", answers);
        draw(handle, cx);
        answer
    };
    let away = |cx: &mut AsyncApp| {
        FRONT.set(false);
        draw(handle, cx);
        FRONT.set(true);
        draw(handle, cx);
    };
    let sends = crate::keys::hint("cmd-enter", "ctrl-enter");
    for key in ["enter", "space", sends] {
        let mut answer = ask(cx);
        read();
        list_key(handle, cx, "tab");
        away(cx);
        list_key(handle, cx, key);
        assert_eq!(answered(&mut answer), None, "an early {key} answered");
        read();
        list_key(handle, cx, "tab");
        list_key(handle, cx, if key == sends { "enter" } else { key });
        assert_eq!(answered(&mut answer), Some(Some(1)), "a later {key}");
        kept(cx, key);

        // The next question takes the place of this one.
        let mut answer = ask(cx);
        list_key(handle, cx, "tab");
        list_key(handle, cx, key);
        assert_eq!(answered(&mut answer), None, "{key} answered the next one");
        away(cx);
        list_key(handle, cx, "escape");
        assert_eq!(answered(&mut answer), Some(None), "Escape had to wait");
        kept(cx, key);
        // A Tab that was held in the other window came up.
        crate::runner::up(handle, cx, "tab");
    }
    draft(cx, "");
    LOOKED.set(true);
}

// The click that brings the window to the front was not made on a question that
// somebody reads, however long it has been there.
fn from_another_app(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let detail = "Its edits are lost.";
    let answers = vec![("Discard and close", 1)];
    let mut answer = question(handle, cx, "Keep open", "Close it?", detail, answers);
    draw(handle, cx);
    let discard = BUTTONS.take()[1].center();
    let read = || std::thread::sleep(crate::question::READ);
    read();
    let down = gpui::MouseDownEvent {
        position: discard,
        click_count: 1,
        first_mouse: true,
        ..Default::default()
    };
    let up = gpui::MouseUpEvent {
        position: discard,
        click_count: 1,
        ..Default::default()
    };
    // Both in one update would be the click of a screen reader.
    for event in [PlatformInput::MouseDown(down), PlatformInput::MouseUp(up)] {
        AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
    }
    draw(handle, cx);
    let first = answered(&mut answer);
    assert!(first.is_none(), "the click to the front answered");
    list_key(handle, cx, "enter");
    assert!(answered(&mut answer).is_none(), "it took the keyboard");
    // A press can come in before the window is told that it is in front, or stay
    // down while the window goes behind another one and comes back.
    for behind in [true, false] {
        read();
        FRONT.set(!behind);
        mouse(handle, cx, discard, true, 1);
        if !behind {
            FRONT.set(false);
            draw(handle, cx);
        }
        FRONT.set(true);
        draw(handle, cx);
        read();
        mouse(handle, cx, discard, false, 1);
        let why = format!("a press from another app answered, behind {behind}");
        assert!(answered(&mut answer).is_none(), "{why}");
    }
    // Its time starts again when the window is back.
    read();
    FRONT.set(false);
    draw(handle, cx);
    FRONT.set(true);
    draw(handle, cx);
    click(handle, cx, discard, 1);
    let soon = answered(&mut answer);
    assert!(soon.is_none(), "it counted time behind another app");
    read();
    click(handle, cx, discard, 1);
    assert_eq!(answered(&mut answer), Some(Some(1)));
}

// A screen reader can press what a question covers. GPUI clicks the middle of
// that then, and an answer can lie there. No trial can call the listener of GPUI,
// so this sends what it sends.
fn by_readers(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let ask = |cx: &mut AsyncApp| {
        let detail = "Its edits are lost.";
        let answers = vec![("Discard and close", 1)];
        let answer = question(handle, cx, "Keep open", "Close it?", detail, answers);
        draw(handle, cx);
        std::thread::sleep(crate::question::READ);
        let buttons = BUTTONS.take();
        (answer, buttons[0].center(), buttons[1].center())
    };
    // On a control made `for_readers`, or on another one.
    let press = |cx: &mut AsyncApp, on: Option<gpui::ElementId>, position| {
        AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| {
                if let Some(on) = on {
                    return crate::question::reader_click(&on, position, w, cx);
                }
                let click_count = 1;
                let down = gpui::MouseDownEvent {
                    position,
                    click_count,
                    ..Default::default()
                };
                let up = gpui::MouseUpEvent {
                    position,
                    click_count,
                    ..Default::default()
                };
                w.dispatch_event(PlatformInput::MouseDown(down), cx);
                w.dispatch_event(PlatformInput::MouseUp(up), cx);
            })
            .unwrap();
        draw(handle, cx);
    };
    let mut wrong = Vec::new();
    for (what, on) in [("a file", None), ("Send", Some("send".into()))] {
        for discards in [false, true] {
            let (mut answer, keep, discard) = ask(cx);
            press(cx, on.clone(), if discards { discard } else { keep });
            if answered(&mut answer).is_some() {
                wrong.push(format!("{what} below an answer, discards: {discards}"));
                continue;
            }
            // Nor does it change what comes next.
            if discards {
                click(handle, cx, discard, 1);
            } else {
                list_key(handle, cx, "tab");
                list_key(handle, cx, "enter");
            }
            if answered(&mut answer) != Some(Some(1)) {
                wrong.push(format!("the answer after {what}, discards: {discards}"));
            }
        }
        // The keyboard stays on the other answer, and the next Tab goes round.
        let (mut answer, keep, _) = ask(cx);
        list_key(handle, cx, "tab");
        press(cx, on, keep);
        // On X11 one that comes within 0.1 seconds of the last moves nothing.
        std::thread::sleep(std::time::Duration::from_millis(150));
        list_key(handle, cx, "tab");
        list_key(handle, cx, "enter");
        if answered(&mut answer) != Some(None) {
            wrong.push(format!("the keyboard after {what}"));
        }
    }
    // A real mouse takes the keyboard along, wherever it comes up.
    let (mut answer, keep, _) = ask(cx);
    list_key(handle, cx, "tab");
    mouse(handle, cx, keep, true, 1);
    mouse(handle, cx, point(px(5.), px(5.)), false, 1);
    draw(handle, cx);
    list_key(handle, cx, "enter");
    if answered(&mut answer) != Some(None) {
        wrong.push("the keyboard after a real press".into());
    }
    for index in [0_usize, 1] {
        let (mut answer, keep, discard) = ask(cx);
        let on = ("decision-button", index).into();
        press(cx, Some(on), [keep, discard][index]);
        if answered(&mut answer) != Some((index == 1).then_some(1)) {
            wrong.push(format!("the answer itself, {index}"));
        }
    }
    assert!(wrong.is_empty(), "wrong: {wrong:#?}");
    eprintln!("Presses of a screen reader passed.");
}

// A press that begins too soon, or the second of two, leaves nothing behind: no
// answer, and the keyboard is on the button that does nothing.
fn hasty(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let ask = |cx: &mut AsyncApp| {
        let detail = "Its edits are lost.";
        let answers = vec![("Discard and close", 1)];
        let answer = question(handle, cx, "Keep open", "Close it?", detail, answers);
        draw(handle, cx);
        (answer, BUTTONS.take()[1].center())
    };
    let read = || std::thread::sleep(crate::question::READ);
    for (tab, clicks) in [(false, 1), (true, 1), (false, 2)] {
        let (mut answer, discard) = ask(cx);
        if tab {
            list_key(handle, cx, "tab");
        }
        if clicks == 2 {
            read();
        }
        click(handle, cx, discard, clicks);
        assert!(answered(&mut answer).is_none(), "a hasty click answered");
        // Nor does a key that follows it press what it had refused.
        for key in ["enter", "space"] {
            list_key(handle, cx, key);
            let why = format!("{key} answered after {clicks} clicks, tab {tab}");
            assert_eq!(answered(&mut answer), None, "{why}");
        }
        read();
        list_key(handle, cx, "enter");
        assert_eq!(answered(&mut answer), Some(None), "the keyboard moved");
    }
    // However long the mouse stays down, and whatever is pressed meanwhile.
    for key in [None, Some("enter"), Some("space")] {
        let (mut answer, discard) = ask(cx);
        mouse(handle, cx, discard, true, 1);
        if let Some(key) = key {
            list_key(handle, cx, key);
            // Nothing is under the pointer after a key until it moves.
            drag(handle, cx, discard + point(px(1.), px(0.)));
        }
        read();
        mouse(handle, cx, discard, false, 1);
        draw(handle, cx);
        let early = answered(&mut answer);
        assert!(early.is_none(), "an early press answered after {key:?}");
        click(handle, cx, discard, 1);
        assert_eq!(answered(&mut answer), Some(Some(1)));
    }
    // A key while the mouse is down ends the press for good, also one that came
    // when the question had been read.
    for key in ["x", "tab", "down", "cmd-v"] {
        let (mut answer, discard) = ask(cx);
        read();
        mouse(handle, cx, discard, true, 1);
        list_key(handle, cx, key);
        drag(handle, cx, discard + point(px(1.), px(0.)));
        mouse(handle, cx, discard, false, 1);
        draw(handle, cx);
        let late = answered(&mut answer);
        assert!(late.is_none(), "a press answered after {key}");
        click(handle, cx, discard, 1);
        assert_eq!(answered(&mut answer), Some(Some(1)));
    }
    // So does another button of the mouse.
    let beside = point(px(60.), px(60.));
    let (mut answer, discard) = ask(cx);
    read();
    mouse(handle, cx, discard, true, 1);
    let (button, click_count) = (gpui::MouseButton::Right, 1);
    let down = PlatformInput::MouseDown(gpui::MouseDownEvent {
        position: beside,
        button,
        click_count,
        ..Default::default()
    });
    let up = PlatformInput::MouseUp(gpui::MouseUpEvent {
        position: discard,
        button,
        click_count,
        ..Default::default()
    });
    for event in [down, up] {
        AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
    }
    mouse(handle, cx, discard, false, 1);
    draw(handle, cx);
    let other = answered(&mut answer);
    assert!(other.is_none(), "it answered after another button");
    click(handle, cx, discard, 1);
    assert_eq!(answered(&mut answer), Some(Some(1)));
    // Off the button and back again, a press stays what it was.
    for early in [true, false] {
        let (mut answer, discard) = ask(cx);
        if !early {
            read();
        }
        mouse(handle, cx, discard, true, 1);
        drag(handle, cx, beside);
        drag(handle, cx, discard);
        if early {
            read();
        }
        mouse(handle, cx, discard, false, 1);
        draw(handle, cx);
        let back = answered(&mut answer);
        assert_eq!(back, (!early).then_some(Some(1)), "dragged, early {early}");
        if early {
            click(handle, cx, discard, 1);
            assert_eq!(answered(&mut answer), Some(Some(1)));
        }
    }
    // The button that does nothing need not wait.
    let (mut answer, _) = ask(cx);
    draw(handle, cx);
    let keep = BUTTONS.take()[0].center();
    click(handle, cx, keep, 1);
    assert_eq!(answered(&mut answer), Some(None));
}

// The pointer moves while the left button is down.
fn drag(handle: WindowHandle<Axio>, cx: &mut AsyncApp, position: gpui::Point<Pixels>) {
    let moved = PlatformInput::MouseMove(gpui::MouseMoveEvent {
        position,
        pressed_button: Some(gpui::MouseButton::Left),
        ..Default::default()
    });
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| w.dispatch_event(moved, cx))
        .unwrap();
    draw(handle, cx);
}

// A question that opens in the middle of a sentence is not answered by it.
fn typing(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let title = "Use what was copied?";
    let detail = "It opened after a look at the disk.";
    let answers = vec![("Save from clipboard", 1)];
    let mut answer = question(handle, cx, "Cancel", title, detail, answers);
    draw(handle, cx);
    for key in ["shift-a", "space", "tab", "b", "enter", "tab", "c", "space"] {
        list_key(handle, cx, key);
        assert!(answered(&mut answer).is_none(), "{key} answered");
    }
    handle
        .update(cx, |app, w, _| {
            assert!(w.has_active_prompt() && app.editor.text().is_empty());
        })
        .unwrap();
    // The letters took the keyboard back to the button that does nothing.
    std::thread::sleep(crate::question::READ);
    list_key(handle, cx, "enter");
    assert_eq!(answered(&mut answer), Some(None));
    // Nor does what somebody pastes, although a shortcut can take that key.
    let bound = |_: &mut Axio, w: &mut gpui::Window, _: &mut gpui::Context<Axio>| {
        w.bindings_for_action(&crate::Paste).len()
    };
    assert_ne!(handle.update(cx, bound).unwrap(), 0);
    // Left and Right look as if they went back to the other button.
    for key in [
        "x",
        "cmd-v",
        "ctrl-v",
        "backspace",
        "shift-enter",
        "left",
        "right",
    ] {
        let answers = vec![("Save from clipboard", 1)];
        let mut answer = question(handle, cx, "Cancel", title, detail, answers);
        draw(handle, cx);
        for key in ["tab", key, "enter"] {
            list_key(handle, cx, key);
            assert!(answered(&mut answer).is_none(), "{key} answered");
        }
        std::thread::sleep(crate::question::READ);
        list_key(handle, cx, "enter");
        assert_eq!(answered(&mut answer), Some(None), "after {key}");
    }
}

pub fn scrolling(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let home = std::path::PathBuf::from(std::env::var_os("AXIO_DIR").unwrap());
    handle
        .update(cx, |app, w, cx| {
            let shell = terminal::Terminal::launch(&app.project().root, &home, 16, 80).unwrap();
            app.work_mut().terminals.fixture(shell);
            app.work_mut().panel = true;
            w.focus(&app.terminal_focus, cx);
        })
        .unwrap();
    draw(handle, cx);
    let position = handle
        .update(cx, |app, _, _| {
            let term = app.work_mut().shell_mut().unwrap();
            for i in 0..120 {
                term.parser.process(format!("row{i}\r\n").as_bytes());
            }
            app.grid_origin.get() + point(px(5.), px(4.))
        })
        .unwrap();
    draw(handle, cx);
    click(handle, cx, position, 2);
    let selected = |cx: &mut AsyncApp| {
        handle
            .update(cx, |app, _, _| {
                let term = app.work_mut().shell_mut().unwrap();
                term.selected.copy(term.parser.screen_mut()).unwrap()
            })
            .unwrap()
    };
    let initial = selected(cx);
    assert!(
        initial.starts_with("row") && !initial.contains('\n'),
        "{initial:?}"
    );
    let roll = |cx: &mut AsyncApp, delta| {
        AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| {
                w.dispatch_event(
                    PlatformInput::Scroll(ScrollEvent {
                        position,
                        delta,
                        ..Default::default()
                    }),
                    cx,
                );
                w.draw(cx).clear(cx);
            })
            .unwrap();
    };
    let offset = |cx: &AsyncApp| {
        handle
            .read_with(cx, |app, _| {
                app.work().shell().unwrap().parser.screen().scrollback()
            })
            .unwrap()
    };
    let line = handle
        .read_with(cx, |app, cx| {
            crate::terminal::terminal_cell(cx, app.text_size.factor()).height
        })
        .unwrap();
    let tiny = ScrollDelta::Pixels(point(px(0.), line * 0.125));
    roll(cx, tiny);
    assert_eq!(offset(cx), 0);
    handle
        .read_with(cx, |app, _| {
            assert!(
                app.work().shell().unwrap().selected.range().is_some(),
                "a sub-row movement cleared the selection"
            )
        })
        .unwrap();
    for _ in 0..7 {
        roll(cx, tiny);
    }
    assert_eq!(offset(cx), 1, "slow pixel events must accumulate");
    roll(cx, ScrollDelta::Lines(point(0., 2.)));
    assert_eq!(offset(cx), 3);
    roll(cx, ScrollDelta::Lines(point(0., -1.)));
    assert_eq!(offset(cx), 2);
    assert_eq!(selected(cx), initial);
    let pixels = |fraction: f32| ScrollDelta::Pixels(point(px(0.), line * fraction));
    roll(cx, pixels(0.75));
    roll(cx, pixels(-0.5));
    roll(cx, pixels(-0.5));
    assert_eq!(offset(cx), 1, "reversing should clear unfinished motion");
    roll(cx, pixels(-1.75));
    assert_eq!(offset(cx), 0);
    roll(cx, pixels(1.));
    assert_eq!(offset(cx), 1);
    roll(cx, pixels(0.75));
    list_key(handle, cx, "shift-pageup");
    let page = offset(cx);
    assert!(page > 1);
    roll(cx, pixels(0.5));
    assert_eq!(offset(cx), page, "Page Up should clear unfinished motion");
    assert_eq!(selected(cx), initial);
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Terminal(terminal::Command::Toggle), w, cx);
            app.work_mut().terminals = Default::default();
        })
        .unwrap();
    eprintln!("Precise terminal scrolling passed.");
}

/// Clicks the button that says `label` in the question on screen.
pub fn choose(handle: WindowHandle<Axio>, cx: &mut AsyncApp, label: &str) {
    let place = answer_at(handle, cx, label);
    std::thread::sleep(crate::question::READ);
    click(handle, cx, place, 1);
}

pub fn answer_at(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    label: &str,
) -> gpui::Point<gpui::Pixels> {
    draw(handle, cx);
    let at = handle
        .read_with(cx, |_, cx| {
            let labels = decision::latest_buttons(cx);
            labels.iter().position(|it| it == label)
        })
        .unwrap();
    BUTTONS.take()[at.expect("no such button")].center()
}

pub async fn wait_for_answer(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    use std::time::{Duration, Instant};
    let end = Instant::now() + Duration::from_secs(3);
    while let Some(state) = handle
        .update(cx, |app, w, cx| {
            (app.confirming || app.closing).then(|| decision::latest_state(w, cx))
        })
        .unwrap()
    {
        assert!(Instant::now() < end, "the decision did not finish. {state}");
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
}

pub async fn close_after_deletion(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let root = handle
        .read_with(cx, |app, _| app.project().root.clone())
        .unwrap();
    handle
        .update(cx, |app, w, cx| {
            // A platform sheet need not appear as an in-window prompt.
            app.closing = true;
            app.act(Command::Chats(chats::Command::CloseProject), w, cx);
            assert!(
                !w.has_active_prompt() && !app.confirming,
                "second sheet during workspace close"
            );
            app.closing = false;
        })
        .unwrap();
    for name in ["first.txt", "last.txt"] {
        std::fs::write(root.join(name), name).unwrap();
        handle
            .update(cx, |app, w, cx| {
                app.act(Command::Files(files::Command::Open(name.into())), w, cx)
            })
            .unwrap();
    }
    for (i, action) in [
        Some(Command::Chats(chats::Command::CloseProject)),
        Some(Command::Chats(chats::Command::RemoveProject)),
        None,
    ]
    .into_iter()
    .enumerate()
    {
        // A warning about the first tab must not cover a second, newly missing tab.
        if i == 1 {
            std::fs::remove_file(root.join("first.txt")).unwrap();
        }
        if i == 2 {
            handle
                .update(cx, |app, w, cx| {
                    app.act(
                        Command::Files(files::Command::Open("first.txt".into())),
                        w,
                        cx,
                    )
                })
                .unwrap();
        }
        handle
            .update(cx, |app, w, cx| {
                if let Some(action) = action {
                    app.act(action, w, cx);
                    assert!(app.confirming);
                } else {
                    assert!(!app.may_close(w, cx));
                    assert!(app.closing);
                }
                assert!(w.has_active_prompt());
            })
            .unwrap();
        draw(handle, cx);
        std::fs::remove_file(root.join("last.txt")).unwrap();
        list_key(handle, cx, "tab");
        list_key(handle, cx, "enter");
        wait_for_answer(handle, cx).await;
        handle
            .update(cx, |app, w, cx| {
                assert_eq!(
                    app.project().root,
                    root,
                    "lost the project during confirmation"
                );
                assert_eq!(app.project().buffers["last.txt"].text, "last.txt");
                assert_eq!(
                    app.document.text(),
                    if i == 2 { "first.txt" } else { "last.txt" }
                );
                assert!(
                    app.notice
                        .problem
                        .as_deref()
                        .unwrap()
                        .contains("unavailable")
                );
                app.act(Command::Dismiss, w, cx);
            })
            .unwrap();
        std::fs::write(root.join("last.txt"), "last.txt").unwrap();
    }
    std::fs::write(root.join("first.txt"), "first.txt").unwrap();
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Files(files::Command::Close), w, cx);
            app.act(Command::Files(files::Command::Close), w, cx);
        })
        .unwrap();
    for (name, action) in [
        ("closing", Command::Chats(chats::Command::CloseProject)),
        ("removing", Command::Chats(chats::Command::RemoveProject)),
    ] {
        let folder = root.join(name);
        std::fs::create_dir(&folder).unwrap();
        let path = folder.join("known.txt");
        std::fs::write(&path, "known").unwrap();
        handle
            .update(cx, |app, w, cx| {
                assert!(app.open(&folder, w, cx));
                app.display(w, cx);
                app.act(
                    Command::Files(files::Command::Open("known.txt".into())),
                    w,
                    cx,
                );
                std::fs::remove_file(path).unwrap();
                app.act(action, w, cx);
                assert!(w.has_active_prompt());
            })
            .unwrap();
        draw(handle, cx);
        list_key(handle, cx, "tab");
        list_key(handle, cx, "enter");
        wait_for_answer(handle, cx).await;
        handle
            .read_with(cx, |app, _| assert_eq!(app.project().root, root))
            .unwrap();
    }
    eprintln!(
        "Kept newly missing files during project close, removal and workspace close. Accepted an unchanged warning."
    );
}

pub async fn close_tab(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let path = handle
        .update(cx, |app, w, cx| {
            app.act(
                Command::Files(files::Command::Open("wave.txt".into())),
                w,
                cx,
            );
            app.document.raw.borrow_mut().insert("edit ");
            app.project().root.join("wave.txt")
        })
        .unwrap();
    let original = std::fs::read(&path).unwrap();
    for (command, cancel) in [
        (Command::Files(files::Command::Reload), true),
        (Command::Files(files::Command::Close), true),
        (Command::Files(files::Command::Close), false),
    ] {
        handle
            .update(cx, |app, w, cx| {
                app.act(command, w, cx);
                assert!(app.confirming && w.has_active_prompt());
                assert!(!app.may_close(w, cx));
            })
            .unwrap();
        draw(handle, cx);
        list_key(handle, cx, "tab");
        list_key(handle, cx, if cancel { "escape" } else { "enter" });
        wait_for_answer(handle, cx).await;
        handle
            .update(cx, |app, w, cx| {
                assert!(!w.has_active_prompt());
                assert_eq!(app.project().editing(), cancel);
                if cancel {
                    assert!(app.document.focused(w, cx));
                    assert!(app.document.text().contains("edit "));
                    assert!(app.project().current().unwrap().dirty());
                }
            })
            .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), original);
    }
    eprintln!(
        "Kept an unsaved edit on Escape, then explicitly discarded it without writing the file."
    );
}

type Rects = Vec<Bounds<Pixels>>;
thread_local! {
    pub static BUTTONS: std::cell::RefCell<Rects> = const { std::cell::RefCell::new(Vec::new()) };
    static SCROLL: std::cell::Cell<(Pixels,Pixels)> = const { std::cell::Cell::new((px(0.),px(0.))) };
    static DECISION: std::cell::RefCell<Rects> = const { std::cell::RefCell::new(Vec::new()) };
    static PAGE: std::cell::RefCell<Rects> = const { std::cell::RefCell::new(Vec::new()) };
    static SAID: std::cell::RefCell<Rects> = const { std::cell::RefCell::new(Vec::new()) };
    static HISTORY: std::cell::RefCell<Rects> = const { std::cell::RefCell::new(Vec::new()) };
    static PATCH: std::cell::RefCell<Rects> = const { std::cell::RefCell::new(Vec::new()) };
    static ACTIONS: std::cell::RefCell<Rects> = const { std::cell::RefCell::new(Vec::new()) };
    static TURNS: std::cell::RefCell<Vec<Rects>> = const { std::cell::RefCell::new(Vec::new()) };
    static REVIEW: std::cell::RefCell<Rects> = const { std::cell::RefCell::new(Vec::new()) };
    static QUESTION: std::cell::RefCell<Rects> = const { std::cell::RefCell::new(Vec::new()) };
    static COMPOSER: std::cell::RefCell<Rects> = const { std::cell::RefCell::new(Vec::new()) };
}

pub fn measure_page(items: Rects, _: &mut gpui::Window, _: &mut gpui::App) {
    PAGE.set(items);
}

pub fn measure_history(items: Rects, _: &mut gpui::Window, _: &mut gpui::App) {
    HISTORY.set(items);
}

pub async fn history_row(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let original = AnyWindowHandle::from(handle)
        .update(cx, |_, w, _| w.viewport_size())
        .unwrap();
    super::prepare_viewport(handle.into(), gpui::size(px(920.), original.height), cx).await;
    let (width, sidebar, size) = handle
        .update(cx, |app, _, _| {
            let old = (app.layout.dock_width, app.layout.sidebar, app.text_size);
            // A saved width that nobody chose is still half of the space.
            app.layout.dock_width = Some(px(700.));
            app.apply_panes(crate::drafts::Panes::default());
            assert_eq!(app.layout.dock_width, None);
            app.layout.sidebar = false;
            app.layout.dock_width = Some(px(386.));
            old
        })
        .unwrap();
    for percent in [100, 150] {
        handle
            .update(cx, |app, _, cx| {
                app.set_text_size(crate::theme::TextSize::read(percent).unwrap());
                cx.notify();
            })
            .unwrap();
        handle
            .update(cx, |app, w, _| assert!(!app.compact(w)))
            .unwrap();
        HISTORY.take();
        draw(handle, cx);
        let buttons = HISTORY.take();
        assert_eq!(buttons.len(), 3);
        for b in &buttons {
            assert!(
                b.right() <= buttons[0].left() + px(356.) && b.size.height >= px(30.),
                "Git action clipped at {percent}% {buttons:?}"
            );
        }
    }
    handle
        .update(cx, |app, _, cx| {
            app.layout.dock_width = width;
            app.layout.sidebar = sidebar;
            app.set_text_size(size);
            cx.notify();
        })
        .unwrap();
    super::prepare_viewport(handle.into(), original, cx).await;
}

pub fn measure_patch(items: Rects, _: &mut gpui::Window, _: &mut gpui::App) {
    PATCH.set(items);
}

pub fn measure_turns(items: Rects, _: &mut gpui::Window, _: &mut gpui::App) {
    TURNS.with_borrow_mut(|turns| turns.push(items));
}

pub fn measure_actions(items: Rects, _: &mut gpui::Window, _: &mut gpui::App) {
    ACTIONS.set(items);
}

/// The buttons and notes drawn above the open patch.
pub fn patch_actions(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> Vec<Bounds<Pixels>> {
    ACTIONS.take();
    draw(handle, cx);
    ACTIONS.take()
}

/// Clicks **Next lines** above the open patch and returns the rows drawn.
pub fn next_lines(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> usize {
    TURNS.take();
    draw(handle, cx);
    let next = TURNS.with_borrow(|turns| turns[0][1].center());
    click(handle, cx, next, 1);
    PATCH.take();
    draw(handle, cx);
    PATCH.take().len()
}

// Draw only the open page. Turning from the end of one page starts the next
// at its top, and the controls stay put in a narrow panel at either size.
pub async fn patch_pages(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let original = AnyWindowHandle::from(handle)
        .update(cx, |_, w, _| w.viewport_size())
        .unwrap();
    super::prepare_viewport(handle.into(), gpui::size(px(920.), original.height), cx).await;
    let (width, sidebar, size) = handle
        .update(cx, |app, _, _| {
            let old = (app.layout.dock_width, app.layout.sidebar, app.text_size);
            app.layout.sidebar = false;
            app.layout.dock_width = Some(px(386.));
            old
        })
        .unwrap();
    for percent in [100, 150] {
        handle
            .update(cx, |app, w, cx| {
                app.set_text_size(crate::theme::TextSize::read(percent).unwrap());
                assert!(!app.compact(w));
                cx.notify();
            })
            .unwrap();
        let mut columns = Vec::new();
        for (page, rows) in [(0, 400), (1, 400), (2, 101)] {
            handle
                .update(cx, |app, _, _| {
                    app.project().changes.scroll.scroll_to_bottom()
                })
                .unwrap();
            draw(handle, cx);
            handle
                .update(cx, |app, w, cx| {
                    let target = app.project().page_target(app.index, page).unwrap();
                    app.act(Command::Changes(changes::Command::PatchPage(target)), w, cx);
                    assert_eq!(app.project().patch_page(), page);
                })
                .unwrap();
            PATCH.take();
            TURNS.take();
            draw(handle, cx);
            let (patch, turns) = (PATCH.take(), TURNS.take());
            let panel = handle
                .read_with(cx, |app, _| app.project().changes.scroll.bounds())
                .unwrap();
            assert_eq!(patch.len(), rows, "drew another page at {percent}%");
            assert_eq!(turns.len(), 2, "missing page controls");
            for shown in [&patch[0], &turns[0][0]] {
                assert!(
                    shown.top() >= panel.top() && shown.bottom() <= panel.bottom(),
                    "page {page} opened away from its top at {percent}% {shown:?} in {panel:?}"
                );
            }
            for controls in turns {
                assert_eq!(controls.len(), 2);
                for b in &controls {
                    assert!(
                        b.left() >= panel.left()
                            && b.right() <= panel.right()
                            && b.size.height >= px(30.),
                        "page control clipped at {percent}% {b:?} in {panel:?}"
                    );
                }
                columns.push((controls[0].left(), controls[1].left()));
            }
        }
        assert!(
            columns.iter().all(|c| *c == columns[0]),
            "page controls moved at {percent}% {columns:?}"
        );
    }
    handle
        .update(cx, |app, _, cx| {
            app.layout.dock_width = width;
            app.layout.sidebar = sidebar;
            app.set_text_size(size);
            cx.notify();
        })
        .unwrap();
    super::prepare_viewport(handle.into(), original, cx).await;
}

pub fn measure_review(items: Rects, _: &mut gpui::Window, _: &mut gpui::App) {
    REVIEW.set(items);
}

/// Presses or lets go of the button that approves the question on screen.
pub fn press_approve(handle: WindowHandle<Axio>, cx: &mut AsyncApp, down: bool, count: usize) {
    let position = REVIEW.with_borrow(|items| items.last().unwrap().center());
    mouse(handle, cx, position, down, count);
}

/// A key goes down, stays down for `repeats` more presses and comes up.
pub fn hold(handle: WindowHandle<Axio>, cx: &mut AsyncApp, key: &'static str, repeats: usize) {
    let keystroke = gpui::Keystroke::parse(key).unwrap();
    crate::runner::as_a_person(key);
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| {
            for n in 0..=repeats {
                let event = gpui::KeyDownEvent {
                    keystroke: keystroke.clone(),
                    is_held: n > 0,
                    prefer_character_input: false,
                };
                w.dispatch_event(gpui::PlatformInput::KeyDown(event), cx);
                crate::runner::went_down(key);
            }
            w.dispatch_event(
                gpui::PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke }),
                cx,
            );
        })
        .unwrap();
    crate::runner::came_up(key);
}

pub fn measure_question(items: Rects, _: &mut gpui::Window, _: &mut gpui::App) {
    QUESTION.set(items);
}

/// The buttons of a request beside a file, whole and apart in every width of the
/// chat. Its words get shorter below 525 px, and below 645 px at 150 %.
pub fn review_row(handle: WindowHandle<Axio>, cx: &mut AsyncApp, run: u64, request: u64) {
    let (width, sidebar, size, space) = handle
        .update(cx, |app, w, _| {
            let old = (app.layout.dock_width, app.layout.sidebar, app.text_size);
            app.layout.sidebar = false;
            assert!(app.project().dock.is_some());
            (old.0, old.1, old.2, w.viewport_size().width - px(16.))
        })
        .unwrap();
    let chats = [
        416., 440., 465., 489., 507., 525., 540., 557., 580., 600., 622., 645., 663., 680.,
    ]
    .map(px);
    for open in [false, true] {
        for percent in [100, 150] {
            // On a small screen the file has no room beside the widest ones.
            for chat in chats.into_iter().filter(|chat| space - *chat >= px(386.)) {
                handle
                    .update(cx, |app, _, cx| {
                        app.layout.dock_width = Some(space - chat);
                        app.project_mut()
                            .chat_mut()
                            .agent
                            .show_review(run, request, open);
                        app.set_text_size(crate::theme::TextSize::read(percent).unwrap());
                        cx.notify();
                    })
                    .unwrap();
                REVIEW.take();
                QUESTION.take();
                draw(handle, cx);
                let actions = REVIEW.take();
                let row = *COMPOSER.take().last().unwrap();
                let other = row.size.width - (chat - px(60.));
                assert!(other.abs() < px(1.), "{row:?} for a chat of {chat:?}");
                let repeats = handle
                    .read_with(cx, |app, _| {
                        let (_, review) = app.project().chat().agent.pending_review().unwrap();
                        review.repeats()
                    })
                    .unwrap();
                assert_eq!(actions.len(), 5 + usize::from(open) + usize::from(repeats));
                let what = format!("{percent}% open={open} in {chat:?}");
                eprintln!("Buttons at {what} repeats={repeats}: {actions:?}");
                let whole = QUESTION.take();
                assert_eq!(whole.len(), if open { 0 } else { 3 });
                for item in whole {
                    assert!(
                        item.left() >= row.left() && item.right() <= row.right(),
                        "review clipped at {what} {item:?} in {row:?}"
                    );
                }
                // Without the space at both ends of the row.
                let (left, right) = (row.left() + px(5.), row.right() - px(5.));
                for item in &actions {
                    assert!(
                        item.left() >= left && item.right() <= right,
                        "button clipped at {what} {item:?} in {row:?}"
                    );
                }
                for two in actions.windows(2) {
                    assert!(two[0].right() <= two[1].left(), "{what}: {two:?} overlap");
                }
            }
        }
    }
    handle
        .update(cx, |app, _, cx| {
            app.project_mut()
                .chat_mut()
                .agent
                .show_review(run, request, false);
            app.layout.dock_width = width;
            app.layout.sidebar = sidebar;
            app.set_text_size(size);
            cx.notify();
        })
        .unwrap();
    draw(handle, cx);
}

pub fn measure_said(items: Rects, _: &mut gpui::Window, _: &mut gpui::App) {
    SAID.set(items);
}

/// The parts of the composer and the messages above it.
pub fn composer_and_said(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> (Rects, Rects) {
    SAID.take();
    COMPOSER.take();
    draw(handle, cx);
    (COMPOSER.take(), SAID.take())
}

// A message leaves the composer where it was, so a second press lands on the
// button that the first one was for.
fn messages_move_nothing(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let place = |cx: &mut AsyncApp| composer_and_said(handle, cx);
    let sidebar = handle
        .update(cx, |app, w, _| {
            let home = std::path::PathBuf::from(std::env::var_os("AXIO_DIR").unwrap());
            let terminal = terminal::Terminal::launch(&app.project().root, &home, 16, 80).unwrap();
            app.work_mut().terminals.fixture(terminal);
            // Leaves room for the prompt beside a pane on a 1024px display too.
            let sidebar = std::mem::replace(&mut app.layout.sidebar_width, px(198.));
            assert!(!app.compact(w));
            sidebar
        })
        .unwrap();
    for panel in [false, true] {
        handle
            .update(cx, |app, _, cx| {
                app.work_mut().panel = panel;
                app.notice.problem = None;
                app.notice.settle();
                cx.notify();
            })
            .unwrap();
        let (composer, said) = place(cx);
        assert!(!composer.is_empty() && said.is_empty());
        for (problem, notice, rows) in [
            (None, "Queued. It sends when this turn finishes.", 1),
            (Some("Write a prompt first."), "", 1),
            (Some("Long file error. "), "Edits kept.", 2),
        ] {
            handle
                .update(cx, |app, _, cx| {
                    app.notice.problem = problem.map(|text| text.repeat(12));
                    app.notice.text = notice.into();
                    cx.notify();
                })
                .unwrap();
            let (moved, said) = place(cx);
            assert_eq!(moved, composer, "{problem:?} {notice:?} moved the composer");
            assert_eq!(said.len(), rows);
            for (above, below) in said.iter().zip(said.iter().skip(1)) {
                assert!(above.bottom() <= below.top());
            }
            let last = said.last().unwrap();
            assert!(last.bottom() < composer[0].top(), "{last:?} {composer:?}");
            assert!(said[0].top() > px(60.), "{said:?} covers the header");
        }
    }
    handle
        .update(cx, |app, _, cx| {
            app.work_mut().panel = false;
            app.notice.problem = None;
            app.layout.sidebar_width = sidebar;
            app.notice.settle();
            cx.notify();
        })
        .unwrap();
}

// A press between the buttons or beside the text of the composer goes to it.
fn composer_takes_a_press(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let dock = handle
        .update(cx, |app, _, _| app.project_mut().dock.take())
        .unwrap();
    COMPOSER.take();
    draw(handle, cx);
    let actions = *COMPOSER.take().last().unwrap();
    for at in [
        // Between the model and Send, then in the edge below the buttons.
        point(
            actions.left() + actions.size.width * 0.7,
            actions.center().y,
        ),
        point(actions.center().x, actions.bottom() + px(2.)),
    ] {
        handle
            .update(cx, |app, w, cx| {
                w.focus(&app.focus, cx);
                assert!(!app.editor.focused(w, cx));
            })
            .unwrap();
        click(handle, cx, at, 1);
        handle
            .update(cx, |app, w, cx| {
                assert!(app.editor.focused(w, cx), "{at:?} did not reach the text");
            })
            .unwrap();
    }
    handle
        .update(cx, |app, _, _| app.project_mut().dock = dock)
        .unwrap();
}

pub fn measure_composer(items: Rects, _: &mut gpui::Window, _: &mut gpui::App) {
    COMPOSER.set(items);
}

// The initial client width is already capped by the display. A 1024px
// desktop can still show the composer beside the editor without the sidebar.
fn short_cases(available: Pixels) -> impl Iterator<Item = (Pixels, bool, bool)> {
    [
        (px(1180.), true, true),
        (px(1024.), true, false),
        (px(1024.), false, true),
        (px(730.), true, false),
    ]
    .into_iter()
    .filter(move |(width, _, _)| *width <= available)
}

#[test]
fn short_trial_on_a_1024_display_keeps_split_and_compact_coverage() {
    assert_eq!(
        short_cases(px(1024.)).collect::<Vec<_>>(),
        [
            (px(1024.), true, false),
            (px(1024.), false, true),
            (px(730.), true, false)
        ]
    );
    assert_eq!(short_cases(px(1180.)).next(), Some((px(1180.), true, true)));
}

pub async fn short_layout(handle: WindowHandle<Axio>, available: Pixels, cx: &mut AsyncApp) {
    messages_move_nothing(handle, cx);
    composer_takes_a_press(handle, cx);
    handle
        .update(cx, |app, w, cx| {
            app.editor.raw.borrow_mut().insert("a follow-up");
            app.act(Command::Prompt(prompt::Command::QueueFollowUp), w, cx);
            app.act(
                Command::Files(files::Command::Open("wave.txt".into())),
                w,
                cx,
            );
            app.act(Command::Find(find::Command::ShowReplace), w, cx);
            assert!(app.find.surface.is_some() && app.find.replacement.is_some());
            app.manage = true;
            app.fail("Long file error. ".repeat(80));
            app.tell("Edits kept. ".repeat(30));
            app.work_mut().panel = true;
        })
        .unwrap();
    let mut saw_split = false;
    for (width, sidebar, split) in short_cases(available) {
        let viewport = gpui::size(width, px(470.));
        super::prepare_viewport(handle.into(), viewport, cx).await;
        for scale in [85, 100, 150] {
            handle
                .update(cx, |app, _, cx| {
                    app.layout.sidebar = sidebar;
                    app.set_text_size(crate::theme::TextSize::read(scale).unwrap());
                    cx.notify();
                })
                .unwrap();
            COMPOSER.take();
            draw(handle, cx);
            let page = PAGE.take();
            let composer = COMPOSER.take();
            let said = SAID.take();

            // Header, search, replace, chat options, workspace, terminal. The
            // error is between the last two if there is no composer to be
            // beside.
            let last = if split { 5 } else { 6 };
            assert!(page.len() > last);
            for r in &page {
                assert!(
                    r.top() >= px(0.) && r.bottom() <= viewport.height && r.size.height > px(0.),
                    "outside window at {scale}% {r:?}"
                );
            }
            assert!(page[last].size.height >= px(102.));
            if split {
                saw_split = true;
                assert_eq!(composer.len(), 3);
                assert!(!said.is_empty());
                for (above, below) in said.iter().zip(said.iter().chain(&composer).skip(1)) {
                    assert!(above.bottom() <= below.top(), "{said:?} {composer:?}");
                }
                for r in said.into_iter().chain(composer) {
                    assert!(
                        r.top() >= page[4].top()
                            && r.bottom() <= page[4].bottom()
                            && r.size.height >= px(30.),
                        "clipped beside the editor at {scale}% {r:?}"
                    );
                }
            } else {
                assert!(
                    composer.is_empty() && said.is_empty(),
                    "expected the editor to fill the pane"
                );
            }
        }
    }
    assert!(saw_split, "the display must fit a split workspace");
    long_question(handle, cx);
    long_address(handle, cx);
    eprintln!(
        "Short-window controls fit with Find, Replace, chat options, a queue, notifications and a terminal."
    );
}

pub fn measure_buttons(items: Rects, _: &mut gpui::Window, _: &mut gpui::App) {
    BUTTONS.set(items);
}

pub fn measure_decision(items: Rects, scroll: &gpui::ScrollHandle) {
    SCROLL.set((-scroll.offset().y, scroll.max_offset().y));
    DECISION.set(items);
}

/// Each of the two in an update of its own, as GPUI hands over a real mouse. Both
/// in one are the click of a screen reader.
pub fn click(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    position: gpui::Point<Pixels>,
    click_count: usize,
) {
    mouse(handle, cx, position, true, click_count);
    mouse(handle, cx, position, false, click_count);
    draw(handle, cx);
}

// Every button is inside the smallest window, below what there is to read.
fn all_reachable(text: Bounds<Pixels>, buttons: &[Bounds<Pixels>]) {
    for button in buttons {
        assert!(
            button.top() >= text.bottom()
                && button.bottom() <= px(470.)
                && button.left() >= px(0.)
                && button.right() <= px(730.),
            "clipped {button:?}"
        );
    }
}

// An address has no spaces to break it at, and the text can be large.
fn long_address(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let large = |cx: &mut AsyncApp, size| {
        handle
            .update(cx, |app, _, cx| {
                app.set_text_size(TextSize::read(size).unwrap());
                cx.notify();
            })
            .unwrap()
    };
    large(cx, 150);
    let address = format!("https://reef.example/{}", "tide".repeat(1000));
    let answers = vec![
        ("Sign in again", 1),
        ("Use another account", 2),
        ("Sign out", 3),
    ];
    let mut answer = question(handle, cx, "Keep waiting", "Open it?", &address, answers);
    draw(handle, cx);
    draw(handle, cx);
    let (panel, buttons) = (DECISION.take(), BUTTONS.take());
    assert_eq!((panel.len(), buttons.len()), (3, 4), "a part is missing");
    all_reachable(panel[1], &buttons);
    let total = SCROLL.get().1;
    assert!(total > px(0.), "the address went on outside the window");
    list_key(handle, cx, "end");
    assert_eq!(SCROLL.get(), (total, total));
    list_key(handle, cx, "escape");
    assert_eq!(answered(&mut answer), Some(None));
    large(cx, 100);
    draw(handle, cx);
}

fn long_question(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let title = "Review proposed change?";
    let detail = "Review this edit.\n".repeat(200);
    let answers = vec![("Discard and close", 1), ("Review changes", 2)];
    let mut answer = question(handle, cx, "Keep open", title, &detail, answers);
    draw(handle, cx);
    draw(handle, cx);
    let panel = DECISION.take();
    assert_eq!(
        panel.len(),
        3,
        "missing indication that the question scrolls"
    );
    let buttons = BUTTONS.take();
    assert_eq!(buttons.len(), 3);
    all_reachable(panel[1], &buttons);
    let behind = handle
        .read_with(cx, |app, _| app.grid_origin.get() + point(px(4.), px(4.)))
        .unwrap();
    click(handle, cx, behind, 1);
    assert!(answered(&mut answer).is_none());
    handle
        .update(cx, |app, w, _| assert!(!app.terminal_focus.is_focused(w)))
        .unwrap();
    list_key(handle, cx, "pagedown");
    let (current, total) = SCROLL.get();
    assert!(current > px(0.) && current < total);
    list_key(handle, cx, "end");
    assert_eq!(SCROLL.get(), (total, total));
    assert_eq!(
        BUTTONS.take(),
        buttons,
        "reading the last line moved the buttons"
    );
    list_key(handle, cx, "home");
    assert_eq!(SCROLL.get(), (px(0.), total));
    assert_eq!(DECISION.take().len(), 3);
    // The second click of a double one was meant for what was there before.
    std::thread::sleep(crate::question::READ);
    let review = BUTTONS.take()[2].center();
    click(handle, cx, review, 2);
    assert!(answered(&mut answer).is_none(), "a double click answered");
    click(handle, cx, review, 1);
    assert_eq!(answered(&mut answer), Some(Some(2)));
}
