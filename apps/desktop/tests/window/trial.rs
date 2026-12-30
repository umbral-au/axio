pub mod access;
pub mod agents;
pub mod changes;
pub mod deletion;
pub mod editor;
pub mod history;
pub mod interaction;
pub mod launch;
pub mod notify;
pub mod pictures;
pub mod place;
pub mod pull_requests;
pub mod sign_in;
pub mod tables;
pub mod traces;
pub mod worktree_removal;
pub mod worktree_setup;
pub mod worktree_trash;
use crate::runner::{checked, list_key, prepare_viewport};
// Dispatch only to the fixture window. No desktop input injection, clipboard
// access, live provider or microphone is needed.
use super::{Axio, Command};
use gpui::{
    AnyWindowHandle, AsyncApp, Bounds, ClipboardItem, EntityInputHandler, Keystroke,
    MouseDownEvent, MouseUpEvent, Pixels, PlatformInput, Size, WindowHandle, px,
};

pub async fn run(handle: WindowHandle<Axio>, target: Size<Pixels>, cx: &mut AsyncApp) -> bool {
    checked(async {
        prepare_viewport(handle.into(), target, cx).await;
        let option = std::env::args_os().nth(3).unwrap();
        if option == "--test-traces" {
            traces::run(handle, cx).await;
            eprintln!("Window script completed.");
            return;
        }
        if option == "--test-interaction" {
            interaction::decisions(handle, cx);
            interaction::close_tab(handle, cx).await;
            interaction::close_after_deletion(handle, cx).await;
            interaction::scrolling(handle, cx);
            interaction::short_layout(handle, target.width, cx).await;
            agents::part_of_a_change(handle, cx).await;
            notify::run(handle, cx).await;
            eprintln!("Window script completed.");
            return;
        }
        #[cfg(feature = "voice-local")]
        if option == "--test-voice-settings" {
            voice_settings(handle, cx).await;
            eprintln!("Window script completed.");
            return;
        }
        if option == "--test-quit" || option == "--test-after-quit" {
            handle
                .update(cx, |app, w, cx| {
                    let data = std::path::PathBuf::from(std::env::var_os("AXIO_DIR").unwrap());
                    if option == "--test-quit" {
                        app.act(Command::NewFolder, w, cx);
                        app.field.set("tide", (20, "New folder path"), 4, "", cx);
                        app.update_picker(0, w, cx);
                        app.choose(w, cx);
                        assert!(app.project().root.join("tide").is_dir());
                        app.act(Command::File("wave.txt".into()), w, cx);
                        app.begin_recovery(&data, false, false, w, cx);
                        app.project_mut()
                            .enable_queues(&data, false, crate::drafts::now())
                            .unwrap();
                        app.editor.raw.borrow_mut().insert("later question");
                        app.act(Command::QueueFollowUp, w, cx);
                        assert!(app.editor.text().is_empty());
                        app.document.raw.borrow_mut().insert("last edit");
                        app.editor.raw.borrow_mut().insert("last question");
                        // Quit in this event, before the next capture or recovery tick.
                    } else {
                        assert!(app.project().recoverable);
                        assert!(app.project().queues_found);
                        app.begin_recovery(&data, true, false, w, cx);
                        assert_eq!(app.editor.text(), "last question");
                        assert!(app.work().chats.iter().all(|c| c.follow_ups.is_empty()));
                        assert_eq!(
                            app.project_mut()
                                .enable_queues(&data, true, crate::drafts::now())
                                .unwrap(),
                            (1, 0)
                        );
                        assert_eq!(app.editor.text(), "last question");
                        assert!(app.work().chats.iter().any(|c| {
                            c.follow_ups
                                .front()
                                .is_some_and(|item| &*item.text == "later question")
                        }));
                        assert!(!app.work().running());
                        app.act(Command::File("wave.txt".into()), w, cx);
                        assert!(app.document.text().contains("last edit"));
                        assert_eq!(app.editor.text(), "last question");
                        eprintln!("Quit recovery passed.");
                    }
                })
                .unwrap();
        } else if option == "--test-tables" {
            tables::run(handle, cx).await;
        } else if option == "--test-resume-all" {
            history::resume_all(handle, cx).await;
        } else if option == "--test-resume" || option == "--test-resume-chat" {
            handle
                .update(cx, |app, w, cx| {
                    assert_eq!(app.index, 0);
                    assert_eq!(app.recent.len(), 1);
                    let entry = app.recent[0].clone();
                    assert!(app.project().root.as_os_str().is_empty());
                    app.act(Command::RecentProjects, w, cx);
                    let list = app.picker.as_ref().unwrap();
                    assert_eq!(list.matches.len(), 1);
                    assert!(matches!(
                        list.entries[list.matches[0]].command,
                        Command::Resume(_)
                    ));
                    app.choose(w, cx);
                    assert_eq!(app.project().root, entry.path);
                    if option == "--test-resume" {
                        assert_eq!(app.project().tabs, ["wave.txt", "New Notes.md"]);
                        assert_eq!(app.document.text(), "qa");
                        assert_eq!(app.editor.text(), "keep my draft");
                        assert_eq!(app.text_size.percent(), 110);
                        assert!(!app.work().busy());
                    } else {
                        // A delayed history response must coexist with a newly focused file.
                        app.act(Command::File("resume.rs".into()), w, cx);
                        app.document.raw.borrow_mut().insert("let answer = 42;");
                        assert!(app.document.focused(w, cx));
                    }
                })
                .unwrap();
            if option == "--test-resume-chat" {
                history::wait_loaded(handle, cx).await;
                handle
                    .update(cx, |app, w, cx| {
                        assert!(app.document.focused(w, cx));
                        assert_eq!(app.document.text(), "let answer = 42;");
                    })
                    .unwrap();
                handle
                    .read_with(cx, |app, _| {
                        assert_eq!(
                            app.project().chat().agent.session.as_deref(),
                            Some("day-00")
                        );
                        assert_eq!(app.project().chat().prompts(), ["island 00"]);
                        assert!(!app.work().busy());
                    })
                    .unwrap();
            }
            handle
                .update(cx, |app, w, cx| {
                    let entry = app.recent[0].clone();
                    app.act(Command::ForgetRecent(entry.clone()), w, cx);
                    assert!(app.recent.is_empty());
                    app.act(Command::Project(0), w, cx);
                    app.act(Command::Resume(entry), w, cx);
                    assert_eq!(app.index, 0, "a stale click reopened a forgotten project");
                })
                .unwrap();
            eprintln!("Recent project passed.");
        } else if option == "--test-history" {
            history::run(handle, cx).await;
        } else if option == "--test-access" {
            access::run(handle, cx).await;
        } else if option == "--test-changes" {
            changes::run(handle, cx).await;
        } else if option == "--test-agents" {
            agents::run(handle, cx).await;
        } else if option == "--test-place" {
            place::run(handle, cx).await;
        } else if option == "--test-launch" {
            launch::run(handle, cx).await;
        } else if option == "--test-pictures" {
            pictures::run(handle, cx).await;
        } else if option == "--test-deletion" {
            deletion::run(handle, cx).await;
        } else if option == "--test-sign-in" {
            sign_in::run(handle, cx).await;
        } else if option == "--test-pull-requests" {
            pull_requests::run(handle, cx).await;
        } else if option == "--test-worktree-removal" {
            worktree_removal::run(handle, cx).await;
        } else if option == "--test-worktree-trash" {
            worktree_trash::run(handle, cx).await;
        } else if option == "--test-worktree-setup" {
            worktree_setup::run(handle, cx).await;
        } else {
            workspace(handle, cx).await;
            if option == "--test-reopen" {
                refresh_files(handle, cx).await;
            }
        }
        eprintln!("Window script completed.");
    })
    .await
}

