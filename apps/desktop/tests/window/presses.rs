//! Presses of Return, and of the key that sends from everywhere, that were
//! meant for something else or come before the draft is whole. The native text
//! keeps such keys to itself, so it isn't tried here.
use super::access::until;
use super::interaction::draw;
use super::{AsyncApp, Axio, Command, WindowHandle, list_key, settings_page};
use crate::runner::{down, up};
use crate::{activity, chats, prompt, settings, turns};
use gpui::EntityInputHandler;
use std::time::Duration;

const SENDS: &str = crate::keys::hint("cmd-enter", "ctrl-enter");

async fn wait(cx: &mut AsyncApp, ms: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(ms))
        .await;
}

fn act(handle: WindowHandle<Axio>, cx: &mut AsyncApp, command: Command) {
    handle
        .update(cx, |app, w, cx| {
            app.act(command, w, cx);
            cx.notify();
        })
        .unwrap();
    draw(handle, cx);
}

fn sent(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> bool {
    handle
        .update(cx, |app, _, _| app.checking.take().is_some())
        .unwrap()
}

// GPUI makes a key of its own from a modifier that came up again.
fn tap(handle: WindowHandle<Axio>, cx: &mut AsyncApp, key: &'static str) {
    if key != "shift" {
        down(handle, cx, key, false);
        return up(handle, cx, key);
    }
    for now in [gpui::Modifiers::shift(), gpui::Modifiers::none()] {
        modifiers(handle, cx, now);
    }
}

fn modifiers(handle: WindowHandle<Axio>, cx: &mut AsyncApp, modifiers: gpui::Modifiers) {
    let event = gpui::ModifiersChangedEvent {
        modifiers,
        capslock: Default::default(),
    };
    gpui::AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| {
            w.dispatch_event(gpui::PlatformInput::ModifiersChanged(event), cx);
        })
        .unwrap();
}

fn said(handle: WindowHandle<Axio>, cx: &AsyncApp, start: &str) {
    handle
        .read_with(cx, |app, _| {
            let text = &app.notice.text;
            assert!(text.starts_with(start), "{text:?} instead of {start:?}");
        })
        .unwrap();
}

fn put(handle: WindowHandle<Axio>, cx: &mut AsyncApp, text: &str) {
    handle
        .update(cx, |app, w, cx| {
            let end = text.len();
            app.editor
                .set(text, (3, "Agent prompt"), end, "presses", cx);
            app.capture();
            app.focus_editor(w, cx);
            app.notice.settle();
            cx.notify();
        })
        .unwrap();
    draw(handle, cx);
}

/// Every step starts and ends with `text` in the message box of an idle chat.
pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let text = "lagoon draft two";
    super::history::wait_loaded(handle, cx).await;
    put(handle, cx, text);
    wait(cx, 800).await;
    choice(handle, cx).await;
    new_line(handle, cx, text).await;
    switch(handle, cx).await;
    rows(handle, cx).await;
    queue(handle, cx).await;
    link(handle, cx).await;
    unseen(handle, cx).await;
    another_app(handle, cx).await;
    button(handle, cx).await;
    opening(handle, cx, text).await;
    renaming(handle, cx).await;
    page(handle, cx).await;
    dictation(handle, cx).await;
    recovered(handle, cx, text).await;
    pictures(handle, cx, text).await;
    new_chats(handle, cx).await;
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.editor.text(), text);
            assert!(!app.confirming && app.notice.problem.is_none());
            assert!(!app.projects.iter().any(|p| p.work.running()));
        })
        .unwrap();
    eprintln!("Presses passed.");
}

fn pick(handle: WindowHandle<Axio>, cx: &mut AsyncApp, list: Command, row: &str) {
    if row == "Focus prompt" {
        handle
            .update(cx, |app, w, cx| w.focus(&app.chat_browser.focus, cx))
            .unwrap();
    }
    act(handle, cx, list);
    handle
        .update(cx, |app, w, cx| {
            app.field.set(row, (4, "Search"), row.len(), "", cx);
            app.update_picker(0, w, cx);
            let picker = app.picker.as_ref().unwrap();
            let first = &picker.entries[picker.matches[picker.selected]].label;
            assert_eq!(first, row);
            cx.notify();
        })
        .unwrap();
    draw(handle, cx);
}

