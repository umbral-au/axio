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
}
#[cfg(any(not(feature = "voice-demo"), feature = "voice-local"))]
pub fn prompt_controls(items: Vec<Bounds<Pixels>>, _: &mut gpui::Window, _: &mut gpui::App) {
    INSERT.set(items.first().copied());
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
    handle
        .update(cx, |app, w, cx| {
            app.project_mut().chat_mut().note = draft.into();
            app.project_mut().chat_mut().cursor = caret;
            app.display_chat(w, cx);
            assert_eq!(app.editor.cursor(), caret);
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
            app.editor.select_all();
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
            app.field.set("domain.rs", 7, 9, "", cx);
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
            app.field.set("domain.rs", 7, 9, "", cx);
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
            app.field.set("insert file path", 7, 16, "", cx);
            app.choose(w, cx);
            assert!(app.picker.as_ref().unwrap().inserting_path());
            app.field.set("vanishing", 7, 9, "", cx);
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
    eprintln!(
        "Insert path passed. Keyboard, mouse, selection, Undo, cancellation and stale edits."
    );
}