#[cfg(feature = "voice-local")]
async fn voice_settings(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    assert!(crate::speech::conversation_sample() && !crate::speech::microphone());
    handle
        .update(cx, |app, window, cx| {
            assert!(!app.voice_controls);
            app.act(Command::ToggleVoice, window, cx);
            assert!(app.voice_controls && app.voice.active.is_none() && !app.recording);
            app.act(Command::ToggleVoice, window, cx);
            assert!(!app.voice_controls && !app.recording && !app.replies.busy());
            app.act(Command::ToggleVoice, window, cx);
            app.act(Command::SavePreferences, window, cx);
            app.act(Command::ToggleShortReplies, window, cx);
            assert!(app.replies.short);
            app.load_preferences();
            assert!(!app.replies.short && app.voice.active.is_none() && !app.recording);
            app.act(Command::ClearPreferences, window, cx);

            // Another action ends a hold. It reports the loss once, and the
            // next action clears it.
            let here = crate::voice::Target {
                project: app.index,
                chat: 0,
                stamp: 1,
                turn: None,
                project_turn: None,
            };
            app.voice
                .begin(crate::voice::Mode::Dictate, here, false)
                .unwrap();
            app.act(Command::Sidebar, window, cx);
            assert!(app.voice.active.is_none() && !app.recording);
            assert!(matches!(
                &app.voice_message,
                Some(super::VoiceMessage::Text(text)) if text.starts_with("Dictation cancelled.")
            ));
            app.act(Command::Sidebar, window, cx);
            assert!(app.voice_message.is_none());
            app.voice.start_conversation(here).unwrap();
            app.act(
                Command::Voice(crate::voice::Input::Toggle(crate::voice::Mode::Dictate)),
                window,
                cx,
            );
            assert!(app.notice.text.contains("End the conversation"));
            app.drop_voice();
            assert!(
                app.notice.text.is_empty(),
                "stale instructions after mic closed"
            );
        })
        .unwrap();
    assert!(
        crate::speech::has_echo_control(),
        "the fixture must exercise configured paths"
    );
    list_key(handle, cx, crate::keys::hint("cmd-,", "ctrl-,"));
    handle
        .update(cx, |app, w, cx| {
            let settings = app.picker.as_ref().unwrap();
            assert!(settings.settings && app.field.focused(w, cx));
            assert!(
                !settings
                    .entries
                    .iter()
                    .any(|e| matches!(e.command, Command::ToggleInterruption)),
                "a generated conversation has no interruption input"
            );
        })
        .unwrap();
    for (query, enabled, disabled) in [
        ("Spoken reply length", "Short", "Standard"),
        ("Spoken replies", "Muted", "On"),
    ] {
        handle
            .update(cx, |app, w, cx| {
                app.field
                    .set(query, (15, "Search settings"), query.len(), "", cx);
                app.update_picker(0, w, cx);
                assert_eq!(app.picker.as_ref().unwrap().total, 1);
            })
            .unwrap();
        for (on, expected) in [(true, enabled), (false, disabled)] {
            list_key(handle, cx, "enter");
            handle
                .update(cx, |app, w, cx| {
                    let list = app.picker.as_ref().unwrap();
                    assert!(app.field.focused(w, cx));
                    assert_eq!(app.field.text(), query);
                    assert_eq!(list.entries[list.matches[list.selected]].hint, expected);
                    assert_eq!(
                        if query == "Spoken replies" {
                            app.replies.muted
                        } else {
                            app.replies.short
                        },
                        on
                    );
                    assert!(!app.recording && !app.replies.busy() && app.voice.active.is_none());
                    assert!(app.voice.hands_free.is_none() && app.editor.text().is_empty());
                })
                .unwrap();
        }
    }
    list_key(handle, cx, "escape");
    handle
        .read_with(cx, |app, _| assert!(app.picker.is_none()))
        .unwrap();
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::VoiceSetup, w, cx);
            assert!(app.confirming && w.has_active_prompt());
            assert!(!app.may_close(w, cx));
        })
        .unwrap();
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
    list_key(handle, cx, "escape");
    interaction::wait_for_answer(handle, cx).await;
    handle
        .update(cx, |app, w, _| {
            assert!(!w.has_active_prompt() && !app.recording && app.voice.active.is_none());
        })
        .unwrap();
    eprintln!(
        "Voice settings passed. Playback preferences changed without starting input or a reply."
    );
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
        unsafe extern "C" {
            fn axio_trial_request_tree();
        }
        // The trial runs on the main thread after the window opens.
        unsafe { axio_trial_request_tree() };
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
                assert_eq!(app.sidebar_width, px(287.));
                assert_eq!(app.dock_width, Some(px(463.)));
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
        window
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                assert!(
                    w.dispatch_keystroke(Keystroke::parse(name).unwrap(), cx),
                    "Unhandled key {name}"
                );
            })
            .unwrap();
    };
    let draft = |cx: &AsyncApp| handle.read_with(cx, |app, _| app.editor.text()).unwrap();
    let undo = super::keys::hint("cmd-z", "ctrl-z");
    let redo = super::keys::hint("cmd-shift-z", "ctrl-y");
    for k in ["w", "a", "v", "e"] {
        key(cx, k);
    }
    assert_eq!(draft(cx), "wave");
    key(cx, undo);
    assert_eq!(draft(cx), "");
    key(cx, redo);
    assert_eq!(draft(cx), "wave");

    let larger = super::keys::hint("cmd-=", "ctrl-=");
    let smaller = super::keys::hint("cmd--", "ctrl--");
    let actual = super::keys::hint("cmd-0", "ctrl-0");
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

    key(cx, super::keys::hint("cmd-shift-e", "ctrl-shift-e"));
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
            app.act(Command::File("wave.txt".into()), w, cx);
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
            app.act(Command::AddSelection, w, cx);
            assert!(app.editor.focused(w, cx));
            assert!(!app.work().running());
        })
        .unwrap();
    assert_eq!(draft(cx), "wave\n\nwave.txt:1\n```\nlagoon\n```\n");
    key(cx, undo);
    assert_eq!(draft(cx), "wave");
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::FocusFile, w, cx);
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
            app.act(Command::Review, w, cx);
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
            app.act(Command::Review, w, cx);
            assert!(!app.project().review);
            assert!(app.document.raw.borrow().review_marks.is_empty());
        })
        .unwrap();
    assert_eq!(file(cx), "sea\nx\nbay\n");
    key(cx, undo);
    assert_eq!(file(cx), "lagoon\nx\nlagoon\n");
    key(cx, super::keys::hint("cmd-p", "ctrl-p"));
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
    key(cx, super::keys::hint("cmd-f", "ctrl-f"));
    handle
        .update(cx, |app, _, cx| {
            app.find_box.set("lagoon", (6, "Find"), 6, "", cx);
            app.update_find(0);
            assert_eq!(app.find_count, "1 of 2");
        })
        .unwrap();
    key(cx, super::keys::hint("cmd-g", "ctrl-g"));
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.find_count, "2 of 2");
            assert_eq!(app.document.raw.borrow().range(), 9..15);
        })
        .unwrap();
    key(cx, "escape");
    key(cx, super::keys::hint("cmd-l", "ctrl-l"));
    key(cx, undo);
    assert_eq!(draft(cx), "");
    assert_eq!(file(cx), "lagoon\nx\nlagoon\n");
    key(cx, super::keys::hint("cmd-shift-p", "ctrl-shift-p"));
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
    key(cx, "enter");
    handle
        .read_with(cx, |app, _| {
            assert!(app.picker.is_none());
            assert_eq!(app.text_size.percent(), 120);
        })
        .unwrap();
    key(cx, actual);
    key(cx, super::keys::hint("cmd-,", "ctrl-,"));
    key(cx, smaller);
    handle
        .read_with(cx, |app, _| {
            let settings = app.picker.as_ref().unwrap();
            assert!(settings.entries.iter().any(|e| e.label.contains("90%")));
        })
        .unwrap();
    key(cx, actual);
    handle
        .update(cx, |app, _, _| {
            let settings = app.picker.as_ref().unwrap();
            assert!(
                settings
                    .entries
                    .iter()
                    .any(|e| matches!(e.command, Command::DraftRecovery))
            );
            assert!(
                !settings
                    .entries
                    .iter()
                    .any(|e| matches!(e.command, Command::RemoveProject | Command::Ask))
            );
            app.sidebar_width = px(386.);
            app.terminal_height = Some(px(170.));
        })
        .unwrap();
    handle
        .update(cx, |app, w, cx| {
            app.field
                .set("background reviews", (15, "Search settings"), 18, "", cx);
            app.update_picker(0, w, cx);
        })
        .unwrap();
    for off in [true, false] {
        key(cx, "enter");
        handle
            .update(cx, |app, w, cx| {
                assert_eq!(app.quiet, off);
                assert!(app.field.focused(w, cx));
                let picker = app.picker.as_ref().unwrap();
                assert_eq!(
                    picker.entries[picker.matches[picker.selected]].hint,
                    if off { "Off" } else { "On" }
                );
            })
            .unwrap();
    }
    #[cfg(unix)]
    for off in [true, false] {
        handle
            .update(cx, |app, w, cx| {
                app.field
                    .set("startup files", (15, "Search settings"), 13, "", cx);
                app.update_picker(0, w, cx);
            })
            .unwrap();
        key(cx, "enter");
        handle
            .read_with(cx, |app, _| {
                assert_eq!(app.bare_shell, off);
                let picker = app.picker.as_ref().unwrap();
                assert_eq!(
                    picker.entries[picker.matches[picker.selected]].hint,
                    if off { "Off" } else { "On" }
                );
            })
            .unwrap();
    }
    handle
        .update(cx, |app, w, cx| {
            app.field
                .set("Wrap editor", (15, "Search settings"), 11, "", cx);
            app.update_picker(0, w, cx);
        })
        .unwrap();
    for off in [true, false] {
        key(cx, "enter");
        handle
            .update(cx, |app, w, cx| {
                assert_eq!(app.unwrapped, off);
                assert!(app.field.focused(w, cx));
                assert_eq!(app.field.text(), "Wrap editor");
                let picker = app.picker.as_ref().unwrap();
                assert_eq!(
                    picker.entries[picker.matches[picker.selected]].hint,
                    if off { "Off" } else { "On" }
                );
            })
            .unwrap();
    }
    handle
        .update(cx, |app, w, cx| {
            app.field
                .set("Keyboard shortcuts", (15, "Search settings"), 18, "", cx);
            app.update_picker(0, w, cx);
        })
        .unwrap();
    key(cx, "enter");
    handle
        .update(cx, |app, w, cx| {
            assert!(app.picker.as_ref().unwrap().shortcuts && app.field.focused(w, cx));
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
        .read_with(cx, |app, _| assert!(app.picker.as_ref().unwrap().shortcuts))
        .unwrap();
    key(cx, "escape");
    handle
        .update(cx, |app, w, cx| {
            assert!(app.picker.is_none() && app.editor.focused(w, cx))
        })
        .unwrap();
    eprintln!("Shortcuts passed. Enter in Help ran no action and Escape returned to the prompt.");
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
            p.change_scope = super::changes::Scope::Untracked;
            p.snapshot = Some(super::changes::inspect_scope(&p.root, p.change_scope));
            assert_eq!(
                p.snapshot.as_ref().unwrap().as_ref().unwrap().files.len(),
                1
            );
        })
        .unwrap();
    act(cx, Command::Changes);
    act(cx, Command::Patch(0));
    let patch_target = handle
        .read_with(cx, |app, _| app.project().patch_target(app.index).unwrap())
        .unwrap();
    let comment = handle
        .read_with(cx, |app, _| {
            let p = app.project();
            let file = &p.snapshot.as_ref().unwrap().as_ref().unwrap().files[0];
            let row = file.readable().nth(2).unwrap();
            p.comment_target(app.index, 2, &row).unwrap()
        })
        .unwrap();
    act(cx, Command::CommentLine(comment.clone()));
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
            act(cx, Command::CommentLine(comment.clone()));
            assert_eq!(draft(cx), before);
            act(cx, Command::Changes);
        }
    };
    reopen_changes(cx);
    act(cx, Command::CommentLine(comment.clone()));
    assert_eq!(draft(cx), format!("{first}\n\n{quote}"));
    key(cx, undo);
    assert_eq!(draft(cx), first);
    key(cx, undo);
    assert_eq!(draft(cx), quote);
    key(cx, undo);
    assert_eq!(draft(cx), "");
    eprintln!("Line feedback passed. Quoted one change twice with independent undo and no send.");
    reopen_changes(cx);
    act(cx, Command::AddPatch(patch_target.clone()));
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
    act(cx, Command::ChangedLines);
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
                    .is_some_and(|picker| picker.changed_lines)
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
    act(cx, Command::CommentLine(comment));
    assert_eq!(draft(cx), "");
    act(cx, Command::AddPatch(patch_target));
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
    act(cx, Command::QueueFollowUp);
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
    act(cx, Command::QueueFollowUp);
    handle
        .update(cx, |app, _, _| {
            app.editor.raw.borrow_mut().insert("second (obsolete)");
        })
        .unwrap();
    act(cx, Command::QueueFollowUp);
    act(cx, Command::FollowUps);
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
    act(cx, Command::FollowUps);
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
    act(cx, Command::FollowUps);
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
    act(cx, Command::FollowUps);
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
    act(cx, Command::ActivityFilter(super::picker::Filter::Queued));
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
            assert_eq!(app.sidebar_width, px(242.));
            assert_eq!(app.terminal_height, None);
        })
        .unwrap();
    act(cx, Command::NewChat);
    handle
        .update(cx, |app, _, _| {
            assert!(app.project().chat().agent.pending_review().is_none());
            assert!(app.editor.insert(app.editor.draft_stamp(), "keep my draft"));
        })
        .unwrap();
    key(cx, super::keys::hint("cmd-alt-a", "ctrl-alt-a"));
    let preview = act(cx, Command::ActivityList);
    handle
        .read_with(cx, |app, _| {
            let p = app.project();
            assert!(p.chat().agent.reviewing());
            assert_eq!(p.work.chats.last().unwrap().note, "keep my draft");
            let groups = super::ui::activity::groups(&app.projects, &app.returned);
            let first = &groups[0].1[0];
            assert!(matches!(first.cmd, Command::Chat(_, n) if n == p.selected));
        })
        .unwrap();
    act(cx, Command::ActivityList);
    pages(handle, cx);
    assert!(preview.contains("+island"));
    let (other_run, other_request) = handle
        .update(cx, |app, _, _| {
            let mut other = super::Project::open(&root.join("other")).unwrap();
            other.collapsed = true;
            let review = start_review(&mut other);
            app.projects.push(other);
            review
        })
        .unwrap();
    assert_ne!(run, other_run);
    use super::picker::Filter;
    act(cx, Command::ActivityFilter(Filter::Review));
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.picker.as_ref().unwrap().total, 2);
            app.field
                .set("other", (10, "Search agent activity"), 5, "", cx);
            app.update_picker(0, w, cx);
            assert_eq!(app.picker.as_ref().unwrap().total, 1);
        })
        .unwrap();
    act(cx, Command::ActivityFilter(Filter::Unread));
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.field.text(), "other");
            assert_eq!(app.picker.as_ref().unwrap().total, 0);
        })
        .unwrap();
    act(cx, Command::ActivityFilter(Filter::Failed));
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
    act(cx, Command::ActivityFilter(Filter::Running));
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.field.text(), "other");
            assert_eq!(app.picker.as_ref().unwrap().total, 1);
        })
        .unwrap();
    key(cx, "escape");
    act(cx, Command::NextReview);
    // A stale click from the other project cannot answer this request.
    act(cx, Command::DecideAction(run, request, false));
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.index, 2);
            assert!(!app.project().collapsed);
            let (id, proposal) = app.project().chat().agent.pending_review().unwrap();
            assert_eq!(id, other_run);
            assert!(proposal.open);
        })
        .unwrap();
    act(cx, Command::NextReview);
    handle
        .read_with(cx, |app, _| assert_eq!(app.index, 1))
        .unwrap();
    let preview = act(cx, Command::ReviewAction(run, request, true));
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
    let chat = act(cx, Command::ReviewAction(run, request, false));
    handle
        .read_with(cx, |app, _| {
            assert!(
                app.transcript.raw.borrow().range().is_empty(),
                "the review selection leaked into chat"
            );
        })
        .unwrap();
    assert!(chat.contains("Check the proposed edit") && !chat.contains("+island"));
    act(cx, Command::ReviewAction(run, request, true));
    act(cx, Command::DecideAction(run, request, false));
    handle
        .update(cx, |app, _, _| {
            let a = &mut app.project_mut().chat_mut().agent;
            pump_until(a, |a| !a.running());
            assert_eq!(a.history.last().unwrap().status, "Tool refused");
            assert!(!a.decide(run, request, true));
        })
        .unwrap();
    assert!(draft(cx).is_empty());
    act(cx, Command::NextFollowUp);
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
    act(cx, Command::NextReview);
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
    act(cx, Command::DeclineNote(run, request));
    handle
        .read_with(cx, |app, _| assert!(app.picker.is_none()))
        .unwrap();
    act(cx, Command::DeclineNote(other_run, other_request));
    let note = "Please show alternatives instead 🐚";
    for attempt in 0..3 {
        crate::runner::shipped(handle, cx, |app, w, cx| {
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
        });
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
        })
        .unwrap();
    let next_unread = super::keys::hint("cmd-alt-u", "ctrl-alt-u");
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
    let new_file = super::keys::hint("cmd-alt-n", "ctrl-alt-n");
    let enter_path = |cx: &mut AsyncApp, path: &str| {
        handle
            .update(cx, |app, w, cx| {
                assert_eq!(app.picker.as_ref().unwrap().creating, Some(app.index));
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
                    super::terminal::Terminal::launch(&app.project().root, &data, 16, 80).unwrap();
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
                super::terminal::composition::Input {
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
                app.act(Command::FocusFile, w, cx);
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
                app.act(Command::FocusFile, w, cx);
            })
            .unwrap();
    }
    key(cx, larger);
    handle
        .update(cx, |app, w, cx| {
            app.sidebar_width = px(287.);
            app.dock_width = Some(px(463.));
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

fn start_review(project: &mut super::Project) -> (u64, u64) {
    scripted_review(project, "review.json")
}

fn scripted_review(project: &mut super::Project, fixture: &str) -> (u64, u64) {
    let engine =
        std::path::PathBuf::from(std::env::var_os("AXIO_TEST_ENGINE").expect("test engine"));
    let data = std::env::var_os("AXIO_DIR").unwrap();
    let script = std::path::Path::new(&data).join(fixture);
    assert!(script.is_file());
    let mut cmd = super::agent::command(&engine, &project.root, None, super::agent::Mode::Review);
    cmd.env_clear()
        .env("HOME", &data)
        .env("AXIO_DIR", &data)
        .env("AXIO_DEV_SCRIPT", script)
        .env("PATH", "/usr/bin:/bin");
    let a = &mut project.chat_mut().agent;
    let mode = super::agent::Mode::Review;
    a.start(cmd, mode, String::new(), "Check the proposed edit")
        .unwrap();
    pump_until(a, |a| a.pending_review().is_some());
    let (run, r) = a.pending_review().unwrap();
    (run, r.request)
}

fn pump_until(a: &mut super::agent::Agent, done: impl Fn(&super::agent::Agent) -> bool) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(8);
    while !done(a) {
        assert!(
            a.running() && std::time::Instant::now() < end,
            "{}",
            a.activity()
        );
        a.pump();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn browse_lists(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let window = AnyWindowHandle::from(handle);
    let draw = |cx: &mut AsyncApp| window.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
    let key = |cx: &mut AsyncApp, name| list_key(handle, cx, name);
    handle
        .update(cx, |app, _, _| {
            app.sidebar = true;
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
    let files = super::keys::hint("cmd-1", "ctrl-1");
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
    key(cx, "home");
    key(cx, super::keys::hint("cmd-alt-n", "ctrl-alt-n"));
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
    list_key(handle, cx, super::keys::hint("cmd-1", "ctrl-1"));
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
                let sidebar = app.sidebar_width;
                app.sidebar_width = px(420.);
                assert!(app.compact(w));
                let data = std::path::PathBuf::from(std::env::var_os("AXIO_DIR").unwrap());
                let terminal = super::terminal::Terminal::launch(&root, &data, 16, 80).unwrap();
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
                app.sidebar_width = sidebar;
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
    list_key(handle, cx, super::keys::hint("cmd-p", "ctrl-p"));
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
    list_key(handle, cx, super::keys::hint("cmd-1", "ctrl-1"));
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
            app.act(Command::Folder("docs".into()), w, cx);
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
                picker.current_search("qa")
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
    let search = super::keys::hint("cmd-shift-f", "ctrl-shift-f");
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
        accessible(handle, cx, "Next project result, F4");
        accessible(handle, cx, "Previous project result, Shift F4");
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
            assert!(app.picker.as_ref().unwrap().project_search);
            assert!(
                app.field.text().is_empty(),
                "a different project inherited the search"
            );
            app.act(Command::Project(1), w, cx);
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
            assert!(app.project().results.is_none());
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
            app.act(Command::File("docs/tide.md".into()), w, cx);
            app.act(Command::File("New Notes.md".into()), w, cx);
            app.act(Command::QuickOpen, w, cx);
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
        list_key(handle, cx, super::keys::hint("cmd-p", "ctrl-p"));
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

#[cfg(target_os = "macos")]
fn accessible(handle: WindowHandle<Axio>, cx: &mut AsyncApp, label: &str) -> serde_json::Value {
    let json = AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            w.debug_a11y_tree_json()
                .expect("active fixture accessibility tree")
        })
        .unwrap();
    let tree: serde_json::Value = serde_json::from_str(&json).unwrap();
    tree["nodes"]
        .as_object()
        .unwrap()
        .values()
        .map(|node| &node["aria"])
        .find(|node| node["label"].as_str().is_some_and(|s| s.starts_with(label)))
        .unwrap_or_else(|| panic!("missing accessible label {label}"))
        .clone()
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
            Command::Chat(app.index, app.work().chats.len() - 1)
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
    // The keys that open it, and each that closes it.
    let toggle = super::keys::hint("cmd-shift-a", "ctrl-shift-a");
    for close in ["escape", toggle, super::keys::hint("cmd-w", "ctrl-w")] {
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
    // The key that sends only brings the hidden draft back.
    list_key(handle, cx, toggle);
    interaction::draw(handle, cx);
    act(cx, Command::Ask);
    unchanged(cx);
    // A pane that was open under it stays open and gets the keyboard.
    if panel {
        act(cx, Command::ActivityList);
        act(cx, Command::Sidebar);
        act(cx, Command::Sidebar);
        act(cx, Command::Terminal);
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
    act(cx, Command::ShowFind);
    handle
        .read_with(cx, |app, _| {
            assert!(app.picker.as_ref().is_some_and(|p| p.activity.is_some()));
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