// The press that chooses from a list goes on in the message box.
async fn choice(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    for (marked, other) in [
        (false, None),
        (true, None),
        // It doesn't say that the first one came up.
        (false, Some("shift")),
    ] {
        // Only X11 doesn't mark the repeats.
        if !marked && !x11(cx) {
            continue;
        }
        pick(handle, cx, Command::Commands, "Focus prompt");
        down(handle, cx, SENDS, false);
        draw(handle, cx);
        handle
            .update(cx, |app, w, cx| {
                assert!(app.picker.is_none() && app.editor.focused(w, cx));
            })
            .unwrap();
        if let Some(other) = other {
            tap(handle, cx, other);
        }
        wait(cx, 750).await;
        for _ in 0..3 {
            down(handle, cx, SENDS, marked);
            assert!(
                !sent(handle, cx),
                "a held key sent, marked {marked}, {other:?}"
            );
        }
        up(handle, cx, SENDS);
        wait(cx, 150).await;
        down(handle, cx, SENDS, false);
        up(handle, cx, SENDS);
        assert!(sent(handle, cx), "the next press was lost");
        wait(cx, 150).await;
    }
}

// GPUI loses the release of Return on X11 if Shift comes up in the same moment.
async fn new_line(handle: WindowHandle<Axio>, cx: &mut AsyncApp, text: &str) {
    if !x11(cx) {
        return;
    }
    for lost in ["shift-enter", "enter", SENDS] {
        put(handle, cx, text);
        wait(cx, 800).await;
        down(handle, cx, lost, false);
        assert_eq!(sent(handle, cx), lost != "shift-enter", "{lost}");
        wait(cx, 750).await;
        down(handle, cx, "enter", false);
        assert!(!sent(handle, cx), "a repeat of {lost} sent");
        // A key that X11 repeats has ended the repeats of the one before.
        tap(handle, cx, "a");
        wait(cx, 150).await;
        down(handle, cx, "enter", false);
        assert!(
            sent(handle, cx),
            "Return was lost after {lost} and a letter"
        );
        down(handle, cx, "enter", false);
        assert!(!sent(handle, cx), "its own repeat sent");
        up(handle, cx, "enter");
        wait(cx, 150).await;
    }
    put(handle, cx, text);
    wait(cx, 800).await;
}

fn x11(cx: &AsyncApp) -> bool {
    cx.update(|cx| cx.compositor_name()) == "X11"
}

// A key that was held before the list had the keyboard chooses no row, whatever
// the row does.
async fn rows(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let open = |cx: &mut AsyncApp| handle.read_with(cx, |app, _| app.picker.is_some()).unwrap();
    for row in ["Queue follow-up in this chat", "Focus prompt"] {
        for key in ["enter", SENDS] {
            pick(handle, cx, Command::Commands, row);
            for marked in [true, false] {
                // Only X11 doesn't mark the repeats.
                if !marked && !x11(cx) {
                    continue;
                }
                if !marked {
                    handle
                        .update(cx, |app, w, cx| app.back_from_another_app(w, cx))
                        .unwrap();
                    wait(cx, 850).await;
                }
                for _ in 0..3 {
                    down(handle, cx, key, marked);
                    assert!(open(cx), "a held {key} chose {row:?}, marked {marked}");
                }
                up(handle, cx, key);
                wait(cx, 150).await;
            }
            if row != "Focus prompt" {
                list_key(handle, cx, "escape");
                continue;
            }
            down(handle, cx, key, false);
            assert!(!open(cx), "the next {key} was lost");
            up(handle, cx, key);
            wait(cx, 150).await;
        }
    }
    handle
        .update(cx, |app, w, cx| app.focus_editor(w, cx))
        .unwrap();
    draw(handle, cx);
    wait(cx, 800).await;
}

