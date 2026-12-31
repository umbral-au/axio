// Stops turns with a click and with the shortcut, whose question a second press
// answers. Nobody can take back an approval, a message or a command, so the keys
// after the shortcut must do none of that. Most turns are made up, see
// `stand_in`, and end when a step says so.
use super::access::{answer, next_question};
use super::interaction::{FRONT, click, draw, hold, wait_for_answer};
use super::keyboard::{Kept, asked, command, named, question, settled, walk};
use super::names::in_field;
use super::{AsyncApp, Axio, Command, WindowHandle, list_key};
use crate::runner::stand_in::{Turn, act, mouse, ready, room, until};
use crate::runner::{drawn, front::LOOKED, prepare_viewport, press};
use crate::{StopAgent, chats, files, terminal, turns};
use gpui::{AnyWindowHandle, Focusable, MouseButton, Pixels, PlatformInput, Point, px};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::{Duration, Instant};

const DRAFT: &str = "Low tide words";
const ASKS: &str = "Stop this turn?";

/// What somebody can press after the shortcut without a stop, and whether they
/// had a look at the question before.
const KEYS: [(bool, &[&str]); 4] = [
    (true, &["enter"]),
    (true, &["space"]),
    (true, &["tab", "tab", "enter"]),
    (false, &["tab", "enter", "space", "escape"]),
];

async fn wait(cx: &AsyncApp, ms: u64) {
    let timer = cx.background_executor().timer(Duration::from_millis(ms));
    timer.await;
}

fn target(app: &Axio) -> Option<u64> {
    app.project().chat().agent.target()
}

fn works(app: &Axio) -> bool {
    target(app).is_some()
}

fn runs(app: &Axio) -> bool {
    app.project().chat().agent.running()
}

fn queued(app: &Axio) -> usize {
    app.project().chat().follow_ups.len()
}

fn is<T>(handle: WindowHandle<Axio>, cx: &AsyncApp, what: impl Fn(&Axio) -> T) -> T {
    handle.read_with(cx, |app, _| what(app)).unwrap()
}

fn dispatch(handle: WindowHandle<Axio>, cx: &mut AsyncApp, event: PlatformInput) {
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| w.dispatch_event(event, cx))
        .unwrap();
}

fn right(handle: WindowHandle<Axio>, cx: &mut AsyncApp, position: Point<Pixels>, down: bool) {
    let (button, click_count) = (MouseButton::Right, 1);
    let event = if down {
        PlatformInput::MouseDown(gpui::MouseDownEvent {
            button,
            position,
            click_count,
            ..Default::default()
        })
    } else {
        PlatformInput::MouseUp(gpui::MouseUpEvent {
            button,
            position,
            click_count,
            ..Default::default()
        })
    };
    dispatch(handle, cx, event);
}

/// The shortcut goes down or comes up, and the next frame shows what it did.
fn shortcut(handle: WindowHandle<Axio>, cx: &mut AsyncApp, down: Option<bool>) {
    key(handle, cx, crate::keys::hint("cmd-.", "ctrl-."), down);
}

fn key(handle: WindowHandle<Axio>, cx: &mut AsyncApp, key: &'static str, down: Option<bool>) {
    let keystroke = gpui::Keystroke::parse(key).unwrap();
    let event = match down {
        Some(is_held) => PlatformInput::KeyDown(gpui::KeyDownEvent {
            keystroke,
            is_held,
            prefer_character_input: false,
        }),
        None => PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke }),
    };
    dispatch(handle, cx, event);
    draw(handle, cx);
}

fn modifiers(handle: WindowHandle<Axio>, cx: &mut AsyncApp, control: bool, alt: bool) {
    let event = gpui::ModifiersChangedEvent {
        modifiers: gpui::Modifiers {
            control,
            alt,
            ..Default::default()
        },
        capslock: Default::default(),
    };
    dispatch(handle, cx, PlatformInput::ModifiersChanged(event));
}

/// Presses it once. X11 takes a press right after a release for a repeat.
async fn tap(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    shortcut(handle, cx, Some(false));
    shortcut(handle, cx, None);
    wait(cx, 150).await;
}

fn asks(handle: WindowHandle<Axio>, cx: &mut AsyncApp, title: &str) -> bool {
    handle
        .update(cx, |app, w, cx| {
            app.confirming && w.has_active_prompt() && crate::decision::latest_title(cx) == title
        })
        .unwrap()
}

fn to_stop(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let stop = cx.update(turns::stop::focus);
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| w.focus(&stop, cx))
        .unwrap();
    draw(handle, cx);
    let there = AnyWindowHandle::from(handle).update(cx, |_, w, _| stop.is_focused(w));
    assert!(there.unwrap(), "Stop is not on screen");
}

pub(super) fn to_box(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, w, cx| app.focus_editor(w, cx))
        .unwrap();
    draw(handle, cx);
}

pub(super) fn to_file(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, w, cx| {
            w.focus(&app.document.view.focus_handle(cx), cx)
        })
        .unwrap();
    draw(handle, cx);
}

pub(super) fn to_shell(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, w, cx| w.focus(&app.terminal_focus, cx))
        .unwrap();
    draw(handle, cx);
}

/// Writes as somebody who dictates, and waits until the app has heard of it.
async fn write(handle: WindowHandle<Axio>, cx: &mut AsyncApp, text: &str) {
    handle
        .update(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            assert!(app.editor.insert(app.editor.draft_stamp(), text));
        })
        .unwrap();
    until(handle, cx, "the draft", |app| {
        app.project().chat().note == app.editor.text()
    })
    .await;
}

async fn begins(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> Turn {
    let turn = Turn::new(handle, "review", cx);
    until(handle, cx, "the turn", works).await;
    turn
}

fn empty(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, _, _| {
            app.project_mut().chat_mut().follow_ups.clear();
            app.editor.select_all();
            app.editor.raw.borrow_mut().insert("");
            app.capture();
            app.notice.settle();
        })
        .unwrap();
    draw(handle, cx);
}

/// The chat is as it was before a turn that is made up.
async fn clean(handle: WindowHandle<Axio>, cx: &mut AsyncApp, turn: Option<Turn>) {
    empty(handle, cx);
    if let Some(turn) = turn {
        ends(handle, cx, turn).await;
    }
    handle
        .update(cx, |app, _, _| {
            app.project_mut().chat_mut().agent = Default::default()
        })
        .unwrap();
    draw(handle, cx);
}

