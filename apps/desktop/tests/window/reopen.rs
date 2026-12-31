#[cfg(target_os = "macos")]
use super::accessible;
use super::{
    AnyWindowHandle, AsyncApp, Axio, Command, EntityInputHandler, WindowHandle, editor,
    interaction, list_key, pump_until, px, scripted_review, settings_page,
};
use crate::find;
use crate::{activity, changes, chats, files, prompt, terminal, turns};
use gpui::{Bounds, ClipboardItem, Keystroke, MouseDownEvent, MouseUpEvent, PlatformInput};

pub(super) async fn run(handle: WindowHandle<Axio>, option: &str, cx: &mut AsyncApp) {
    workspace(handle, cx).await;
    if option == "--test-reopen" {
        refresh_files(handle, cx).await;
    }
}

fn lists_shortcuts(app: &Axio) -> bool {
    let picker = app.picker.as_ref().unwrap();
    app.picker_title(picker) == "Keyboard shortcuts"
}

async fn workspace(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let data = std::path::PathBuf::from(std::env::var_os("AXIO_DIR").unwrap())
        .canonicalize()
        .unwrap();
    let root = data.parent().unwrap();
    assert!(data.join("review.json").is_file());
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.project().root, root.join("project"))
        })
        .unwrap();
    #[cfg(target_os = "macos")]
    {
        super::request_tree();
        let send = accessible(handle, cx, "Send · type a prompt first");
        assert_eq!(send["role"], "Label");
    }
    let option = std::env::args_os().nth(3).unwrap();
    if option == "--test-reopen" {
        handle
            .update(cx, |app, w, cx| {
                assert!(app.project().recoverable && app.project().tabs.is_empty());
                assert!(app.editor.text().is_empty() && app.project().drafts.is_none());
                app.begin_recovery(&data, true, true, w, cx);
                let p = app.project();
                assert_eq!(p.tabs, ["wave.txt", "New Notes.md"]);
                assert_eq!(p.active.as_deref(), Some("New Notes.md"));
                assert_eq!(app.document.text(), "qa");
                assert_eq!(app.document.cursor(), 1);
                assert_eq!(app.editor.text(), "keep my draft");
                assert_eq!(app.layout.sidebar_width, px(287.));
                assert_eq!(app.layout.dock_width, Some(px(463.)));
                assert_eq!(app.text_size.percent(), 110);
                assert!(!p.work.busy() && p.work.shell().is_none());
                assert!(p.work.chats.iter().all(|c| c.agent.history.is_empty()));
            })
            .unwrap();
        browse_lists(handle, cx);
        eprintln!(
            "Reopen trial passed. Restored layout, tabs, cursor, prompt and file edit without sending, saving or starting a task."
        );
        return;
    }
    assert_eq!(option, "--test-save");
    let window = AnyWindowHandle::from(handle);
    let key = |cx: &mut AsyncApp, name: &'static str| {
        crate::runner::as_a_person(name);
        window
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                let keystroke = Keystroke::parse(name).unwrap();
                assert!(
                    w.dispatch_keystroke(keystroke.clone(), cx),
                    "Unhandled key {name}"
                );
                let up = gpui::KeyUpEvent { keystroke };
                w.dispatch_event(gpui::PlatformInput::KeyUp(up), cx);
            })
            .unwrap();
        crate::runner::came_up(name);
    };
    let draft = |cx: &AsyncApp| handle.read_with(cx, |app, _| app.editor.text()).unwrap();
    let undo = crate::keys::hint("cmd-z", "ctrl-z");
    let redo = crate::keys::hint("cmd-shift-z", "ctrl-y");
    for k in ["w", "a", "v", "e"] {
        key(cx, k);
    }
    assert_eq!(draft(cx), "wave");
    key(cx, undo);
    assert_eq!(draft(cx), "");
    key(cx, redo);
    assert_eq!(draft(cx), "wave");

    let larger = crate::keys::hint("cmd-=", "ctrl-=");
    let smaller = crate::keys::hint("cmd--", "ctrl--");
    let actual = crate::keys::hint("cmd-0", "ctrl-0");
    let check_size = |cx: &mut AsyncApp, expected: u8, line: f32| {
        window.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
        handle
            .update(cx, |app, w, cx| {
                assert_eq!(app.text_size.percent(), expected);
                assert!(app.editor.focused(w, cx));
                assert_eq!(app.editor.prompt_height().1, px(line));
                let caret = app.editor.view.update(cx, |pane, cx| {
                    pane.bounds_for_range(2..2, Bounds::default(), w, cx)
                        .unwrap()
                });
                assert_eq!(caret.size.height, px(line));
                assert_eq!(app.editor.cursor(), 4);
            })
            .unwrap();
    };
    for _ in 0..6 {
        key(cx, larger);
    }
    check_size(cx, 150, 30.);
    for _ in 0..8 {
        key(cx, smaller);
    }
    check_size(cx, 85, 17.);
    key(cx, actual);
    check_size(cx, 100, 20.);
    key(cx, undo);
    assert_eq!(draft(cx), "");
    key(cx, redo);
    assert_eq!(draft(cx), "wave");

    let text = "wave ".repeat(80);
    handle
        .update(cx, |app, _, _| {
            let stamp = app.editor.draft_stamp();
            assert!(app.editor.insert(stamp, &text));
            assert!(!app.editor.insert(stamp, "stale"));
        })
        .unwrap();
    key(cx, "up");
    let moved = handle.read_with(cx, |app, _| app.editor.cursor()).unwrap();
    assert!(
        moved > 0 && moved < draft(cx).len(),
        "Up should move one wrapped row, got {moved}"
    );
    key(cx, "shift-down");
    handle
        .update(cx, |app, _, _| {
            let d = app.editor.raw.borrow();
            assert_eq!(d.range(), moved..d.text.len());
        })
        .unwrap();
    key(cx, undo);
    assert_eq!(draft(cx), "wave");
    handle
        .update(cx, |app, _, _| {
            assert!(app.editor.insert(app.editor.draft_stamp(), "\r\nx\r\nwave"));
        })
        .unwrap();
    // Draw the taller prompt in the same event, before the listener runs.
    window.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
    handle
        .read_with(cx, |app, _| {
            use std::task::{Context, Poll, Waker};

            let mut task = Context::from_waker(Waker::noop());
            let mut next = || std::pin::pin!(app.editor.changes.next()).poll(&mut task);
            assert_eq!(next(), Poll::Ready(true), "resize swallowed the edit");
            assert_eq!(next(), Poll::Pending, "resize queued a second change");
        })
        .unwrap();
    key(cx, "up");
    handle
        .read_with(cx, |app, _| {
            let (height, line) = app.editor.prompt_height();
            assert_eq!(
                height,
                line * 3.,
                "Three short lines must fit without wrapping"
            );
        })
        .unwrap();
    assert_eq!(
        handle.read_with(cx, |app, _| app.editor.cursor()).unwrap(),
        7
    );
    key(cx, "up");
    assert_eq!(
        handle.read_with(cx, |app, _| app.editor.cursor()).unwrap(),
        4
    );
    key(cx, "shift-down");
    key(cx, "shift-down");
    handle
        .update(cx, |app, _, _| {
            let d = app.editor.raw.borrow();
            assert_eq!(&d.text[d.range()], "\r\nx\r\nwave");
        })
        .unwrap();
    key(cx, undo);
    assert_eq!(draft(cx), "wave");

    // Cross page boundaries on one logical line with no hard line breaks.
    handle
        .update(cx, |app, _, _| {
            assert!(
                app.editor
                    .insert(app.editor.draft_stamp(), &"river ".repeat(500))
            );
        })
        .unwrap();
    key(cx, "ctrl-home");
    key(cx, "pagedown");
    let page = handle.read_with(cx, |app, _| app.editor.cursor()).unwrap();
    assert!(page > 0 && page < draft(cx).len());
    key(cx, "shift-pageup");
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.editor.raw.borrow().range(), 0..page);
        })
        .unwrap();
    key(cx, undo);
    assert_eq!(draft(cx), "wave");

    key(cx, crate::keys::hint("cmd-shift-e", "ctrl-shift-e"));
    window.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
    handle
        .update(cx, |app, w, cx| {
            assert!(
                app.file_browser.focus.contains_focused(w, cx),
                "Focus file should let arrows browse"
            );
            assert!(!app.file_browser.focus.is_focused(w));
        })
        .unwrap();
    handle
        .update(cx, |app, w, cx| {
            app.act(
                Command::Files(files::Command::Open("wave.txt".into())),
                w,
                cx,
            );
            assert!(app.document.focused(w, cx));
            assert_eq!(app.document.text(), "lagoon\nx\nlagoon\n");
        })
        .unwrap();
    window
        .update(cx, |view, w, cx| {
            w.draw(cx).clear(cx);
            let editor = view
                .downcast::<Axio>()
                .unwrap()
                .read(cx)
                .document
                .view
                .clone();
            let mut position = editor.update(cx, |pane, cx| {
                pane.bounds_for_range(2..2, Bounds::default(), w, cx)
                    .unwrap()
                    .origin
            });
            position.y += px(8.);
            w.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    position,
                    click_count: 2,
                    ..Default::default()
                }),
                cx,
            );
            w.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    position,
                    click_count: 2,
                    ..Default::default()
                }),
                cx,
            );
        })
        .unwrap();
    let file = |cx: &AsyncApp| handle.read_with(cx, |app, _| app.document.text()).unwrap();
    key(cx, larger);
    key(cx, actual);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.document.raw.borrow().range(), 0..6);
        })
        .unwrap();
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Prompt(prompt::Command::AddSelection), w, cx);
            assert!(app.editor.focused(w, cx));
            assert!(!app.work().running());
        })
        .unwrap();
    assert_eq!(draft(cx), "wave\n\nwave.txt:1\n```\nlagoon\n```\n");
    key(cx, undo);
    assert_eq!(draft(cx), "wave");
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Files(files::Command::Focus), w, cx);
            assert_eq!(app.document.raw.borrow().range(), 0..6);
        })
        .unwrap();
    for k in ["s", "e", "a"] {
        key(cx, k);
    }
    assert_eq!(file(cx), "sea\nx\nlagoon\n");
    handle
        .update(cx, |app, w, cx| {
            app.document.view.update(cx, |pane, cx| {
                pane.paste(ClipboardItem::new_string("!".into()), w, cx);
            });
        })
        .unwrap();
    key(cx, "x");
    assert_eq!(file(cx), "sea!x\nx\nlagoon\n");
    key(cx, undo);
    assert_eq!(file(cx), "sea!\nx\nlagoon\n");
    assert_eq!(draft(cx), "wave", "file undo changed the draft");
    // The draft can still redo Add Selection while the file can redo x.
    key(cx, redo);
    assert_eq!(
        file(cx),
        "sea!x\nx\nlagoon\n",
        "file redo missed its editor"
    );
    assert_eq!(draft(cx), "wave", "file redo changed the draft");
    key(cx, undo);
    assert_eq!(file(cx), "sea!\nx\nlagoon\n");
    key(cx, undo);
    assert_eq!(file(cx), "sea\nx\nlagoon\n");
    key(cx, undo);
    assert_eq!(file(cx), "lagoon\nx\nlagoon\n");
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.document.raw.borrow().range(), 0..6);
        })
        .unwrap();
    handle
        .update(cx, |app, w, cx| {
            app.document.select_all();
            app.document.view.update(cx, |pane, cx| {
                pane.paste(ClipboardItem::new_string("sea\nx\nbay\n".into()), w, cx);
            });
            app.act(Command::Files(files::Command::Review), w, cx);
            assert!(app.project().review);
            assert_eq!(app.document.text(), "lagoon\nsea\nx\nlagoon\nbay\n");
            app.document.select_all();
            let doc = app.document.raw.borrow();
            assert_eq!(&doc.text[doc.range()], "lagoon\nsea\nx\nlagoon\nbay\n");
            assert_eq!(doc.review_marks, b"-+ -+");
            assert!(!doc.editable());
        })
        .unwrap();
    window.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Files(files::Command::Review), w, cx);
            assert!(!app.project().review);
            assert!(app.document.raw.borrow().review_marks.is_empty());
        })
        .unwrap();
    assert_eq!(file(cx), "sea\nx\nbay\n");
    key(cx, undo);
    assert_eq!(file(cx), "lagoon\nx\nlagoon\n");
    key(cx, crate::keys::hint("cmd-p", "ctrl-p"));
    handle
        .update(cx, |app, w, cx| {
            assert!(app.picker.is_some());
            app.field.set(
                ":3:5",
                (7, "File name or path, optional line and column"),
                4,
                "",
                cx,
            );
            app.choose(w, cx);
            assert_eq!((app.document.line(), app.document.column()), (3, 5));
            app.follow("wave.txt:1:3", w, cx);
            assert_eq!((app.document.line(), app.document.column()), (1, 3));
            app.follow("wave.txt:1:99", w, cx);
            assert_eq!((app.document.line(), app.document.column()), (1, 3));
        })
        .unwrap();
    key(cx, crate::keys::hint("cmd-f", "ctrl-f"));
    handle
        .update(cx, |app, _, cx| {
            app.find.field.set("lagoon", (6, "Find"), 6, "", cx);
            app.update_find(0);
            assert_eq!(app.find.count, "1 of 2");
        })
        .unwrap();
    key(cx, crate::keys::hint("cmd-g", "ctrl-g"));
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.find.count, "2 of 2");
            assert_eq!(app.document.raw.borrow().range(), 9..15);
        })
        .unwrap();
    key(cx, "escape");
    key(cx, crate::keys::hint("cmd-l", "ctrl-l"));
    key(cx, undo);
    assert_eq!(draft(cx), "");
    assert_eq!(file(cx), "lagoon\nx\nlagoon\n");
    key(cx, crate::keys::hint("cmd-shift-p", "ctrl-shift-p"));
    handle
        .update(cx, |app, w, cx| {
            app.field
                .set("Larger text", (16, "Search changed lines"), 11, "", cx);
            app.update_picker(0, w, cx);
        })
        .unwrap();
    key(cx, larger);
    handle
        .update(cx, |app, w, cx| {
            assert!(app.picker.is_some() && app.field.focused(w, cx));
            assert_eq!(app.field.text(), "Larger text");
            assert_eq!(app.text_size.percent(), 110);
        })
        .unwrap();
    list_key(handle, cx, "enter");
    handle
        .read_with(cx, |app, _| {
            assert!(!app.covered());
            assert_eq!(app.text_size.percent(), 120);
        })
        .unwrap();
    settings_page::from_commands(handle, cx);
    settings_page::values(handle, cx).await;
    settings_page::second_presses(handle, cx).await;
    settings_page::held_from_elsewhere(handle, cx).await;
    settings_page::from_another_app(handle, cx).await;
    settings_page::from_a_section(handle, cx);
    key(cx, actual);
    key(cx, crate::keys::hint("cmd-,", "ctrl-,"));
    key(cx, smaller);
    handle
        .read_with(cx, |app, _| {
            let rows = app.setting_sections().into_iter().flat_map(|s| s.rows);
            assert!(app.settings_open());
            assert!(
                rows.filter(|r| matches!(r.command, Command::DefaultText))
                    .any(|r| r.value == "90%")
            );
        })
        .unwrap();
    key(cx, actual);
    handle
        .update(cx, |app, _, _| {
            let rows: Vec<_> = app
                .setting_sections()
                .into_iter()
                .flat_map(|s| s.rows)
                .collect();
            assert!(
                rows.iter()
                    .any(|e| matches!(e.command, Command::Prompt(prompt::Command::DraftRecovery)))
            );
            assert!(!rows.iter().any(|e| matches!(
                e.command,
                Command::Chats(chats::Command::RemoveProject) | Command::Turns(turns::Command::Ask)
            )));
        })
        .unwrap();
    for query in [
        "background reviews",
        #[cfg(unix)]
        "startup files",
        "Wrap editor",
    ] {
        settings_page::search(handle, cx, query);
        for off in [true, false] {
            if !off {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(125))
                    .await;
            }
            list_key(handle, cx, "enter");
            handle
                .update(cx, |app, w, cx| {
                    let stored = match query {
                        "background reviews" => app.quiet,
                        #[cfg(unix)]
                        "startup files" => app.bare_shell,
                        _ => app.unwrapped,
                    };
                    assert_eq!(stored, off);
                    assert_eq!(
                        settings_page::value(app, query),
                        if off { "Off" } else { "On" }
                    );
                    assert!(
                        app.page
                            .as_ref()
                            .unwrap()
                            .list
                            .focused_index(w, cx)
                            .is_some()
                    );
                })
                .unwrap();
        }
    }
    settings_page::double_click(handle, cx);
    settings_page::search(handle, cx, "Keyboard shortcuts");
    list_key(handle, cx, "enter");
    handle
        .update(cx, |app, w, cx| {
            assert!(lists_shortcuts(app) && app.field.focused(w, cx));
            app.field.set(
                "close window",
                (18, "Search keyboard shortcuts"),
                12,
                "",
                cx,
            );
            app.update_picker(0, w, cx);
            assert_eq!(app.picker.as_ref().unwrap().total, 1);
        })
        .unwrap();
    key(cx, "enter");
    handle
        .read_with(cx, |app, _| assert!(lists_shortcuts(app)))
        .unwrap();
    key(cx, "escape");
    handle
        .read_with(cx, |app, _| {
            assert_eq!(settings_page::value(app, "Keyboard shortcuts"), "View");
        })
        .unwrap();
    key(cx, "escape");
    handle
        .update(cx, |app, w, cx| {
            assert!(app.picker.is_none() && app.editor.focused(w, cx))
        })
        .unwrap();
    eprintln!("Shortcuts passed. Enter in Help ran no action and Escape returned to the prompt.");
    // From here on the side pane covers the prompt.
    handle
        .update(cx, |app, _, _| {
            app.layout.sidebar_width = px(386.);
            app.layout.terminal_height = Some(px(170.));
        })
        .unwrap();
    let act = |cx: &mut AsyncApp, cmd| {
        handle.update(cx, |app, w, cx| app.act(cmd, w, cx)).unwrap();
        window.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
        handle
            .read_with(cx, |app, _| app.transcript.raw.borrow().text.clone())
            .unwrap()
    };
    handle
        .update(cx, |app, _, _| {
            let p = app.project_mut();
            p.changes.scope = crate::changes::Scope::Untracked;
            p.changes.snapshot = Some(crate::changes::inspect_scope(&p.root, p.changes.scope));
            assert_eq!(
                p.changes
                    .snapshot
                    .as_ref()
                    .unwrap()
                    .as_ref()
                    .unwrap()
                    .files
                    .len(),
                1
            );
        })
        .unwrap();
    act(cx, Command::Changes(changes::Command::Toggle));
    act(cx, Command::Changes(changes::Command::Patch(0)));
    let patch_target = handle
        .read_with(cx, |app, _| app.project().patch_target(app.index).unwrap())
        .unwrap();
    let comment = handle
        .read_with(cx, |app, _| {
            let p = app.project();
            let file = &p.changes.snapshot.as_ref().unwrap().as_ref().unwrap().files[0];
            let row = file.readable().nth(2).unwrap();
            p.comment_target(app.index, 2, &row).unwrap()
        })
        .unwrap();
    act(
        cx,
        Command::Changes(changes::Command::CommentLine(comment.clone())),
    );
    let quote = "wave.txt · Untracked · added, new line 2 (snapshot)\n```\nx\n```\n";
    assert_eq!(draft(cx), quote);
    handle
        .update(cx, |app, w, cx| {
            assert!(app.editor.focused(w, cx));
            app.editor.raw.borrow_mut().insert("Why this value?");
        })
        .unwrap();
    let first = draft(cx);
    assert_eq!(first, format!("{quote}Why this value?"));
    let reopen_changes = |cx: &mut AsyncApp| {
        if handle
            .read_with(cx, |app, _| app.project().dock.is_none())
            .unwrap()
        {
            // In a narrow window adding a line reveals the composer. A
            // hidden patch must not respond to a delayed click.
            let before = draft(cx);
            act(
                cx,
                Command::Changes(changes::Command::CommentLine(comment.clone())),
            );
            assert_eq!(draft(cx), before);
            act(cx, Command::Changes(changes::Command::Toggle));
        }
    };
    reopen_changes(cx);
    act(
        cx,
        Command::Changes(changes::Command::CommentLine(comment.clone())),
    );
    assert_eq!(draft(cx), format!("{first}\n\n{quote}"));
    key(cx, undo);
    assert_eq!(draft(cx), first);
    key(cx, undo);
    assert_eq!(draft(cx), quote);
    key(cx, undo);
    assert_eq!(draft(cx), "");
    eprintln!("Line feedback passed. Quoted one change twice with independent undo and no send.");
    reopen_changes(cx);
    act(
        cx,
        Command::Changes(changes::Command::AddPatch(patch_target.clone())),
    );
    assert_eq!(
        draft(cx),
        "wave.txt · Untracked patch (snapshot)\n```diff\n@@ -0,0 +1,3 @@\n+lagoon\n+x\n+lagoon\n```\n"
    );
    key(cx, undo);
    assert_eq!(draft(cx), "");
    handle
        .read_with(cx, |app, _| {
            assert!(app.project().chat().agent.history.is_empty())
        })
        .unwrap();
    act(cx, Command::Changes(changes::Command::Lines));
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.picker.as_ref().unwrap().entries.len(), 3);
            app.field
                .set("wave.txt:2", (16, "Search changed lines"), 10, "", cx);
            app.update_picker(0, w, cx);
        })
        .unwrap();
    key(cx, larger);
    key(cx, actual);
    handle
        .update(cx, |app, w, cx| {
            assert!(
                app.picker
                    .as_ref()
                    .and_then(|picker| picker.shown::<changes::lines::Lines>())
                    .is_some()
            );
            assert!(app.field.focused(w, cx));
            assert_eq!(app.field.text(), "wave.txt:2");
        })
        .unwrap();
    key(cx, "enter");
    handle
        .update(cx, |app, w, cx| {
            assert!(app.picker.is_none());
            assert!(app.document.focused(w, cx));
            assert_eq!((app.document.line(), app.document.column()), (2, 1));
        })
        .unwrap();
    act(cx, Command::Changes(changes::Command::CommentLine(comment)));
    assert_eq!(draft(cx), "");
    act(
        cx,
        Command::Changes(changes::Command::AddPatch(patch_target)),
    );
    assert_eq!(draft(cx), "");
    let (run, request) = handle
        .update(cx, |app, _, _| start_review(app.project_mut()))
        .unwrap();
    interaction::review_row(handle, cx, run, request);
    handle
        .update(cx, |app, _, _| {
            app.editor.raw.borrow_mut().insert("follow-up 🪸");
        })
        .unwrap();
    act(cx, Command::Prompt(prompt::Command::QueueFollowUp));
    assert!(draft(cx).is_empty());
    handle
        .read_with(cx, |app, _| {
            let chat = app.project().chat();
            assert_eq!(&*chat.follow_ups[0].text, "follow-up 🪸");
            assert_eq!(chat.agent.target(), Some(run));
            assert!(chat.agent.pending_review().is_some());
        })
        .unwrap();
    handle
        .update(cx, |app, _, _| {
            app.editor.raw.borrow_mut().insert("second 🌊")
        })
        .unwrap();
    act(cx, Command::Prompt(prompt::Command::QueueFollowUp));
    handle
        .update(cx, |app, _, _| {
            app.editor.raw.borrow_mut().insert("second (obsolete)");
        })
        .unwrap();
    act(cx, Command::Prompt(prompt::Command::QueueFollowUp));
    act(cx, Command::Prompt(prompt::Command::FollowUps));
    handle
        .update(cx, |app, w, cx| {
            app.field
                .set("second", (19, "Search queued follow-ups"), 6, "", cx);
            app.update_picker(1, w, cx);
            let item = app.picker.as_ref().unwrap().selected_follow_up().unwrap();
            assert_eq!(item.index, 2);
            app.finish_removal(&item, false, w, cx);
            assert_eq!(app.project().chat().follow_ups.len(), 3);
            app.update_picker(-1, w, cx);
            app.finish_removal(&item, true, w, cx);
            assert!(app.notice.text.ends_with("Nothing removed."));
            assert_eq!(app.project().chat().follow_ups.len(), 3);
            app.update_picker(1, w, cx);
            app.finish_removal(&item, true, w, cx);
            assert_eq!(app.field.text(), "second");
            assert!(app.field.focused(w, cx));
            let list = app.picker.as_ref().unwrap();
            assert_eq!((list.total, list.selected), (1, 0));
            assert_eq!(list.selected_follow_up().unwrap().index, 1);
            assert_eq!(app.project().chat().follow_ups.len(), 2);
            assert!(app.project().chat().agent.pending_review().is_some());
        })
        .unwrap();
    key(cx, "escape");
    act(cx, Command::Prompt(prompt::Command::FollowUps));
    key(cx, "down");
    let stale = handle
        .read_with(cx, |app, _| {
            let list = app.picker.as_ref().unwrap();
            assert_eq!(list.selected, 1);
            list.entries[0].command.clone()
        })
        .unwrap();
    key(cx, "shift-enter");
    handle
        .read_with(cx, |app, _| {
            assert!(app.picker.is_none());
            assert_eq!(&*app.project().chat().follow_ups[0].text, "second 🌊");
        })
        .unwrap();
    act(cx, Command::Prompt(prompt::Command::FollowUps));
    act(cx, stale);
    handle
        .update(cx, |app, w, cx| {
            assert!(app.picker.is_some() && app.field.focused(w, cx));
            app.field
                .set("SECOND", (19, "Search queued follow-ups"), 6, "", cx);
            app.update_picker(0, w, cx);
            assert_eq!(app.picker.as_ref().unwrap().total, 1);
        })
        .unwrap();
    key(cx, "enter");
    assert_eq!(draft(cx), "second 🌊");
    act(cx, Command::Prompt(prompt::Command::FollowUps));
    crate::runner::read_list(handle, cx);
    key(cx, "enter");
    assert_eq!(draft(cx), "second 🌊");
    handle
        .update(cx, |app, _, _| {
            let chat = app.project().chat();
            assert_eq!(chat.follow_ups.len(), 1);
            assert_eq!(chat.agent.target(), Some(run));
            assert!(chat.agent.pending_review().is_some());
            app.editor.select_all();
            app.editor.raw.borrow_mut().insert("");
        })
        .unwrap();
    act(
        cx,
        Command::Activity(activity::Command::Filter(crate::activity::Filter::Queued)),
    );
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.picker.as_ref().unwrap().total, 1)
        })
        .unwrap();
    act(cx, Command::CancelField);
    eprintln!(
        "Queue selection passed. Moved and filtered a follow-up while preserving approval, draft and stale targets."
    );
    act(cx, Command::ResetLayout);
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.layout.sidebar_width, px(242.));
            assert_eq!(app.layout.terminal_height, None);
        })
        .unwrap();
    act(cx, Command::Chats(chats::Command::New));
    handle
        .update(cx, |app, _, _| {
            assert!(app.project().chat().agent.pending_review().is_none());
            assert!(app.editor.insert(app.editor.draft_stamp(), "keep my draft"));
        })
        .unwrap();
    key(cx, crate::keys::hint("cmd-alt-a", "ctrl-alt-a"));
    let preview = act(cx, Command::Activity(activity::Command::List));
    handle
        .read_with(cx, |app, _| {
            let p = app.project();
            assert!(p.chat().agent.reviewing());
            assert_eq!(p.work.chats.last().unwrap().note, "keep my draft");
            let groups = crate::ui::activity::groups(&app.projects, &app.returned);
            let first = &groups[0].1[0];
            assert!(
                matches!(first.cmd, Command::Chats(chats::Command::Show(_, n)) if n == p.selected)
            );
        })
        .unwrap();
    act(cx, Command::Activity(activity::Command::List));
    pages(handle, cx);
    assert!(preview.contains("+island"));
    let (other_run, other_request) = handle
        .update(cx, |app, _, _| {
            let mut other = crate::Project::open(&root.join("other")).unwrap();
            other.collapsed = true;
            let review = start_review(&mut other);
            app.projects.push(other);
            review
        })
        .unwrap();
    assert_ne!(run, other_run);
    use crate::activity::Filter;
    act(
        cx,
        Command::Activity(activity::Command::Filter(Filter::Review)),
    );
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.picker.as_ref().unwrap().total, 2);
            app.field
                .set("other", (10, "Search agent activity"), 5, "", cx);
            app.update_picker(0, w, cx);
            assert_eq!(app.picker.as_ref().unwrap().total, 1);
        })
        .unwrap();
    act(
        cx,
        Command::Activity(activity::Command::Filter(Filter::Unread)),
    );
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.field.text(), "other");
            assert_eq!(app.picker.as_ref().unwrap().total, 0);
        })
        .unwrap();
    act(
        cx,
        Command::Activity(activity::Command::Filter(Filter::Failed)),
    );
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.field.text(), "other");
            assert_eq!(
                app.picker.as_ref().unwrap().total,
                0,
                "waiting for a decision is not a failure"
            );
        })
        .unwrap();
    act(
        cx,
        Command::Activity(activity::Command::Filter(Filter::Running)),
    );
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.field.text(), "other");
            assert_eq!(app.picker.as_ref().unwrap().total, 1);
        })
        .unwrap();
    key(cx, "escape");
    act(cx, Command::Activity(activity::Command::NextReview));
    // A stale click from the other project cannot answer this request.
    act(
        cx,
        Command::Turns(turns::Command::DecideAction(run, request, false)),
    );
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.index, 2);
            assert!(!app.project().collapsed);
            let (id, proposal) = app.project().chat().agent.pending_review().unwrap();
            assert_eq!(id, other_run);
            assert!(proposal.open);
        })
        .unwrap();
    act(cx, Command::Activity(activity::Command::NextReview));
    handle
        .read_with(cx, |app, _| assert_eq!(app.index, 1))
        .unwrap();
    let preview = act(
        cx,
        Command::Turns(turns::Command::ReviewAction(run, request, true)),
    );
    assert!(preview.contains("Review changes to wave.txt") && preview.contains("+island"));
    assert!(!preview.contains("Check the proposed edit"));
    handle
        .update(cx, |app, _, _| {
            {
                let mut d = app.transcript.raw.borrow_mut();
                let at = d.text.find("+island").unwrap();
                d.select(at, at + "+island".len());
            }
            app.project_mut().chat_mut().note = "draft during review".into();
            app.sync_transcript();
            let d = app.transcript.raw.borrow();
            assert_eq!(&d.text[d.range()], "+island", "typing reset the review");
        })
        .unwrap();
    let chat = act(
        cx,
        Command::Turns(turns::Command::ReviewAction(run, request, false)),
    );
    handle
        .read_with(cx, |app, _| {
            assert!(
                app.transcript.raw.borrow().range().is_empty(),
                "the review selection leaked into chat"
            );
        })
        .unwrap();
    assert!(chat.contains("Check the proposed edit") && !chat.contains("+island"));
    act(
        cx,
        Command::Turns(turns::Command::ReviewAction(run, request, true)),
    );
    act(
        cx,
        Command::Turns(turns::Command::DecideAction(run, request, false)),
    );
    handle
        .update(cx, |app, _, _| {
            let a = &mut app.project_mut().chat_mut().agent;
            pump_until(a, |a| !a.running());
            assert_eq!(a.history.last().unwrap().status, "Tool refused");
            assert!(!a.decide(run, request, true));
        })
        .unwrap();
    assert!(draft(cx).is_empty());
    act(cx, Command::Prompt(prompt::Command::NextFollowUp));
    assert_eq!(draft(cx), "follow-up 🪸");
    handle
        .update(cx, |app, w, cx| {
            app.follow(&format!("axio:reuse/{run}"), w, cx);
            assert_eq!(app.editor.text(), "follow-up 🪸");
            app.follow(&format!("axio:queue-reuse/{other_run}"), w, cx);
            assert_eq!(app.editor.text(), "follow-up 🪸");
            app.follow(&format!("axio:queue-reuse/{run}"), w, cx);
            assert_eq!(app.editor.text(), "Check the proposed edit");
            let chat = app.project().chat();
            assert_eq!(chat.follow_ups.len(), 1);
            assert_eq!(&*chat.follow_ups[0].text, "follow-up 🪸");
            assert!(!chat.agent.running());
        })
        .unwrap();
    handle
        .update(cx, |app, _, _| {
            assert!(!app.project().chat().agent.running());
            app.editor.select_all();
            app.editor.raw.borrow_mut().insert("");
        })
        .unwrap();
    eprintln!(
        "Queue passed. A scripted review stayed pending and the follow-up waited for recall."
    );
    act(cx, Command::Activity(activity::Command::NextReview));
    // A note belongs to a particular request, never to a draft or a palette query.
    act(cx, Command::Commands);
    handle
        .update(cx, |app, w, cx| {
            app.field
                .set("decline with note", (8, "Search commands"), 17, "", cx);
            app.update_picker(0, w, cx);
            assert_eq!(
                app.picker.as_ref().unwrap().total,
                1,
                "missing review note command"
            );
            app.choose(w, cx);
            assert!(app.field.text().is_empty());
        })
        .unwrap();
    interaction::draw(handle, cx);
    handle
        .update(cx, |app, w, cx| {
            for invalid in ["", "hidden\u{2069}", &"山".repeat(342)] {
                app.field
                    .set(invalid, (25, "Note for the agent"), 0, "", cx);
                app.choose(w, cx);
                assert!(!app.confirming && !w.has_active_prompt());
                assert_eq!(app.field.text(), invalid);
            }
        })
        .unwrap();
    key(cx, "escape");
    handle
        .read_with(cx, |app, _| {
            assert!(app.picker.is_none());
            assert!(app.project().chat().agent.pending_review().is_some());
        })
        .unwrap();
    act(
        cx,
        Command::Turns(turns::Command::DeclineNote(run, request)),
    );
    handle
        .read_with(cx, |app, _| assert!(app.picker.is_none()))
        .unwrap();
    act(
        cx,
        Command::Turns(turns::Command::DeclineNote(other_run, other_request)),
    );
    let note = "Please show alternatives instead 🐚";
    for marked in [true, false] {
        handle
            .update(cx, |app, _, cx| {
                app.field.set(note, (25, "Note for the agent"), 0, "", cx);
            })
            .unwrap();
        interaction::draw(handle, cx);
        let button = |cx: &mut AsyncApp, id: &'static str| {
            crate::runner::drawn(handle, cx, &id.into()).expect(id)
        };
        let send = button(cx, "confirm-note").center();
        super::access::click_to_the_front(handle, cx, send, marked);
        handle
            .update(cx, |app, w, _| {
                let asks = app.confirming || w.has_active_prompt();
                assert!(!asks, "a click to the front would send the note");
                assert_eq!(app.field.text(), note);
            })
            .unwrap();
        let cancel = button(cx, "cancel-note").center();
        super::access::click_to_the_front(handle, cx, cancel, marked);
        handle
            .read_with(cx, |app, _| {
                assert!(app.picker.is_none(), "Cancel needs a second click");
                assert!(app.project().chat().agent.pending_review().is_some());
            })
            .unwrap();
        act(
            cx,
            Command::Turns(turns::Command::DeclineNote(other_run, other_request)),
        );
    }
    for attempt in 0..3 {
        handle
            .update(cx, |app, w, cx| {
                if attempt != 1 {
                    app.field.set(note, (25, "Note for the agent"), 0, "", cx);
                }
                assert_eq!(app.field.text(), note);
                app.choose(w, cx);
                assert!(app.confirming && w.has_active_prompt());
                if attempt == 1 {
                    app.field.set(
                        "changed during confirmation",
                        (25, "Note for the agent"),
                        0,
                        "",
                        cx,
                    );
                }
            })
            .unwrap();
        interaction::draw(handle, cx);
        if attempt != 0 {
            list_key(handle, cx, "tab");
        }
        list_key(handle, cx, "enter");
        interaction::wait_for_answer(handle, cx).await;
        handle
            .read_with(cx, |app, _| {
                if attempt < 2 {
                    assert!(app.picker.is_some());
                    assert!(app.project().chat().agent.pending_review().is_some());
                } else {
                    assert!(app.picker.is_none());
                    assert!(app.field.text().is_empty());
                    assert_eq!(
                        std::fs::read(app.project().root.join("wave.txt")).unwrap(),
                        b"lagoon\nx\nlagoon\n"
                    );
                }
            })
            .unwrap();
    }
    eprintln!("Decline notes passed. Cancel and stale decisions left the action pending.");
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.index, 2);
            let a = &mut app.project_mut().chat_mut().agent;
            pump_until(a, |a| !a.running());
            assert_eq!(a.history.last().unwrap().status, "Tool refused");
        })
        .unwrap();
    handle
        .update(cx, |app, _, _| {
            app.projects[1].collapsed = true;
            app.projects[1].work.chats[0].unread = true;
            // This window is not in front. If the app saw the turn end before this step did, the chat on
            // screen is unread as well.
            app.project_mut().chat_mut().unread = false;
        })
        .unwrap();
    let next_unread = crate::keys::hint("cmd-alt-u", "ctrl-alt-u");
    key(cx, next_unread);
    handle
        .read_with(cx, |app, _| {
            assert_eq!((app.index, app.project().selected), (1, 0));
            assert!(!app.project().collapsed);
            assert!(!app.project().chat().unread);
            assert_eq!(
                app.project().work.chats.last().unwrap().note,
                "keep my draft"
            );
        })
        .unwrap();
    key(cx, next_unread);
    handle
        .read_with(cx, |app, _| {
            assert_eq!((app.index, app.project().selected), (1, 0))
        })
        .unwrap();
    let new_file = crate::keys::hint("cmd-alt-n", "ctrl-alt-n");
    let enter_path = |cx: &mut AsyncApp, path: &str| {
        handle
            .update(cx, |app, w, cx| {
                assert_eq!(app.picker.as_ref().unwrap().creating(), Some(app.index));
                app.field.set(
                    path,
                    (14, "New file path"),
                    path.encode_utf16().count(),
                    "",
                    cx,
                );
                app.update_picker(0, w, cx);
            })
            .unwrap();
    };
    key(cx, new_file);
    enter_path(cx, "cancel.txt");
    key(cx, "escape");
    key(cx, new_file);
    enter_path(cx, "wave.txt");
    key(cx, "enter");
    handle
        .read_with(cx, |app, _| {
            assert!(app.notice.problem.is_some());
            assert!(!app.project().root.join("cancel.txt").exists());
        })
        .unwrap();
    enter_path(cx, "New Notes.md");
    key(cx, "enter");
    assert_eq!(file(cx), "");
    handle
        .read_with(cx, |app, _| {
            assert!(app.picker.is_none() && app.project().editing());
            assert_eq!(app.project().active.as_deref(), Some("New Notes.md"));
            assert!(app.project().root.join("New Notes.md").is_file());
        })
        .unwrap();
    key(cx, "q");
    key(cx, "a");
    key(cx, "left");
    #[cfg(unix)]
    {
        handle
            .update(cx, |app, w, cx| {
                let shell =
                    crate::terminal::Terminal::launch(&app.project().root, &data, 16, 80).unwrap();
                app.work_mut().terminals.fixture(shell);
                app.work_mut().panel = true;
                w.focus(&app.terminal_focus, cx);
            })
            .unwrap();
        use gpui::InputHandler;
        let mut ime = handle
            .update(cx, |app, _, cx| {
                let shell = app.work_mut().shell_mut().unwrap();
                shell.send(b"printf 'ime[%s]\\n' '").unwrap();
                crate::terminal::composition::Input {
                    app: cx.weak_entity(),
                    mark: shell.mark.clone(),
                    caret: gpui::Bounds::default(),
                }
            })
            .unwrap();
        window
            .update(cx, |_, w, cx| {
                ime.replace_and_mark_text_in_range(None, "に", Some(1..1), w, cx);
                assert_eq!(ime.marked_text_range(w, cx), Some(0..1));
                ime.replace_text_in_range(None, "日本", w, cx);
                assert_eq!(ime.marked_text_range(w, cx), None);
            })
            .unwrap();
        handle
            .update(cx, |app, _, _| {
                let shell = app.work_mut().shell_mut().unwrap();
                shell.send(b"'\r").unwrap();
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
                while !shell.parser.screen().contents().contains("ime[日本]") {
                    shell.pump();
                    assert!(
                        std::time::Instant::now() < deadline,
                        "missing IME commit on {:?}",
                        shell.parser.screen().contents()
                    );
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
            })
            .unwrap();
        let mut columns = Vec::new();
        for (n, percent) in [100, 150, 85, 100].into_iter().enumerate() {
            match n {
                1 => {
                    for _ in 0..5 {
                        key(cx, larger);
                    }
                }
                2 => {
                    for _ in 0..7 {
                        key(cx, smaller);
                    }
                }
                3 => key(cx, actual),
                _ => {}
            }
            window.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
            handle
                .update(cx, |app, w, _| {
                    assert!(app.terminal_focus.is_focused(w));
                    assert_eq!(app.text_size.percent(), percent);
                    let shell = app.work_mut().shell_mut().unwrap();
                    let (rows, cols) = shell.parser.screen().size();
                    columns.push(cols.get());
                    let expected = format!("size{n} {rows} {cols}");
                    shell
                        .send(format!("printf 'size%d ' {n}; stty size\r").as_bytes())
                        .unwrap();
                    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
                    while !shell.parser.screen().contents().contains(&expected) {
                        shell.pump();
                        assert!(
                            std::time::Instant::now() < deadline,
                            "expected {expected} on {:?}",
                            shell.parser.screen().contents()
                        );
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                    eprintln!("Terminal at {percent}% reported {rows} rows and {cols} columns.");
                })
                .unwrap();
            #[cfg(target_os = "macos")]
            {
                let terminal = accessible(handle, cx, "Project shell");
                let visible = handle
                    .read_with(cx, |app, _| {
                        app.work().shell().unwrap().parser.screen().contents()
                    })
                    .unwrap();
                assert!(visible.contains(&format!("size{n} ")));
                assert_eq!(terminal["value"], visible);
            }
        }
        assert!(columns[1] < columns[0] && columns[2] > columns[0]);
        assert_eq!(columns[3], columns[0]);
        handle
            .update(cx, |app, w, cx| {
                app.act(Command::Files(files::Command::Focus), w, cx);
            })
            .unwrap();
        handle
            .update(cx, |app, w, cx| w.focus(&app.terminal_focus, cx))
            .unwrap();
        window
            .update(cx, |_, w, cx| {
                ime.replace_and_mark_text_in_range(None, "stale", None, w, cx);
                assert_eq!(ime.marked_text_range(w, cx), None);
            })
            .unwrap();
        eprintln!(
            "Terminal committed composed text once and ignored the old input handler after refocus."
        );
        handle
            .update(cx, |app, w, cx| {
                app.work_mut().panel = false;
                app.work_mut().terminals = Default::default();
                app.act(Command::Files(files::Command::Focus), w, cx);
            })
            .unwrap();
    }
    key(cx, larger);
    handle
        .update(cx, |app, w, cx| {
            app.layout.sidebar_width = px(287.);
            app.layout.dock_width = Some(px(463.));
            app.capture();
            app.begin_recovery(&data, false, true, w, cx);
            assert!(app.project().drafts.is_some());
            app.capture();
            assert_eq!(app.project().flush_recovery(true).unwrap(), 0);
            crate::drafts::recent::remember(&data, &app.project().root, None, crate::drafts::now())
                .unwrap();
        })
        .unwrap();
    eprintln!(
        "Window trial passed. Filtered Activity, cycled two independent reviews and rejected a stale decision. Created a file, refused overwrite, checked Settings and jumped to a pending review. Reviewed and declined a scripted edit. Added a selection and a patch to a draft, undid each and opened a changed line. Draft and file undo, wrapped selection, page movement, double-click, paste, Quick Open, links, Find and focus."
    );
}

fn start_review(project: &mut crate::Project) -> (u64, u64) {
    scripted_review(project, "review.json")
}

fn browse_lists(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let window = AnyWindowHandle::from(handle);
    let draw = |cx: &mut AsyncApp| window.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
    let key = |cx: &mut AsyncApp, name| list_key(handle, cx, name);
    handle
        .update(cx, |app, _, _| {
            app.layout.sidebar = true;
            let p = app.project_mut();
            p.collapsed = false;
            p.work.chats.truncate(1);
            p.selected = 0;
            for n in 1..100 {
                p.new_chat();
                p.chat_mut().title = format!("Chat {n}");
            }
        })
        .unwrap();
    draw(cx);
    handle
        .update(cx, |app, w, cx| {
            w.focus(&app.chat_browser.focus, cx);
            w.focus_next(cx);
        })
        .unwrap();
    draw(cx);
    #[cfg(target_os = "macos")]
    {
        let row = accessible(handle, cx, "Open Chat 99");
        assert!(row["size_of_set"].as_u64().unwrap() >= 100);
        assert!(row["position_in_set"].as_u64().unwrap() > 0);
    }
    key(cx, "end");
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.project().selected, 99, "moving must not open a chat");
            assert!(app.chat_browser.scroll.offset().y < px(-2000.));
            assert!(app.chat_browser.focus.contains_focused(w, cx));
        })
        .unwrap();
    key(cx, "home");
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.chat_browser.scroll.offset().y, px(0.))
        })
        .unwrap();
    key(cx, "down");
    key(cx, "down");
    key(cx, "up");
    key(cx, "tab");
    handle
        .update(cx, |app, w, cx| {
            assert!(
                !app.chat_browser.focus.contains_focused(w, cx),
                "one Tab leaves the list"
            );
        })
        .unwrap();
    key(cx, "shift-tab");
    key(cx, "down");
    key(cx, "enter");
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.project().selected, 98);
            assert!(app.project().files.entries.len() >= 102);
        })
        .unwrap();
    let files = crate::keys::hint("cmd-1", "ctrl-1");
    key(cx, files);
    draw(cx);
    let check_focus = |cx: &mut AsyncApp, path: &str| {
        handle
            .update(cx, |app, w, cx| {
                assert_eq!(app.project().files.folder, std::path::Path::new(path));
                assert!(
                    app.file_browser.focus.contains_focused(w, cx),
                    "Files lost focus in {path:?}"
                );
                assert!(!app.file_browser.focus.is_focused(w), "focus a file row");
            })
            .unwrap();
    };
    check_focus(cx, "");
    settings_page::selected_file(handle, cx);
    check_focus(cx, "");
    key(cx, "home");
    key(cx, crate::keys::hint("cmd-alt-n", "ctrl-alt-n"));
    handle
        .read_with(cx, |app, _| {
            assert_eq!(
                app.field.text(),
                "docs/",
                "create inside the focused folder"
            );
        })
        .unwrap();
    key(cx, "escape");
    key(cx, "enter");
    check_focus(cx, "docs");
    #[cfg(target_os = "macos")]
    {
        let folder = accessible(handle, cx, "docs · folder");
        assert_eq!(folder["level"], 1);
        assert_eq!(folder["expanded"], true);
        let file = accessible(handle, cx, "docs/tide.md");
        assert_eq!(file["level"], 2);
    }
    handle
        .read_with(cx, |app, _| {
            let p = app.project();
            assert!(
                p.files.entries.iter().any(|e| e.0 == "wave.txt"),
                "expanding docs hid root files"
            );
            assert!(p.files.entries.iter().any(|e| e.0 == "docs/tide.md"));
        })
        .unwrap();
    key(cx, "enter");
    check_focus(cx, "");
    for path in ["docs", ""] {
        let position = handle
            .read_with(cx, |app, _| {
                app.file_browser.scroll.bounds_for_item(0).unwrap().center()
            })
            .unwrap();
        window
            .update(cx, |_, w, cx| {
                w.dispatch_event(
                    PlatformInput::MouseDown(MouseDownEvent {
                        position,
                        click_count: 1,
                        ..Default::default()
                    }),
                    cx,
                );
                w.dispatch_event(
                    PlatformInput::MouseUp(MouseUpEvent {
                        position,
                        click_count: 1,
                        ..Default::default()
                    }),
                    cx,
                );
                w.draw(cx).clear(cx);
            })
            .unwrap();
        check_focus(cx, path);
    }
    key(cx, "end");
    handle
        .update(cx, |app, w, cx| {
            assert!(app.file_browser.focus.contains_focused(w, cx));
            assert!(app.file_browser.scroll.offset().y < px(-2000.));
            assert_ne!(app.project().active.as_deref(), Some("wave.txt"));
        })
        .unwrap();
    key(cx, "tab");
    handle
        .update(cx, |app, w, cx| {
            assert!(!app.file_browser.focus.contains_focused(w, cx));
        })
        .unwrap();
    key(cx, "shift-tab");
    handle
        .read_with(cx, |app, _| {
            assert!(
                app.file_browser.scroll.offset().y > px(-200.),
                "Tab must reveal the focused file"
            )
        })
        .unwrap();
    key(cx, "end");
    key(cx, "enter");
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.project().active.as_deref(), Some("wave.txt"))
        })
        .unwrap();
    key(cx, files);
    draw(cx);
    key(cx, "home");
    key(cx, "enter");
    check_focus(cx, "docs");
    // End reaches the last visible row, even with a folder open.
    key(cx, "end");
    key(cx, "enter");
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.project().active.as_deref(), Some("wave.txt"));
        })
        .unwrap();
    key(cx, files);
    key(cx, "home");
    key(cx, "right");
    key(cx, "left");
    key(cx, "left");
    check_focus(cx, "");
    key(cx, "right");
    check_focus(cx, "docs");
    key(cx, "right");
    key(cx, "enter");
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.project().active.as_deref(), Some("docs/tide.md"));
            assert_eq!(app.document.text(), "low tide");
        })
        .unwrap();
    eprintln!(
        "Browsed 100 chats and over 100 files, visited a folder and opened its file by keyboard."
    );
}

