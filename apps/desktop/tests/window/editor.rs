//! Disposable editor workflows in the reopened window.
#[cfg(target_os = "macos")]
use super::accessible;
use super::list_key;
use crate::{Axio, Command, chats, files, find, recovery::FileAction, turns};
use gpui::{
    AnyWindowHandle, AsyncApp, Bounds, MouseDownEvent, MouseUpEvent, PlatformInput, WindowHandle,
    px,
};

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp, root: &std::path::Path) {
    editor_locations(handle, cx);
    #[cfg(unix)]
    terminal_refresh(handle, cx, root).await;
    editor_refresh(handle, cx, root).await;
    find_selection(handle, cx, root);
    reading_position(handle, cx, root);
    let bulk = root.join("bulk");
    std::fs::create_dir(&bulk).unwrap();
    handle
        .update(cx, |app, w, cx| {
            app.capture();
            assert!(app.open(&bulk, w, cx));
            app.display(w, cx);
            for name in ["a.rs", "b.rs"] {
                std::fs::write(bulk.join(name), "").unwrap();
                app.act(Command::Files(files::Command::Open(name.into())), w, cx);
                app.document
                    .raw
                    .borrow_mut()
                    .insert(&format!("let x = 1; // 🪸 {}", "é".repeat(200)));
            }
            let selection = app.document.location();
            app.act(Command::Files(files::Command::ToggleWrap), w, cx);
            assert!(app.document.raw.borrow().unwrapped);
            assert_eq!(app.document.location(), selection);
        })
        .unwrap();
    AnyWindowHandle::from(handle)
        .update(cx, |_, window, cx| window.draw(cx).clear(cx))
        .unwrap();
    handle
        .read_with(cx, |app, _| {
            let d = app.document.raw.borrow();
            assert!(d.left > 0., "unwrapped caret must scroll horizontally");
        })
        .unwrap();
    let original_left = handle
        .read_with(cx, |app, _| app.document.raw.borrow().left)
        .unwrap();
    for file in ["a.rs", "b.rs"] {
        handle
            .update(cx, |app, w, cx| {
                app.act(Command::Files(files::Command::Open(file.into())), w, cx)
            })
            .unwrap();
        AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
        handle
            .read_with(cx, |app, _| {
                let d = app.document.raw.borrow();
                assert_eq!(d.caret, d.text.len());
                assert_eq!(
                    d.left, original_left,
                    "the caret went offscreen returning to {file}"
                );
            })
            .unwrap();
    }
    list_key(handle, cx, crate::keys::hint("cmd-alt-s", "ctrl-alt-s"));
    handle
        .update(cx, |app, w, cx| {
            assert!(!app.project().dirty());
            for name in ["a.rs", "b.rs"] {
                assert_eq!(
                    std::fs::read_to_string(bulk.join(name)).unwrap(),
                    app.document.text()
                );
            }
            app.act(Command::Files(files::Command::ToggleWrap), w, cx);
            assert_eq!(app.document.raw.borrow().left, 0.);
            app.act(Command::Files(files::Command::CloseOtherSaved), w, cx);
            assert_eq!(app.project().tabs, ["b.rs"]);
            app.act(Command::Files(files::Command::Reopen), w, cx);
            assert_eq!(app.project().active.as_deref(), Some("a.rs"));
            let path = bulk.join("merge.txt");
            std::fs::write(&path, "a\n🪸\nz").unwrap();
            app.act(
                Command::Files(files::Command::Open("merge.txt".into())),
                w,
                cx,
            );
            app.document.select_all();
            app.document.raw.borrow_mut().insert("A\n🪸\nz");
            std::fs::write(&path, "a\n🪸\nZ").unwrap();
            app.act(Command::Files(files::Command::Review), w, cx);
            app.act(Command::Files(files::Command::Review), w, cx);
            let cmd = Command::Files(files::Command::CombineEdits(app.index, "merge.txt".into()));
            app.act(cmd, w, cx);
            assert_eq!(app.document.text(), "A\n🪸\nZ");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "a\n🪸\nZ");
            app.document.raw.borrow_mut().history(false);
            assert_eq!(app.document.text(), "A\n🪸\nz");
            app.act(Command::Files(files::Command::Save), w, cx);
            assert_eq!(
                std::fs::read_to_string(&path).unwrap(),
                "a\n🪸\nZ",
                "saving after undo erased the disk edit"
            );
            assert!(matches!(
                app.project().current().unwrap().conflict,
                Some(crate::project::Conflict::Changed(_))
            ));
            // Saving the other tab must still preflight the undone combine.
            app.act(Command::Files(files::Command::Open("a.rs".into())), w, cx);
            let other = app.document.text();
            app.document.raw.borrow_mut().insert("// pending");
            app.act(Command::Files(files::Command::SaveAll), w, cx);
            assert_eq!(std::fs::read_to_string(bulk.join("a.rs")).unwrap(), other);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "a\n🪸\nZ");
            app.document.raw.borrow_mut().history(false);
            app.act(
                Command::Files(files::Command::Open("merge.txt".into())),
                w,
                cx,
            );
            app.document.raw.borrow_mut().history(true);
            app.act(Command::Files(files::Command::Save), w, cx);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "A\n🪸\nZ");
            app.document.raw.borrow_mut().history(false);
            app.capture();
            assert!(app.project().current().unwrap().conflict.is_some());
            app.document.raw.borrow_mut().history(true);
            app.capture();
            let saved = app.project().current().unwrap();
            assert!(
                !saved.dirty() && saved.conflict.is_none(),
                "redoing a saved combine should leave a clean file"
            );

            // Even an edit made after Combine can be part of the last saved base.
            app.document.raw.borrow_mut().insert("!");
            app.act(Command::Files(files::Command::Open("a.rs".into())), w, cx);
            app.act(Command::Files(files::Command::SaveAll), w, cx);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "A\n🪸\nZ!");
            app.act(
                Command::Files(files::Command::Open("merge.txt".into())),
                w,
                cx,
            );
            app.document.raw.borrow_mut().history(false);
            app.document.raw.borrow_mut().history(false);
            app.capture();
            app.document.raw.borrow_mut().history(true);
            app.act(Command::Files(files::Command::Save), w, cx);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "A\n🪸\nZ");

            // Undo and type in the same event, then restore from a fresh project.
            let data = crate::drafts::data_dir().unwrap();
            app.begin_recovery(&data, false, false, w, cx);
            assert!(app.project().drafts.is_some());
            app.document.raw.borrow_mut().history(false);
            app.document.raw.borrow_mut().insert("!");
            app.capture();
            let expected = app.document.text();
            assert_eq!(app.project_mut().flush_recovery(true).unwrap(), 0);
            app.document.forget(&app.file_key());
            *app.project_mut() = crate::project::Project::open(&bulk).unwrap();
            app.begin_recovery(&data, true, false, w, cx);
            assert_eq!(app.document.text(), expected);
            assert!(app.project().current().unwrap().conflict.is_some());
            app.act(Command::Files(files::Command::Save), w, cx);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "A\n🪸\nZ");
            app.act(Command::Dismiss, w, cx);
        })
        .unwrap();
    eprintln!("Combine, undo, save conflict, redo and recovery passed.");
    review_changes(handle, cx, root).await;
    turn_restore(handle, cx, root).await;
    replace_and_close(handle, cx, root);
    close_by_button(handle, cx, root).await;
    eprintln!(
        "Bulk edit passed. Toggled wrap, saved two Unicode files by shortcut and reopened a closed tab."
    );
}

