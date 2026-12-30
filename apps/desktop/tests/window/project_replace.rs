// Project search must leave disk alone even when it opens several tabs.
use super::{AsyncApp, Axio, Command, WindowHandle, lines::history, list_key, settle};
use crate::files;
use crate::keys::hint;
use crate::search;
use gpui::{Bounds, Pixels};

thread_local! {
    static BUTTON:std::cell::Cell<Option<Bounds<Pixels>>>=const{std::cell::Cell::new(None)};
}
pub fn controls(items: Vec<Bounds<Pixels>>, w: &mut gpui::Window, _: &mut gpui::App) {
    let button = *items.last().unwrap();
    assert!(
        button.right() <= w.viewport_size().width && button.bottom() <= w.viewport_size().height,
        "replacement buttons overflow {button:?}"
    );
    BUTTON.set(Some(button));
}

const ONE: &str = "batch-one.txt";
const TWO: &str = "batch-two.txt";
const THREE: &str = "batch-three.txt";
const TEXT: &str = "🌊 atoll atoll\r\n";
const CHANGED: &str = "🌊 港 港\r\n";

fn draw(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    gpui::AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
}

async fn preview(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::ProjectSearch(search::Command::Open), w, cx);
            app.field
                .set("atoll", (12, "Find text in project"), 5, "", cx);
            app.update_picker(0, w, cx);
        })
        .unwrap();
    settle(handle, cx).await;
    draw(handle, cx);
    list_key(handle, cx, hint("cmd-alt-f", "ctrl-alt-f"));
    settle(handle, cx).await;
    draw(handle, cx);
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.field.text(), "", "Replace must start in a fresh field");
            assert!(app.field.focused(w, cx));
            app.field.set("港", (11, "Replace with"), 1, "", cx);
            app.update_picker(0, w, cx);
            let panel = app.picker.as_ref().unwrap().preview.as_ref().unwrap();
            assert_eq!(panel.summary(), "3 of 3 files");
            assert_eq!(panel.rows[0].after, "🌊 港 港");
        })
        .unwrap();
    draw(handle, cx);
}

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let root = handle
        .update(cx, |app, w, cx| {
            for name in [ONE, TWO, THREE] {
                std::fs::write(app.project().root.join(name), TEXT).unwrap();
            }
            app.act(Command::Files(files::Command::Open(ONE.into())), w, cx);
            app.project().root.clone()
        })
        .unwrap();
    draw(handle, cx);
    list_key(handle, cx, hint("cmd-d", "ctrl-d"));
    let review = hint("cmd-enter", "ctrl-enter");
    preview(handle, cx).await;
    list_key(handle, cx, review);
    let stale = handle
        .read_with(cx, |app, _| {
            let panel = app.picker.as_ref().unwrap().preview.as_ref().unwrap();
            assert!(panel.confirming());
            panel.apply().unwrap()
        })
        .unwrap();
    // A newer field value must invalidate both the click and the confirmation.
    handle
        .update(cx, |app, w, cx| {
            app.field.set("different", (11, "Replace with"), 9, "", cx);
            app.act(stale.clone(), w, cx);
            app.update_picker(0, w, cx);
            assert!(
                !app.picker
                    .as_ref()
                    .unwrap()
                    .preview
                    .as_ref()
                    .unwrap()
                    .confirming()
            );
        })
        .unwrap();
    list_key(handle, cx, "escape");
    preview(handle, cx).await;
    list_key(handle, cx, review);
    std::fs::write(root.join(TWO), "other process").unwrap();
    list_key(handle, cx, "enter");
    handle
        .read_with(cx, |app, _| {
            assert!(app.picker.is_none());
            assert_eq!(app.document.text(), TEXT.repeat(2));
            assert!(!app.project().buffers.contains_key(THREE));
        })
        .unwrap();
    std::fs::write(root.join(TWO), TEXT).unwrap();
    preview(handle, cx).await;
    list_key(handle, cx, "up");
    list_key(handle, cx, "enter");
    let excluded = handle
        .read_with(cx, |app, _| {
            let panel = app.picker.as_ref().unwrap().preview.as_ref().unwrap();
            assert_eq!(panel.summary(), "2 of 3 files");
            let last = panel.rows.last().unwrap();
            assert!(!last.included);
            last.path.split(':').next().unwrap().to_owned()
        })
        .unwrap();
    let other = if excluded == TWO { THREE } else { TWO };
    let button = BUTTON.take().expect("review button missing");
    super::output::click(handle, cx, button);
    draw(handle, cx);
    super::output::click_count(handle, cx, button, 2);
    handle
        .read_with(cx, |app, _| {
            assert_eq!(
                app.document.text(),
                TEXT.repeat(2),
                "double click applied without confirmation"
            );
        })
        .unwrap();
    list_key(handle, cx, "escape");
    handle
        .read_with(cx, |app, _| {
            let panel = app
                .picker
                .as_ref()
                .expect("lost preview")
                .preview
                .as_ref()
                .unwrap();
            assert_eq!(panel.summary(), "2 of 3 files");
            assert_eq!(app.field.text(), "港");
        })
        .unwrap();
    list_key(handle, cx, review);
    handle
        .update(cx, |app, w, cx| {
            app.act(stale, w, cx);
            assert!(
                app.picker
                    .as_ref()
                    .unwrap()
                    .preview
                    .as_ref()
                    .unwrap()
                    .confirming()
            );
        })
        .unwrap();
    list_key(handle, cx, review);
    list_key(handle, cx, "enter");
    handle
        .update(cx, |app, w, cx| {
            assert!(app.picker.is_none());
            assert_eq!(app.document.text(), CHANGED.repeat(2));
            assert!(!app.project().buffers.contains_key(&excluded));
            assert_eq!(app.project().buffers[other].text, CHANGED);
            assert!(app.project().tabs.iter().any(|s| s == other));
            app.act(Command::Files(files::Command::Open(other.into())), w, cx);
            history(app, false);
            assert_eq!(app.document.text(), TEXT);
            history(app, true);
            assert_eq!(app.document.text(), CHANGED);
            app.act(Command::Files(files::Command::Open(ONE.into())), w, cx);
            history(app, false);
            assert_eq!(app.document.text(), TEXT.repeat(2));
            history(app, false);
            assert_eq!(app.document.text(), TEXT, "lost earlier edit before batch");
            history(app, true);
            history(app, true);
            assert_eq!(app.document.text(), CHANGED.repeat(2));
            app.act(Command::Commands, w, cx);
            app.field.set(
                "undo project replacement",
                (8, "Search commands"),
                0,
                "",
                cx,
            );
            app.choose(w, cx);
            assert_eq!(app.document.text(), TEXT.repeat(2));
            assert_eq!(app.project().buffers[other].text, TEXT);
            assert!(app.project().search.undo_replace.is_none());
            // Undo the inverse edit, the project edit and finally the
            // original duplication so the hidden window can close cleanly.
            for expected in [CHANGED.repeat(2), TEXT.repeat(2), TEXT.to_owned()] {
                history(app, false);
                assert_eq!(app.document.text(), expected);
            }
            app.capture();
            assert!(!app.project().current().unwrap().dirty());
            for name in [ONE, TWO, THREE] {
                assert_eq!(std::fs::read_to_string(root.join(name)).unwrap(), TEXT);
            }
        })
        .unwrap();
    background_tab(handle, cx).await;
    eprintln!(
        "Project replacement passed. Checked stale previews, file selection, per-file and batch undo without saving."
    );
}

