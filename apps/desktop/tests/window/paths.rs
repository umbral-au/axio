//! Use the real composer and the asynchronous file picker in both renderers.
use super::{AsyncApp, Axio, WindowHandle, list_key, output::click, settle};
use crate::keys;
use gpui::{Bounds, Pixels};

#[cfg(axio_appkit)]
unsafe extern "C" {
    fn axio_trial_select_all(view: *mut std::ffi::c_void);
}

thread_local! {
    static INSERT: std::cell::Cell<Option<Bounds<Pixels>>> = const { std::cell::Cell::new(None) };
    static CONTROLS: std::cell::Cell<Vec<Bounds<Pixels>>> = const { std::cell::Cell::new(Vec::new()) };
}
pub fn prompt_controls(items: Vec<Bounds<Pixels>>, _: &mut gpui::Window, _: &mut gpui::App) {
    INSERT.set(items.first().copied());
    CONTROLS.set(items);
}
#[cfg(feature = "window-trial")]
pub fn drawn_controls() -> Vec<Bounds<Pixels>> {
    CONTROLS.take()
}

fn undo(app: &Axio) {
    #[cfg(axio_appkit)]
    // SAFETY: only the hidden trial's own AppKit composer receives Undo.
    unsafe {
        super::axio_trial_undo(app.editor.raw.as_ptr())
    };
    #[cfg(not(axio_appkit))]
    app.editor.raw.borrow_mut().history(false);
}

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let draft = "Explain 🪸 @mai:2 next";
    let caret = "Explain 🪸 @mai:2".encode_utf16().count();
    let original = handle
        .update(cx, |app, w, cx| {
            app.project_mut().chat_mut().note = draft.into();
            app.project_mut().chat_mut().cursor = caret;
            app.display_chat(w, cx);
            assert_eq!(app.editor.cursor(), caret);
            app.editor.revision()
        })
        .unwrap();
    let draw = |cx: &mut AsyncApp| {
        gpui::AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| w.draw(cx).clear(cx))
            .unwrap()
    };
    draw(cx);
    let show = |cx: &mut AsyncApp| list_key(handle, cx, keys::hint("cmd-shift-m", "ctrl-shift-m"));
    show(cx);
    handle
        .update(cx, |app, w, cx| {
            assert!(app.picker.is_some(), "project path picker did not open");
            assert_eq!(app.field.text(), "mai:2");
            app.choose(w, cx);
        })
        .unwrap();
    settle(handle, cx).await;
    draw(cx);
    handle
        .update(cx, |app, w, cx| {
            assert!(app.picker.is_none() && app.editor.focused(w, cx));
            assert_eq!(app.editor.text(), "Explain 🪸 `main.rs:2` next");
            assert_eq!(
                app.editor.cursor(),
                "Explain 🪸 `main.rs:2`".encode_utf16().count()
            );
            assert_eq!(app.editor.text(), app.project().chat().note);
            assert!(!app.work().running() && !app.confirming && app.project().tabs.is_empty());
            undo(app);
            assert_eq!(app.editor.text(), draft);
            assert_eq!(app.editor.cursor(), caret, "undo lost the insertion point");
            assert!(
                !app.editor.complete_path(original, "Explain 🪸 ", "late.rs"),
                "undo revived an old path completion"
            );
            assert_eq!(app.editor.text(), draft);
            #[cfg(axio_appkit)]
            // SAFETY: the hidden window owns this text view on the main thread.
            unsafe {
                super::axio_trial_redo(app.editor.raw.as_ptr())
            };
            #[cfg(not(axio_appkit))]
            app.editor.raw.borrow_mut().history(true);
            assert_eq!(app.editor.text(), "Explain 🪸 `main.rs:2` next");
            undo(app);
            assert_eq!(app.editor.cursor(), caret);
            #[cfg(axio_appkit)]
            // SAFETY: select only the contents of this trial's prompt.
            unsafe {
                axio_trial_select_all(app.editor.raw.as_ptr())
            };
            #[cfg(not(axio_appkit))]
            {
                let stamp = app.editor.draft_stamp();
                let revision = app.editor.revision();
                assert_ne!(stamp, 0);
                app.editor.select_all();
                assert_eq!(app.editor.revision(), revision);
                assert_ne!(app.editor.draft_stamp(), 0);
                assert!(
                    !app.editor.insert(stamp, "late speech"),
                    "speech replaced a newer selection"
                );
                assert_eq!(app.editor.text(), draft);
            }
            assert_eq!(app.editor.selection(), Some(0..draft.len()));
        })
        .unwrap();
    draw(cx);
    let revision = handle
        .read_with(cx, |app, _| app.editor.revision())
        .unwrap();
    show(cx);
    list_key(handle, cx, keys::hint("cmd-enter", "ctrl-enter"));
    handle
        .read_with(cx, |app, _| {
            let picker = app.picker.as_ref().unwrap();
            assert!(picker.pending_open.is_none() && app.field.text().is_empty());
        })
        .unwrap();
    list_key(handle, cx, "escape");
    handle
        .update(cx, |app, w, cx| {
            assert!(app.picker.is_none() && app.editor.focused(w, cx));
            assert_eq!(app.editor.revision(), revision);
            assert_eq!(app.editor.selection(), Some(0..draft.len()));
        })
        .unwrap();

    draw(cx);
    click(handle, cx, INSERT.take().expect("missing Insert file path"));
    handle
        .update(cx, |app, w, cx| {
            assert!(app.picker.as_ref().unwrap().inserting_path());
            app.field.set(
                "domain.rs",
                (7, "File name or path, optional line and column"),
                9,
                "",
                cx,
            );
            app.update_picker(0, w, cx);
        })
        .unwrap();
    settle(handle, cx).await;
    draw(cx);
    let row = handle
        .read_with(cx, |app, _| {
            let picker = app.picker.as_ref().unwrap();
            assert_eq!(picker.entries[picker.matches[0]].label, "domain.rs");
            picker.scroll.bounds_for_item(0).unwrap()
        })
        .unwrap();
    click(handle, cx, row);
    draw(cx);
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.editor.text(), "`domain.rs`");
            assert!(app.picker.is_none() && app.editor.focused(w, cx));
            undo(app);
            assert_eq!(app.editor.text(), draft);
            assert_eq!(app.editor.selection(), Some(0..draft.len()));
        })
        .unwrap();

    // Simulate another edit between pressing Return and receiving the scan.
    draw(cx);
    show(cx);
    handle
        .update(cx, |app, w, cx| {
            app.field.set(
                "domain.rs",
                (7, "File name or path, optional line and column"),
                9,
                "",
                cx,
            );
            app.choose(w, cx);
            assert!(app.editor.append_context(" later"));
        })
        .unwrap();
    settle(handle, cx).await;
    handle
        .read_with(cx, |app, _| {
            assert!(app.picker.is_none());
            assert_eq!(app.editor.text(), format!("{draft} later"));
            assert!(!app.work().running() && !app.confirming && app.project().tabs.is_empty());
        })
        .unwrap();

    // A row selected from Commands must still refer to a real, visible file
    // when it is used. Never substitute a lower-ranked result.
    let root = handle
        .read_with(cx, |app, _| app.project().root.clone())
        .unwrap();
    let gone = root.join("vanishing.rs");
    let filtered = root.join("secrets.txt");
    std::fs::write(&gone, "").unwrap();
    std::fs::write(&filtered, "").unwrap();
    handle
        .update(cx, |app, w, cx| {
            app.act(crate::Command::Commands, w, cx);
            app.field.set(
                "insert file path",
                (7, "File name or path, optional line and column"),
                16,
                "",
                cx,
            );
            app.choose(w, cx);
            assert!(app.picker.as_ref().unwrap().inserting_path());
            app.field.set(
                "vanishing",
                (7, "File name or path, optional line and column"),
                9,
                "",
                cx,
            );
            app.update_picker(0, w, cx);
        })
        .unwrap();
    settle(handle, cx).await;
    draw(cx);
    handle
        .read_with(cx, |app, _| {
            let picker = app.picker.as_ref().unwrap();
            assert_eq!(picker.entries[picker.matches[0]].label, "vanishing.rs");
            assert!(!picker.entries.iter().any(|e| e.label == "secrets.txt"));
        })
        .unwrap();
    std::fs::remove_file(gone).unwrap();
    std::fs::remove_file(filtered).unwrap();
    list_key(handle, cx, "enter");
    handle
        .update(cx, |app, w, cx| {
            assert!(app.picker.is_none() && app.editor.focused(w, cx));
            assert_eq!(app.editor.text(), format!("{draft} later"));
            assert!(app.notice.text.contains("unavailable"));
            app.project_mut().chat_mut().note.clear();
            app.display_chat(w, cx);
        })
        .unwrap();
    super::step("File drop");
    file_drops(handle, cx).await;
    eprintln!(
        "Insert path passed. Keyboard, mouse, selection, Undo, cancellation and stale edits."
    );
}

