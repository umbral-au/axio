//! The tip of a control and the movement of the sidebar, with real presses and keys.
use super::interaction::{self, draw};
use super::keyboard::command;
use super::pictures::act;
use super::{AnyWindowHandle, AsyncApp, Axio, Command, WindowHandle, list_key, px};
use crate::keys::{self, hint};
use crate::runner::stand_in::{Turn, until};
use crate::runner::{drawn, drawn_each, press};
use crate::{chats, files, project::Dock, turns};
use gpui::{Bounds, ElementId, Pixels, PlatformInput, Point, point};
use std::time::{Duration, Instant};

async fn wait(cx: &mut AsyncApp, time: Duration) {
    cx.background_executor().timer(time).await;
}

fn place(handle: WindowHandle<Axio>, cx: &mut AsyncApp, id: &str) -> Bounds<Pixels> {
    let id = ElementId::from(id.to_owned());
    drawn(handle, cx, &id).unwrap_or_else(|| panic!("{id:?} is not drawn"))
}

fn is_drawn(handle: WindowHandle<Axio>, cx: &mut AsyncApp, id: &str) -> bool {
    drawn(handle, cx, &ElementId::from(id.to_owned())).is_some()
}

fn send(handle: WindowHandle<Axio>, cx: &mut AsyncApp, events: Vec<PlatformInput>) {
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| {
            for event in events {
                w.dispatch_event(event, cx);
            }
        })
        .unwrap();
}

fn move_to(handle: WindowHandle<Axio>, cx: &mut AsyncApp, position: Point<Pixels>) {
    let moved = gpui::MouseMoveEvent {
        position,
        ..Default::default()
    };
    send(handle, cx, vec![PlatformInput::MouseMove(moved)]);
    draw(handle, cx);
}

fn typing(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> bool {
    handle
        .update(cx, |app, w, cx| app.editor.focused(w, cx))
        .unwrap()
}

fn type_prompt(handle: WindowHandle<Axio>, cx: &mut AsyncApp, text: &str) {
    handle
        .update(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            app.editor.raw.borrow_mut().insert(text);
        })
        .unwrap();
}

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    // Chat 1 is on screen. Chat 0 becomes empty again, and 2 waits beside them.
    for note in ["Watch the tide", "Name the harbours", "Count the gulls"] {
        act(handle, cx, Command::Chats(chats::Command::New));
        type_prompt(handle, cx, note);
    }
    act(handle, cx, Command::Chats(chats::Command::Show(1, 1)));
    handle
        .update(cx, |app, _, _| {
            let chats = &mut app.projects[1].work.chats;
            assert_eq!(chats.len(), 3);
            chats[0].note.clear();
        })
        .unwrap();
    tips(handle, cx).await;
    label(handle, cx).await;
    #[cfg(not(axio_appkit))]
    latest(handle, cx).await;
    under_a_question(handle, cx).await;
    under_a_request(handle, cx).await;
    movement(handle, cx).await;
    eprintln!("Names passed.");
}

async fn tips(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let height = AnyWindowHandle::from(handle)
        .update(cx, |_, w, _| w.viewport_size().height)
        .unwrap();
    // The words are written out here, so that a tip which leaves its keys out is seen.
    for (id, below, name, keys) in [
        ("files", true, "Files", hint("⌘1", "Ctrl+1")),
        ("hide", true, "Hide sidebar", hint("⌘B", "Ctrl+B")),
        ("settings", false, "Settings", hint("⌘,", "Ctrl+,")),
    ] {
        let control = place(handle, cx, id);
        let tip = tip_comes(handle, cx, id, control.center()).await;
        assert!(!tip.intersects(&control), "the tip of {id} covers it");
        assert_eq!(tip.top() > control.bottom(), below, "{id}");
        assert!(tip.left() >= px(0.) && tip.bottom() <= height, "{id}");
        place(handle, cx, &format!("tip-name {name}"));
        place(handle, cx, &format!("tip-keys {keys}"));
    }
    buttons(handle, cx).await;
    // It names a key only where the keyboard is in a place that hears it.
    let sends = |cx: &mut AsyncApp| {
        draw(handle, cx);
        let ask = Command::Turns(turns::Command::Ask);
        handle
            .read_with(cx, |_, cx| keys::shown(&ask, cx).is_some())
            .unwrap()
    };
    assert!(typing(handle, cx) && sends(cx));
    act(handle, cx, Command::Commands);
    assert!(!sends(cx), "a list sends the draft behind it");
    list_key(handle, cx, "escape");
    assert!(typing(handle, cx) && sends(cx));
    move_to(handle, cx, point(px(600.), px(300.)));
    eprintln!("Tips passed.");
}