// What goes next in the queue takes a press of its own too.
async fn queue(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, _, _| {
            let chat = app.project_mut().chat_mut();
            assert!(chat.follow_ups.is_empty());
            for text in ["low tide", "high tide"] {
                let item = crate::project::FollowUp::new(text, crate::drafts::now());
                chat.follow_ups.push_back(item);
            }
        })
        .unwrap();
    pick_queued(handle, cx, "high");
    let next = |cx: &AsyncApp| {
        handle
            .read_with(cx, |app, _| {
                app.project().chat().follow_ups[0].text.to_string()
            })
            .unwrap()
    };
    for marked in [true, false] {
        if !marked && !x11(cx) {
            continue;
        }
        if !marked {
            handle
                .update(cx, |app, w, cx| app.back_from_another_app(w, cx))
                .unwrap();
            wait(cx, 850).await;
        }
        for _ in 0..3 {
            down(handle, cx, "shift-enter", marked);
            assert_eq!(next(cx), "low tide", "a held key, marked {marked}");
        }
        up(handle, cx, "shift-enter");
    }
    down(handle, cx, "shift-enter", false);
    assert_eq!(next(cx), "high tide", "the next press was lost");
    // The repeats must not turn the order round again.
    pick_queued(handle, cx, "low");
    down(handle, cx, "shift-enter", true);
    assert_eq!(next(cx), "high tide", "a repeat counted");
    up(handle, cx, "shift-enter");
    handle
        .update(cx, |app, w, cx| {
            app.project_mut().chat_mut().follow_ups.clear();
            app.dismiss_picker(w, cx);
            app.focus_editor(w, cx);
            app.notice.settle();
            cx.notify();
        })
        .unwrap();
    draw(handle, cx);
    wait(cx, 800).await;
}

fn pick_queued(handle: WindowHandle<Axio>, cx: &mut AsyncApp, text: &str) {
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Prompt(prompt::Command::FollowUps), w, cx);
            app.field.set(text, (4, "Search"), text.len(), "", cx);
            app.update_picker(0, w, cx);
            let item = app.picker.as_ref().unwrap().selected_follow_up();
            assert_eq!(item.expect("nothing is selected").index, 1);
            cx.notify();
        })
        .unwrap();
    draw(handle, cx);
}

// A link in the conversation can send too. This one leads nowhere.
async fn link(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, w, cx| {
            let mut answer = crate::agent::Answer::default();
            answer.prompt = "Look at the tide".into();
            answer.status = "Complete";
            answer.text = "It is low. [Chart](no-such-chart)".into();
            app.project_mut().chat_mut().agent.history.push(answer);
            app.sync_transcript();
            app.notice.settle();
            w.focus(&gpui::Focusable::focus_handle(&app.transcript.view, cx), cx);
            cx.notify();
        })
        .unwrap();
    draw(handle, cx);
    handle
        .update(cx, |app, w, cx| {
            let mut pane = app.transcript.raw.borrow_mut();
            let at = pane.text.rfind("Chart").expect("no link in the reply");
            pane.select(at, at + "Chart".len());
            assert!(app.transcript.focused(w, cx));
        })
        .unwrap();
    let followed = |app: &Axio| app.notice.problem.is_some();
    assert!(!handle.read_with(cx, |app, _| followed(app)).unwrap());
    for marked in [true, false] {
        if !marked && !x11(cx) {
            continue;
        }
        if !marked {
            handle
                .update(cx, |app, w, cx| app.back_from_another_app(w, cx))
                .unwrap();
            wait(cx, 850).await;
        }
        for _ in 0..3 {
            down(handle, cx, "enter", marked);
        }
        up(handle, cx, "enter");
        // The link is followed a moment later.
        wait(cx, 150).await;
        let went = handle.read_with(cx, |app, _| followed(app)).unwrap();
        assert!(!went, "a held Return followed it, marked {marked}");
    }
    down(handle, cx, "enter", false);
    up(handle, cx, "enter");
    until(handle, cx, "the link to be followed", followed).await;
    handle
        .update(cx, |app, w, cx| {
            let why = app.notice.problem.take().unwrap();
            assert!(why.starts_with("That link does not lead"), "{why}");
            app.project_mut().chat_mut().agent.history.pop();
            app.sync_transcript();
            app.notice.settle();
            app.focus_editor(w, cx);
            cx.notify();
        })
        .unwrap();
    draw(handle, cx);
    wait(cx, 800).await;
}