fn reading_position(handle: WindowHandle<Axio>, cx: &mut AsyncApp, root: &std::path::Path) {
    use gpui::{EntityInputHandler, ScrollDelta, ScrollEvent, point};
    let folder = root.join("reading");
    std::fs::create_dir(&folder).unwrap();
    let text = "self.raw.borrow\n".repeat(400);
    std::fs::write(folder.join("long.rs"), &text).unwrap();
    std::fs::write(folder.join("short.rs"), "short").unwrap();
    handle
        .update(cx, |app, w, cx| {
            app.capture();
            assert!(app.open(&folder, w, cx));
            app.display(w, cx);
        })
        .unwrap();
    let window = AnyWindowHandle::from(handle);
    let open = |cx: &mut AsyncApp, file: &str| {
        handle
            .update(cx, |app, w, cx| {
                app.act(Command::Files(files::Command::Open(file.into())), w, cx)
            })
            .unwrap();
        window.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
    };
    let scale = |cx: &mut AsyncApp, size| {
        handle
            .update(cx, |app, _, cx| {
                app.set_text_size(crate::theme::TextSize::read(size).unwrap());
                cx.notify();
            })
            .unwrap();
        window.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
    };
    scale(cx, 100);
    open(cx, "long.rs");
    let editor = handle
        .read_with(cx, |app, _| app.document.view.clone())
        .unwrap();
    let position = window
        .update(cx, |_, w, cx| {
            editor.update(cx, |pane, cx| {
                pane.bounds_for_range(6..6, Bounds::default(), w, cx)
                    .unwrap()
                    .center()
            })
        })
        .unwrap();
    window
        .update(cx, |_, w, cx| {
            w.dispatch_event(
                PlatformInput::Scroll(ScrollEvent {
                    position,
                    delta: ScrollDelta::Pixels(point(px(0.), px(-1350.))),
                    ..Default::default()
                }),
                cx,
            );
            w.draw(cx).clear(cx);
        })
        .unwrap();
    let scroll = |cx: &AsyncApp| {
        handle
            .read_with(cx, |app, _| app.document.raw.borrow().scroll)
            .unwrap()
    };
    let start = scroll(cx);
    assert!(start > 1000);
    open(cx, "short.rs");
    open(cx, "long.rs");
    assert_eq!(
        scroll(cx),
        start,
        "switching tabs moved the reader back to the caret"
    );
    open(cx, "short.rs");
    scale(cx, 150);
    open(cx, "long.rs");
    assert_eq!(
        scroll(cx) / 30,
        start / 20,
        "lost the top line when resizing text in a different tab"
    );
    scale(cx, 100);
    list_key(handle, cx, "ctrl-home");
    assert_eq!(scroll(cx), 0);
    window
        .update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            let position = editor.update(cx, |pane, cx| {
                pane.bounds_for_range(6..6, Bounds::default(), w, cx)
                    .unwrap()
                    .center()
            });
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
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.document.raw.borrow().range(), 5..8)
        })
        .unwrap();
    list_key(handle, cx, "right");
    list_key(handle, cx, "ctrl-backspace");
    handle
        .read_with(cx, |app, _| {
            assert!(app.document.text().starts_with("self..borrow\n"))
        })
        .unwrap();
    list_key(handle, cx, crate::keys::hint("cmd-z", "ctrl-z"));
    handle
        .read_with(cx, |app, _| assert_eq!(app.document.text(), text))
        .unwrap();
    eprintln!("Tab reading position, identifier selection, word deletion and undo passed.");
}