/// A picture says what it does, and a text only which keys do the same. A text without keys says it all.
async fn buttons(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let files = || Command::Files(files::Command::Toggle);
    act(handle, cx, files());
    says(handle, cx, "close-dock", "Hide workspace dock", None).await;
    act(handle, cx, Command::Chats(chats::Command::Search));
    in_field(handle, cx).await;
    says(handle, cx, "cancel", "Cancel", Some("Escape")).await;
    let archived = place(handle, cx, "archived").center();
    move_to(handle, cx, archived);
    wait(cx, Duration::from_millis(700)).await;
    assert!(
        !is_drawn(handle, cx, "tip"),
        "a text without keys has a tip"
    );
    act(handle, cx, Command::CancelField);
    act(handle, cx, files());
    // The name is the text that is there now.
    let draft = |cx: &mut AsyncApp, text: &str| {
        handle
            .update(cx, |app, _, _| {
                app.projects[0].chat_mut().note = text.into()
            })
            .unwrap();
    };
    draft(cx, "Mind the ebb");
    act(handle, cx, Command::Chats(chats::Command::Project(0)));
    let open = hint("⌘O", "Ctrl+O");
    says(handle, cx, "choose", "Move draft to project…", Some(open)).await;
    // The empty Send says both keys of the box. On the button itself Return sends whatever it does in
    // the box, so the tip says where they count.
    let both = hint(
        "In the message box: Return sends, Shift+Return for a new line",
        "In the message box: Enter sends, Shift+Enter for a new line",
    );
    act(handle, cx, Command::Chats(chats::Command::Show(1, 0)));
    // Where these words stand beside Send already, a tip would only repeat them.
    let long = |cx: &mut AsyncApp| {
        let hint = drawn(handle, cx, &"send-hint".into());
        hint.is_some_and(|at| at.size.width > px(150.))
    };
    let window = AnyWindowHandle::from(handle);
    let before = window.update(cx, |_, w, _| w.viewport_size()).unwrap();
    if long(cx) {
        let send = place(handle, cx, "send-empty").center();
        move_to(handle, cx, send);
        wait(cx, Duration::from_millis(700)).await;
        assert!(!is_drawn(handle, cx, "tip"), "a tip repeats the hint");
        // While Git writes nothing can be sent, and nothing stands beside it.
        let writes = |cx: &mut AsyncApp, now| {
            handle
                .update(cx, |app, _, _| app.project_mut().changes.git_writing = now)
                .unwrap();
            draw(handle, cx);
        };
        writes(cx, true);
        assert!(drawn(handle, cx, &"send-hint".into()).is_none());
        says(handle, cx, "send-empty", both, None).await;
        writes(cx, false);
    }
    let small = gpui::size(px(730.), before.height);
    crate::runner::prepare_viewport(window, small, cx).await;
    assert!(!long(cx), "a small window has room for the long hint");
    says(handle, cx, "send-empty", both, None).await;
    // The line below the box says whether Axio asks before it sends.
    let (tip, send) = (place(handle, cx, "tip"), place(handle, cx, "send-empty"));
    assert!(tip.bottom() < send.top(), "{tip:?}, {send:?}");
    crate::runner::prepare_viewport(window, before, cx).await;
    // Above Send, a tip would cover the end of a draft while somebody reads it once more.
    act(handle, cx, Command::Chats(chats::Command::Show(1, 1)));
    let send = place(handle, cx, "send").center();
    move_to(handle, cx, send);
    wait(cx, Duration::from_millis(700)).await;
    assert!(!is_drawn(handle, cx, "tip"), "a tip covers the draft");
    draft(cx, "");
    handle
        .update(cx, |app, w, cx| app.focus_editor(w, cx))
        .unwrap();
    draw(handle, cx);
    let path = hint("⇧⌘M", "Ctrl+Shift+M");
    says(handle, cx, "insert-path", "Insert file path", Some(path)).await;
}

/// The button that comes while somebody reads further up. On a Mac the conversation gets the wheel from
/// the system and not from here.
#[cfg(not(axio_appkit))]
async fn latest(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let mut turn = Turn::new(handle, "review", cx);
    let text = "The gulls follow the boats home.\n\n".repeat(80);
    turn.says(
        serde_json::json!({"type":"item.completed","id":1,"stop":null,
        "item":{"type":"message","text":text}}),
    );
    until(handle, cx, "the reply", |app| {
        let last = app.project().chat().agent.history.last();
        last.is_some_and(|answer| answer.text.contains("gulls"))
    })
    .await;
    let position = place(handle, cx, "conversation").center();
    move_to(handle, cx, position);
    let wheel = gpui::ScrollEvent {
        position,
        delta: gpui::ScrollDelta::Pixels(point(px(0.), px(300.))),
        ..Default::default()
    };
    send(handle, cx, vec![PlatformInput::Scroll(wheel)]);
    // Only a frame says how far up it is, and in a still window none comes by itself.
    draw(handle, cx);
    until(handle, cx, "the place further up", |app| {
        app.transcript.events.latest().is_some()
    })
    .await;
    let keys = hint("⇧⌘L", "Ctrl+Shift+L");
    says(
        handle,
        cx,
        "latest-reply",
        "Jump to latest reply",
        Some(keys),
    )
    .await;
    turn.leave(handle, cx);
    eprintln!("The tip of Latest passed.");
}

