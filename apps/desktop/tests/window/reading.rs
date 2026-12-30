//! A real scroll view with synthetic replies, including a moving status header.
use super::clicks::drawn;
#[cfg(not(axio_appkit))]
use crate::terminal;
use crate::{
    Axio, Command, agent::Answer, chats, find, runner::prepare_viewport, saved::Part,
    theme::TextSize,
};
use gpui::{AsyncApp, Pixels, Size, WindowHandle, px, size};

#[cfg(axio_appkit)]
unsafe extern "C" {
    fn axio_trial_reply(view: *mut std::ffi::c_void, select: bool, selected: *mut i32) -> f64;
    fn axio_trial_resize(view: *mut std::ffi::c_void, width: f64, height: f64);
    fn axio_trial_question(view: *mut std::ffi::c_void) -> f64;
    fn axio_trial_scroll(view: *mut std::ffi::c_void, up: f64);
}

fn reading(app: &Axio, select: bool) -> (f64, i32) {
    #[cfg(axio_appkit)]
    {
        let mut selected = 0;
        // SAFETY: the window owns the hidden native view on the main thread.
        let y = unsafe { axio_trial_reply(app.transcript.raw.as_ptr(), select, &mut selected) };
        (y, selected)
    }
    #[cfg(not(axio_appkit))]
    {
        let mut d = app.transcript.raw.borrow_mut();
        let phrase = "Message 048 🪸";
        if select {
            let at = d.text.find(phrase).unwrap();
            d.select(at + phrase.len(), at);
        }
        let selected = match &d.text[d.range()] {
            "" => 0,
            s if s == phrase => 1,
            _ => -1,
        };
        (d.scroll as f64, selected)
    }
}

