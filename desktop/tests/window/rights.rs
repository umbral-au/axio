//! A question whose answer gives an agent rights is Axio's own on every
//! system, and a stray key gives nothing.
use super::clicks::draw;
use super::list_key;
use crate::{
    AskAgent, Axio, CloseProject, CloseWindow, Command, Commands, NextReview, Quit, StartChat,
    StopAgent, agent::Mode, decision,
};
use gpui::{
    AnyWindowHandle, AsyncApp, Context, KeyDownEvent, KeyUpEvent, Keystroke, PlatformInput, Window,
    WindowHandle,
};
use std::time::{Duration, Instant};

/// Does `act` as the app people use on macOS and Windows does, where the
/// system shows most questions. The one that follows has to be Axio's own.
#[cfg(feature = "window-trial")]
pub fn shipped<R>(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    act: impl FnOnce(&mut Axio, &mut Window, &mut Context<Axio>) -> R,
) -> R {
    cx.update(decision::as_shipped);
    let done = handle.update(cx, act).unwrap();
    cx.update(decision::everywhere);
    done
}

fn send(handle: WindowHandle<Axio>, cx: &mut AsyncApp, event: PlatformInput) {
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| w.dispatch_event(event, cx))
        .unwrap();
}

fn down(handle: WindowHandle<Axio>, cx: &mut AsyncApp, key: &'static str, is_held: bool) {
    let event = KeyDownEvent {
        keystroke: Keystroke::parse(key).unwrap(),
        is_held,
        prefer_character_input: false,
    };
    send(handle, cx, PlatformInput::KeyDown(event));
}

fn up(handle: WindowHandle<Axio>, cx: &mut AsyncApp, key: &'static str) {
    let keystroke = Keystroke::parse(key).unwrap();
    send(handle, cx, PlatformInput::KeyUp(KeyUpEvent { keystroke }));
}

// Goes down, repeats for as long as it is held and comes up.
fn hold(handle: WindowHandle<Axio>, cx: &mut AsyncApp, key: &'static str, repeats: usize) {
    for n in 0..=repeats {
        down(handle, cx, key, n > 0);
    }
    up(handle, cx, key);
}

// In a narrow window the side pane covers the prompt, and the steps before
// these can leave it open.
fn focus_prompt(app: &mut Axio, w: &mut Window, cx: &mut Context<Axio>) {
    app.project_mut().dock = None;
    app.focus_editor(w, cx);
}

fn ask(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, w, cx| {
            focus_prompt(app, w, cx);
            app.act(Command::Access, w, cx);
            assert!(app.confirming, "nothing was asked");
            assert!(w.has_active_prompt(), "the system asked");
        })
        .unwrap();
    draw(handle, cx);
    handle
        .update(cx, |app, w, cx| {
            assert!(!app.editor.focused(w, cx), "the prompt kept the keyboard");
        })
        .unwrap();
}

// A shortcut takes the press that opens the question, so nothing in the window
// sees it, and the key stays down.
fn ask_with_return(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, w, cx| {
            focus_prompt(app, w, cx);
            app.act(Command::Settings, w, cx);
            app.field.set("what this chat may do", 8, 21, "", cx);
            app.update_picker(0, w, cx);
            assert_eq!(app.picker.as_ref().unwrap().total, 1);
        })
        .unwrap();
    draw(handle, cx);
    down(handle, cx, "enter", false);
    draw(handle, cx);
    handle
        .update(cx, |app, w, _| {
            assert!(app.picker.is_none(), "Return chose nothing");
            assert!(app.confirming && w.has_active_prompt(), "nothing was asked");
        })
        .unwrap();
}