async fn background_tab(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    const NAME: &str = "background.txt";
    const SOURCE: &str = "\u{feff}marker\nmarker";
    handle
        .update(cx, |app, w, cx| {
            let path = app.project().root.join(NAME);
            std::fs::write(&path, "old text").unwrap();
            app.act(Command::Files(files::Command::Open(NAME.into())), w, cx);
            app.act(Command::Files(files::Command::Open(ONE.into())), w, cx);
            std::fs::write(path, SOURCE).unwrap();
            app.act(Command::ProjectSearch(search::Command::Open), w, cx);
            app.field
                .set("atoll", (12, "Find text in project"), 5, "", cx);
            app.update_picker(0, w, cx);
            app.request_replace(w, cx);
            assert!(
                app.picker.as_ref().unwrap().pending_open.is_some(),
                "Replace was lost while the search was running"
            );
            app.field
                .set("marker", (12, "Find text in project"), 6, "", cx);
            app.update_picker(0, w, cx);
            assert!(app.picker.as_ref().unwrap().pending_open.is_none());
        })
        .unwrap();
    draw(handle, cx);
    list_key(handle, cx, hint("cmd-alt-f", "ctrl-alt-f"));
    settle(handle, cx).await;
    draw(handle, cx);
    list_key(handle, cx, hint("cmd-enter", "ctrl-enter"));
    handle
        .read_with(cx, |app, _| {
            let panel = app.picker.as_ref().unwrap().preview.as_ref().unwrap();
            assert_eq!(app.field.text(), "");
            assert_eq!(panel.summary(), "Apply 2 edits in 1 file?");
            assert_eq!(app.project().buffers[NAME].text, "old text");
        })
        .unwrap();
    super::output::click(handle, cx, BUTTON.take().unwrap());
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.document.text(), "\u{feff}\n");
            assert_eq!(app.project().buffers[NAME].original, SOURCE);
            assert_eq!(
                std::fs::read_to_string(app.project().root.join(NAME)).unwrap(),
                SOURCE
            );
            assert!(app.project().search.undo_replace.is_some());
            history(app, false);
            app.capture();
            assert_eq!(app.document.text(), SOURCE);
            assert!(!app.project().current().unwrap().dirty());
            app.act(Command::Files(files::Command::Close), w, cx);
            assert!(app.project().search.undo_replace.is_none());
        })
        .unwrap();
}