pub fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let draw = |cx: &mut AsyncApp| {
        gpui::AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
        handle.read_with(cx, |app, _| reading(app, false)).unwrap()
    };
    let (project, chat) = handle
        .update(cx, |app, w, cx| {
            app.project_mut().dock = None;
            app.act(Command::Chats(chats::Command::New), w, cx);
            let mut answer = Answer::default();
            answer.prompt = "Read the messages".into();
            answer.status = "Working";
            answer.text = (0..120).map(|i| format!("Message {i:03} 🪸\n\n")).collect();
            app.project_mut().chat_mut().agent.history.push(answer);
            (app.index, app.project().selected)
        })
        .unwrap();
    draw(cx);
    let (tail, _) = draw(cx);
    for error in [false, true] {
        if error {
            handle
                .update(cx, |app, _, cx| {
                    app.fail("The chart could not be read.");
                    cx.notify();
                })
                .unwrap();
        }
        let before = draw(cx);
        handle
            .update(cx, |app, _, cx| {
                app.tell("Window layout reset.");
                cx.notify();
            })
            .unwrap();
        assert_eq!(draw(cx), before, "a confirmation moved the last line");
        handle
            .update(cx, |app, _, cx| {
                app.notice.settle();
                assert_eq!(app.notice.problem.is_some(), error);
                cx.notify();
            })
            .unwrap();
        assert_eq!(
            draw(cx),
            before,
            "clearing a confirmation moved the last line"
        );
    }
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Dismiss, w, cx);
            assert!(app.notice.problem.is_none());
        })
        .unwrap();
    assert_eq!(draw(cx).0, tail);
    #[cfg(not(axio_appkit))]
    {
        use gpui::{
            Bounds, EntityInputHandler, PlatformInput, ScrollDelta, ScrollEvent, point, px,
        };
        let (reader, at) = handle
            .read_with(cx, |app, _| {
                let d = app.transcript.raw.borrow();
                let at = d.text[..d.text.find("Message 118").unwrap()]
                    .encode_utf16()
                    .count();
                (app.transcript.view.clone(), at)
            })
            .unwrap();
        let scroll = |cx: &mut AsyncApp, delta| {
            gpui::AnyWindowHandle::from(handle)
                .update(cx, |_, w, cx| {
                    let position = reader.update(cx, |pane, cx| {
                        pane.bounds_for_range(at..at, Bounds::default(), w, cx)
                            .unwrap()
                            .center()
                    });
                    w.dispatch_event(
                        PlatformInput::Scroll(ScrollEvent {
                            position,
                            delta: ScrollDelta::Pixels(point(px(0.), px(delta))),
                            ..Default::default()
                        }),
                        cx,
                    );
                })
                .unwrap();
        };
        for _ in 0..3 {
            for (delta, expected, button) in [(4., tail - 4., true), (-4., tail, false)] {
                scroll(cx, delta);
                assert_eq!(draw(cx).0, expected);
                for _ in 0..2 {
                    let seen = super::clicks::drawn(handle, cx, &"latest-reply".into());
                    assert_eq!(seen.is_some(), button);
                    assert_eq!(draw(cx).0, expected, "Latest moved the scroll limit");
                }
            }
        }
        // A release outside the app may never reach the view.
        gpui::AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| {
                let position = reader.update(cx, |pane, cx| {
                    pane.bounds_for_range(at..at, Bounds::default(), w, cx)
                        .unwrap()
                        .center()
                });
                w.dispatch_event(
                    PlatformInput::MouseDown(gpui::MouseDownEvent {
                        position,
                        click_count: 1,
                        ..Default::default()
                    }),
                    cx,
                );
                w.dispatch_event(
                    PlatformInput::MouseMove(gpui::MouseMoveEvent {
                        position,
                        modifiers: Default::default(),
                        pressed_button: None,
                    }),
                    cx,
                );
            })
            .unwrap();
        assert!(
            handle
                .read_with(cx, |app, _| app.transcript.following())
                .unwrap()
        );
        scroll(cx, 245.);
        handle
            .update(cx, |app, _, cx| {
                assert!(reading(app, false).0 < tail);
                app.project_mut().chat_mut().agent.history[0]
                    .text
                    .push_str("More 🪸");
                app.sync_transcript();
                cx.notify();
            })
            .unwrap();
        assert!(
            draw(cx).0 < tail,
            "an update before repaint cancelled the scroll"
        );
    }
    handle
        .update(cx, |app, _, cx| {
            reading(app, true);
            cx.notify();
        })
        .unwrap();
    let (before, selected) = draw(cx);
    assert!(
        before > 0. && before < tail && selected == 1,
        "before {before}, tail {tail}, selection {selected}"
    );
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Chats(chats::Command::New), w, cx);
            let answer = &mut app.project_mut().work.chats[chat].agent.history[0];
            answer.status = "Waiting for approval";
            answer.text.push_str("More messages");
        })
        .unwrap();
    assert_eq!(draw(cx).1, 0);
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Chats(chats::Command::Show(project, chat)), w, cx)
        })
        .unwrap();
    let (after, selected) = draw(cx);
    assert_eq!(selected, 1, "lost the selected words after switching chats");
    assert!(
        (before - after).abs() < 2.,
        "lost the reading row {before} -> {after}"
    );
    handle
        .update(cx, |app, w, cx| {
            assert_ne!(project, 1);
            app.act(Command::Chats(chats::Command::Show(1, 0)), w, cx);
        })
        .unwrap();
    assert_eq!(draw(cx).1, 0);
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Chats(chats::Command::Show(project, chat)), w, cx)
        })
        .unwrap();
    assert_eq!(draw(cx).1, 1, "a project switch lost the selection");
    handle
        .update(cx, |app, _, cx| {
            app.project_mut().chat_mut().agent.history[0].status = "Complete";
            cx.notify();
        })
        .unwrap();
    assert_eq!(draw(cx).1, 1, "streaming changed the selected words");
    handle
        .update(cx, |app, _, cx| {
            app.project_mut().chat_mut().note = "draft".into();
            cx.notify();
        })
        .unwrap();
    let (unchanged, selected) = draw(cx);
    assert_eq!(selected, 1);
    assert!(
        (unchanged - after).abs() < 2.,
        "editing the draft moved the reply {after} -> {unchanged}"
    );
    handle
        .update(cx, |app, _, cx| {
            app.project_mut().chat_mut().agent.history[0]
                .tools
                .push(crate::agent::Step {
                    name: "Read",
                    target: "other.txt".into(),
                    result: "Done",
                    ..Default::default()
                });
            cx.notify();
        })
        .unwrap();
    let (shifted, selected) = draw(cx);
    assert_eq!(selected, 1);
    assert!(
        shifted > unchanged,
        "the top row did not follow an inserted tool step"
    );
    handle
        .update(cx, |app, _, cx| {
            let answer = &mut app.project_mut().chat_mut().agent.history[0];
            answer.text = answer.text.replace("Message 048 🪸", "A replacement");
            cx.notify();
        })
        .unwrap();
    assert_eq!(draw(cx).1, 0, "unrelated words became selected");
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Chats(chats::Command::Latest), w, cx)
        })
        .unwrap();
    let latest = draw(cx).0;
    assert!(latest > after);
    handle
        .update(cx, |app, _, cx| {
            app.project_mut().chat_mut().agent.history[0].text.push_str(
                "

New paragraph",
            );
            cx.notify();
        })
        .unwrap();
    let following = draw(cx).0;
    assert!(
        following > latest,
        "Latest did not follow the next paragraph"
    );
    keeps_the_end(handle, cx);
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Find(find::Command::Show), w, cx);
            app.find.field.set("Message 008", (6, "Find"), 0, "", cx);
            app.update_find(0);
            assert_eq!(app.find.count, "1 of 1");
            app.project_mut().chat_mut().agent.history[0].status = "Updated";
            app.sync_transcript();
            assert_eq!(app.find.count, "1 of 1");
            cx.notify();
        })
        .unwrap();
    assert!(draw(cx).0 < after, "an update hid a pending Find jump");
    assert!(super::clicks::drawn(handle, cx, &"latest-reply".into()).is_none());
    folding(handle, cx);
    selecting(handle, cx);
    #[cfg(not(axio_appkit))]
    tab_to_links(handle, cx);
    eprintln!(
        "Conversation reading passed. Kept the visible row and selection through chat and status changes."
    );
}