async fn chosen(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> Option<Mode> {
    let end = Instant::now() + Duration::from_secs(3);
    while handle.read_with(cx, |app, _| app.confirming).unwrap() {
        assert!(Instant::now() < end, "the question stayed open");
        cx.background_executor()
            .timer(Duration::from_millis(5))
            .await;
    }
    handle
        .update(cx, |app, w, cx| {
            assert!(!w.has_active_prompt());
            assert!(app.editor.focused(w, cx), "the prompt lost the keyboard");
            assert_eq!(app.editor.text(), app.project().chat().note);
            app.project_mut().chat_mut().agent.access.take()
        })
        .unwrap()
}

// The Mac's menu stays usable while a question of Axio's own is open. What it
// asks for reaches the window through the element with the keyboard.
fn menu(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let commands: [fn() -> Box<dyn gpui::Action>; 8] = [
        || Box::new(AskAgent),
        || Box::new(StopAgent),
        || Box::new(StartChat),
        || Box::new(NextReview),
        || Box::new(Commands),
        || Box::new(CloseProject),
        || Box::new(CloseWindow),
        || Box::new(Quit),
    ];
    let reach = |cx: &mut AsyncApp, open: bool| {
        for command in commands {
            let command = command();
            handle
                .update(cx, |app, w, cx| {
                    let name = command.name();
                    assert_eq!(app.confirming, open, "after {name}");
                    assert_eq!(w.is_action_available(&*command, cx), !open, "{name}");
                    if open {
                        w.dispatch_action(command, cx);
                    }
                })
                .unwrap();
            draw(handle, cx);
        }
    };
    handle.update(cx, focus_prompt).unwrap();
    draw(handle, cx);
    reach(cx, false);
    let before = handle
        .read_with(cx, |app, _| (app.index, app.project().selected))
        .unwrap();
    ask(handle, cx);
    reach(cx, true);
    handle
        .update(cx, |app, w, _| {
            assert!(app.confirming && w.has_active_prompt() && app.picker.is_none());
            assert_eq!((app.index, app.project().selected), before);
        })
        .unwrap();
}

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    cx.update(decision::as_shipped);
    menu(handle, cx);
    list_key(handle, cx, "escape");
    assert!(chosen(handle, cx).await.is_none());
    for (key, repeats) in [
        ("space", 0),
        ("enter", 0),
        ("space", 5),
        ("enter", 5),
        ("escape", 0),
    ] {
        ask(handle, cx);
        hold(handle, cx, key, repeats);
        assert!(chosen(handle, cx).await.is_none(), "{key} gave rights");
    }
    let modes = [Mode::ReadOnly, Mode::Review, Mode::Alone];
    // Nor does a key that is held on an answer, or that was already down when
    // the keyboard came to it.
    for key in ["space", "enter"] {
        // X11 does not mark a repeated press, and the first takes a while.
        for (early, marked) in [(false, true), (true, true), (true, false)] {
            ask(handle, cx);
            if early {
                down(handle, cx, key, false);
            }
            for _ in 0..modes.len() {
                list_key(handle, cx, "tab");
            }
            if early {
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
                down(handle, cx, key, marked);
                up(handle, cx, key);
            } else {
                hold(handle, cx, key, 5);
            }
            draw(handle, cx);
            handle
                .update(cx, |app, w, _| {
                    assert!(app.confirming && w.has_active_prompt(), "{key} answered");
                })
                .unwrap();
            list_key(handle, cx, "escape");
            assert!(chosen(handle, cx).await.is_none());
        }
    }
    // Nor one that was down before there was a question at all.
    ask_with_return(handle, cx);
    for _ in 0..modes.len() {
        list_key(handle, cx, "tab");
    }
    cx.background_executor()
        .timer(Duration::from_millis(150))
        .await;
    down(handle, cx, "enter", false);
    up(handle, cx, "enter");
    draw(handle, cx);
    handle
        .update(cx, |app, w, _| {
            assert!(app.confirming && w.has_active_prompt(), "it answered");
        })
        .unwrap();
    list_key(handle, cx, "escape");
    assert!(chosen(handle, cx).await.is_none());
    for (n, mode) in modes.into_iter().enumerate() {
        ask(handle, cx);
        for _ in 0..=n {
            list_key(handle, cx, "tab");
        }
        hold(handle, cx, "space", 0);
        assert!(chosen(handle, cx).await == Some(mode), "answer {n}");
    }
    #[cfg(feature = "window-trial")]
    cx.update(decision::everywhere);
    eprintln!("Rights passed. A stray key gave none, and each answer gave its own.");
}
