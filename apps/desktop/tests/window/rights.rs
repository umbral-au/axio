//! A question whose answer gives an agent rights or deletes work is Axio's own
//! on every system, and a stray key does neither.
use super::clicks::{draw, press};
use super::list_key;
use crate::runner::front::{self, CHANGES};
use crate::{
    AskAgent, Axio, CloseProject, CloseWindow, Command, Commands, NextReview, PickSelected, Quit,
    StartChat, StopAgent, agent::Mode, chats, files, group, keys::hint, settings, turns,
};
use gpui::{
    AnyWindowHandle, AsyncApp, Context, KeyDownEvent, KeyUpEvent, Keystroke, PlatformInput, Window,
    WindowHandle,
};
use std::time::{Duration, Instant};

fn send(handle: WindowHandle<Axio>, cx: &mut AsyncApp, event: PlatformInput) {
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| w.dispatch_event(event, cx))
        .unwrap();
}

pub fn down(handle: WindowHandle<Axio>, cx: &mut AsyncApp, key: &'static str, is_held: bool) {
    let event = KeyDownEvent {
        keystroke: Keystroke::parse(key).unwrap(),
        is_held,
        prefer_character_input: false,
    };
    crate::runner::as_a_person(key);
    send(handle, cx, PlatformInput::KeyDown(event));
    crate::runner::went_down(key);
}

pub fn up(handle: WindowHandle<Axio>, cx: &mut AsyncApp, key: &'static str) {
    let keystroke = Keystroke::parse(key).unwrap();
    send(handle, cx, PlatformInput::KeyUp(KeyUpEvent { keystroke }));
    crate::runner::came_up(key);
}