async fn refresh_files(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    use std::{
        fs,
        time::{Duration, Instant},
    };
    async fn wait_for(handle: WindowHandle<Axio>, cx: &mut AsyncApp, path: &str, visible: bool) {
        let until = Instant::now() + Duration::from_secs(4);
        while handle
            .read_with(cx, |app, _| {
                app.project().files.entries.iter().any(|e| e.0 == path)
            })
            .unwrap()
            != visible
        {
            assert!(Instant::now() < until, "Files missed a change to {path}");
            cx.background_executor()
                .timer(Duration::from_millis(15))
                .await;
        }
        AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
    }
    let root = handle
        .read_with(cx, |app, _| app.project().root.clone())
        .unwrap();
    let fresh = "docs/after.md";
    fs::write(root.join(fresh), "from outside").unwrap();
    list_key(handle, cx, crate::keys::hint("cmd-1", "ctrl-1"));
    wait_for(handle, cx, fresh, true).await;
    list_key(handle, cx, "home");
    list_key(handle, cx, "right");
    fs::remove_file(root.join(fresh)).unwrap();
    handle
        .update(cx, |app, w, cx| app.act(Command::Refresh, w, cx))
        .unwrap();
    wait_for(handle, cx, fresh, false).await;
    handle
        .update(cx, |app, w, cx| {
            assert!(
                app.file_browser.focus.contains_focused(w, cx),
                "refresh lost keyboard focus"
            );
            assert_eq!(app.project().buffers["New Notes.md"].text, "qa");
        })
        .unwrap();
    #[cfg(unix)]
    {
        let sidebar = handle
            .update(cx, |app, w, cx| {
                let sidebar = app.layout.sidebar_width;
                app.layout.sidebar_width = px(420.);
                assert!(app.compact(w));
                let data = std::path::PathBuf::from(std::env::var_os("AXIO_DIR").unwrap());
                let terminal = crate::terminal::Terminal::launch(&root, &data, 16, 80).unwrap();
                app.work_mut().terminals.fixture(terminal);
                app.show_terminal(w, cx);
                app.send_keys(b"sleep 0.4 && printf moon > docs/late.md\r", w, cx);
                sidebar
            })
            .unwrap();
        wait_for(handle, cx, "docs/late.md", true).await;
        handle
            .update(cx, |app, w, cx| {
                assert!(app.terminal_focus.is_focused(w));
                assert_eq!(
                    fs::read_to_string(root.join("docs/late.md")).unwrap(),
                    "moon"
                );
                app.toggle_terminal(w, cx);
                app.work_mut().terminals = Default::default();
                assert!(
                    app.dock_focus.contains_focused(w, cx),
                    "Closing the terminal must leave focus in the visible dock"
                );
                app.layout.sidebar_width = sidebar;
            })
            .unwrap();
    }
    let nested = "docs/maps/lagoon.md";
    fs::create_dir(root.join("docs/maps")).unwrap();
    fs::write(root.join(nested), "coral").unwrap();
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
    handle
        .update(cx, |app, w, cx| {
            assert!(
                app.file_browser.focus.contains_focused(w, cx),
                "Files lost focus on redraw"
            );
        })
        .unwrap();
    list_key(handle, cx, crate::keys::hint("cmd-p", "ctrl-p"));
    let until = Instant::now() + Duration::from_secs(4);
    while !handle
        .read_with(cx, |app, _| {
            app.picker
                .as_ref()
                .expect("Quick Open must still work from Files")
                .entries
                .iter()
                .any(|e| e.label == nested)
        })
        .unwrap()
    {
        assert!(Instant::now() < until, "Quick Open missed {nested}");
        cx.background_executor()
            .timer(Duration::from_millis(15))
            .await;
    }
    handle
        .update(cx, |app, w, cx| {
            app.field.set(
                nested,
                (7, "File name or path, optional line and column"),
                nested.len(),
                "",
                cx,
            );
            app.choose(w, cx);
            assert_eq!(app.document.text(), "coral");
        })
        .unwrap();
    list_key(handle, cx, crate::keys::hint("cmd-1", "ctrl-1"));
    wait_for(handle, cx, nested, true).await;
    list_key(handle, cx, "left");
    list_key(handle, cx, "left");
    handle
        .update(cx, |app, w, cx| {
            assert!(
                !app.project().files.expanded("docs/maps"),
                "Left twice returns to the parent and collapses it"
            );
            assert!(app.project().files.expanded("docs"));
            app.act(Command::Refresh, w, cx);
            app.act(Command::Files(files::Command::Folder("docs".into())), w, cx);
        })
        .unwrap();
    cx.background_executor()
        .timer(Duration::from_millis(100))
        .await;
    handle
        .read_with(cx, |app, _| {
            assert!(
                !app.project().files.expanded("docs"),
                "late refresh reopened docs"
            );
            assert_eq!(app.project().buffers["New Notes.md"].text, "qa");
        })
        .unwrap();
    eprintln!("Files refresh passed. Revealed a Quick Open hit and preserved focus and drafts.");
    project_results(handle, cx, &root).await;
    editor::run(handle, cx, &root).await;
}