fn replace_and_close(handle: WindowHandle<Axio>, cx: &mut AsyncApp, root: &std::path::Path) {
    use crate::keys::hint;
    use gpui::Focusable;
    let folder = root.join("editing");
    std::fs::create_dir(&folder).unwrap();
    let path = folder.join("island.txt");
    let text = "sea one\nsea two\nsea three";
    std::fs::write(&path, text).unwrap();
    handle
        .update(cx, |app, w, cx| {
            app.capture();
            assert!(app.open(&folder, w, cx));
            app.display(w, cx);
            app.act(
                Command::Files(files::Command::Open("island.txt".into())),
                w,
                cx,
            );
            app.act(Command::Find(find::Command::ShowReplace), w, cx);
            app.find.field.set("sea", (6, "Find"), 3, "", cx);
            app.find
                .replacement
                .as_ref()
                .unwrap()
                .set("bay", (11, "Replace with"), 3, "", cx);
            app.document.raw.borrow_mut().select(7, 7);
            app.act(Command::Find(find::Command::ReplaceOne), w, cx);
            assert_eq!(app.document.text(), text);
            assert_eq!(app.document.selection(), Some(0..3));
            w.focus(
                &app.find.replacement.as_ref().unwrap().view.focus_handle(cx),
                cx,
            );
        })
        .unwrap();
    let key = |cx: &mut AsyncApp, name| list_key(handle, cx, name);
    key(cx, "enter");
    key(cx, hint("cmd-s", "ctrl-s"));
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(
                std::fs::read_to_string(&path).unwrap(),
                "bay one\nsea two\nsea three"
            );
            assert!(
                app.find
                    .replacement
                    .as_ref()
                    .is_some_and(|f| f.focused(w, cx) && f.text() == "bay"),
                "saving lost Replace focus"
            );
            app.act(Command::Find(find::Command::ReplaceAll), w, cx);
            assert_eq!(app.document.text(), "bay one\nbay two\nbay three");
            assert!(app.document.focused(w, cx), "Replace all lost Undo");
        })
        .unwrap();
    key(cx, hint("cmd-z", "ctrl-z"));
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.document.text(), "bay one\nsea two\nsea three");
            app.act(Command::Find(find::Command::Close), w, cx);
            app.act(Command::Find(find::Command::Show), w, cx);
        })
        .unwrap();
    for chord in [hint("cmd-alt-s", "ctrl-alt-s"), hint("cmd-b", "ctrl-b")] {
        key(cx, chord);
        handle
            .update(cx, |app, w, cx| {
                assert!(app.find.surface.is_some() && app.find.field.focused(w, cx));
            })
            .unwrap();
    }
    key(cx, "escape");
    handle
        .update(cx, |app, w, cx| {
            assert!(app.document.focused(w, cx));
            app.editor.raw.borrow_mut().insert("unrelated draft");
            app.document.select_all();
            app.document.raw.borrow_mut().insert("my edit");
            app.act(Command::Find(find::Command::Show), w, cx);
            assert!(app.find.field.focused(w, cx));
            app.prepare(&Command::Files(files::Command::Close));
            let target = app.file_resolution(w, cx).unwrap();
            app.finish_file_resolution(target, None, w, cx);
            assert!(app.document.focused(w, cx), "Keep open lost focus");
            assert_eq!(app.document.text(), "my edit");
            let target = app.file_resolution(w, cx).unwrap();
            app.document.raw.borrow_mut().insert(" 🪸");
            app.finish_file_resolution(target, Some(FileAction::Discard), w, cx);
            assert_eq!(app.project().current().unwrap().text, "my edit 🪸");
            let target = app.file_resolution(w, cx).unwrap();
            std::fs::write(&path, "external change").unwrap();
            app.finish_file_resolution(target, Some(FileAction::Save), w, cx);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "external change");
            assert_eq!(app.project().current().unwrap().text, "my edit 🪸");
            let target = app.file_resolution(w, cx).unwrap();
            app.finish_file_resolution(target, Some(FileAction::Review), w, cx);
            assert!(app.project().review);
            assert_eq!(app.project().current().unwrap().text, "my edit 🪸");
            app.act(Command::Files(files::Command::Review), w, cx);
            let target = app.file_resolution(w, cx).unwrap();
            app.finish_file_resolution(target, Some(FileAction::Discard), w, cx);
            assert!(app.project().tabs.is_empty());
            app.act(Command::Files(files::Command::Reopen), w, cx);
            assert_eq!(app.document.text(), "external change");
            for n in 0..36 {
                let edit = format!("new version {n} 🌊");
                app.document.select_all();
                app.document.raw.borrow_mut().insert(&edit);
                app.capture();
                let target = app.file_resolution(w, cx).unwrap();
                let before = std::fs::read_to_string(&path).unwrap();
                let save = n % 2 == 0;
                let action = if save {
                    FileAction::Save
                } else {
                    FileAction::Discard
                };
                app.finish_file_resolution(target, Some(action), w, cx);
                assert!(app.project().tabs.is_empty());
                assert_eq!(app.editor.text(), "unrelated draft");
                app.act(Command::Files(files::Command::Reopen), w, cx);
                assert_eq!(app.document.text(), if save { edit } else { before });
                assert_eq!(app.project().tabs, ["island.txt"]);
            }
        })
        .unwrap();
    eprintln!(
        "Replace and close passed. Kept Find focus, undid Replace all and checked 36 save or discard cycles."
    );
}

// Each button of the question does what it says.
async fn close_by_button(handle: WindowHandle<Axio>, cx: &mut AsyncApp, root: &std::path::Path) {
    use super::interaction::{choose, wait_for_answer};
    let path = root.join("editing").join("harbour.txt");
    for (label, left) in [("Discard and close", "old"), ("Save and close", "my edit")] {
        std::fs::write(&path, "old").unwrap();
        handle
            .update(cx, |app, w, cx| {
                let open = files::Command::Open("harbour.txt".into());
                app.act(Command::Files(open), w, cx);
                app.document.select_all();
                app.document.raw.borrow_mut().insert("my edit");
                app.act(Command::Files(files::Command::Close), w, cx);
                assert!(app.confirming && w.has_active_prompt());
            })
            .unwrap();
        choose(handle, cx, label);
        wait_for_answer(handle, cx).await;
        handle
            .read_with(cx, |app, _| {
                assert!(
                    !app.project().tabs.iter().any(|it| it == "harbour.txt"),
                    "{label} kept it open"
                );
            })
            .unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), left, "{label}");
    }
    eprintln!("Discard and Save each did what its button says.");
}