// Its row stays selected, so every repeat would switch once more.
async fn switch(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let new_line = |cx: &mut AsyncApp| {
        handle
            .read_with(cx, |app, _| app.send_key.new_line)
            .unwrap()
    };
    let row = crate::keys::hint("Return key", "Enter key");
    act(handle, cx, Command::Settings(settings::Command::Open));
    settings_page::search(handle, cx, row);
    let shown = |cx: &mut AsyncApp| {
        handle
            .read_with(cx, |app, _| settings_page::value(app, row))
            .unwrap()
    };
    for (key, wanted) in [("enter", true), ("space", false)] {
        // It goes by the release, and one that repeated was held.
        for marked in [true, false] {
            if !marked && !x11(cx) {
                continue;
            }
            down(handle, cx, key, false);
            for _ in 0..3 {
                down(handle, cx, key, marked);
            }
            up(handle, cx, key);
            draw(handle, cx);
            assert_eq!(new_line(cx), !wanted, "a held {key}, marked {marked}");
            wait(cx, 150).await;
        }
        list_key(handle, cx, key);
        draw(handle, cx);
        assert_eq!(new_line(cx), wanted, "the next {key} was lost");
        assert_eq!(shown(cx), if wanted { "New line" } else { "Sends" });
        said(handle, cx, crate::keys::hint("Return ", "Enter "));
        wait(cx, 150).await;
    }
    list_key(handle, cx, "escape");
    super::history::wait_loaded(handle, cx).await;
    wait(cx, 800).await;
}

// A Compose key marks an empty text and then arrives itself.
async fn unseen(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    for key in ["enter", SENDS] {
        handle
            .update(cx, |app, w, cx| {
                app.editor.view.update(cx, |view, cx| {
                    view.replace_and_mark_text_in_range(None, "", None, w, cx);
                });
            })
            .unwrap();
        down(handle, cx, "f13", false);
        up(handle, cx, "f13");
        down(handle, cx, key, false);
        up(handle, cx, key);
        assert!(!sent(handle, cx), "{key} ended an unseen letter and sent");
        wait(cx, 150).await;
        down(handle, cx, key, false);
        up(handle, cx, key);
        assert!(sent(handle, cx), "the next {key} was lost");
        wait(cx, 150).await;
    }

    let mark = |cx: &mut AsyncApp, marked: Option<std::ops::Range<usize>>| {
        handle
            .update(cx, |app, _, _| app.editor.raw.borrow_mut().marked = marked)
            .unwrap();
    };
    mark(cx, Some(0..1));
    down(handle, cx, SENDS, false);
    up(handle, cx, SENDS);
    assert!(!sent(handle, cx), "letters that can still change were sent");
    said(handle, cx, "Nothing sent. Finish the word");
    mark(cx, None);
    wait(cx, 150).await;
}

// X11 says nothing about a key that is down when the window comes back.
async fn another_app(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    if !x11(cx) {
        return;
    }
    let back = |cx: &mut AsyncApp| {
        handle
            .update(cx, |app, w, cx| {
                app.back_from_another_app(w, cx);
                app.notice.settle();
            })
            .unwrap();
    };
    for key in ["enter", SENDS] {
        back(cx);
        // One that came up says nothing about Return, nor does Shift.
        up(handle, cx, "a");
        tap(handle, cx, "shift");
        wait(cx, 850).await;
        for _ in 0..3 {
            down(handle, cx, key, false);
            assert!(!sent(handle, cx), "a {key} from another app sent");
        }
        said(handle, cx, "Nothing sent.");
        up(handle, cx, key);
        wait(cx, 150).await;
        down(handle, cx, key, false);
        up(handle, cx, key);
        assert!(sent(handle, cx), "the next {key} was lost");
        wait(cx, 150).await;

        // X11 repeats the arrow from now on, and no longer what was held.
        back(cx);
        tap(handle, cx, "left");
        wait(cx, 850).await;
        down(handle, cx, key, false);
        up(handle, cx, key);
        assert!(sent(handle, cx), "{key} was lost after an arrow");
        wait(cx, 150).await;
    }
}