async fn project_results(handle: WindowHandle<Axio>, cx: &mut AsyncApp, root: &std::path::Path) {
    use std::{
        fs,
        time::{Duration, Instant},
    };
    async fn results(handle: WindowHandle<Axio>, cx: &mut AsyncApp, count: usize, selected: usize) {
        let until = Instant::now() + Duration::from_secs(4);
        while !handle
            .read_with(cx, |app, _| {
                let picker = app
                    .picker
                    .as_ref()
                    .expect("project results should be visible");
                assert_eq!(app.field.text(), "qa", "lost the project search");
                picker
                    .shown::<crate::search::Found>()
                    .is_some_and(|(_, rows)| rows.answer("qa"))
            })
            .unwrap()
        {
            assert!(Instant::now() < until, "project search timed out");
            cx.background_executor()
                .timer(Duration::from_millis(15))
                .await;
        }
        AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
        handle
            .read_with(cx, |app, _| {
                let p = app.picker.as_ref().unwrap();
                assert_eq!((p.total, p.selected), (count, selected));
            })
            .unwrap();
    }
    let key = |cx: &mut AsyncApp, name| list_key(handle, cx, name);
    let search = crate::keys::hint("cmd-shift-f", "ctrl-shift-f");
    let check = |cx: &AsyncApp, path: &str, line: usize| {
        handle
            .read_with(cx, |app, _| {
                assert_eq!(app.project().active.as_deref(), Some(path));
                assert_eq!(app.document.line(), line);
                let text = app.document.text();
                assert_eq!(text[app.document.selection().unwrap()].to_lowercase(), "qa");
                assert_eq!(app.project().buffers["New Notes.md"].text, "qa");
            })
            .unwrap();
    };
    fs::write(root.join("docs/surf.md"), "qa again\r\nnext QA").unwrap();
    fs::write(root.join("docs/tide.md"), "low tide\n🪸 qa").unwrap();
    key(cx, search);
    handle
        .update(cx, |app, w, cx| {
            app.field.set("qa", (12, "Find text in project"), 2, "", cx);
            app.update_picker(0, w, cx);
        })
        .unwrap();
    results(handle, cx, 4, 0).await;
    key(cx, "down");
    key(cx, "enter");
    check(cx, "docs/surf.md", 1);
    key(cx, search);
    results(handle, cx, 4, 1).await;
    handle
        .read_with(cx, |app, _| assert_eq!(app.field.selection(), Some(0..2)))
        .unwrap();
    key(cx, "escape");
    key(cx, "f4");
    check(cx, "docs/surf.md", 2);
    key(cx, "f4");
    check(cx, "docs/tide.md", 2);
    key(cx, "f4");
    check(cx, "New Notes.md", 1);
    key(cx, "shift-f4");
    check(cx, "docs/tide.md", 2);
    // Reopening runs a fresh search. Keep the same line when an earlier result appears.
    fs::write(root.join("aaa.txt"), "qa").unwrap();
    key(cx, search);
    results(handle, cx, 5, 4).await;
    key(cx, "enter");
    fs::remove_file(root.join("docs/surf.md")).unwrap();
    key(cx, "shift-f4");
    results(handle, cx, 3, 2).await;
    check(cx, "docs/tide.md", 2);
    key(cx, "enter");
    key(cx, "shift-f4");
    check(cx, "aaa.txt", 1);
    key(cx, search);
    results(handle, cx, 3, 1).await;
    let (old, position) = handle
        .read_with(cx, |app, _| {
            let picker = app.picker.as_ref().unwrap();
            (
                picker.entries[1].command.clone(),
                picker.scroll.bounds_for_item(2).unwrap().center(),
            )
        })
        .unwrap();
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| {
            w.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    position,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
            w.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    position,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
            w.draw(cx).clear(cx);
        })
        .unwrap();
    check(cx, "docs/tide.md", 2);
    #[cfg(target_os = "macos")]
    {
        accessible(handle, cx, "Project results · 3 of 3");
        // What a tip shows is also said, the keys after the name.
        for (name, keys) in [
            ("Next project result", "F4"),
            ("Previous project result", "Shift F4"),
            ("Hide sidebar", "Command B"),
        ] {
            let said = accessible(handle, cx, name);
            assert_eq!(said["description"], keys, "{name}");
        }
    }
    key(cx, search);
    results(handle, cx, 3, 2).await;
    handle
        .update(cx, |app, w, cx| {
            app.select_entry(old, w, cx);
            assert!(
                app.picker.is_some(),
                "a click from an old search was accepted"
            );
            app.act(Command::CancelField, w, cx);
            app.capture();
            assert!(app.open(&root.parent().unwrap().join("other"), w, cx));
            app.display(w, cx);
        })
        .unwrap();
    key(cx, "f4");
    handle
        .update(cx, |app, w, cx| {
            let list = app.picker.as_ref().unwrap();
            assert!(list.shown::<crate::search::Found>().is_some());
            assert!(
                app.field.text().is_empty(),
                "a different project inherited the search"
            );
            app.act(Command::Chats(chats::Command::Project(1)), w, cx);
        })
        .unwrap();
    key(cx, "f4");
    check(cx, "New Notes.md", 1);
    key(cx, search);
    results(handle, cx, 3, 0).await;
    key(cx, "backspace");
    key(cx, "escape");
    key(cx, search);
    handle
        .read_with(cx, |app, _| {
            assert!(app.field.text().is_empty(), "cleared query reappeared");
            assert!(app.project().search.results.is_none());
        })
        .unwrap();
    key(cx, "escape");
    eprintln!(
        "Project results passed. Reopened a search, wrapped across files and refreshed stale hits."
    );
    quick_switch(handle, cx).await;
}