// The engine fixture covers a real approved write separately. Here a
// synthetic completed step links to the disposable project's real Git view.
async fn review_changes(handle: WindowHandle<Axio>, cx: &mut AsyncApp, root: &std::path::Path) {
    use crate::{agent, changes, project::Dock};
    use std::time::{Duration, Instant};
    handle
        .update(cx, |app, w, cx| {
            app.capture();
            assert!(app.open(root, w, cx));
            app.display(w, cx);
            app.act(Command::Chats(chats::Command::New), w, cx);
            let mut answer = agent::Answer::default();
            answer.status = "Complete";
            answer.tools.push(agent::Step {
                name: "File change",
                result: "Done",
                ..Default::default()
            });
            let project = app.project_mut();
            project.changes.scope = changes::Scope::Staged;
            project.changes.snapshot = None;
            let agent = &mut project.chat_mut().agent;
            agent.latest_id = 100;
            agent.history.push(answer);
            app.follow("axio:changes/99", w, cx);
            app.follow("axio:changes/100/1", w, cx);
            assert!(!app.project().changes.comparing);
            app.follow("axio:changes/100", w, cx);
            assert!(app.project().dock == Some(Dock::Changes) && app.project().changes.comparing);
            assert!(app.project().changes.scope == changes::Scope::All);
        })
        .unwrap();
    let until = Instant::now() + Duration::from_secs(8);
    while handle
        .read_with(cx, |app, _| app.project().changes.comparing)
        .unwrap()
    {
        assert!(Instant::now() < until, "comparison did not finish");
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    handle
        .read_with(cx, |app, _| {
            let snapshot = app
                .project()
                .changes
                .snapshot
                .as_ref()
                .unwrap()
                .as_ref()
                .unwrap();
            assert!(snapshot.files.iter().any(|f| f.path == "docs/tide.md"));
            assert!(!app.work().busy());
        })
        .unwrap();
    eprintln!("Turn review passed. Only the latest completed write opened all project changes.");
}

async fn turn_restore(handle: WindowHandle<Axio>, cx: &mut AsyncApp, root: &std::path::Path) {
    use super::interaction::{draw, wait_for_answer};
    use std::fs;
    use std::time::{Duration, Instant};

    let path = root.join("from-turn.txt");
    let data = std::path::PathBuf::from(std::env::var_os("AXIO_DIR").unwrap());
    fs::write(data.join("turn.json"),serde_json::json!({"replies":[[
        {"tool_call":{"id":"t1","name":"write_file","arguments":{"path":"from-turn.txt","content":"test\n"}}}
    ],[{"text":"created"}]]}).to_string()).unwrap();
    let run = handle
        .update(cx, |app, w, cx| {
            app.act(Command::Chats(chats::Command::New), w, cx);
            let (run, request) = super::scripted_review(app.project_mut(), "turn.json");
            let a = &mut app.project_mut().chat_mut().agent;
            a.show_review(run, request, true);
            assert!(a.decide(run, request, true));
            super::pump_until(a, |a| !a.running());
            assert_eq!(a.turn_files().unwrap().run, run);
            app.follow(&format!("axio:turn-files/{run}/extra"), w, cx);
            app.follow(&format!("axio:undo-files/{run}"), w, cx);
            assert!(!app.confirming && app.git_check.is_none());
            run
        })
        .unwrap();
    let settle = |cx: &mut AsyncApp| {
        handle
            .read_with(cx, |app, _| !app.restoring_files && app.git_check.is_none())
            .unwrap()
    };
    for attempt in 0..4 {
        assert_eq!(fs::read(&path).unwrap(), b"test\n");
        handle
            .update(cx, |app, w, cx| {
                if attempt == 0 {
                    app.work_mut().expanded = true;
                    app.act(
                        Command::Turns(turns::Command::Files(
                            crate::turn_files::Action::Review,
                            run,
                        )),
                        w,
                        cx,
                    );
                    assert!(!app.work().expanded, "the terminal still hides the preview");
                } else if attempt == 1 {
                    app.act(
                        Command::Files(files::Command::Open("note-42.txt".into())),
                        w,
                        cx,
                    );
                    let sidebar = (app.layout.sidebar, app.layout.sidebar_width);
                    (app.layout.sidebar, app.layout.sidebar_width) = (true, px(420.));
                    assert!(app.compact(w) && app.project().editing());
                    app.document.raw.borrow_mut().insert("pending");
                    assert!(app.project().current().unwrap().text.is_empty());
                    app.follow(&format!("axio:turn-files/{run}"), w, cx);
                    assert!(app.project().dock.is_none());
                    assert_eq!(app.project().current().unwrap().text, "pending");
                    (app.layout.sidebar, app.layout.sidebar_width) = sidebar;
                    app.project_mut().edit(String::new());
                } else {
                    app.follow(&format!("axio:turn-files/{run}"), w, cx);
                }
            })
            .unwrap();
        let until = Instant::now() + Duration::from_secs(8);
        while !settle(cx) {
            assert!(Instant::now() < until, "turn preview didn't finish");
            cx.background_executor()
                .timer(Duration::from_millis(10))
                .await;
        }
        handle
            .update(cx, |app, w, cx| {
                let chat = app.project().chat();
                assert!(chat.agent.turn_review.as_ref().unwrap().can_undo());
                let blocks = crate::transcript::blocks(chat, true);
                assert!(blocks.iter().any(|b| b.text().contains("+test")));
                assert!(blocks.iter().any(|b| b.text().contains("Undo file edits")));
                app.follow(&format!("axio:undo-files/{run}"), w, cx);
                assert!(app.confirming && w.has_active_prompt());
                if attempt == 2 {
                    let p = app.project_mut();
                    p.install_text("from-turn.txt", "test\n".into());
                    p.buffers.get_mut("from-turn.txt").unwrap().text = "unsaved".into();
                }
            })
            .unwrap();
        draw(handle, cx);
        if attempt == 1 {
            fs::write(&path, b"later edit\n").unwrap();
        }
        if attempt != 0 {
            list_key(handle, cx, "tab");
        }
        list_key(handle, cx, "enter");
        wait_for_answer(handle, cx).await;
        while !settle(cx) {
            assert!(Instant::now() < until, "file restore didn't finish");
            cx.background_executor()
                .timer(Duration::from_millis(10))
                .await;
        }
        if attempt == 1 {
            assert_eq!(fs::read(&path).unwrap(), b"later edit\n");
            fs::write(&path, b"test\n").unwrap();
        }
        if attempt == 2 {
            handle
                .update(cx, |app, _, _| {
                    let buffer = app.project_mut().buffers.remove("from-turn.txt").unwrap();
                    assert_eq!(buffer.text, "unsaved");
                    assert!(app.project().chat().agent.turn_files().is_some());
                })
                .unwrap();
        }
    }
    assert!(!path.exists());
    handle
        .update(cx, |app, w, cx| {
            assert!(app.project().chat().agent.turn_files().is_none());
            app.follow(&format!("axio:undo-files/{run}"), w, cx);
            assert!(!app.confirming);
        })
        .unwrap();
    eprintln!(
        "Turn file restore passed. Preview, Cancel, later edit, unsaved tab, confirmed removal and stale link."
    );
}

fn editor_locations(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let back = crate::keys::hint("cmd-[", "alt-left");
    let forward = crate::keys::hint("cmd-]", "alt-right");
    let key = |cx: &mut AsyncApp, name| list_key(handle, cx, name);
    let check = |cx: &AsyncApp, name: &str, line: usize, column: usize| {
        handle
            .read_with(cx, |app, _| {
                assert_eq!(app.project().active.as_deref(), Some(name));
                assert_eq!((app.document.line(), app.document.column()), (line, column));
                assert_eq!(app.project().buffers["New Notes.md"].text, "qa");
            })
            .unwrap();
    };
    let file = "docs/tide.md";
    handle
        .update(cx, |app, w, cx| {
            app.follow("docs/tide.md:2:3", w, cx);
            assert_eq!(app.document.text(), "low tide\n🪸 qa");
        })
        .unwrap();
    check(cx, file, 2, 3);
    key(cx, crate::keys::hint("cmd-p", "ctrl-p"));
    handle
        .update(cx, |app, w, cx| {
            app.field.set(
                ":1:4",
                (7, "File name or path, optional line and column"),
                4,
                "",
                cx,
            );
            app.choose(w, cx);
        })
        .unwrap();
    check(cx, file, 1, 4);
    #[cfg(target_os = "macos")]
    accessible(handle, cx, "Go back in editor");
    key(cx, back);
    check(cx, file, 2, 3);
    #[cfg(target_os = "macos")]
    accessible(handle, cx, "Go forward in editor");
    key(cx, forward);
    check(cx, file, 1, 4);
    key(cx, back);
    // A different jump forks the history. A failed one must leave it alone.
    handle
        .update(cx, |app, w, cx| app.follow("docs/tide.md:999:1", w, cx))
        .unwrap();
    key(cx, forward);
    check(cx, file, 1, 4);
    key(cx, back);
    key(cx, "shift-left");
    key(cx, "shift-left");
    let selected = handle
        .read_with(cx, |app, _| app.document.selection().unwrap())
        .unwrap();
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Files(files::Command::Toggle), w, cx);
            app.act(
                Command::Files(files::Command::Open("New Notes.md".into())),
                w,
                cx,
            );
        })
        .unwrap();
    key(cx, forward);
    handle
        .read_with(cx, |app, _| assert_eq!(app.document.text(), "qa"))
        .unwrap();
    key(cx, back);
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.document.selection(), Some(selected.clone()));
            assert_eq!(&app.document.text()[selected], "🪸 ");
            assert_eq!(
                app.document.column(),
                1,
                "backward selection lost its direction"
            );
        })
        .unwrap();
    key(cx, forward);
    handle
        .read_with(cx, |app, _| assert_eq!(app.document.text(), "qa"))
        .unwrap();
    key(cx, crate::keys::hint("cmd-a", "ctrl-a"));
    key(cx, "z");
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.document.text(), "z");
            app.act(
                Command::Files(files::Command::Open("aaa.txt".into())),
                w,
                cx,
            );
            app.act(Command::Chats(chats::Command::Project(2)), w, cx);
            assert!(!app.project().navigation.can_go(false));
            assert!(!app.project().navigation.can_go(true));
            app.act(Command::Chats(chats::Command::Project(1)), w, cx);
        })
        .unwrap();
    key(cx, back);
    handle
        .read_with(cx, |app, _| assert_eq!(app.document.text(), "z"))
        .unwrap();
    key(cx, crate::keys::hint("cmd-z", "ctrl-z"));
    handle
        .read_with(cx, |app, _| assert_eq!(app.document.text(), "qa"))
        .unwrap();
    key(cx, forward);
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.project().active.as_deref(), Some("aaa.txt"));
            app.act(Command::Files(files::Command::Close), w, cx);
            assert!(!app.project().buffers.contains_key("aaa.txt"));
        })
        .unwrap();
    key(cx, back);
    handle
        .read_with(cx, |app, _| {
            assert!(!app.project().buffers.contains_key("aaa.txt"));
            assert_eq!(app.project().buffers["New Notes.md"].text, "qa");
        })
        .unwrap();
    eprintln!(
        "Editor locations passed. Returned to a selection, switched projects and undid an edit."
    );
    go_to_line(handle, cx);
}