// The button takes the keyboard with a press that ends beside it.
async fn button(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    use crate::runner::drawn;
    super::message_box::held_until_settings(handle, cx, "send");
    assert!(!sent(handle, cx), "a press from before Settings sent");
    crate::runner::press(handle, cx, "send");
    assert!(sent(handle, cx), "the next click was lost");
    let at = drawn(handle, cx, &"send".into()).expect("no button to send");
    let mouse = |cx: &mut AsyncApp, event: gpui::PlatformInput| {
        gpui::AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
    };
    mouse(
        cx,
        gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
            button: gpui::MouseButton::Left,
            position: at.center(),
            click_count: 1,
            ..Default::default()
        }),
    );
    mouse(
        cx,
        gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
            button: gpui::MouseButton::Left,
            position: gpui::Point::default(),
            click_count: 1,
            ..Default::default()
        }),
    );
    draw(handle, cx);
    handle
        .update(cx, |app, w, cx| {
            assert!(!app.editor.focused(w, cx), "the button has no keyboard");
        })
        .unwrap();
    assert!(!sent(handle, cx), "the click counted");
    for key in ["enter", "space"] {
        down(handle, cx, key, true);
        up(handle, cx, key);
        assert!(!sent(handle, cx), "a {key} that repeats sent");
        wait(cx, 150).await;
        if x11(cx) {
            handle
                .update(cx, |app, w, cx| app.back_from_another_app(w, cx))
                .unwrap();
            wait(cx, 850).await;
            down(handle, cx, key, false);
            up(handle, cx, key);
            assert!(!sent(handle, cx), "a {key} from another app sent");
            wait(cx, 150).await;
        }
        down(handle, cx, key, false);
        up(handle, cx, key);
        assert!(sent(handle, cx), "the next {key} was lost");
        wait(cx, 150).await;
    }
    handle
        .update(cx, |app, w, cx| app.focus_editor(w, cx))
        .unwrap();
    draw(handle, cx);
    wait(cx, 800).await;
}

// A field over the chats has the keyboard from the moment it opens. What comes
// before the first frame that shows it is not for the message box.
async fn opening(handle: WindowHandle<Axio>, cx: &mut AsyncApp, text: &str) {
    let title = |app: &Axio| app.project().chat().label();
    let before = handle.read_with(cx, |app, _| title(app)).unwrap();
    for (field, command, name) in [
        ("the name", chats::Command::Rename, before.as_str()),
        ("the search", chats::Command::Search, ""),
    ] {
        for key in ["enter", SENDS, "t"] {
            // The message box had the keyboard for long enough to send.
            wait(cx, 800).await;
            handle
                .update(cx, |app, w, cx| {
                    assert!(app.input.is_none() && app.editor.focused(w, cx));
                    app.act(Command::Chats(command.clone()), w, cx);
                })
                .unwrap();
            // Nothing is drawn in between.
            list_key(handle, cx, key);
            let what = format!("{key} right after opening {field}");
            assert!(!sent(handle, cx), "{what} sent");
            let open = handle
                .read_with(cx, |app, _| {
                    assert_eq!(app.editor.text(), text, "{what} changed the draft");
                    if key == "t" {
                        assert_eq!(app.field.text(), format!("{name}t"), "{what} was lost");
                    }
                    app.input.is_some()
                })
                .unwrap();
            // Return saves a name, and has nothing to look for yet.
            let stays = key == "t" || key == "enter" && name.is_empty();
            assert_eq!(open, stays, "{what}");
            if open {
                list_key(handle, cx, "escape");
            }
            handle
                .read_with(cx, |app, _| {
                    assert!(app.input.is_none());
                    assert_eq!(title(app), before, "{what} renamed the chat");
                })
                .unwrap();
        }
    }
}

// The field for the name is still open, but the message box has the keyboard.
async fn renaming(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let title = |app: &Axio| app.project().chat().title.clone();
    let before = handle.read_with(cx, |app, _| title(app)).unwrap();
    for key in ["enter", SENDS] {
        act(handle, cx, Command::Chats(chats::Command::Rename));
        handle
            .update(cx, |app, w, cx| {
                assert!(app.input.is_some() && app.field.focused(w, cx));
                app.field.raw.borrow_mut().insert("half a na");
                app.focus_editor(w, cx);
                cx.notify();
            })
            .unwrap();
        draw(handle, cx);
        wait(cx, 800).await;
        list_key(handle, cx, key);
        assert!(sent(handle, cx), "{key} went to the name");
        handle
            .read_with(cx, |app, _| {
                assert!(app.input.is_none());
                assert_eq!(title(app), before, "{key} renamed the chat");
            })
            .unwrap();
        wait(cx, 150).await;
    }
}