/// The turn is over by itself, and the app removes its folder.
async fn ends(handle: WindowHandle<Axio>, cx: &mut AsyncApp, mut turn: Turn) {
    turn.says(json!({"type":"turn.ended","outcome":"completed"}));
    turn.engine.unlock().unwrap();
    let folder = turn.dir.clone();
    // Its process has no file open any more. Windows can keep a folder for one.
    drop(turn);
    let over = |app: &Axio| !runs(app) && !folder.exists();
    until(handle, cx, "the end of the turn", over).await;
    // The next frame shows where the keyboard went.
    draw(handle, cx);
}

/// Opens a file beside the chat. A narrow window has no room for the sidebar then.
fn open(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, _, _| app.layout.sidebar = false)
        .unwrap();
    let tide = files::Command::Open("tide.txt".into());
    act(handle, cx, Command::Files(tide));
    let beside = handle.update(cx, |app, w, _| app.project().editing() && app.has_chat(w));
    assert!(beside.unwrap(), "the file is not beside the chat");
}

/// Types a command in a terminal that fills the window, and does not run it.
pub(super) async fn types(handle: WindowHandle<Axio>, cx: &mut AsyncApp, line: &str) {
    if is(handle, cx, |app| app.work().shell().is_none()) {
        handle
            .update(cx, |app, w, cx| app.show_terminal(w, cx))
            .unwrap();
        // What is typed before the shell reads it is on screen twice for a while.
        keys(handle, cx, "echo low-tide\r");
        shows(handle, cx, "low-tide").await;
        act(handle, cx, Command::Terminal(terminal::Command::Expand));
    }
    to_shell(handle, cx);
    keys(handle, cx, line);
    until(handle, cx, "the typed command", |app| {
        let shell = Kept::now(app).shell.unwrap();
        shell.trim_end().ends_with(line)
    })
    .await;
}

fn keys(handle: WindowHandle<Axio>, cx: &mut AsyncApp, text: &str) {
    handle
        .update(cx, |app, w, cx| app.send_keys(text.as_bytes(), w, cx))
        .unwrap();
}

/// Waits until a command has written this line.
async fn shows(handle: WindowHandle<Axio>, cx: &mut AsyncApp, words: &str) {
    until(handle, cx, words, |app| {
        let shell = Kept::now(app).shell.unwrap();
        shell.lines().any(|line| line.trim() == words)
    })
    .await;
    settled(handle, cx).await;
}

/// Closes the file and the terminal.
pub(super) async fn shut(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, _, _| {
            app.layout.sidebar = true;
            app.project_mut().dock = None;
        })
        .unwrap();
    let shell = is(handle, cx, |app| app.work().terminals.current());
    if let Some(id) = shell.filter(|_| is(handle, cx, |app| app.work().shell().is_some())) {
        act(handle, cx, Command::Terminal(terminal::Command::Close(id)));
        if is(handle, cx, |app| app.confirming) {
            answer(handle, cx, 1).await;
        }
        handle
            .update(cx, |app, _, _| {
                (app.work_mut().panel, app.work_mut().expanded) = (false, false);
            })
            .unwrap();
    }
    to_box(handle, cx);
}

/// What is open in front, and the text in its field or in the one of the sidebar.
type Front = (Option<String>, bool, bool);

fn front(app: &Axio) -> Front {
    let text = front_is_open(app).then(|| app.field.text());
    (text, app.input.is_some(), app.page.is_some())
}

/// All that a key could change by mistake, and where the keyboard is.
async fn all(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
) -> (
    (Kept, Front),
    usize,
    Option<u64>,
    Option<u64>,
    Option<gpui::FocusHandle>,
) {
    let kept = if is(handle, cx, |app| app.work().shell().is_some()) {
        settled(handle, cx).await
    } else {
        is(handle, cx, Kept::now)
    };
    let asks = |app: &Axio| app.project().chat().agent.asks().map(|(_, it)| it);
    let (queue, turn, request) = is(handle, cx, |app| (queued(app), target(app), asks(app)));
    let keyboard = AnyWindowHandle::from(handle).update(cx, |_, w, cx| w.focused(cx));
    let kept = (kept, is(handle, cx, front));
    (kept, queue, turn, request, keyboard.unwrap())
}

// Whatever comes after the shortcut is for its question. The turn goes on, and
// the keyboard comes back to where it was.
async fn harmless(handle: WindowHandle<Axio>, cx: &mut AsyncApp, place: &str) {
    let before = all(handle, cx).await;
    assert!(before.2.is_some(), "{place}: no turn");
    for (looked, keys) in KEYS {
        let case = format!("{place}: {keys:?}, after a look: {looked}");
        let mut tries = 0;
        loop {
            LOOKED.set(looked);
            let start = Instant::now();
            tap(handle, cx).await;
            assert!(asks(handle, cx, ASKS), "{case}: it did not ask");
            let mut late = false;
            for key in keys {
                assert!(asks(handle, cx, ASKS), "{case}: gone before {key}");
                let answers = matches!(*key, "enter" | "space");
                hold(handle, cx, key, if answers { 3 } else { 0 });
                draw(handle, cx);
                // This computer was too slow for a Tab without a look.
                late = !looked && *key == "tab" && start.elapsed() >= crate::question::READ;
                if late {
                    list_key(handle, cx, "escape");
                    break;
                }
            }
            LOOKED.set(true);
            wait_for_answer(handle, cx).await;
            // What a key opens or sends can come a moment later. Only a frame
            // tells the app where the keyboard went, and on macOS and Windows a
            // hidden window gets none by itself.
            wait(cx, 30).await;
            draw(handle, cx);
            assert_eq!(all(handle, cx).await, before, "{case}");
            if !late {
                break;
            }
            tries += 1;
            assert!(tries < 5, "{case}: Tab never came soon enough");
        }
    }
}

// Two presses stop the turn, and nothing else happens. The second one can be
// held for long.
async fn stops(handle: WindowHandle<Axio>, cx: &mut AsyncApp, place: &str) {
    let mut before = all(handle, cx).await;
    LOOKED.set(false);
    tap(handle, cx).await;
    assert!(asks(handle, cx, ASKS), "{place}: it did not ask");
    shortcut(handle, cx, Some(false));
    LOOKED.set(true);
    until(handle, cx, "the second press to stop it", |app| !works(app)).await;
    for _ in 0..5 {
        shortcut(handle, cx, Some(true));
        let again = AnyWindowHandle::from(handle).update(cx, |_, w, _| w.has_active_prompt());
        assert!(!again.unwrap(), "{place}: a held key asked again");
    }
    shortcut(handle, cx, None);
    before.2 = None;
    assert_eq!(all(handle, cx).await, before, "{place}");
}