fn go_to_line(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let go = crate::keys::hint("cmd-shift-o", "ctrl-shift-o");
    let key = |cx: &mut AsyncApp, name| list_key(handle, cx, name);
    handle
        .update(cx, |app, w, cx| {
            app.follow("docs/tide.md:1:3", w, cx);
        })
        .unwrap();
    key(cx, go);
    handle
        .read_with(cx, |app, _| {
            let picker = app
                .picker
                .as_ref()
                .expect("go to line should open from a file");
            assert!(
                picker.loading.is_none(),
                "jumping in a file should not scan a folder"
            );
            assert_eq!(app.field.text(), "1:3");
            assert_eq!(app.field.selection(), Some(0..3));
        })
        .unwrap();
    key(cx, "9");
    key(cx, "enter");
    handle
        .update(cx, |app, w, cx| {
            assert!(app.picker.is_some() && app.field.focused(w, cx));
            assert_eq!((app.document.line(), app.document.column()), (1, 3));
            app.field
                .set("1:1", (17, "Line and optional column"), 3, "", cx);
            app.update_picker(0, w, cx);
            let old = app.picker.as_ref().unwrap().entries[0].command.clone();
            app.field
                .set("2:2", (17, "Line and optional column"), 3, "", cx);
            app.select_entry(old, w, cx);
            assert!(app.picker.is_some() && app.field.focused(w, cx));
            assert_eq!(app.field.text(), "2:2");
            assert_eq!((app.document.line(), app.document.column()), (1, 3));
            app.choose(w, cx);
            assert!(app.picker.is_none() && app.document.focused(w, cx));
            assert_eq!((app.document.line(), app.document.column()), (2, 2));
        })
        .unwrap();
    key(cx, crate::keys::hint("cmd-[", "alt-left"));
    key(cx, go);
    key(cx, "2");
    key(cx, "escape");
    handle
        .update(cx, |app, w, cx| {
            assert!(app.document.focused(w, cx));
            assert_eq!((app.document.line(), app.document.column()), (1, 3));
            assert_eq!(app.project().buffers["New Notes.md"].text, "qa");
        })
        .unwrap();
    eprintln!(
        "Go to line passed. Rejected an invalid jump and stale click, counted a composed character and cancelled."
    );
    click_location(handle, cx);
}