/// Presses keys at the milliseconds given, from when they go down until they
/// come up. Only the first of them waits for a person's pace.
#[cfg(feature = "window-trial")]
pub fn timed(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    keys: &[(&'static str, u64, u64)],
    mut after: impl FnMut(usize, &mut AsyncApp),
) {
    crate::runner::as_a_person(keys[0].0);
    let start = Instant::now();
    let until = |ms| {
        std::thread::sleep(Duration::from_millis(ms).saturating_sub(start.elapsed()));
    };
    for (n, &(key, from, to)) in keys.iter().enumerate() {
        until(from);
        let keystroke = Keystroke::parse(key).unwrap();
        let event = KeyDownEvent {
            keystroke,
            is_held: false,
            prefer_character_input: false,
        };
        send(handle, cx, PlatformInput::KeyDown(event));
        crate::runner::went_down(key);
        until(to);
        up(handle, cx, key);
        after(n, cx);
    }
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
            app.act(Command::Turns(turns::Command::Access), w, cx);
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

// Return moves from search to the setting. Hold it down through a click
// that opens the question, so its eventual release cannot answer it.
fn ask_with_return(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, w, cx| {
            focus_prompt(app, w, cx);
            app.act(Command::Settings(settings::Command::Open), w, cx);
            let search = &app.settings_page().unwrap().search;
            let query = "what this chat may do";
            search.set(query, (15, "Search settings"), query.len(), "", cx);
        })
        .unwrap();
    draw(handle, cx);
    // A repeat that follows the keyboard to the result cannot choose it.
    down(handle, cx, "enter", false);
    draw(handle, cx);
    // X11 may pass a second down with no repeat flag.
    down(handle, cx, "enter", false);
    up(handle, cx, "enter");
    draw(handle, cx);
    hold(handle, cx, "enter", 3);
    draw(handle, cx);
    handle
        .update(cx, |app, w, cx| {
            assert!(app.settings_open() && !app.confirming);
            app.act(Command::Settings(settings::Command::Open), w, cx);
        })
        .unwrap();
    draw(handle, cx);
    down(handle, cx, "enter", false);
    draw(handle, cx);
    handle
        .update(cx, |app, w, cx| {
            assert!(
                app.page
                    .as_ref()
                    .unwrap()
                    .list
                    .focused_index(w, cx)
                    .is_some()
            );
            assert!(!app.confirming);
        })
        .unwrap();
    super::clicks::press(handle, cx, "setting-What this chat may do…");
    handle
        .update(cx, |app, w, _| {
            assert!(app.settings_page().is_some(), "Settings closed");
            assert!(app.confirming && w.has_active_prompt(), "nothing was asked");
        })
        .unwrap();
}

async fn answered(handle: WindowHandle<Axio>, key: &str, cx: &mut AsyncApp) {
    // How the question was when the key came, not when the time is up.
    let state = handle
        .update(cx, |_, w, cx| crate::decision::latest_state(w, cx))
        .unwrap();
    let end = Instant::now() + Duration::from_secs(3);
    while handle
        .read_with(cx, |app, _| app.confirming || app.closing)
        .unwrap()
    {
        assert!(
            Instant::now() < end,
            "the question stayed open after {key}. {state} The window really changed {} times.",
            CHANGES.get()
        );
        cx.background_executor()
            .timer(Duration::from_millis(5))
            .await;
    }
}

async fn chosen(handle: WindowHandle<Axio>, key: &str, cx: &mut AsyncApp) -> Option<Mode> {
    answered(handle, key, cx).await;
    handle
        .update(cx, |app, w, cx| {
            assert!(!w.has_active_prompt());
            assert!(app.editor.focused(w, cx), "the prompt lost the keyboard");
            assert_eq!(app.editor.text(), app.project().chat().note);
            app.project_mut().chat_mut().agent.access.take()
        })
        .unwrap()
}

// New chat can replace the chat without changing its index.
fn shown(app: &Axio) -> (usize, usize, chats::Added) {
    (
        app.index,
        app.project().selected,
        app.project().chat().added,
    )
}

// Try both questions while the chat is still eligible for reuse and another
// project is open. The next shortcut in the trial reuses this very slot.
pub(super) async fn keep_chat(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let (before, other) = handle
        .read_with(cx, |app, _| {
            assert!(app.project().chat().untouched());
            let other = group::homes(&app.projects)
                .find(|&i| i != app.index)
                .unwrap();
            (shown(app), other)
        })
        .unwrap();
    let heading = |i| format!("project-{i}");
    press(handle, cx, heading(other));
    assert_eq!(handle.read_with(cx, |app, _| app.index).unwrap(), other);
    press(handle, cx, heading(before.0));
    for question in [turns::Command::Access, turns::Command::WebSearch] {
        press(handle, cx, "commands");
        handle
            .update(cx, |app, w, cx| {
                app.field.set("new chat", (8, "Search commands"), 8, "", cx);
                app.update_picker(0, w, cx);
                assert!(matches!(
                    app.picker.as_ref().unwrap().choice(),
                    Some(Command::Chats(chats::Command::New))
                ));
                app.act(Command::Turns(question), w, cx);
                assert!(app.confirming && w.has_active_prompt() && app.picker.is_none());
            })
            .unwrap();
        draw(handle, cx);
        handle
            .update(cx, |_, w, cx| {
                assert!(!w.is_action_available(&StartChat, cx));
                assert!(!w.is_action_available(&Commands, cx));
                assert!(!w.is_action_available(&PickSelected, cx));
                w.dispatch_action(Box::new(StartChat), cx);
                w.dispatch_action(Box::new(Commands), cx);
                w.dispatch_action(Box::new(PickSelected), cx);
            })
            .unwrap();
        list_key(handle, cx, hint("cmd-n", "ctrl-n"));
        list_key(handle, cx, hint("cmd-shift-p", "ctrl-shift-p"));
        press(handle, cx, "commands");
        press(handle, cx, heading(other));
        press(handle, cx, "new");
        handle
            .update(cx, |app, w, _| {
                assert!(app.confirming && w.has_active_prompt() && app.picker.is_none());
                assert!(shown(app) == before && app.project().chat().untouched());
            })
            .unwrap();
        list_key(handle, cx, "escape");
        answered(handle, "escape", cx).await;
        handle
            .read_with(cx, |app, _| {
                assert!(shown(app) == before && app.project().chat().untouched());
            })
            .unwrap();
    }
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
    let before = handle.read_with(cx, |app, _| shown(app)).unwrap();
    let new_chat = super::clicks::drawn(handle, cx, &"new".into()).unwrap();
    ask(handle, cx);
    reach(cx, true);
    super::output::click(handle, cx, new_chat);
    list_key(handle, cx, crate::keys::hint("cmd-n", "ctrl-n"));
    handle
        .update(cx, |app, w, _| {
            assert!(app.confirming && w.has_active_prompt() && app.picker.is_none());
            assert!(shown(app) == before, "New chat reached past the question");
        })
        .unwrap();
}

// What an answer deletes for good is as safe from a stray key.
async fn deletes(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let path = handle
        .update(cx, |app, w, cx| {
            let path = app.project().root.join("wreck.txt");
            std::fs::write(&path, "old wreck\n").unwrap();
            app.act(
                Command::Files(files::Command::Open("wreck.txt".into())),
                w,
                cx,
            );
            let edited = "edit old wreck\n";
            assert!(app.document.recover(app.document.revision(), edited));
            path
        })
        .unwrap();
    // Nor does one close the window over the edits.
    for key in ["space", "enter", "escape"] {
        handle
            .update(cx, |app, w, cx| {
                assert!(!app.may_close(w, cx), "closed without asking");
                assert!(app.closing && w.has_active_prompt());
            })
            .unwrap();
        draw(handle, cx);
        hold(handle, cx, key, 0);
        answered(handle, key, cx).await;
        handle
            .update(cx, |app, w, _| {
                assert!(!w.has_active_prompt() && app.document.text().contains("edit "));
            })
            .unwrap();
    }
    // Whether the edits, then the file, are still there.
    let edits = |app: &Axio, _: &std::path::Path| app.document.text().contains("edit ");
    let file = |_: &Axio, path: &std::path::Path| path.exists();
    type Kept = fn(&Axio, &std::path::Path) -> bool;
    let questions: [(fn() -> Command, Kept); 2] = [
        (|| Command::Files(files::Command::Reload), edits),
        (
            || Command::Files(files::Command::DeleteRow("wreck.txt".into())),
            file,
        ),
    ];
    for (n, (command, kept)) in questions.into_iter().enumerate() {
        for key in ["space", "enter", "escape", "tab"] {
            handle
                .update(cx, |app, w, cx| {
                    app.act(command(), w, cx);
                    assert!(app.confirming && w.has_active_prompt(), "question {n}");
                })
                .unwrap();
            draw(handle, cx);
            hold(handle, cx, key, 0);
            if key == "tab" {
                hold(handle, cx, "space", 0);
            }
            answered(handle, key, cx).await;
            let left = handle.read_with(cx, |app, _| kept(app, &path)).unwrap();
            assert_eq!(left, key != "tab", "{key} on question {n}");
        }
    }
}

// The window comes back without a draw while it was behind another one, so only
// what watches for that can tell. A key that comes right after chooses nothing.
async fn comes_back(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    for key in ["space", "enter"] {
        ask(handle, cx);
        list_key(handle, cx, "tab");
        AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| {
                assert!(front::comes_back(w, cx), "nothing watches the window");
            })
            .unwrap();
        hold(handle, cx, key, 0);
        draw(handle, cx);
        handle
            .update(cx, |app, w, cx| {
                let state = crate::decision::latest_state(w, cx);
                assert!(app.confirming, "{key} answered. {state}");
                assert!(state.contains("Cancel"), "{state}");
            })
            .unwrap();
        list_key(handle, cx, "escape");
        assert!(chosen(handle, "escape", cx).await.is_none());
    }
}

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    menu(handle, cx);
    list_key(handle, cx, "escape");
    assert!(chosen(handle, "escape", cx).await.is_none());
    for (key, repeats) in [
        ("space", 0),
        ("enter", 0),
        ("space", 5),
        ("enter", 5),
        ("escape", 0),
    ] {
        ask(handle, cx);
        hold(handle, cx, key, repeats);
        assert!(chosen(handle, key, cx).await.is_none(), "{key} gave rights");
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
            assert!(chosen(handle, "escape", cx).await.is_none());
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
    // It leads back to the setting that asked, and another one to the prompt.
    answered(handle, "escape", cx).await;
    draw(handle, cx);
    handle
        .update(cx, |app, w, cx| {
            assert!(app.settings_open() && !w.has_active_prompt());
            let list = &app.page.as_ref().unwrap().list;
            assert!(list.focused_index(w, cx).is_some());
        })
        .unwrap();
    list_key(handle, cx, "escape");
    assert!(chosen(handle, "escape", cx).await.is_none());
    for (n, mode) in modes.into_iter().enumerate() {
        ask(handle, cx);
        for _ in 0..=n {
            list_key(handle, cx, "tab");
        }
        hold(handle, cx, "space", 0);
        assert!(
            chosen(handle, "space", cx).await == Some(mode),
            "answer {n}"
        );
    }
    comes_back(handle, cx).await;
    deletes(handle, cx).await;
    eprintln!("Rights passed. A stray key gave and deleted nothing. Each answer gave its own.");
}