async fn message_box(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    write(handle, cx, DRAFT).await;
    let turn = begins(handle, cx).await;
    to_box(handle, cx);
    harmless(handle, cx, "the message box").await;
    // The box has the keyboard again, but Return counts there only after a look.
    wait(cx, 750).await;
    list_key(handle, cx, "enter");
    assert_eq!(is(handle, cx, queued), 1, "the draft was not for Return");

    // One waits already, and Queue comes after the button that shows it.
    write(handle, cx, DRAFT).await;
    list_key(handle, cx, "tab");
    list_key(handle, cx, "tab");
    harmless(handle, cx, "Queue").await;
    list_key(handle, cx, "space");
    assert_eq!(is(handle, cx, queued), 2, "the keyboard was not on Queue");
    write(handle, cx, DRAFT).await;
    stops(handle, cx, "the message box").await;
    clean(handle, cx, Some(turn)).await;
}

async fn file(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let turn = begins(handle, cx).await;
    open(handle, cx);
    let before = is(handle, cx, |app| app.document.text());
    to_file(handle, cx);
    harmless(handle, cx, "a file").await;
    list_key(handle, cx, "enter");
    let after = is(handle, cx, |app| app.document.text());
    assert_ne!(after, before, "the file did not have the keyboard");
    list_key(handle, cx, crate::keys::hint("cmd-z", "ctrl-z"));
    // The app hears of it a moment later.
    wait(cx, 30).await;
    stops(handle, cx, "a file").await;
    assert_eq!(is(handle, cx, |app| app.document.text()), before);
    clean(handle, cx, Some(turn)).await;
    shut(handle, cx).await;
}

// Return runs what is typed there. The shell gets Ctrl+. itself, so on the other
// systems the shortcut comes from Stop in the header.
async fn shell(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let turn = begins(handle, cx).await;
    types(handle, cx, "echo ebb-tide").await;
    if !cfg!(target_os = "macos") {
        to_stop(handle, cx);
    }
    harmless(handle, cx, "a large terminal").await;
    stops(handle, cx, "a large terminal").await;
    // The line about it goes with the next key, and the terminal grows. A shell
    // that hears of both at once draws its prompt again, before the output.
    handle.update(cx, |app, _, _| app.notice.settle()).unwrap();
    settled(handle, cx).await;
    to_shell(handle, cx);
    list_key(handle, cx, "enter");
    shows(handle, cx, "ebb-tide").await;
    clean(handle, cx, Some(turn)).await;
    shut(handle, cx).await;
}

// Somebody can write in front of the chat while an agent works. The question
// comes above that at once, and the text stays whatever the answer is.
async fn in_front(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let mut lost = Vec::new();
    for place in ["a commit message", "a list over Settings", "a chat's name"] {
        let turn = begins(handle, cx).await;
        writes_in(handle, cx, place).await;
        let before = all(handle, cx).await;
        assert!(before.0.1.0.is_some(), "{place}: nothing is open");
        LOOKED.set(true);
        shortcut(handle, cx, Some(false));
        assert!(asks(handle, cx, ASKS), "{place}: it did not ask at once");
        shortcut(handle, cx, None);
        list_key(handle, cx, "escape");
        wait_for_answer(handle, cx).await;
        wait(cx, 150).await;
        draw(handle, cx);
        if all(handle, cx).await == before {
            harmless(handle, cx, place).await;
            stops(handle, cx, place).await;
        } else {
            lost.push(place);
        }
        handle
            .update(cx, |app, w, cx| {
                if app.picker.is_some() {
                    app.dismiss_picker(w, cx);
                }
                app.close_page(w, cx);
                app.act(Command::CancelField, w, cx);
            })
            .unwrap();
        clean(handle, cx, Some(turn)).await;
    }
    assert!(lost.is_empty(), "the shortcut closed {lost:?}");
    over_a_page(handle, cx).await;
}

// Stop closes a page, and then nothing may stay in front without the keyboard.
// The next Return would be for the message box behind it.
async fn over_a_page(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let settings = || Command::Settings(crate::settings::Command::Open);
    let activity = || Command::Activity(crate::activity::Command::List);
    for (page, front) in [
        (settings(), Command::Commands),
        (activity(), Command::Commands),
        (settings(), Command::Chats(chats::Command::Search)),
    ] {
        write(handle, cx, DRAFT).await;
        let turn = begins(handle, cx).await;
        to_box(handle, cx);
        let mut before = all(handle, cx).await;
        for stops in [false, true] {
            act(handle, cx, page.clone());
            act(handle, cx, front.clone());
            assert!(is(handle, cx, |app| app.page.is_some()));
            assert!(is(handle, cx, front_is_open));
            LOOKED.set(true);
            tap(handle, cx).await;
            assert!(asks(handle, cx, ASKS), "it did not ask");
            if stops {
                tap(handle, cx).await;
                until(handle, cx, "the second press to stop it", |app| !works(app)).await;
                before.2 = None;
            } else {
                list_key(handle, cx, "escape");
            }
            wait_for_answer(handle, cx).await;
            draw(handle, cx);
            assert_eq!(all(handle, cx).await, before, "stops: {stops}");
        }
        clean(handle, cx, Some(turn)).await;
    }
}

// A Return in Quick open can wait until all files were looked through. After the
// shortcut the file must not open by itself and take the next key.
async fn waits_for_files(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    open(handle, cx);
    shut(handle, cx).await;
    for (asked, when) in [
        (true, "while it asks"),
        (true, "after Escape"),
        (false, "without a turn"),
    ] {
        let turn = if asked {
            Some(begins(handle, cx).await)
        } else {
            None
        };
        act(handle, cx, Command::Files(files::Command::QuickOpen));
        for key in ["t", "i", "d", "e"] {
            list_key(handle, cx, key);
        }
        // This folder is looked through too soon, so the step says when it is.
        let looks = |app: &mut Axio, _: &mut gpui::Window, _: &mut gpui::Context<Axio>| {
            let list = app.picker.as_mut().unwrap();
            assert!(list.loading.replace(Default::default()).is_some());
        };
        handle.update(cx, looks).unwrap();
        list_key(handle, cx, "enter");
        let waits = |app: &Axio| app.picker.as_ref().unwrap().pending_open.is_some();
        assert!(is(handle, cx, waits), "Return does not wait");
        let found = |cx: &mut AsyncApp| {
            handle
                .update(cx, |app, w, cx| {
                    app.picker.as_mut().unwrap().loading = None;
                    app.finish_pending_open(w, cx);
                })
                .unwrap();
            draw(handle, cx);
        };
        let before = all(handle, cx).await;
        assert_eq!(before.0.1.0.as_deref(), Some("tide"));
        LOOKED.set(true);
        tap(handle, cx).await;
        assert_eq!(asks(handle, cx, ASKS), asked, "{when}");
        if when == "while it asks" {
            found(cx);
        }
        if asked {
            list_key(handle, cx, "escape");
            wait_for_answer(handle, cx).await;
            wait(cx, 30).await;
            draw(handle, cx);
        }
        if when != "while it asks" {
            found(cx);
        }
        assert_eq!(all(handle, cx).await, before, "{when}");
        let close = |app: &mut Axio, w: &mut gpui::Window, cx: &mut gpui::Context<Axio>| {
            app.dismiss_picker(w, cx)
        };
        handle.update(cx, close).unwrap();
        clean(handle, cx, turn).await;
    }
}

