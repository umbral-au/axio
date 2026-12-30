//! Exercise the editor's live text and a choice from an older list.
use super::{AsyncApp, Axio, Command, WindowHandle, lines::history, list_key};
use crate::{files, keys::hint, project::Selection};
use gpui::{AnyWindowHandle, MouseDownEvent, MouseUpEvent, PlatformInput};

pub fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    const DISK: &str = "fn original() {}";
    const LIVE: &str = "// 🌊 reef\r\nfn café() {}\r\nmod bay {\r\n  fn ferry_wait() {}\r\n}\r\nfn ferry_wait() {}";
    let before = LIVE.find("reef").unwrap();
    let first = LIVE.find("ferry_wait").unwrap();
    let last = LIVE.rfind("ferry_wait").unwrap();
    let key = |cx: &mut AsyncApp, name| list_key(handle, cx, name);
    let go = hint("cmd-r", "ctrl-r");
    let window = AnyWindowHandle::from(handle);
    let draw = |cx: &mut AsyncApp| window.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
    let path = handle
        .update(cx, |app, w, cx| {
            let path = app.project().root.join("outline.rs");
            std::fs::write(&path, DISK).unwrap();
            app.act(
                Command::Files(files::Command::Open("outline.rs".into())),
                w,
                cx,
            );
            assert!(app.document.recover(app.document.revision(), LIVE));
            let at = Selection::surviving(LIVE, LIVE, before..before + 4, false).unwrap();
            assert!(app.document.restore_location(at));
            path
        })
        .unwrap();
    draw(cx);
    key(cx, go);
    let filter = |cx: &mut AsyncApp, text: &str, count| {
        handle
            .update(cx, |app, w, cx| {
                assert!(app.picker.is_some(), "symbol shortcut did not open a list");
                app.field.set(
                    text,
                    (23, "Search symbols in this file"),
                    text.encode_utf16().count(),
                    "",
                    cx,
                );
                app.update_picker(0, w, cx);
                let p = app.picker.as_ref().unwrap();
                assert!(p.loading.is_none());
                assert_eq!(p.total, count, "wrong matches for {text}");
            })
            .unwrap();
        draw(cx);
    };
    let check = |cx: &mut AsyncApp, start, len| {
        handle
            .update(cx, |app, w, cx| {
                assert!(app.picker.is_none() && app.document.focused(w, cx));
                assert_eq!(app.document.text(), LIVE);
                assert_eq!(app.document.selection(), Some(start..start + len));
            })
            .unwrap();
    };
    filter(cx, "original", 0);
    key(cx, "enter");
    key(cx, "escape");
    check(cx, before, 4);
    key(cx, go);
    filter(cx, "fw", 2);
    key(cx, "down");
    key(cx, "enter");
    check(cx, last, 10);
    key(cx, hint("cmd-[", "alt-left"));
    check(cx, before, 4);
    key(cx, hint("cmd-]", "alt-right"));
    check(cx, last, 10);
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Commands, w, cx);
            app.field
                .set("go to symbol", (8, "Search commands"), 12, "", cx);
            app.choose(w, cx);
        })
        .unwrap();
    filter(cx, "CAFÉ", 1);
    let old = handle
        .read_with(cx, |app, _| {
            let p = app.picker.as_ref().unwrap();
            p.entries[p.matches[0]].command.clone()
        })
        .unwrap();
    filter(cx, "ferry", 2);
    handle
        .update(cx, |app, w, cx| {
            app.select_entry(old, w, cx);
            assert!(app.picker.is_some(), "old query jumped");
        })
        .unwrap();
    draw(cx);
    let position = handle
        .read_with(cx, |app, _| {
            app.picker
                .as_ref()
                .unwrap()
                .scroll
                .bounds_for_item(0)
                .unwrap()
                .center()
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
        })
        .unwrap();
    draw(cx);
    check(cx, first, 10);
    key(cx, go);
    filter(cx, "fw:6", 1);
    key(cx, "enter");
    check(cx, last, 10);
    key(cx, go);
    filter(cx, "café", 1);
    key(cx, "enter");
    check(cx, LIVE.find("café").unwrap(), "café".len());
    key(cx, go);
    filter(cx, "fw", 2);
    handle
        .update(cx, |app, w, cx| {
            history(app, false);
            assert_eq!(app.document.text(), DISK);
            app.choose(w, cx);
            assert!(app.picker.is_none() && app.document.focused(w, cx));
            assert_eq!(app.document.text(), DISK);
            history(app, true);
            assert_eq!(app.document.text(), LIVE);
            history(app, false);
            app.capture();
            assert!(!app.project().current().unwrap().dirty());
        })
        .unwrap();
    assert_eq!(std::fs::read_to_string(path).unwrap(), DISK);
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Files(files::Command::GoToSymbol), w, cx);
            let old = app.picker.as_ref().unwrap().entries[0].command.clone();
            std::fs::write(app.project().root.join("outline.txt"), DISK).unwrap();
            app.act(
                Command::Files(files::Command::Open("outline.txt".into())),
                w,
                cx,
            );
            assert_eq!(app.project().active.as_deref(), Some("outline.txt"));
            app.act(Command::Commands, w, cx);
            let commands = app.picker.as_ref().unwrap();
            assert!(
                !commands
                    .entries
                    .iter()
                    .any(|e| matches!(e.command, Command::Files(files::Command::GoToSymbol))),
                "unsupported file offered a symbol list"
            );
            app.act(Command::CancelField, w, cx);
            app.act(
                Command::Files(files::Command::Open("outline.rs".into())),
                w,
                cx,
            );
            app.act(Command::Files(files::Command::GoToSymbol), w, cx);
            app.select_entry(old, w, cx);
            assert!(
                app.picker.is_some(),
                "a previous tab visit reopened a location"
            );
            app.act(Command::CancelField, w, cx);
        })
        .unwrap();
    eprintln!(
        "Symbol navigation passed. Checked unsaved text, Unicode, duplicate names, mouse, Back, stale results and Undo."
    );
}