// The header shows all of a confirmation, beside its buttons, or none of it.
pub async fn confirmations(handle: WindowHandle<Axio>, available: Size<Pixels>, cx: &mut AsyncApp) {
    let long = "Draft kept. It changed during the model check, so send it again.";
    let mut shown = Vec::new();
    for width in [available.width, px(900.), px(730.)] {
        prepare_viewport(handle.into(), size(width, available.height), cx).await;
        for percent in [100, 120, 150] {
            for text in ["Draft saved", long] {
                handle
                    .update(cx, |app, _, cx| {
                        app.set_text_size(TextSize::read(percent).unwrap());
                        app.tell(text);
                        cx.notify();
                    })
                    .unwrap();
                let said = drawn(handle, cx, &"notice-text".into()).unwrap();
                let buttons = drawn(handle, cx, &"manage".into()).unwrap();
                let above = said.top() < px(60.);
                let place = format!("{text:?} at {width:?} and {percent} %: {said:?}");
                if above {
                    assert!(said.size.height <= px(40.), "cut off, {place}");
                    assert!(said.right() < buttons.left(), "over a button, {place}");
                }
                shown.push((width, percent, text == long, above));
            }
        }
    }
    let (wide, narrow) = (available.width, px(730.));
    for (at, above) in [
        ((wide, 100, true), true),
        ((wide, 120, false), true),
        ((narrow, 100, true), false),
        ((narrow, 120, true), false),
    ] {
        assert!(
            shown.contains(&(at.0, at.1, at.2, above)),
            "{at:?} {shown:?}"
        );
    }
    handle
        .update(cx, |app, _, cx| {
            app.set_text_size(TextSize::default());
            app.notice.settle();
            cx.notify();
        })
        .unwrap();
    prepare_viewport(handle.into(), available, cx).await;
    eprintln!("Confirmations passed. Each one was whole at every width and text size.");
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Room {
    PaneOpens,
    PromptGrows,
    Back,
    PaneCloses,
    TerminalOpens,
    TerminalCloses,
}

fn change_room(app: &mut Axio, w: &mut gpui::Window, room: Room, cx: &mut gpui::Context<Axio>) {
    #[cfg(axio_appkit)]
    {
        let _ = (w, cx);
        let (width, height) = match room {
            Room::PaneOpens => (-500., 0.),
            Room::PromptGrows => (0., -160.),
            Room::Back => (500., 160.),
            Room::PaneCloses => (500., 0.),
            Room::TerminalOpens => (0., -200.),
            Room::TerminalCloses => (0., 200.),
        };
        // SAFETY: the window owns the hidden native view on the main thread.
        unsafe { axio_trial_resize(app.transcript.raw.as_ptr(), width, height) };
    }
    #[cfg(not(axio_appkit))]
    match room {
        Room::PaneOpens => {
            app.project_mut().dock = Some(crate::Dock::Changes);
            assert!(!app.compact(w), "the chat was not beside the pane");
        }
        Room::PromptGrows => {
            let prompt = "one line of a prompt\n".repeat(8);
            assert!(app.editor.insert(app.editor.draft_stamp(), &prompt));
        }
        Room::Back | Room::PaneCloses => {
            app.editor.set("", (3, "Agent prompt"), 0, "", cx);
            app.project_mut().dock = None;
        }
        Room::TerminalOpens | Room::TerminalCloses => {
            app.act(Command::Terminal(terminal::Command::Toggle), w, cx);
            assert_eq!(app.work().panel, room == Room::TerminalOpens, "{room:?}");
        }
    }
}

// A pane beside the chat makes its lines wrap, and a longer prompt takes height
// from it. Neither is somebody scrolling up to read.
fn keeps_the_end(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let draw = |cx: &mut AsyncApp| {
        for _ in 0..3 {
            gpui::AnyWindowHandle::from(handle)
                .update(cx, |_, w, cx| w.draw(cx).clear(cx))
                .unwrap();
        }
        handle
            .read_with(cx, |app, _| {
                (reading(app, false).0, app.transcript.following())
            })
            .unwrap()
    };
    let (text, sidebar) = handle
        .update(cx, |app, w, cx| {
            // Leaves room for the chat beside a pane on a 1024px display too.
            let sidebar = std::mem::replace(&mut app.layout.sidebar_width, gpui::px(198.));
            let tide = "the tide turns ".repeat(20);
            let long = (0..120).map(|i| format!("Message {i:03} 🪸 {tide}\n\n"));
            let answer = &mut app.project_mut().chat_mut().agent.history[0];
            let text = std::mem::replace(&mut answer.text, long.collect());
            app.act(Command::Chats(chats::Command::Latest), w, cx);
            (text, sidebar)
        })
        .unwrap();
    let mut end = draw(cx).0;
    let original = handle.read_with(cx, |app, _| app.text_size).unwrap();
    for scale in [crate::theme::TextSize::read(150).unwrap(), original] {
        handle
            .update(cx, |app, _, cx| {
                app.set_text_size(scale);
                cx.notify();
            })
            .unwrap();
        let (now, following) = draw(cx);
        assert!(following, "text scale moved the end out of view");
        assert_eq!(now > end, scale != original);
        end = now;
    }
    for room in [Room::PaneOpens, Room::PromptGrows, Room::Back] {
        handle
            .update(cx, |app, w, cx| {
                change_room(app, w, room, cx);
                cx.notify();
            })
            .unwrap();
        let (now, following) = draw(cx);
        assert!(following, "{room:?} moved the end out of view");
        assert_eq!(now > end, room != Room::Back, "{room:?}: {end} -> {now}");
        end = now;
    }
    // The row somebody reads further up keeps its place too.
    handle
        .update(cx, |app, _, cx| {
            reading(app, true);
            cx.notify();
        })
        .unwrap();
    draw(cx);
    let top = handle.read_with(cx, |app, _| top_line(app)).unwrap();
    handle
        .update(cx, |app, w, cx| {
            change_room(app, w, Room::PaneOpens, cx);
            cx.notify();
        })
        .unwrap();
    assert!(!draw(cx).1);
    let now = handle.read_with(cx, |app, _| top_line(app)).unwrap();
    assert_eq!(now, top, "the row being read moved");
    handle
        .update(cx, |app, w, cx| {
            change_room(app, w, Room::PaneCloses, cx);
            app.project_mut().chat_mut().agent.history[0].text = text;
            app.layout.sidebar_width = sidebar;
            app.act(Command::Chats(chats::Command::Latest), w, cx);
        })
        .unwrap();
    assert!(draw(cx).1);
}

fn top_line(app: &Axio) -> String {
    let place = app.transcript.reading().unwrap();
    let line = |text: &str| {
        let at = place.row(text).unwrap().0;
        let line = text[..at].rfind('\n').map_or(0, |n| n + 1);
        text[line..].chars().take(11).collect()
    };
    #[cfg(axio_appkit)]
    return app.transcript.with_text(line).unwrap();
    #[cfg(not(axio_appkit))]
    return line(&app.transcript.raw.borrow().text);
}

// Reads that end while somebody reads stay as they are, and opening output
// leaves the rows on screen in place.
fn folding(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    use crate::agent::Step;
    let draw = |cx: &mut AsyncApp| {
        gpui::AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
        handle
            .read_with(cx, |app, _| reading(app, false).0)
            .unwrap()
    };
    let lines = |cx: &mut AsyncApp| {
        handle
            .read_with(cx, |app, _| {
                crate::transcript::blocks(app.project().chat(), false)
                    .iter()
                    .map(|b| b.text() + "\n")
                    .collect::<String>()
            })
            .unwrap()
    };
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Find(find::Command::Close), w, cx);
            app.act(Command::Chats(chats::Command::New), w, cx);
            let mut long = Answer::default();
            long.tools = (1..=6)
                .map(|id| Step {
                    id,
                    name: "Read file",
                    target: format!("{id}.txt"),
                    result: if id < 6 { "Done" } else { "" },
                    ..Default::default()
                })
                .collect();
            long.text = (0..120).map(|i| format!("Message {i:03} 🪸\n\n")).collect();
            let mut short = Answer::default();
            short.tools.push(Step {
                id: 7,
                name: "Command",
                target: "make".into(),
                result: "Done",
                output: "row\n".repeat(200),
                ..Default::default()
            });
            let history = &mut app.project_mut().chat_mut().agent.history;
            history.extend([long, short]);
            cx.notify();
        })
        .unwrap();
    draw(cx);
    draw(cx);
    handle
        .update(cx, |app, _, cx| {
            reading(app, true);
            cx.notify();
        })
        .unwrap();
    let before = draw(cx);
    handle
        .update(cx, |app, _, cx| {
            app.project_mut().chat_mut().agent.history[0].tools[5].result = "Done";
            cx.notify();
        })
        .unwrap();
    let after = draw(cx);
    assert!(
        before > 0. && (before - after).abs() < 2.,
        "{before} -> {after}"
    );
    assert!(
        lines(cx).contains("Read file 1.txt"),
        "folded under a reader"
    );
    handle
        .update(cx, |app, _, cx| {
            app.follow_reply();
            cx.notify();
        })
        .unwrap();
    draw(cx);
    assert!(lines(cx).contains("Read 6 files   Show"));
    let end = draw(cx);
    for words in ["Hide output", "Show output"] {
        handle
            .update(cx, |app, w, cx| app.follow("axio:step/1/7", w, cx))
            .unwrap();
        let shown = draw(cx);
        assert!(lines(cx).contains(words));
        assert!((shown - end).abs() < 2., "{words}: {end} -> {shown}");
    }
    // The same holds for the middle of a long output, with the reader there.
    let start = handle
        .update(cx, |app, w, cx| {
            let step = &mut app.project_mut().chat_mut().agent.history[1].tools[0];
            step.gap = crate::agent::redact::excerpt(&step.output);
            app.follow("axio:step/1/7", w, cx);
        })
        .map(|_| draw(cx))
        .unwrap();
    assert!(lines(cx).contains("176 lines left out   Show all"));
    for words in ["Show less", "Show all"] {
        handle
            .update(cx, |app, w, cx| app.follow("axio:all/1/7", w, cx))
            .unwrap();
        let shown = draw(cx);
        assert!(lines(cx).contains(words));
        assert!((shown - start).abs() < 2., "{words}: {start} -> {shown}");
    }
}