fn front_is_open(app: &Axio) -> bool {
    app.picker.is_some() || app.input.is_some()
}

async fn writes_in(handle: WindowHandle<Axio>, cx: &mut AsyncApp, place: &str) {
    const TEXT: &str = "Name the reefs";
    to_box(handle, cx);
    match place {
        "a commit message" => handle
            .update(cx, |app, w, cx| {
                let back = app.leave_list(w, cx).unwrap();
                app.show_list(crate::changes::CommitMessage::default(), "", back, w, cx);
                let field = (28, "Commit message");
                app.field.set(TEXT, field, TEXT.len(), "", cx);
            })
            .unwrap(),
        "a list over Settings" => {
            let settings = crate::settings::Command::Open;
            act(handle, cx, Command::Settings(settings));
            act(handle, cx, Command::Shortcuts);
            handle
                .update(cx, |app, w, cx| {
                    app.field
                        .set("n", (18, "Search keyboard shortcuts"), 1, "", cx);
                    app.update_picker(0, w, cx);
                })
                .unwrap();
        }
        _ => {
            act(handle, cx, Command::Chats(chats::Command::Rename));
            in_field(handle, cx).await;
            let set = |app: &mut Axio, _: &mut gpui::Window, cx: &mut gpui::Context<Axio>| {
                app.field.set(TEXT, (5, "Chat name"), TEXT.len(), "", cx);
            };
            handle.update(cx, set).unwrap();
        }
    }
    draw(handle, cx);
}

fn yes(number: u64, asks: bool) -> Value {
    if asks {
        json!({"request":number,"answers":[{"options":[1]}]})
    } else {
        json!({"request":number,"allow":true})
    }
}

// The keyboard is on the button that allows something, long enough for it to
// count.
async fn approval(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let mut turn = begins(handle, cx).await;
    for (number, asks) in [(1, false), (2, true)] {
        turn.says(if asks {
            question(number)
        } else {
            command(number)
        });
        until(handle, cx, "the request", asked(Some(number))).await;
        if asks {
            handle
                .update(cx, |app, w, cx| w.focus(&app.card.choices, cx))
                .unwrap();
            ready(handle, cx).await;
            list_key(handle, cx, "2");
        }
        walk(handle, cx, if asks { 2 } else { 3 });
        ready(handle, cx).await;
        harmless(handle, cx, "the button that allows it").await;
        assert_eq!(turn.answer(number), None);
        ready(handle, cx).await;
        list_key(handle, cx, "enter");
        until(handle, cx, "the answer", asked(None)).await;
        let yes = Some(yes(number, asks));
        assert_eq!(turn.answer(number), yes, "it had not the keyboard");
    }

    // The shortcut answers no other question, not even one before a command.
    let mut long = command(3);
    long["action"] = "make low\n".repeat(30).trim_end().into();
    turn.says(long);
    until(handle, cx, "the long command", asked(Some(3))).await;
    let run = is(handle, cx, target).unwrap();
    press(handle, cx, "review-action");
    ready(handle, cx).await;
    press(handle, cx, named("approve-open", run, 3));
    answers_nothing(handle, cx).await;
    assert_eq!(turn.answer(3), None, "the shortcut allowed it");
    act(handle, cx, Command::Turns(turns::Command::Stop));
    assert!(asks(handle, cx, ASKS));
    list_key(handle, cx, "escape");
    wait_for_answer(handle, cx).await;
    clean(handle, cx, Some(turn)).await;

    act(handle, cx, Command::Turns(turns::Command::Access));
    answers_nothing(handle, cx).await;
}

async fn answers_nothing(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let title = cx.update(|cx| crate::decision::latest_title(cx).to_owned());
    assert!(title != ASKS && asks(handle, cx, &title), "{title}");
    for _ in 0..3 {
        tap(handle, cx).await;
        assert!(asks(handle, cx, &title), "the shortcut answered: {title}");
    }
    list_key(handle, cx, "escape");
    wait_for_answer(handle, cx).await;
}

// The first press can go on for as long as it likes.
async fn held(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let turn = begins(handle, cx).await;
    let x11 = cx.update(|cx| cx.compositor_name() == "X11");
    let still = |cx: &mut AsyncApp, why: &str| {
        assert!(asks(handle, cx, ASKS), "{why} answered it");
        assert!(is(handle, cx, works), "{why} stopped the turn");
    };
    shortcut(handle, cx, Some(false));
    for _ in 0..20 {
        shortcut(handle, cx, Some(true));
        still(cx, "a repeat with a mark");
    }
    // Only macOS says for sure which press is a repeat, and nothing else.
    if !cfg!(target_os = "macos") {
        for _ in 0..20 {
            shortcut(handle, cx, Some(false));
            still(cx, "a repeat without a mark");
        }
    }
    if x11 {
        for _ in 0..20 {
            shortcut(handle, cx, None);
            shortcut(handle, cx, Some(false));
            still(cx, "a repeat in two parts");
        }
        // GPUI drops the release before a repeat, unless the two come apart.
        shortcut(handle, cx, None);
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(400) {
            shortcut(handle, cx, Some(false));
            still(cx, "a repeat after one in two parts");
            wait(cx, 20).await;
        }
    }
    if !cfg!(target_os = "macos") {
        // With Alt it is another shortcut, whose repeat comes in two parts.
        modifiers(handle, cx, true, true);
        key(handle, cx, "ctrl-alt-.", None);
        key(handle, cx, "ctrl-alt-.", Some(false));
        still(cx, "a repeat with Alt");
        wait(cx, 150).await;
        modifiers(handle, cx, true, false);
        shortcut(handle, cx, Some(false));
        still(cx, "a repeat once Alt came up");
    }
    // Ctrl comes up for a moment while the period stays down.
    for control in [false, true] {
        modifiers(handle, cx, control, false);
        wait(cx, 150).await;
    }
    shortcut(handle, cx, Some(true));
    still(cx, "a repeat with a mark once Ctrl came up");
    shortcut(handle, cx, None);
    wait(cx, 150).await;
    shortcut(handle, cx, Some(false));
    until(handle, cx, "a new press to stop it", |app| !works(app)).await;
    shortcut(handle, cx, None);
    clean(handle, cx, Some(turn)).await;

    // Another window can have got the release.
    let turn = begins(handle, cx).await;
    tap(handle, cx).await;
    for front in [false, true] {
        FRONT.set(front);
        draw(handle, cx);
    }
    if !cfg!(target_os = "macos") {
        tap(handle, cx).await;
        still(cx, "a key from before another window");
    }
    tap(handle, cx).await;
    until(handle, cx, "the press after it to stop it", |app| {
        !works(app)
    })
    .await;
    clean(handle, cx, Some(turn)).await;
}