/// Rests the pointer on a control until its tip comes, which is not at once. macOS can tell a hidden
/// window where the real pointer is, and that ends the wait for a tip. Only there it comes back.
async fn tip_comes(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    id: &str,
    position: Point<Pixels>,
) -> Bounds<Pixels> {
    move_to(handle, cx, position);
    let start = Instant::now();
    let mut moves = 1;
    assert!(!is_drawn(handle, cx, "tip"), "{id} has a tip at once");
    loop {
        wait(cx, Duration::from_millis(50)).await;
        let (there, waited) = (is_drawn(handle, cx, "tip"), start.elapsed().as_millis());
        if there {
            eprintln!("The tip of {id} came after {waited} ms and {moves} moves.");
            return place(handle, cx, "tip");
        }
        assert!(waited < 5000, "{id} has no tip after {moves} moves");
        if cfg!(target_os = "macos") && waited > 700 * moves {
            move_to(handle, cx, position);
            moves += 1;
        }
    }
}

/// The tip of a control, as it is written here.
async fn says(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    id: &str,
    name: &str,
    keys: Option<&str>,
) {
    let control = place(handle, cx, id).center();
    tip_comes(handle, cx, id, control).await;
    place(handle, cx, &format!("tip-name {name}"));
    if let Some(keys) = keys {
        place(handle, cx, &format!("tip-keys {keys}"));
    }
}

/// The field takes the keyboard a frame after it opened, and its keys are known in the one after that.
pub(super) async fn in_field(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    // Only on Linux does a hidden window get that frame, so this does what it would.
    #[cfg(not(target_os = "linux"))]
    handle
        .update(cx, |app, w, cx| {
            w.focus(&gpui::Focusable::focus_handle(&app.field.view, cx), cx);
            app.field.focus_text();
            cx.notify();
        })
        .unwrap();
    for _ in 0..100 {
        wait(cx, Duration::from_millis(20)).await;
        draw(handle, cx);
        let there = handle.update(cx, |app, w, cx| app.field.focused(w, cx));
        if there.unwrap() {
            return draw(handle, cx);
        }
    }
    panic!("the field never got the keyboard");
}

/// A label without a command has the same tip, and it goes with a press, a turn of the wheel and the chat.
async fn label(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let show = |n| Command::Chats(chats::Command::Show(1, n));
    let away = point(px(600.), px(300.));
    act(handle, cx, Command::Chats(chats::Command::Manage));
    let label = place(handle, cx, "no-session");
    let position = label.center();
    let press = gpui::MouseDownEvent {
        position,
        click_count: 1,
        ..Default::default()
    };
    let wheel = gpui::ScrollEvent {
        position,
        delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-8.))),
        ..Default::default()
    };
    let ends = [
        ("a press", Some(PlatformInput::MouseDown(press))),
        ("the wheel", Some(PlatformInput::Scroll(wheel))),
        ("another chat", None),
    ];
    for (what, event) in ends {
        move_to(handle, cx, away);
        let tip = tip_comes(handle, cx, "the label", position).await;
        assert!(!tip.intersects(&label), "the tip covers its label");
        if let Some(event) = event {
            send(handle, cx, vec![event]);
        } else {
            // The label of the next chat is drawn in the same place, under a pointer that rests.
            handle
                .update(cx, |app, w, cx| {
                    app.act(show(2), w, cx);
                    app.manage = true;
                })
                .unwrap();
        }
        draw(handle, cx);
        assert!(is_drawn(handle, cx, "no-session"), "{what}");
        assert!(!is_drawn(handle, cx, "tip"), "the tip outlived {what}");
        let up = gpui::MouseUpEvent {
            position,
            click_count: 1,
            ..Default::default()
        };
        send(handle, cx, vec![PlatformInput::MouseUp(up)]);
    }
    move_to(handle, cx, away);
    act(handle, cx, show(1));
    eprintln!("The tip of a label passed.");
}