async fn file_drops(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    use std::path::PathBuf;
    use std::time::{Duration, Instant};
    let root = handle
        .read_with(cx, |app, _| app.project().root.clone())
        .unwrap();
    let first = root.join("main.rs");
    let second = root.join("island/other.txt");
    let draft = "files 🪸";
    handle
        .update(cx, |app, w, cx| {
            let chat = app.project_mut().chat_mut();
            chat.note = draft.into();
            chat.cursor = draft.encode_utf16().count();
            app.display_chat(w, cx);
            app.focus_editor(w, cx);
        })
        .unwrap();
    list_key(handle, cx, keys::hint("cmd-a", "ctrl-a"));
    handle
        .update(cx, |app, _, _| {
            #[cfg(axio_appkit)]
            unsafe {
                axio_trial_select_all(app.editor.raw.as_ptr());
            }
            #[cfg(not(axio_appkit))]
            app.editor.select_all();
            assert_eq!(app.editor.selection(), Some(0..draft.len()));
        })
        .unwrap();
    #[cfg(not(axio_appkit))]
    {
        use gpui::{ExternalPaths, FileDropEvent as Event, PlatformInput};
        gpui::AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                assert!(w.last_input_was_keyboard());
                let position = gpui::point(gpui::px(2.), gpui::px(2.));
                let paths = ExternalPaths([first.clone()].into_iter().collect());
                w.dispatch_event(
                    PlatformInput::FileDrop(Event::Entered { position, paths }),
                    cx,
                );
                w.dispatch_event(PlatformInput::FileDrop(Event::Exited), cx);
                assert!(!cx.has_active_drag());
            })
            .unwrap();
        handle
            .read_with(cx, |app, _| {
                assert!(
                    app.file_offer.borrow().is_none(),
                    "cancelled drag kept its paths"
                );
                assert!(app.path_drop.is_none());
            })
            .unwrap();
    }
    let drop_pair = |cx: &mut AsyncApp, other: &PathBuf| {
        #[cfg(axio_appkit)]
        handle
            .update(cx, |app, _, _| {
                unsafe extern "C" {
                    fn axio_trial_drop(
                        view: *mut std::ffi::c_void,
                        a: *const std::ffi::c_char,
                        b: *const std::ffi::c_char,
                    ) -> bool;
                }
                let a = std::ffi::CString::new(first.to_str().unwrap()).unwrap();
                let b = std::ffi::CString::new(other.to_str().unwrap()).unwrap();
                // SAFETY: the hidden window owns the view and copies both paths synchronously.
                assert!(unsafe {
                    axio_trial_drop(app.editor.raw.as_ptr(), a.as_ptr(), b.as_ptr())
                });
            })
            .unwrap();
        #[cfg(not(axio_appkit))]
        gpui::AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| {
                use gpui::{ExternalPaths, FileDropEvent as Event, PlatformInput};
                w.draw(cx).clear(cx);
                let position = INSERT.get().expect("insert button").center()
                    - gpui::point(gpui::px(0.), gpui::px(28.));
                let paths = ExternalPaths([first.clone(), other.clone()].into_iter().collect());
                for event in [
                    Event::Entered { position, paths },
                    Event::Pending { position },
                    Event::Submit { position },
                    Event::Exited,
                ] {
                    w.dispatch_event(PlatformInput::FileDrop(event), cx);
                }
            })
            .unwrap();
    };
    #[cfg(not(axio_appkit))]
    handle
        .read_with(cx, |app, _| {
            // A previous drag left while the composer was hidden for review.
            app.file_offer.replace(Some(vec![second.clone()]));
        })
        .unwrap();
    drop_pair(cx, &second);
    let until = Instant::now() + Duration::from_secs(4);
    while handle
        .read_with(cx, |app, _| app.editor.text() == draft)
        .unwrap()
    {
        assert!(
            Instant::now() < until,
            "file drop did not reach the composer, notice {:?}",
            handle
                .read_with(cx, |app, _| app.notice.text.clone())
                .unwrap()
        );
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.editor.text(), "`main.rs` `island/other.txt`");
            assert_eq!(app.project().chat().note, app.editor.text());
            assert!(!app.confirming && !app.work().running() && app.project().tabs.is_empty());
            undo(app);
            assert_eq!(app.editor.text(), draft);
            assert_eq!(app.editor.selection(), Some(0..draft.len()));
        })
        .unwrap();
    drop_pair(cx, &root.parent().unwrap().join("outside.txt"));
    let until = Instant::now() + Duration::from_secs(4);
    while handle
        .read_with(cx, |app, _| !app.notice.text.contains("No paths"))
        .unwrap()
    {
        assert!(Instant::now() < until, "unavailable file not refused");
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.editor.text(), draft);
            assert_eq!(app.editor.selection(), Some(0..draft.len()));
            app.confirming = true;
            app.act(
                crate::Command::Prompt(crate::prompt::Command::DropPaths(vec![first.clone()])),
                w,
                cx,
            );
            assert!(app.path_drop.is_none());
            app.confirming = false;
            app.act(
                crate::Command::Prompt(crate::prompt::Command::DropPaths(vec![first.clone()])),
                w,
                cx,
            );
            assert!(app.path_drop.is_some());
            app.project_mut().chat_mut().note = "A newer draft".into();
            app.display_chat(w, cx);
        })
        .unwrap();
    let wait_for_drop = async |cx: &mut AsyncApp| {
        let until = Instant::now() + Duration::from_secs(4);
        while handle
            .read_with(cx, |app, _| app.path_drop.is_some())
            .unwrap()
        {
            assert!(Instant::now() < until, "late drop did not settle");
            cx.background_executor()
                .timer(Duration::from_millis(10))
                .await;
        }
    };
    wait_for_drop(cx).await;
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.editor.text(), "A newer draft");
            assert_eq!(app.project().chat().note, "A newer draft");
            app.project_mut().chat_mut().note.clear();
            app.display_chat(w, cx);
        })
        .unwrap();
    #[cfg(not(axio_appkit))]
    gpui::AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| {
            use gpui::{ExternalPaths, FileDropEvent as Event, PlatformInput};
            w.draw(cx).clear(cx);
            let position =
                INSERT.get().unwrap().center() - gpui::point(gpui::px(0.), gpui::px(28.));
            let paths = ExternalPaths([first.clone()].into_iter().collect());
            // A late offer after release must never turn the next click into a drop.
            w.dispatch_event(PlatformInput::FileDrop(Event::Submit { position }), cx);
            w.dispatch_event(
                PlatformInput::FileDrop(Event::Entered { position, paths }),
                cx,
            );
            w.dispatch_event(
                PlatformInput::MouseDown(gpui::MouseDownEvent {
                    position,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
            assert!(!cx.has_active_drag());
            w.dispatch_event(
                PlatformInput::MouseUp(gpui::MouseUpEvent {
                    position,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
        })
        .unwrap();
    handle
        .read_with(cx, |app, _| {
            assert!(app.path_drop.is_none() && app.file_offer.borrow().is_none());
            assert!(app.editor.text().is_empty());
        })
        .unwrap();
    #[cfg(not(axio_appkit))]
    {
        use crate::{Command, files};
        let sidebar = handle
            .update(cx, |app, w, cx| {
                let sidebar = (app.layout.sidebar, app.layout.sidebar_width);
                // A window of 1,024 pixels has no room for the sidebar, the
                // prompt and an open file, so the file would hide the prompt.
                app.layout.sidebar = false;
                app.act(
                    Command::Files(files::Command::Open("domain.rs".into())),
                    w,
                    cx,
                );
                assert!(!app.compact(w) && app.project().editing());
                app.drop_paths(vec![first], w, cx);
                assert!(app.path_drop.is_some());
                (app.layout.sidebar, app.layout.sidebar_width) = (true, gpui::px(420.));
                assert!(app.compact(w) && app.project().editing());
                app.document.raw.borrow_mut().insert("pending");
                assert_ne!(app.project().current().unwrap().text, app.document.text());
                sidebar
            })
            .unwrap();
        wait_for_drop(cx).await;
        handle
            .update(cx, |app, w, cx| {
                assert!(app.project().editing() && app.editor.text().is_empty());
                assert!(app.document.text().contains("pending"));
                app.document.raw.borrow_mut().history(false);
                (app.layout.sidebar, app.layout.sidebar_width) = sidebar;
                app.act(Command::Files(files::Command::Close), w, cx);
            })
            .unwrap();
    }
    eprintln!("File drop passed. Selection, ordered names, Undo, refused group and stale draft.");
}