// AppKit asks the window about a key with Command before it asks the menu. The
// question has to take each one there, or nobody could tell a repeat.
#[cfg(target_os = "macos")]
async fn from_appkit(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    unsafe extern "C" {
        fn axio_trial_shortcut(repeats: bool) -> bool;
    }
    // SAFETY: the trial runs on the main thread and holds nothing of the app here.
    let took = |repeats| unsafe { axio_trial_shortcut(repeats) };
    let turn = begins(handle, cx).await;
    to_box(handle, cx);
    assert!(took(false), "the menu got the first press");
    draw(handle, cx);
    for _ in 0..5 {
        assert!(asks(handle, cx, ASKS) && is(handle, cx, works));
        assert!(took(true), "the menu got a repeat");
        draw(handle, cx);
    }
    assert!(took(false), "the menu got the second press");
    until(handle, cx, "AppKit’s key to stop it", |app| !works(app)).await;
    clean(handle, cx, Some(turn)).await;
}

// A held Return from the read-only list must not choose Stop, even once the
// user has found the row. A new press asks the same question as the menu.
async fn stop_in_commands(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    act(handle, cx, Command::Shortcuts);
    crate::runner::down(handle, cx, "enter", false);
    act(handle, cx, Command::Commands);
    handle
        .update(cx, |app, w, cx| {
            app.field.set("stop", (8, "Search commands"), 4, "", cx);
            app.update_picker(0, w, cx);
            assert!(matches!(
                app.picker.as_ref().unwrap().choice(),
                Some(Command::Turns(turns::Command::Stop))
            ));
        })
        .unwrap();
    draw(handle, cx);
    crate::runner::read_list(handle, cx);
    crate::runner::down(handle, cx, "enter", true);
    assert!(!asks(handle, cx, ASKS));
    if cx.update(|cx| cx.compositor_name()) == "X11" {
        crate::runner::down(handle, cx, "enter", false);
        assert!(!asks(handle, cx, ASKS));
    }
    crate::runner::up(handle, cx, "enter");
    assert!(is(handle, cx, works));
    list_key(handle, cx, "enter");
    next_question(handle, cx, ASKS).await;
    list_key(handle, cx, "escape");
    wait_for_answer(handle, cx).await;
    assert!(is(handle, cx, works));
    assert_eq!(is(handle, cx, |app| app.field.text()), "stop");
    list_key(handle, cx, "escape");
}

// Whoever gets to Stop with the keyboard, or chooses it in the menu, is asked.
async fn asks_first(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    write(handle, cx, DRAFT).await;
    let turn = begins(handle, cx).await;
    stop_in_commands(handle, cx).await;
    for way in ["enter", "space", "menu"] {
        to_stop(handle, cx);
        let before = all(handle, cx).await;
        if way == "menu" {
            AnyWindowHandle::from(handle)
                .update(cx, |_, w, cx| w.dispatch_action(Box::new(StopAgent), cx))
                .unwrap();
            next_question(handle, cx, ASKS).await;
        } else {
            hold(handle, cx, way, 0);
            draw(handle, cx);
        }
        assert!(asks(handle, cx, ASKS), "{way} did not ask");
        list_key(handle, cx, "enter");
        wait_for_answer(handle, cx).await;
        assert_eq!(all(handle, cx).await, before, "{way}");
    }
    // Tab and Return stop it, as they answer every question.
    to_box(handle, cx);
    tap(handle, cx).await;
    list_key(handle, cx, "tab");
    list_key(handle, cx, "enter");
    until(handle, cx, "Return to stop it", |app| !works(app)).await;
    let kept = is(handle, cx, |app| (queued(app), app.editor.text()));
    assert_eq!(kept, (0, DRAFT.into()));
    clean(handle, cx, Some(turn)).await;
}

// A click leaves the keyboard where it is. If that was on Stop itself, which goes
// with the turn, neither a file beside the chat nor a terminal that fills the
// window gets the next Return.
async fn keyboard(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    for (large, on_stop) in [(false, false), (false, true), (true, false), (true, true)] {
        let turn = begins(handle, cx).await;
        if large {
            types(handle, cx, "echo neap-tide").await;
        } else {
            open(handle, cx);
            to_file(handle, cx);
        }
        let kept = settled(handle, cx).await;
        if on_stop {
            to_stop(handle, cx);
        }
        wait(cx, 750).await;
        let stop = if large { "stop-head" } else { "stop" };
        let at = drawn(handle, cx, &stop.into()).expect(stop).center();
        click(handle, cx, at, 1);
        draw(handle, cx);
        assert!(!is(handle, cx, works), "the click did not stop it");
        ends(handle, cx, turn).await;
        let place = handle.update(cx, |app, w, cx| {
            let places = [
                ("the box", app.editor.focused(w, cx)),
                ("the file", app.document.focused(w, cx)),
                ("the terminal", app.terminal_focus.is_focused(w)),
                ("nothing", app.focus.is_focused(w)),
            ];
            places.into_iter().find(|(_, here)| *here).map(|it| it.0)
        });
        let expected = match (large, on_stop) {
            (false, false) => "the file",
            (true, false) => "the terminal",
            (false, true) => "the box",
            (true, true) => "nothing",
        };
        assert_eq!(place.unwrap(), Some(expected));
        if on_stop {
            list_key(handle, cx, "enter");
        }
        assert_eq!(settled(handle, cx).await, kept, "large: {large}");
        clean(handle, cx, None).await;
        shut(handle, cx).await;
    }
}

fn told(handle: WindowHandle<Axio>, cx: &AsyncApp, text: &str) {
    assert_eq!(is(handle, cx, |app| app.notice.text.clone()), text);
}