// A page closes and gives the keyboard back to the message box, with a key
// still down or the next press already on its way.
async fn page(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let covers = |cx: &mut AsyncApp, covered: bool| {
        handle
            .update(cx, |app, w, cx| {
                assert_eq!(app.page.is_some(), covered);
                assert_eq!(app.editor.focused(w, cx), !covered);
            })
            .unwrap();
    };
    let menu = |cx: &mut AsyncApp| {
        gpui::AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| {
                w.dispatch_action(Box::new(crate::AskAgent), cx);
            })
            .unwrap();
        draw(handle, cx);
    };
    let settings = Command::Settings(settings::Command::Open);
    let activity = Command::Activity(activity::Command::List);
    for (page, keys) in [
        (settings.clone(), &["enter", SENDS][..]),
        (activity, &[SENDS]),
    ] {
        for &held in keys {
            for marked in [true, false] {
                if !marked && !x11(cx) {
                    continue;
                }
                let what = format!("{held}, marked {marked}");
                act(handle, cx, page.clone());
                covers(cx, true);
                down(handle, cx, held, false);
                draw(handle, cx);
                if held == "enter" {
                    act(handle, cx, Command::Close);
                }
                covers(cx, false);
                assert!(!sent(handle, cx), "it sent with the page: {what}");
                wait(cx, 750).await;
                // Ctrl or Command can come up before Return.
                for key in [held, held, "enter"] {
                    down(handle, cx, key, marked);
                    assert!(!sent(handle, cx), "a held {key} sent: {what}");
                }
                up(handle, cx, "enter");
                wait(cx, 150).await;
                list_key(handle, cx, held);
                assert!(sent(handle, cx), "the next was lost: {what}");
                wait(cx, 150).await;
            }
        }

        act(handle, cx, page.clone());
        list_key(handle, cx, SENDS);
        covers(cx, false);
        handle.update(cx, |app, _, _| app.notice.settle()).unwrap();
        list_key(handle, cx, SENDS);
        assert!(!sent(handle, cx), "a second quick press sent");
        said(handle, cx, "Nothing sent.");
        wait(cx, 750).await;
        list_key(handle, cx, SENDS);
        assert!(sent(handle, cx), "the next press was lost");
        wait(cx, 150).await;
    }

    act(handle, cx, settings.clone());
    for _ in 0..2 {
        menu(cx);
        covers(cx, false);
        assert!(!sent(handle, cx), "a quick click in the menu sent");
    }
    wait(cx, 750).await;
    menu(cx);
    assert!(sent(handle, cx), "the menu waited for a key");
    // It can stand for the repeats of a key.
    act(handle, cx, settings);
    down(handle, cx, SENDS, false);
    draw(handle, cx);
    covers(cx, false);
    wait(cx, 750).await;
    menu(cx);
    assert!(!sent(handle, cx), "the menu sent for a held key");
    up(handle, cx, SENDS);
    wait(cx, 150).await;
    menu(cx);
    assert!(sent(handle, cx), "the menu waited for another key");
    wait(cx, 150).await;
}

// The key that dictates can be the first half of the one that sends, and a
// command drops a file that is still being looked at.
async fn dictation(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, _, cx| {
            app.space_key = true;
            app.path_drop = Some(gpui::Task::ready(()));
            app.notice.settle();
            cx.notify();
        })
        .unwrap();
    draw(handle, cx);
    // A keyboard sends Ctrl on its own before Space.
    modifiers(handle, cx, gpui::Modifiers::control());
    down(handle, cx, "ctrl-space", false);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.notice.text, "Still adding the file.");
            assert!(app.path_drop.take().is_some(), "the file was dropped");
            assert!(app.voice.active.is_none());
        })
        .unwrap();
    up(handle, cx, "ctrl-space");
    modifiers(handle, cx, gpui::Modifiers::none());
    until(handle, cx, "Space to come up", |app| !app.space.down()).await;
    wait(cx, 800).await;
}

// The box had the keyboard all along while the copy was read.
async fn recovered(handle: WindowHandle<Axio>, cx: &mut AsyncApp, text: &str) {
    put(handle, cx, "");
    wait(cx, 800).await;
    handle
        .update(cx, |app, w, cx| {
            let target = app.destination(false).unwrap();
            app.apply_copy(target, "a saved draft", w, cx);
            assert_eq!(app.editor.text(), "a saved draft");
            app.notice.settle();
        })
        .unwrap();
    list_key(handle, cx, "enter");
    assert!(!sent(handle, cx), "a draft that nobody saw was sent");
    said(handle, cx, "Nothing sent.");
    wait(cx, 800).await;
    list_key(handle, cx, "enter");
    assert!(sent(handle, cx));
    put(handle, cx, text);
    wait(cx, 800).await;
}