async fn quick_switch(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    use std::time::{Duration, Instant};
    let tabs = handle
        .update(cx, |app, w, cx| {
            app.act(
                Command::Files(files::Command::Open("docs/tide.md".into())),
                w,
                cx,
            );
            app.act(
                Command::Files(files::Command::Open("New Notes.md".into())),
                w,
                cx,
            );
            app.act(Command::Files(files::Command::QuickOpen), w, cx);
            app.update_picker(1, w, cx);
            assert_eq!(app.picker.as_ref().unwrap().selected, 1);
            app.project().tabs.clone()
        })
        .unwrap();
    let until = Instant::now() + Duration::from_secs(4);
    while handle
        .read_with(cx, |app, _| app.picker.as_ref().unwrap().loading.is_some())
        .unwrap()
    {
        assert!(Instant::now() < until, "Quick Open timed out");
        cx.background_executor()
            .timer(Duration::from_millis(15))
            .await;
    }
    handle
        .read_with(cx, |app, _| {
            let picker = app.picker.as_ref().unwrap();
            assert_eq!(picker.selected, 1, "late scan reset the user's selection");
            assert_eq!(
                picker.entries[picker.matches[0]].label, "docs/tide.md",
                "previous tab should be first"
            );
        })
        .unwrap();
    list_key(handle, cx, "escape");
    for expected in ["docs/tide.md", "New Notes.md"] {
        list_key(handle, cx, crate::keys::hint("cmd-p", "ctrl-p"));
        list_key(handle, cx, "enter");
        handle
            .read_with(cx, |app, _| {
                assert_eq!(app.project().active.as_deref(), Some(expected));
                assert_eq!(app.project().buffers["New Notes.md"].text, "qa");
                assert_eq!(app.project().tabs, tabs);
            })
            .unwrap();
    }
    eprintln!(
        "Quick switch passed. Kept the selection during a scan and switched back to an edited tab."
    );
}