// Which clicks on Stop do nothing.
async fn wrong_clicks(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let turn = begins(handle, cx).await;
    let goes_on = |cx: &mut AsyncApp, why: &str| {
        let asks = AnyWindowHandle::from(handle).update(cx, |_, w, _| w.has_active_prompt());
        assert!(!asks.unwrap() && is(handle, cx, works), "{why}");
    };
    let at = drawn(handle, cx, &"stop".into()).unwrap().center();
    wait(cx, 750).await;
    // Another page is over the chat, and its time starts again after that.
    act(
        handle,
        cx,
        Command::Activity(crate::activity::Command::List),
    );
    list_key(handle, cx, "escape");
    draw(handle, cx);
    for (count, why) in [(1, "an early click"), (2, "one more")] {
        click(handle, cx, at, count);
        goes_on(cx, why);
        told(handle, cx, "Click Stop again to stop this turn.");
    }
    wait(cx, 750).await;
    // Another button of the mouse presses nothing and takes no keyboard.
    to_box(handle, cx);
    right(handle, cx, at, true);
    right(handle, cx, at, false);
    mouse(handle, cx, at, true, 1);
    right(handle, cx, at, false);
    goes_on(cx, "the right button stopped it");
    let here = handle.update(cx, |app, w, cx| app.editor.focused(w, cx));
    assert!(here.unwrap(), "Stop took the keyboard");
    // These clicks began beside the button.
    let beside = at - gpui::point(gpui::px(0.), gpui::px(200.));
    click(handle, cx, beside, 1);
    for count in [2, 3] {
        click(handle, cx, at, count);
        goes_on(cx, "a run from elsewhere stopped it");
    }
    click(handle, cx, at, 1);
    assert!(!is(handle, cx, works), "the click did not stop it");
    told(handle, cx, STOPPING);
    clean(handle, cx, Some(turn)).await;
}

const STOPPING: &str = "Stopping this turn. What it has done stays.";

// The words about a stop go once its turn is over, wherever that is by then.
// Whatever Axio said since stays, and another turn neither keeps them nor
// brings them back.
async fn words_go_with_the_turn(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let stop = |cx: &mut AsyncApp| {
        act(handle, cx, Command::Turns(turns::Command::StopNow));
        told(handle, cx, STOPPING);
    };
    let turn = begins(handle, cx).await;
    stop(cx);
    wait(cx, 200).await;
    told(handle, cx, STOPPING);
    ends(handle, cx, turn).await;
    told(handle, cx, "");

    const COPIED: &str = "Reply copied";
    const PROBLEM: &str = "Could not reload.";
    let problem = |app: &Axio| app.notice.problem.clone();
    let turn = begins(handle, cx).await;
    stop(cx);
    handle.update(cx, |app, _, _| app.tell(COPIED)).unwrap();
    ends(handle, cx, turn).await;
    told(handle, cx, COPIED);
    let turn = begins(handle, cx).await;
    handle.update(cx, |app, _, _| app.fail(PROBLEM)).unwrap();
    stop(cx);
    ends(handle, cx, turn).await;
    told(handle, cx, "");
    assert_eq!(is(handle, cx, problem).as_deref(), Some(PROBLEM));
    act(handle, cx, Command::Dismiss);

    // The next turn runs before the app looks again.
    let turn = begins(handle, cx).await;
    let first = is(handle, cx, target);
    stop(cx);
    over_at_once(handle, cx, turn);
    let turn = Turn::new(handle, "review", cx);
    told(handle, cx, STOPPING);
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let (now, said) = is(handle, cx, |app| (target(app), app.notice.text.clone()));
        if now.is_some() && now != first && said.is_empty() {
            break;
        }
        assert!(
            Instant::now() < end,
            "after 10 s: turn {now:?} follows {first:?}, and Axio says {said:?}"
        );
        wait(cx, 5).await;
    }
    ends(handle, cx, turn).await;
    told(handle, cx, "");

    // Another chat came to the front without anybody's doing.
    let turn = begins(handle, cx).await;
    stop(cx);
    let from = handle
        .update(cx, |app, _, _| {
            let p = app.project_mut();
            let from = p.selected;
            p.new_chat();
            from
        })
        .unwrap();
    assert!(!is(handle, cx, runs));
    wait(cx, 200).await;
    told(handle, cx, STOPPING);
    ends(handle, cx, turn).await;
    told(handle, cx, "");
    handle
        .update(cx, |app, _, _| app.project_mut().choose_chat(from))
        .unwrap();

    // The project closed, and the turn is only in the list of those elsewhere.
    let turn = begins(handle, cx).await;
    stop(cx);
    handle
        .update(cx, |app, _, _| {
            let root = app.project().root.clone();
            let chat = std::mem::take(app.project_mut().chat_mut());
            app.returned.push(crate::meanwhile::Returned {
                root,
                linked: None,
                chat,
            });
        })
        .unwrap();
    wait(cx, 200).await;
    told(handle, cx, STOPPING);
    ends(handle, cx, turn).await;
    told(handle, cx, "");
    handle.update(cx, |app, _, _| app.returned.clear()).unwrap();
    clean(handle, cx, None).await;
}

