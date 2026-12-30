//! Exercise the same file shortcuts in AppKit and the portable editor.
use super::{AsyncApp, Axio, Command, WindowHandle, list_key};
use crate::find;
use crate::{files, keys::hint, project::Selection};

pub(super) fn history(app: &Axio, redo: bool) {
    #[cfg(axio_appkit)]
    // SAFETY: this trial owns the document and its main-thread undo manager.
    unsafe {
        if redo {
            super::axio_trial_redo(app.document.raw.as_ptr())
        } else {
            super::axio_trial_undo(app.document.raw.as_ptr())
        }
    }
    #[cfg(not(axio_appkit))]
    app.document.raw.borrow_mut().history(redo);
}

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    const SOURCE: &str = "start\r\n  🌊 tide\r\n    reef\r\nend";
    const UP: &str = "  🌊 tide\r\n    reef\r\nstart\r\nend";
    const COMMENTED: &str = "start\r\n  // 🌊 tide\r\n  //   reef\r\nend";
    const DOUBLE: &str = "start\r\n  🌊 tide\r\n    reef\r\n  🌊 tide\r\n    reef\r\nend";
    let span = |s: &str| s.rfind('🌊').unwrap()..s.rfind("reef\r\n").unwrap() + 6;
    let path = handle
        .update(cx, |app, w, cx| {
            let editor = crate::editor::Editor::new(w, cx);
            let text = "a\r\ne\u{301}🌊x";
            editor.set(text, (1, "File editor"), 0, "", cx);
            let wave = Selection::from_bytes(text, 6..10, false).unwrap();
            assert!(editor.restore_location(wave));
            assert_eq!(editor.location(), Some(wave));
            assert_eq!(editor.selection(), Some(6..10), "selection must use bytes");
            assert!(editor.jump_to(2, 3));
            assert_eq!(editor.cursor(), 7, "cursor must use UTF-16");
            assert_eq!(
                (editor.line(), editor.column()),
                (2, 3),
                "column must count graphemes"
            );

            let path = app.project().root.join("lines.rs");
            std::fs::write(&path, SOURCE).unwrap();
            app.act(
                Command::Files(files::Command::Open("lines.rs".into())),
                w,
                cx,
            );
            let at = Selection::surviving(SOURCE, SOURCE, span(SOURCE), false).unwrap();
            assert!(app.document.restore_location(at));
            path
        })
        .unwrap();
    gpui::AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
    let check = |app: &Axio, s: &str| {
        assert_eq!(
            app.document.text(),
            s,
            "line command changed the wrong rows"
        );
        assert_eq!(
            app.document.selection(),
            Some(span(s)),
            "lost the selected block"
        );
    };
    let comment = hint("cmd-/", "ctrl-/");
    let mut before = SOURCE;
    for (key, after) in [
        (hint("cmd-ctrl-up", "alt-up"), UP),
        (hint("cmd-ctrl-down", "alt-down"), SOURCE),
        (comment, COMMENTED),
        (comment, SOURCE),
        (hint("cmd-d", "ctrl-d"), DOUBLE),
    ] {
        list_key(handle, cx, key);
        handle
            .update(cx, |app, w, cx| {
                assert!(app.document.focused(w, cx));
                check(app, after);
                history(app, false);
                check(app, before);
                history(app, true);
                check(app, after);
                app.capture();
                assert_eq!(app.project().current().unwrap().text, after);
            })
            .unwrap();
        before = after;
    }
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Files(files::Command::Review), w, cx);
            assert!(app.project().review);
        })
        .unwrap();
    list_key(handle, cx, comment);
    handle
        .update(cx, |app, w, cx| {
            assert!(app.project().review);
            app.act(Command::Files(files::Command::Review), w, cx);
            check(app, DOUBLE);
            history(app, false);
            check(app, SOURCE);
            app.capture();
            let duplicate = |app: &mut Axio, w: &mut gpui::Window, cx: &mut gpui::Context<Axio>| {
                app.act(Command::Commands, w, cx);
                app.field
                    .set("duplicate lines", (8, "Search commands"), 15, "", cx);
                app.update_picker(0, w, cx);
                assert_eq!(app.picker.as_ref().unwrap().total, 1);
            };
            duplicate(app, w, cx);
            let old = app.document.location().unwrap();
            assert!(app.document.jump(1));
            app.choose(w, cx);
            assert_eq!(
                app.document.text(),
                SOURCE,
                "stale choice edited another line"
            );
            app.act(Command::CancelField, w, cx);
            assert!(app.document.restore_location(old));
            duplicate(app, w, cx);
            app.choose(w, cx);
            check(app, DOUBLE);
            assert!(app.picker.is_none() && app.document.focused(w, cx));
            history(app, false);
            app.act(Command::Find(find::Command::Show), w, cx);
            app.find.field.set("tide", (6, "Find"), 4, "", cx);
            app.update_find(0);
            assert_eq!(app.find.count, "1 of 1");
            app.focus_surface(w, cx);
        })
        .unwrap();
    gpui::AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
    list_key(handle, cx, hint("cmd-d", "ctrl-d"));
    cx.background_executor()
        .timer(std::time::Duration::from_millis(40))
        .await;
    handle
        .update(cx, |app, w, cx| {
            assert!(app.document.focused(w, cx));
            assert!(app.find.surface.is_some());
            assert_eq!(app.find.count, "2 of 2");
            let chosen = app.document.selection().unwrap();
            assert_eq!(&app.document.text()[chosen], "tide");
            history(app, false);
            app.act(Command::Find(find::Command::Close), w, cx);
            app.capture();
            assert_eq!(app.document.text(), SOURCE);
            assert_eq!(std::fs::read_to_string(path).unwrap(), SOURCE);
        })
        .unwrap();
    eprintln!(
        "Line commands passed. Moved, commented and duplicated selected rows with Undo and Redo."
    );
}