thread_local! {
    static STATUS: std::cell::RefCell<Vec<Bounds<gpui::Pixels>>> = const { std::cell::RefCell::new(Vec::new()) };
    static ACTIONS: std::cell::RefCell<Vec<Bounds<gpui::Pixels>>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub fn measure_file_actions(
    items: Vec<Bounds<gpui::Pixels>>,
    _: &mut gpui::Window,
    _: &mut gpui::App,
) {
    ACTIONS.with(|actions| actions.replace(items));
}

pub fn measure_status(items: Vec<Bounds<gpui::Pixels>>, _: &mut gpui::Window, _: &mut gpui::App) {
    STATUS.with(|status| status.replace(items));
}

fn click_location(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, w, cx| {
            app.act(
                Command::Files(files::Command::Open("New Notes.md".into())),
                w,
                cx,
            );
            app.layout.sidebar = false;
            app.layout.dock_width = Some(px(386.));
            app.document.select_all();
            for _ in 0..8 {
                app.act(Command::LargerText, w, cx);
            }
            assert_eq!(app.text_size.percent(), 150);
            assert_eq!(app.document.selection(), Some(0..2));
        })
        .unwrap();
    #[cfg(target_os = "macos")]
    accessible(handle, cx, "Go to line and column, Ln");
    #[cfg(target_os = "macos")]
    accessible(handle, cx, "Save copy…");
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            let items = STATUS.with(|status| status.borrow().clone());
            let toolbar = ACTIONS.with(|actions| actions.borrow().clone());
            assert_eq!(toolbar.len(), 5);
            assert!(
                // Slot 1 is the flexible spacer between Review and Reload.
                [0, 2, 3, 4].into_iter().all(|i| {
                    let b = toolbar[i];
                    b.size.height >= px(32.)
                        && b.size.width > px(0.)
                        && b.top() == toolbar[0].top()
                        && b.right() <= w.viewport_size().width - px(10.)
                }),
                "file actions should fit on one line: {toolbar:?}"
            );
            assert!(
                toolbar.last().unwrap().right() <= w.viewport_size().width,
                "Save clipped at 150%: {toolbar:?} viewport {:?}",
                w.viewport_size()
            );
            let at = items[3];
            assert!(
                at.right() <= w.viewport_size().width,
                "location control clipped at 150%: {at:?}"
            );
            assert!(
                items.last().unwrap().right() <= w.viewport_size().width,
                "encoding clipped at 150%: {items:?}"
            );
            let position = at.center();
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
    handle
        .update(cx, |app, w, cx| {
            assert!(app.field.focused(w, cx));
            assert!(
                app.picker
                    .as_ref()
                    .is_some_and(|p| p.shown::<files::GoTo>().is_some())
            );
            app.field
                .set("1:2", (17, "Line and optional column"), 3, "", cx);
            app.choose(w, cx);
            assert_eq!(app.document.text(), "qa");
            assert_eq!(app.document.column(), 2);
            app.act(Command::Files(files::Command::LocationBack), w, cx);
            assert_eq!(app.document.selection(), Some(0..2));
            let name = "docs/long.txt";
            let long = "\n".repeat(1000) + &"x".repeat(1024);
            std::fs::write(app.project().root.join(name), &long).unwrap();
            app.act(Command::Files(files::Command::Open(name.into())), w, cx);
            app.document
                .raw
                .borrow_mut()
                .select(long.len() - 3, long.len());
            assert_eq!((app.document.line(), app.document.column()), (1001, 1025));
        })
        .unwrap();
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            let items = STATUS.with(|status| status.borrow().clone());
            assert!(
                items[3].right() <= w.viewport_size().width - px(10.),
                "long line and column clipped: {items:?}"
            );
            assert!(
                items.last().unwrap().right() <= w.viewport_size().width - px(10.),
                "encoding clipped on long lines: {items:?}"
            );
        })
        .unwrap();
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::DefaultText, w, cx);
        })
        .unwrap();
    eprintln!("Location button passed. Clicked at 150% and returned to the unsaved selection.");
}