/// The turn is over, and the app has read that but not looked around since.
fn over_at_once(handle: WindowHandle<Axio>, cx: &mut AsyncApp, mut turn: Turn) {
    turn.says(json!({"type":"turn.ended","outcome":"completed"}));
    turn.engine.unlock().unwrap();
    let folder = turn.dir.clone();
    drop(turn);
    let end = Instant::now() + Duration::from_secs(8);
    while !handle
        .update(cx, |app, _, _| {
            app.project_mut().chat_mut().agent.pump();
            !runs(app) && !folder.exists()
        })
        .unwrap()
    {
        assert!(Instant::now() < end, "the turn did not end");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Goes on clicking after one click, in the end with both buttons at once. The
/// right one makes the system count anew when the left one comes up, and either
/// of the two can come up first.
async fn click_on(handle: WindowHandle<Axio>, cx: &mut AsyncApp, at: Point<Pixels>) {
    for count in [2, 3] {
        click(handle, cx, at, count);
    }
    for (count, left_first) in [(4, true), (5, false)] {
        mouse(handle, cx, at, true, count);
        right(handle, cx, at, true);
        for left in [left_first, !left_first] {
            if left {
                mouse(handle, cx, at, false, 1);
            } else {
                right(handle, cx, at, false);
            }
        }
    }
    wait(cx, 30).await;
}

fn too_early(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> Point<Pixels> {
    let at = drawn(handle, cx, &"stop".into()).unwrap().center();
    click(handle, cx, at, 1);
    told(handle, cx, "Click Stop again to stop this turn.");
    at
}

// A request comes up where Stop was for somebody who clicked there too early and
// goes on clicking.
async fn clicks_on_a_card(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let mut turn = begins(handle, cx).await;
    for (number, asks) in [(1, false), (2, true)] {
        let at = too_early(handle, cx);
        turn.says(if asks {
            question(number)
        } else {
            command(number)
        });
        until(handle, cx, "the request", asked(Some(number))).await;
        if asks {
            handle
                .update(cx, |app, w, cx| w.focus(&app.card.choices, cx))
                .unwrap();
            ready(handle, cx).await;
            list_key(handle, cx, "2");
        }
        ready(handle, cx).await;
        if !asks {
            walk(handle, cx, 3);
        }
        let reads = |cx: &mut AsyncApp| {
            let reads = handle.update(cx, |app, w, cx| app.transcript.focused(w, cx));
            reads.unwrap()
        };
        assert!(!reads(cx), "the conversation had the keyboard before");
        ready(handle, cx).await;
        click_on(handle, cx, at).await;
        // The next key is for the button too, and does nothing there.
        assert!(reads(cx), "the keyboard is not in the conversation");
        list_key(handle, cx, "enter");
        wait(cx, 30).await;
        let waits = is(handle, cx, asked(Some(number)));
        assert!(
            waits && turn.answer(number).is_none(),
            "a click for Stop answered request {number}"
        );
        // The button that allows it is at that place, and takes a new click.
        ready(handle, cx).await;
        click(handle, cx, at, 1);
        until(handle, cx, "the answer", asked(None)).await;
        assert_eq!(turn.answer(number), Some(yes(number, asks)));
    }
    clean(handle, cx, Some(turn)).await;
}

// So does a list, whose rows can send too. In a low window it reaches down there.
async fn clicks_on_a_row(handle: WindowHandle<Axio>, usual: gpui::Size<Pixels>, cx: &mut AsyncApp) {
    prepare_viewport(handle.into(), gpui::size(usual.width, px(500.)), cx).await;
    write(handle, cx, DRAFT).await;
    let turn = begins(handle, cx).await;
    let at = too_early(handle, cx);
    act(handle, cx, Command::Commands);
    // Those that begin with it come first, so the row is far enough down.
    handle
        .update(cx, |app, w, cx| {
            app.field.set("n", (8, "Search commands"), 1, "", cx);
            app.update_picker(0, w, cx);
        })
        .unwrap();
    draw(handle, cx);
    let row = is(handle, cx, |app| {
        let list = app.picker.as_ref().unwrap();
        let name = |i: &usize| list.entries[*i].label == "Queue follow-up in this chat";
        let row = list.matches.iter().position(name).unwrap();
        // The person has scrolled it there.
        let place = list.scroll.bounds_for_item(row).unwrap();
        let mut offset = list.scroll.offset();
        offset.y = (at.y - place.center().y).clamp(-list.scroll.max_offset().y, px(0.));
        list.scroll.set_offset(offset);
        row
    });
    draw(handle, cx);
    is(handle, cx, |app| {
        let scroll = &app.picker.as_ref().unwrap().scroll;
        let mut place = scroll.bounds_for_item(row).unwrap();
        place.origin += scroll.offset();
        let shown = place.intersect(&scroll.bounds());
        assert!(
            shown.contains(&at),
            "{shown:?} is not where Stop was: {at:?}"
        );
    });
    click_on(handle, cx, at).await;
    is(handle, cx, |app| {
        assert!(queued(app) == 0 && app.picker.is_some(), "it chose the row");
    });
    click(handle, cx, at, 1);
    assert_eq!(
        is(handle, cx, queued),
        1,
        "the click did not choose the row"
    );
    clean(handle, cx, Some(turn)).await;
    prepare_viewport(handle.into(), usual, cx).await;
}

fn sends(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    act(handle, cx, Command::Turns(turns::Command::Ask));
}

// The turn ends while the question is open, and another one runs by then, which
// even asks for something. The second press was for the one before.
async fn next_turn(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let turn = begins(handle, cx).await;
    let first = is(handle, cx, target);
    tap(handle, cx).await;
    ends(handle, cx, turn).await;
    let mut turn = begins(handle, cx).await;
    turn.says(command(1));
    until(handle, cx, "the request", asked(Some(1))).await;
    let next = is(handle, cx, target);
    assert_ne!(next, first);
    assert!(asks(handle, cx, ASKS), "the question went with its turn");
    tap(handle, cx).await;
    wait_for_answer(handle, cx).await;
    wait(cx, 30).await;
    assert_eq!(is(handle, cx, target), next, "it stopped the next turn");
    assert!(is(handle, cx, asked(Some(1))) && turn.answer(1).is_none());
    told(handle, cx, "That turn has already ended.");
    clean(handle, cx, Some(turn)).await;
}

// No message leaves the queue while a question is open. If the turn ended before
// the second press, that press keeps the message back.
async fn queue(handle: WindowHandle<Axio>, cx: &mut AsyncApp, script: &PathBuf) {
    let reply = r#"{"replies":[[{"text":"High."},{"pause_ms":1500}]]}"#;
    std::fs::write(script, reply).unwrap();
    write(handle, cx, "Which tide is it?").await;
    sends(handle, cx);
    until(handle, cx, "the turn", works).await;
    write(handle, cx, "Which one is next?").await;
    sends(handle, cx);
    write(handle, cx, DRAFT).await;
    tap(handle, cx).await;
    assert!(asks(handle, cx, ASKS), "the turn was over too soon");
    until(handle, cx, "the end of the turn", |app| !runs(app)).await;
    tap(handle, cx).await;
    wait_for_answer(handle, cx).await;
    wait(cx, 300).await;
    told(
        handle,
        cx,
        "That turn has already ended. Its queue is paused.",
    );
    is(handle, cx, |app| {
        assert!(!runs(app), "the next message went");
        assert_eq!((queued(app), app.editor.text()), (1, DRAFT.into()));
    });
    empty(handle, cx);
}

// Stop comes up where Send was, and Send where Stop was. Somebody who goes on
// clicking there neither stops what they sent nor sends what they write next. The
// left button can come up while the right one is down, and then the system says
// that it was a single click.
async fn clicks(handle: WindowHandle<Axio>, cx: &mut AsyncApp, script: &PathBuf) {
    std::fs::write(script, r#"{"replies":[[{"pause_ms":20000}]]}"#).unwrap();
    write(handle, cx, "Which tide is it?").await;
    wait(cx, 750).await;
    let at = drawn(handle, cx, &"send".into()).unwrap().center();
    click(handle, cx, at, 1);
    until(handle, cx, "the turn", works).await;
    let stop = drawn(handle, cx, &"stop".into()).unwrap();
    assert!(stop.contains(&at), "{stop:?} is not at {at:?}");
    for count in [2, 3, 1] {
        click(handle, cx, at, count);
        assert!(is(handle, cx, works), "click {count} stopped what it sent");
    }
    write(handle, cx, DRAFT).await;
    wait(cx, 750).await;
    let at = stop.center();
    click(handle, cx, at, 1);
    until(handle, cx, "the turn to stop", |app| !runs(app)).await;
    draw(handle, cx);
    let send = drawn(handle, cx, &"send".into()).unwrap();
    assert!(send.contains(&at), "{send:?} is not at {at:?}");
    let still = |cx: &AsyncApp, what: &str| {
        is(handle, cx, |app| {
            assert!(!runs(app) && !app.confirming, "{what} sent it");
            assert_eq!(app.editor.text(), DRAFT, "{what}");
        });
    };
    // Send has only just come up. Only the clicks on Stop may keep these away.
    crate::runner::look();
    for count in 2..6 {
        wait(cx, 200).await;
        click(handle, cx, at, count);
        still(cx, "a click");
    }
    mouse(handle, cx, at, true, 6);
    right(handle, cx, at, true);
    mouse(handle, cx, at, false, 1);
    right(handle, cx, at, false);
    still(cx, "the left button of two");
    // A screen reader presses Send for its own sake.
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| {
            crate::question::reader_click(&"send".into(), at, w, cx)
        })
        .unwrap();
    assert!(is(handle, cx, runs), "Send did nothing");
    until(handle, cx, "the next turn", works).await;

    // The system counts anew for somebody who clicks again a little later.
    write(handle, cx, DRAFT).await;
    wait(cx, 750).await;
    click(handle, cx, at, 1);
    until(handle, cx, "the turn to stop", |app| !runs(app)).await;
    draw(handle, cx);
    crate::runner::look();
    click(handle, cx, at, 1);
    still(cx, "a click that was for Stop");
    told(handle, cx, "Click Send again.");
    wait(cx, 750).await;
    click(handle, cx, at, 2);
    assert!(is(handle, cx, runs), "Send went on doing nothing");
    until(handle, cx, "the last turn", works).await;
    act(handle, cx, Command::Turns(turns::Command::StopNow));
    until(handle, cx, "its end", |app| !runs(app)).await;
    empty(handle, cx);
}

// The click that brings the window back stops the turn that the button was for.
// macOS and Wayland mark its press. Windows sends the press before it says that
// the window is in front.
async fn first_click(handle: WindowHandle<Axio>, cx: &mut AsyncApp, script: &PathBuf) {
    let front = |cx: &mut AsyncApp, front| {
        FRONT.set(front);
        handle
            .update(cx, |app, w, cx| app.switched_window(w, cx))
            .unwrap();
    };
    let leave = |cx: &mut AsyncApp| {
        let stop = drawn(handle, cx, &"stop".into()).unwrap();
        front(cx, false);
        stop.center()
    };
    // Nothing is drawn before the click is over.
    let click = |cx: &mut AsyncApp, position, marked: bool| {
        if marked {
            front(cx, true);
        }
        let down = gpui::MouseDownEvent {
            position,
            click_count: 1,
            first_mouse: marked,
            ..Default::default()
        };
        dispatch(handle, cx, PlatformInput::MouseDown(down));
        if !marked {
            front(cx, true);
        }
        mouse(handle, cx, position, false, 1);
    };
    let goes_on = |cx: &mut AsyncApp, turn: Option<u64>, why: &str| {
        assert!(turn.is_some() && is(handle, cx, target) == turn, "{why}");
        told(handle, cx, "Click Stop again to stop this turn.");
    };
    let reply = r#"{"replies":[[{"pause_ms":2000},{"text":"High tide."}]]}"#;
    std::fs::write(script, reply).unwrap();
    for marked in [true, false] {
        write(handle, cx, "Which tide is it?").await;
        sends(handle, cx);
        until(handle, cx, "the turn", works).await;
        let first = is(handle, cx, target);
        let stop = leave(cx);
        click(cx, stop, marked);
        goes_on(cx, first, "a click where Send had just been");

        // The next turn begins while the window is behind another one.
        write(handle, cx, "Which one is next?").await;
        sends(handle, cx);
        wait(cx, 750).await;
        let stop = leave(cx);
        until(handle, cx, "the next turn", |app| {
            target(app).is_some_and(|turn| Some(turn) != first)
        })
        .await;
        let next = is(handle, cx, target);
        click(cx, stop, marked);
        goes_on(cx, next, "a click for the turn before");

        draw(handle, cx);
        wait(cx, 750).await;
        let stop = leave(cx);
        // A turn at work goes on drawing there.
        draw(handle, cx);
        click(cx, stop, marked);
        assert!(!is(handle, cx, works), "it did not count, {marked}");
        until(handle, cx, "the turn to stop", |app| !runs(app)).await;
        draw(handle, cx);
    }
}

pub async fn run(handle: WindowHandle<Axio>, target: gpui::Size<gpui::Pixels>, cx: &mut AsyncApp) {
    let start = Instant::now();
    let took = |what: &str| eprintln!("{} s: {what}", start.elapsed().as_secs());
    room(handle, target, cx).await;
    message_box(handle, cx).await;
    took("the message box");
    file(handle, cx).await;
    took("a file");
    shell(handle, cx).await;
    took("a terminal");
    in_front(handle, cx).await;
    waits_for_files(handle, cx).await;
    took("what somebody writes in front");
    approval(handle, cx).await;
    took("an approval");
    held(handle, cx).await;
    #[cfg(target_os = "macos")]
    from_appkit(handle, cx).await;
    asks_first(handle, cx).await;
    next_turn(handle, cx).await;
    took("a held key, and what asks");
    keyboard(handle, cx).await;
    wrong_clicks(handle, cx).await;
    words_go_with_the_turn(handle, cx).await;
    clicks_on_a_card(handle, cx).await;
    clicks_on_a_row(handle, target, cx).await;
    took("clicks on a turn that is made up");
    let script = PathBuf::from(std::env::var_os("AXIO_DEV_SCRIPT").unwrap());
    act(handle, cx, Command::Chats(chats::Command::New));
    write(handle, cx, "Which bay is this?").await;
    sends(handle, cx);
    answer(handle, cx, 2).await;
    until(handle, cx, "a reply", |app| !runs(app)).await;
    queue(handle, cx, &script).await;
    took("a queue");
    clicks(handle, cx, &script).await;
    took("clicks on Send and Stop");
    first_click(handle, cx, &script).await;
    took("all");
    eprintln!("Stopping passed.");
}