// Grow the paragraph that contains the selection while the view is at its end.
fn selecting(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let draw = |cx: &mut AsyncApp| {
        super::clicks::draw(handle, cx);
        handle.read_with(cx, |app, _| reading(app, false)).unwrap()
    };
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Chats(chats::Command::New), w, cx);
            let mut answer = Answer::default();
            answer.prompt = "When does the tide turn?".into();
            answer.text = "The tide is rising. ".repeat(500) + "Message 048 🪸";
            app.project_mut().chat_mut().agent.history.push(answer);
        })
        .unwrap();
    draw(cx);
    let end = draw(cx).0;
    assert!(super::clicks::drawn(handle, cx, &"latest-reply".into()).is_none());
    handle
        .update(cx, |app, _, _| {
            assert!(app.transcript.following());
            reading(app, true);
            assert!(!app.transcript.following());
        })
        .unwrap();
    assert_eq!(draw(cx), (end, 1));
    for _ in 0..2 {
        handle
            .update(cx, |app, _, _| {
                app.project_mut().chat_mut().agent.history[0]
                    .text
                    .push_str(&" Still rising.".repeat(200));
            })
            .unwrap();
        assert_eq!(draw(cx), (end, 1), "growth moved the selected words");
    }
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.transcript.events.latest(), Some(true));
            app.focus_editor(w, cx);
        })
        .unwrap();
    handle
        .update(cx, |app, w, cx| {
            app.confirming = true;
            app.act(Command::Chats(chats::Command::Latest), w, cx);
            app.confirming = false;
        })
        .unwrap();
    assert_eq!(draw(cx), (end, 1), "Latest moved a chat during a decision");
    super::clicks::press(handle, cx, "latest-reply");
    let (after, selected) = draw(cx);
    assert!(after > end && selected == 0);
    assert!(
        handle
            .read_with(cx, |app, _| app.transcript.following())
            .unwrap()
    );
    handle
        .update(cx, |app, w, cx| {
            assert!(app.editor.focused(w, cx));
            assert_eq!(app.transcript.events.latest(), None);
        })
        .unwrap();
    assert!(super::clicks::drawn(handle, cx, &"latest-reply".into()).is_none());
}