fn find_selection(handle: WindowHandle<Axio>, cx: &mut AsyncApp, root: &std::path::Path) {
    let key = |cx: &mut AsyncApp, name| list_key(handle, cx, name);
    let use_selection = crate::keys::hint("cmd-e", "ctrl-e");
    let file = "docs/choose.txt";
    let before = "Café\nA cafe\u{301} outside";
    std::fs::write(root.join(file), before).unwrap();
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Files(files::Command::Open(file.into())), w, cx);
            app.document.raw.borrow_mut().select(8, 14);
        })
        .unwrap();
    key(cx, use_selection);
    handle
        .update(cx, |app, w, cx| {
            assert!(
                app.find.field.focused(w, cx),
                "selection shortcut did not focus Find"
            );
            assert_eq!(app.find.field.text(), "cafe\u{301}");
            assert_eq!(app.document.selection(), Some(8..14));
            assert_eq!(app.find.count, "2 of 2");
            assert_eq!(app.find.field.selection(), Some(0..6));
        })
        .unwrap();
    key(cx, "enter");
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.document.selection(), Some(0..5))
        })
        .unwrap();
    key(cx, "escape");
    handle
        .update(cx, |app, _, _| app.document.select_all())
        .unwrap();
    key(cx, use_selection);
    handle
        .update(cx, |app, w, cx| {
            assert!(app.find.surface.is_none() && app.document.focused(w, cx));
            assert_eq!(app.find.field.text(), "cafe\u{301}");
            assert_eq!(app.document.selection(), Some(0..before.len()));
            app.document.raw.borrow_mut().insert("reef reef");
            app.act(Command::Files(files::Command::Review), w, cx);
            let start = app.document.text().find("reef").unwrap();
            app.document.raw.borrow_mut().select(start, start + 4);
        })
        .unwrap();
    key(cx, use_selection);
    handle
        .update(cx, |app, w, cx| {
            assert!(app.find.field.focused(w, cx) && app.project().review);
            assert_eq!(app.find.field.text(), "reef");
            assert_eq!(app.find.count, "1 of 2");
            assert_eq!(std::fs::read_to_string(root.join(file)).unwrap(), before);
        })
        .unwrap();
    eprintln!(
        "Selection Find passed. Kept the exact Unicode selection, wrapped and searched a review."
    );
}