/// A question that comes by itself ends a tip in its own first frame.
async fn under_a_question(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let files = place(handle, cx, "files").center();
    tip_comes(handle, cx, "files", files).await;
    let answers = vec![("Close", ())];
    let answer = handle
        .update(cx, |_, w, cx| {
            let title = "Close the harbour?";
            Box::pin(crate::decision::ask(title, "", answers, w, cx))
        })
        .unwrap();
    draw(handle, cx);
    assert!(!is_drawn(handle, cx, "tip"), "a tip lies over a question");
    list_key(handle, cx, "escape");
    assert_eq!(answer.await, None);
    draw(handle, cx);
    eprintln!("A question over a tip passed.");
}

/// No tip comes over a request, and nothing moves beside one.
async fn under_a_request(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let mut turn = Turn::new(handle, "review", cx);
    turn.says(command(1));
    until(handle, cx, "the request", |app| {
        app.project().chat().agent.asks().is_some()
    })
    .await;
    move_to(handle, cx, point(px(600.), px(300.)));
    let files = place(handle, cx, "files").center();
    move_to(handle, cx, files);
    wait(cx, Duration::from_millis(700)).await;
    assert!(!is_drawn(handle, cx, "tip"), "a tip lies over a request");
    cx.update(|cx| cx.set_reduce_motion(false));
    draw(handle, cx);
    let there = place(handle, cx, "hide");
    for _ in 0..2 {
        act(handle, cx, Command::Sidebar);
    }
    assert_eq!(place(handle, cx, "hide"), there, "it moves over a request");
    cx.update(|cx| cx.set_reduce_motion(true));
    turn.leave(handle, cx);
    eprintln!("A request without tips passed.");
}

/// Clicks on something and says where these are in the very next frame, in which a movement begins. A slow
/// computer can be past its end one frame later.
fn first_frame<const N: usize>(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    id: &str,
    then: [&'static str; N],
) -> [Option<Bounds<Pixels>>; N] {
    let position = place(handle, cx, id).center();
    let down = gpui::MouseDownEvent {
        position,
        click_count: 1,
        ..Default::default()
    };
    let up = gpui::MouseUpEvent {
        position,
        click_count: 1,
        ..Default::default()
    };
    send(
        handle,
        cx,
        vec![PlatformInput::MouseDown(down), PlatformInput::MouseUp(up)],
    );
    drawn_each(handle, cx, then.map(ElementId::from))
}

async fn movement(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    draw(handle, cx);
    let there = place(handle, cx, "hide");
    let open = |cx: &mut AsyncApp| handle.read_with(cx, |app, _| app.layout.sidebar).unwrap();
    // Trials, and everybody who asks for less movement, see the end at once.
    press(handle, cx, "hide");
    assert!(!open(cx));
    act(handle, cx, Command::Sidebar);
    assert_eq!(place(handle, cx, "hide"), there);
    press(handle, cx, "hide");
    wait(cx, Duration::from_millis(50)).await;
    cx.update(|cx| cx.set_reduce_motion(false));
    draw(handle, cx);
    let page = place(handle, cx, "files");
    let [moving, files] = first_frame(handle, cx, "reopen", ["hide", "files"]);
    assert!(open(cx));
    assert!(moving.unwrap().left() < there.left(), "nothing moves");
    assert_eq!(files, Some(page), "the page moves");
    // A press on the way counts, and once.
    press(handle, cx, "files");
    let dock = handle.read_with(cx, |app, _| app.project().dock).unwrap();
    assert!(dock == Some(Dock::Files));
    wait(cx, Duration::from_millis(400)).await;
    draw(handle, cx);
    assert_eq!(place(handle, cx, "hide"), there);
    let dock = handle.read_with(cx, |app, _| app.project().dock).unwrap();
    assert!(dock == Some(Dock::Files));
    // On its way out it still covers the button that brings it back.
    let slid = Duration::from_millis(400);
    let [hide, button, sidebar] =
        first_frame(handle, cx, "hide", ["hide", "reopen", "sidebar-gone"]);
    assert!(!open(cx) && hide.is_none());
    let (button, sidebar) = (button.unwrap(), sidebar.unwrap());
    let covered = button.center();
    assert!(
        sidebar.right() > button.right(),
        "{sidebar:?} leaves {button:?} free"
    );
    interaction::click(handle, cx, covered, 1);
    assert!(!open(cx), "a press went through the sidebar");
    wait(cx, slid).await;
    draw(handle, cx);
    interaction::click(handle, cx, covered, 1);
    assert!(open(cx), "the sidebar stayed in the way");
    // Its button comes in with it. A fast computer draws again before that is inside the window.
    wait(cx, slid).await;
    draw(handle, cx);
    press(handle, cx, "hide");
    assert!(!open(cx), "Hide left the sidebar open");
    cx.update(|cx| cx.set_reduce_motion(true));
    draw(handle, cx);
    eprintln!("Movement passed.");
}