// A picture belongs to the chat it was pasted into, and Return waits until the
// user could see what became of it.
async fn pictures(handle: WindowHandle<Axio>, cx: &mut AsyncApp, text: &str) {
    let image = || {
        gpui::ClipboardItem::new_image(&gpui::Image::from_bytes(
            gpui::ImageFormat::Png,
            b"no picture".to_vec(),
        ))
    };
    let (here, waiting) = handle
        .update(cx, |app, w, cx| {
            let here = (app.index, app.project().selected);
            let view = app.editor.view.clone();
            view.update(cx, |view, cx| view.paste(image(), w, cx));
            app.act(Command::Turns(turns::Command::Ask), w, cx);
            assert!(app.checking.is_none(), "the draft went without it");
            app.act(Command::Prompt(prompt::Command::QueueFollowUp), w, cx);
            assert_eq!(app.editor.text(), text, "it was queued without it");
            view.update(cx, |view, cx| view.paste(image(), w, cx));
            app.act(Command::Chats(chats::Command::New), w, cx);
            assert!(app.project().chat().pictures.is_empty(), "another chat");
            let chats = &app.projects[here.0].work.chats;
            (here, chats[here.1].pictures.len())
        })
        .unwrap();
    assert_eq!(waiting, 2, "a picture is gone");
    draw(handle, cx);
    act(
        handle,
        cx,
        Command::Chats(chats::Command::Show(here.0, here.1)),
    );
    put(handle, cx, text);
    until(handle, cx, "the pictures", |app| {
        !app.project().chat().pictures.reading()
    })
    .await;
    wait(cx, 800).await;

    // It can fail before a frame showed that it was on its way.
    handle
        .update(cx, |app, _, _| {
            let places = app.project_mut().chat_mut().pictures.reserve(1);
            app.settle_picture(&places.unwrap()[0], Err("No picture.".into()));
        })
        .unwrap();
    list_key(handle, cx, "enter");
    assert!(!sent(handle, cx), "the draft went without its picture");
    act(handle, cx, Command::Dismiss);
    handle
        .update(cx, |app, w, cx| app.focus_editor(w, cx))
        .unwrap();
    wait(cx, 800).await;

    let view = |cx: &mut AsyncApp| {
        handle
            .update(cx, |app, w, cx| {
                let view = app.editor.view.clone();
                view.update(cx, |view, cx| view.paste(image(), w, cx));
                app.take_pasted(cx);
                assert!(app.project().chat().pictures.reading());
            })
            .unwrap();
        draw(handle, cx);
    };
    view(cx);
    wait(cx, 800).await;
    until(handle, cx, "the picture to fail", |app| {
        !app.project().chat().pictures.reading()
    })
    .await;
    handle
        .update(cx, |app, w, cx| {
            assert!(app.project().chat().pictures.is_empty());
            // An error stays until the user dismisses it.
            let why = app.notice.problem.as_deref();
            assert_eq!(why, Some(crate::pictures::UNREADABLE));
            app.act(Command::Dismiss, w, cx);
            app.focus_editor(w, cx);
        })
        .unwrap();
    wait(cx, 800).await;
}

// An empty chat can take the place of another one that was never used.
async fn new_chats(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let here = handle
        .read_with(cx, |app, _| (app.index, app.project().selected))
        .unwrap();
    for _ in 0..2 {
        act(handle, cx, Command::Chats(chats::Command::New));
        handle
            .update(cx, |app, _, cx| {
                assert!(app.editor.insert(app.editor.draft_stamp(), "ok"));
                app.capture();
                cx.notify();
            })
            .unwrap();
        list_key(handle, cx, "enter");
        assert!(!sent(handle, cx), "a chat that just came up sent");
        said(handle, cx, "Nothing sent.");
        put(handle, cx, "");
        wait(cx, 800).await;
    }
    act(
        handle,
        cx,
        Command::Chats(chats::Command::Show(here.0, here.1)),
    );
}