async fn editor_refresh(handle: WindowHandle<Axio>, cx: &mut AsyncApp, root: &std::path::Path) {
    use crate::project::Conflict;
    use std::{
        fs,
        time::{Duration, Instant},
    };
    async fn settle(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
        let until = Instant::now() + Duration::from_secs(4);
        while handle
            .read_with(cx, |app, _| {
                app.projects.iter().any(|p| p.editor_scan.is_some())
            })
            .unwrap()
        {
            assert!(Instant::now() < until, "editor disk check did not complete");
            cx.background_executor()
                .timer(Duration::from_millis(10))
                .await;
        }
    }
    let name = "docs/current.txt";
    let path = root.join(name);
    fs::write(&path, "a 🪸 coast").unwrap();
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Files(files::Command::Open(name.into())), w, cx)
        })
        .unwrap();
    list_key(handle, cx, crate::keys::hint("cmd-f", "ctrl-f"));
    handle
        .update(cx, |app, w, cx| {
            app.find.field.set("🪸", (6, "Find"), 2, "", cx);
            app.update_find(0);
            assert_eq!(app.document.selection(), Some(2..6));
            fs::write(&path, "🪸 bay 🪸 coast").unwrap();
            app.refresh_visible(w, cx);
        })
        .unwrap();
    settle(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.document.text(), "🪸 bay 🪸 coast");
            assert_eq!(app.document.selection(), Some(9..13));
            assert_eq!(app.find.count, "2 of 2");
            assert!(app.find.field.focused(w, cx));
            assert!(app.notice.text.contains("Reloaded"));
        })
        .unwrap();
    list_key(handle, cx, "escape");
    handle
        .update(cx, |app, w, cx| {
            // Start a read, then type before the edit notification reaches Axio.
            fs::write(&path, "other tool").unwrap();
            app.refresh_visible(w, cx);
            app.document.select_all();
            app.document.raw.borrow_mut().insert("my edit");
            assert!(!app.project().current().unwrap().dirty());
        })
        .unwrap();
    settle(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.document.text(), "my edit");
            let b = app.project().current().unwrap();
            assert!(b.dirty());
            assert_eq!(b.baseline(), "other tool");
            app.act(Command::Files(files::Command::Save), w, cx);
            assert_eq!(fs::read_to_string(&path).unwrap(), "other tool");
            assert!(app.notice.problem.is_some());
            app.act(Command::Files(files::Command::Review), w, cx);
            assert!(app.document.text().contains("other tool"));
            fs::write(&path, "fresh baseline").unwrap();
            app.refresh_visible(w, cx);
        })
        .unwrap();
    settle(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            assert!(app.document.text().contains("fresh baseline"));
            assert!(app.document.text().contains("my edit"));
            app.act(Command::Files(files::Command::Review), w, cx);
            fs::remove_file(&path).unwrap();
            app.refresh_visible(w, cx);
        })
        .unwrap();
    settle(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.document.text(), "my edit");
            assert!(matches!(
                app.project().current().unwrap().conflict,
                Some(Conflict::Unavailable)
            ));
            fs::write(&path, "🪸 bay 🪸 coast").unwrap();
            app.refresh_visible(w, cx);
            app.act(
                Command::Files(files::Command::Open("New Notes.md".into())),
                w,
                cx,
            );
            app.act(Command::Chats(chats::Command::Project(2)), w, cx);
        })
        .unwrap();
    settle(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.index, 2);
            app.act(Command::Chats(chats::Command::Project(1)), w, cx);
            assert_eq!(app.document.text(), "qa");
            app.act(Command::Files(files::Command::Open(name.into())), w, cx);
            assert_eq!(app.document.text(), "my edit");
            assert!(app.project().current().unwrap().conflict.is_none());
        })
        .unwrap();
    list_key(handle, cx, crate::keys::hint("cmd-z", "ctrl-z"));
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.document.text(), "🪸 bay 🪸 coast");
            let neighbor = "docs/neighbor.txt";
            fs::write(root.join(neighbor), "neighbor").unwrap();
            app.act(Command::Files(files::Command::Open(neighbor.into())), w, cx);
            fs::write(&path, "while hidden").unwrap();
            app.act(Command::Files(files::Command::Close), w, cx);
            assert_eq!(app.project().active.as_deref(), Some(name));
        })
        .unwrap();
    settle(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(
                app.document.text(),
                "while hidden",
                "closing a tab exposed stale text"
            );
            app.refresh_visible(w, cx);
            app.document.select_all();
            app.document.raw.borrow_mut().insert("saved version");
            app.act(Command::Files(files::Command::Save), w, cx);
            assert!(app.project().editor_scan.is_none());
            assert_eq!(fs::read_to_string(&path).unwrap(), "saved version");
            app.act(Command::Chats(chats::Command::Project(2)), w, cx);
            fs::write(&path, "while away").unwrap();
            app.act(Command::Chats(chats::Command::Project(1)), w, cx);
        })
        .unwrap();
    settle(handle, cx).await;
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.document.text(), "while away");
            assert!(!app.project().current().unwrap().dirty());
        })
        .unwrap();
    eprintln!("Editor refresh passed. Preserved Find, conflicts, unsaved text and undo.");
    handle
        .update(cx, |app, w, cx| {
            let file = "docs/twice.txt";
            fs::write(root.join(file), "a\nb\nc").unwrap();
            app.act(Command::Files(files::Command::Open(file.into())), w, cx);
            app.document.select_all();
            app.document.raw.borrow_mut().insert("A\nb\nc");
            fs::write(root.join(file), "a\nb\nC").unwrap();
            app.act(Command::Files(files::Command::Review), w, cx);
            app.act(Command::Files(files::Command::Review), w, cx);
            app.act(
                Command::Files(files::Command::CombineEdits(app.index, file.into())),
                w,
                cx,
            );
            assert_eq!(app.document.text(), "A\nb\nC");
            app.document.raw.borrow_mut().history(false);
            app.document.raw.borrow_mut().history(false);
            app.capture();
            app.refresh_visible(w, cx);
        })
        .unwrap();
    settle(handle, cx).await;
    handle
        .update(cx, |app, _, _| {
            assert_eq!(
                app.document.text(),
                "a\nb\nc",
                "refresh lost the redo stack"
            );
            app.document.raw.borrow_mut().history(true);
            app.document.raw.borrow_mut().history(true);
            assert_eq!(app.document.text(), "A\nb\nC");
        })
        .unwrap();
}

#[cfg(unix)]
async fn terminal_refresh(handle: WindowHandle<Axio>, cx: &mut AsyncApp, root: &std::path::Path) {
    use std::{
        fs,
        time::{Duration, Instant},
    };
    let path = root.join("docs/pulse.txt");
    fs::write(&path, "old\ncoast").unwrap();
    handle
        .update(cx, |app, w, cx| {
            app.act(
                Command::Files(files::Command::OpenAt("docs/pulse.txt".into(), 2, 3)),
                w,
                cx,
            );
            assert_eq!(app.document.text(), "old\ncoast");
            let data = std::path::PathBuf::from(std::env::var_os("AXIO_DIR").unwrap());
            let terminal = crate::terminal::Terminal::launch(root, &data, 16, 80).unwrap();
            app.work_mut().terminals.fixture(terminal);
            app.show_terminal(w, cx);
            app.send_keys(
                b"sleep 0.4 && printf 'longer\\ncoast' > docs/pulse.txt\r",
                w,
                cx,
            );
        })
        .unwrap();
    let until = Instant::now() + Duration::from_secs(5);
    while handle
        .read_with(cx, |app, _| app.document.text() != "longer\ncoast")
        .unwrap()
    {
        if Instant::now() > until {
            assert_eq!(fs::read_to_string(&path).unwrap(), "longer\ncoast");
            panic!("the editor missed the terminal's write to the clean file");
        }
        cx.background_executor()
            .timer(Duration::from_millis(15))
            .await;
    }
    handle
        .update(cx, |app, w, cx| {
            assert!(app.terminal_focus.is_focused(w));
            assert_eq!((app.document.line(), app.document.column()), (2, 3));
            assert!(!app.project().current().unwrap().dirty());
            app.toggle_terminal(w, cx);
            app.work_mut().terminals = Default::default();
        })
        .unwrap();
    eprintln!("Terminal refresh passed. Reloaded a clean editor without moving focus.");
}