// Opens Activity over a chat with a draft, looks around and goes back.
fn pages(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let act = |cx: &mut AsyncApp, cmd: Command| {
        handle.update(cx, |app, w, cx| app.act(cmd, w, cx)).unwrap();
        interaction::draw(handle, cx);
    };
    let row = |cx: &mut AsyncApp| {
        handle
            .update(cx, |app, w, cx| {
                let open = app.page.as_ref().expect("no page");
                open.list.focused_index(w, cx)
            })
            .unwrap()
    };
    let chat = handle
        .read_with(cx, |app, _| app.project().selected)
        .unwrap();
    let panel = handle.read_with(cx, |app, _| app.work().panel).unwrap();
    let other = handle
        .read_with(cx, |app, _| {
            Command::Chats(chats::Command::Show(app.index, app.work().chats.len() - 1))
        })
        .unwrap();
    act(cx, other);
    let unchanged = |cx: &mut AsyncApp| {
        handle
            .update(cx, |app, w, cx| {
                assert!(!app.covered());
                assert_eq!(app.editor.text(), "keep my draft");
                assert_eq!(app.work().panel, panel);
                assert!(app.editor.focused(w, cx), "the keyboard went elsewhere");
                assert!(!app.confirming && !app.project().chat().agent.running());
            })
            .unwrap();
    };
    settings_page::round_trip(handle, cx);
    unchanged(cx);
    // The keys that open it, and each that closes it.
    let toggle = crate::keys::hint("cmd-shift-a", "ctrl-shift-a");
    for close in ["escape", toggle, crate::keys::hint("cmd-w", "ctrl-w")] {
        list_key(handle, cx, toggle);
        interaction::draw(handle, cx);
        handle
            .update(cx, |app, w, _| {
                assert!(app.page.is_some() && !app.shows_chat(w));
            })
            .unwrap();
        list_key(handle, cx, close);
        interaction::draw(handle, cx);
        unchanged(cx);
    }
    // Two attempts in quick succession cannot send the hidden draft.
    for open in [toggle, crate::keys::hint("cmd-,", "ctrl-,")] {
        list_key(handle, cx, open);
        for _ in 0..2 {
            settings_page::send_key_or_menu(handle, cx);
            unchanged(cx);
        }
    }
    // The key that sends only brings the hidden draft back.
    list_key(handle, cx, toggle);
    interaction::draw(handle, cx);
    act(cx, Command::Turns(turns::Command::Ask));
    unchanged(cx);
    // A pane that was open under it stays open and gets the keyboard.
    if panel {
        act(cx, Command::Activity(activity::Command::List));
        act(cx, Command::Sidebar);
        act(cx, Command::Sidebar);
        act(cx, Command::Terminal(terminal::Command::Toggle));
        handle
            .update(cx, |app, w, cx| {
                assert!(!app.covered() && app.work().panel);
                assert!(app.terminal_focus.is_focused(w));
                app.focus_editor(w, cx);
            })
            .unwrap();
        interaction::draw(handle, cx);
        unchanged(cx);
    }
    // Arrows stay in the list, and a search above it returns to it.
    list_key(handle, cx, toggle);
    interaction::draw(handle, cx);
    let first = row(cx).expect("no row has the keyboard");
    list_key(handle, cx, "end");
    interaction::draw(handle, cx);
    let last = row(cx).unwrap();
    assert!(last >= first);
    list_key(handle, cx, "down");
    interaction::draw(handle, cx);
    assert_eq!(row(cx), Some(last));
    act(cx, Command::Find(find::Command::Show));
    handle
        .read_with(cx, |app, _| {
            assert!(
                app.picker
                    .as_ref()
                    .is_some_and(|p| p.activity_filter().is_some())
            );
        })
        .unwrap();
    list_key(handle, cx, "escape");
    interaction::draw(handle, cx);
    assert_eq!(row(cx), Some(last), "the search lost the place in the list");
    list_key(handle, cx, "home");
    interaction::draw(handle, cx);
    assert_eq!(row(cx), Some(first));
    // The largest text still leaves room for rows in the smallest window.
    for _ in 0..8 {
        act(cx, Command::LargerText);
    }
    list_key(handle, cx, "end");
    interaction::draw(handle, cx);
    assert_eq!(row(cx), Some(last));
    act(cx, Command::DefaultText);
    // Return opens the chat that waits. Its question is not answered.
    list_key(handle, cx, "home");
    interaction::draw(handle, cx);
    list_key(handle, cx, "enter");
    interaction::draw(handle, cx);
    handle
        .read_with(cx, |app, _| {
            assert!(!app.covered());
            assert_eq!(app.project().selected, chat);
            assert!(app.project().chat().agent.pending_review().is_some());
            let last = app.work().chats.last().unwrap();
            assert_eq!(last.note, "keep my draft");
        })
        .unwrap();
    eprintln!("Activity page passed. Opened, searched and closed without touching a draft.");
}