const QUESTION: &str = "How deep is the channel?";

/// How far the question sent last starts below the top of the conversation, or
/// nothing while none of its first line shows.
fn question(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> Option<f32> {
    let view = drawn(handle, cx, &"conversation".into()).unwrap();
    #[cfg(axio_appkit)]
    // SAFETY: the window owns the hidden native view on the main thread.
    let top = handle
        .read_with(cx, |app, _| unsafe {
            Some(axio_trial_question(app.transcript.raw.as_ptr()) as f32)
        })
        .unwrap();
    #[cfg(not(axio_appkit))]
    let top = handle
        .update(cx, |app, w, cx| {
            use gpui::{Bounds, EntityInputHandler};
            let text = app.transcript.raw.borrow().text.clone();
            let at = text[..text.rfind(QUESTION).unwrap()].encode_utf16().count();
            let line = app.transcript.view.update(cx, |pane, cx| {
                pane.bounds_for_range(at..at, Bounds::default(), w, cx)
            })?;
            Some(f32::from(line.top() - view.top()))
        })
        .unwrap();
    top.filter(|top| *top > -1. && *top < f32::from(view.size.height))
}

// Only a direct send asks the view to follow. A queued or restored turn
// comes in through ordinary transcript updates, even in the active chat.
pub async fn after_sending(handle: WindowHandle<Axio>, available: Size<Pixels>, cx: &mut AsyncApp) {
    let draw = |cx: &mut AsyncApp| {
        super::clicks::draw(handle, cx);
        handle
            .read_with(cx, |app, _| reading(app, false).0)
            .unwrap()
    };
    let turn = |cx: &mut AsyncApp, id, direct| {
        handle
            .update(cx, |app, _, cx| {
                app.transcript.start();
                let agent = &mut app.project_mut().chat_mut().agent;
                let mut answer = Answer::default();
                answer.prompt = QUESTION.into();
                answer.id = id;
                agent.latest_id = id;
                agent.history.push(answer);
                app.editor.set("", (3, "Agent prompt"), 0, "", cx);
                if direct {
                    app.follow_reply();
                }
            })
            .unwrap();
        draw(cx)
    };
    let grow = |cx: &mut AsyncApp, text: &str| {
        handle
            .update(cx, |app, _, _| {
                app.project_mut()
                    .chat_mut()
                    .agent
                    .history
                    .last_mut()
                    .unwrap()
                    .text
                    .push_str(text);
            })
            .unwrap();
        draw(cx)
    };
    let room = |cx: &mut AsyncApp, room: Room| {
        handle
            .update(cx, |app, w, cx| {
                change_room(app, w, room, cx);
                cx.notify();
            })
            .unwrap();
        draw(cx);
    };
    let zoom = |cx: &mut AsyncApp, percent| {
        handle
            .update(cx, |app, _, cx| {
                app.set_text_size(TextSize::read(percent).unwrap());
                cx.notify();
            })
            .unwrap();
        draw(cx);
    };
    let following = |cx: &mut AsyncApp| {
        handle
            .read_with(cx, |app, _| app.transcript.following())
            .unwrap()
    };
    // Leaves room for the chat beside a pane on a 1024px display too.
    let sidebar = handle
        .update(cx, |app, _, _| {
            std::mem::replace(&mut app.layout.sidebar_width, px(198.))
        })
        .unwrap();
    assert_eq!(turn(cx, 80, false), 0.);
    assert_eq!(grow(cx, "A queued answer"), 0.);
    // The message box gives its lines back in the same moment.
    room(cx, Room::PromptGrows);
    assert!(turn(cx, 81, true) > 0.);
    #[cfg(axio_appkit)]
    room(cx, Room::Back);
    let first = question(handle, cx);
    assert!(first.is_some(), "a sent question is out of sight");
    // The Mac's line above “You” is as tall at every text size. Only the 12
    // points above that line grow.
    let place = |first: f32, percent: f32| match cfg!(axio_appkit) {
        true => first + (12. * percent / 100.).round() - 12.,
        false => first * percent / 100.,
    };
    let narrow = size(px(730.), available.height);
    let stays = async |cx: &mut AsyncApp, away: bool| {
        let check = |cx: &mut AsyncApp, change: &str, percent: f32| {
            let now = question(handle, cx);
            assert_eq!(following(cx), !away, "{change}, scrolled away: {away}");
            let held = now
                .zip(first)
                .is_some_and(|(now, first)| (now - place(first, percent)).abs() <= 2.);
            assert_eq!(held, !away, "{change}: {first:?} -> {now:?}");
        };
        room(cx, Room::TerminalOpens);
        check(cx, "the terminal opened", 100.);
        room(cx, Room::TerminalCloses);
        check(cx, "the terminal closed", 100.);
        for percent in [150, 85, 100] {
            zoom(cx, percent);
            check(cx, "another text size", percent as f32);
        }
        for change in [Room::PaneOpens, Room::PaneCloses] {
            room(cx, change);
            check(cx, "a pane beside the chat", 100.);
        }
        for width in [narrow, available] {
            prepare_viewport(handle.into(), width, cx).await;
            draw(cx);
            check(cx, "another width", 100.);
        }
    };
    stays(cx, false).await;
    grow(cx, "At high water");
    stays(cx, false).await;
    let wheel = |cx: &mut AsyncApp, up: f32| {
        #[cfg(axio_appkit)]
        handle
            .update(cx, |app, _, _| {
                // SAFETY: the window owns the hidden native view on the main thread.
                unsafe { axio_trial_scroll(app.transcript.raw.as_ptr(), up.into()) }
            })
            .unwrap();
        #[cfg(not(axio_appkit))]
        {
            use gpui::{PlatformInput, ScrollDelta, ScrollEvent, point};
            let view = drawn(handle, cx, &"conversation".into()).unwrap();
            gpui::AnyWindowHandle::from(handle)
                .update(cx, |_, w, cx| {
                    w.dispatch_event(
                        PlatformInput::Scroll(ScrollEvent {
                            position: view.center(),
                            delta: ScrollDelta::Pixels(point(px(0.), px(up))),
                            ..Default::default()
                        }),
                        cx,
                    );
                })
                .unwrap();
        }
        draw(cx);
    };
    wheel(cx, 90.);
    stays(cx, true).await;
    // The end is where the question stands at the top again.
    wheel(cx, -9000.);
    assert!(following(cx));
    stays(cx, false).await;
    let held = |cx: &mut AsyncApp| {
        let now = question(handle, cx).zip(first);
        now.is_some_and(|(now, first)| (now - first).abs() <= 2.)
    };
    // Messages from before this window come above it, and the oldest turn makes
    // room for a new one.
    let saved = vec![
        Part::Question("Where is the ebb?".into()),
        Part::Reply("Below the pier.".into()),
    ];
    handle
        .update(cx, |app, _, _| {
            app.project_mut().chat_mut().transcript = Some(saved);
        })
        .unwrap();
    draw(cx);
    assert!(held(cx), "earlier messages took the question's place");
    let oldest = handle
        .update(cx, |app, _, _| {
            app.project_mut().chat_mut().agent.history.remove(0)
        })
        .unwrap();
    draw(cx);
    assert!(held(cx), "a dropped turn took the question's place");
    // Words that need more than a lower view has end it.
    room(cx, Room::TerminalOpens);
    for _ in 0..200 {
        if !held(cx) {
            break;
        }
        grow(cx, " The channel is deep here.");
    }
    room(cx, Room::TerminalCloses);
    assert!(
        following(cx) && !held(cx),
        "space came back below the reply"
    );
    let top = draw(cx);
    assert!(grow(cx, &" there is more room.".repeat(600)) > top);
    for change in [Room::TerminalOpens, Room::TerminalCloses] {
        room(cx, change);
        assert!(following(cx), "{change:?} stopped following");
    }
    handle
        .update(cx, |app, _, _| {
            app.layout.sidebar_width = sidebar;
            app.work_mut().terminals = Default::default();
            let chat = app.project_mut().chat_mut();
            chat.transcript = None;
            chat.agent.history.insert(0, oldest);
            app.transcript.start();
        })
        .unwrap();
    assert_eq!(grow(cx, " Another word."), 0.);
    eprintln!("After sending passed. The question kept its place in every room.");
}

#[cfg(not(axio_appkit))]
fn tab_to_links(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    use gpui::{Bounds, EntityInputHandler};
    handle
        .update(cx, |app, _, cx| {
            app.project_mut().chat_mut().agent.history[0].text =
                "[Tide](src/tide.rs)\n\n".repeat(30);
            app.sync_transcript();
            app.transcript.start();
            cx.notify();
        })
        .unwrap();
    super::clicks::draw(handle, cx);
    for _ in 0..30 {
        handle
            .update(cx, |app, _, cx| {
                assert!(app.transcript.step(true));
                cx.notify();
            })
            .unwrap();
        super::clicks::draw(handle, cx);
        let strip = super::clicks::drawn(handle, cx, &"latest-reply".into());
        handle
            .update(cx, |app, w, cx| {
                let range = app.transcript.raw.borrow().range();
                // The fixture is ASCII, so these byte offsets are UTF-16 offsets too.
                let link = app.transcript.view.update(cx, |pane, cx| {
                    pane.bounds_for_range(range, Bounds::default(), w, cx)
                        .unwrap()
                });
                if let Some(strip) = strip {
                    assert!(
                        link.bottom() <= strip.top(),
                        "link {link:?} under Latest {strip:?}"
                    );
                }
            })
            .unwrap();
    }
}
