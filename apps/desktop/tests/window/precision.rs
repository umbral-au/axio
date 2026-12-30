//! Search real editor buffers. Verify the filters also govern the edit.
use super::{AsyncApp, Axio, Command, WindowHandle, list_key};
use crate::{files, find, search};
use gpui::{Bounds, Focusable, Pixels, px};

thread_local! {
    static FILTERS: std::cell::Cell<Option<[Bounds<Pixels>;2]>>=const {std::cell::Cell::new(None)};
}
pub fn measure_find(items: Vec<Bounds<Pixels>>, field: usize, w: &mut gpui::Window) {
    assert!(
        items.last().unwrap().right() <= w.viewport_size().width,
        "Find controls overflow"
    );
    assert!(
        items[field].size.width >= px(80.),
        "Find field collapsed to {:?}",
        items[field].size.width
    );
    FILTERS.set(Some([items[field + 1], items[field + 2]]));
}

fn click_filter(handle: WindowHandle<Axio>, cx: &mut AsyncApp, which: usize) {
    gpui::AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
    super::output::click(handle, cx, FILTERS.take().expect("missing filters")[which]);
}

const SOURCE: &str = "port PORT report port_name port9 éport e\u{301}port port猫 obj.port port()\n";
const EDIT: &str = "dock PORT report port_name port9 éport e\u{301}port port猫 obj.dock dock()\n";

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let draw = |cx: &mut AsyncApp| {
        gpui::AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| w.draw(cx).clear(cx))
            .unwrap()
    };
    let path = handle
        .update(cx, |app, w, cx| {
            let path = app.project().root.join("ports.rs");
            std::fs::write(&path, SOURCE).unwrap();
            app.act(
                Command::Files(files::Command::Open("ports.rs".into())),
                w,
                cx,
            );
            app.act(Command::Find(find::Command::Show), w, cx);
            app.find.field.set("port", (6, "Find"), 4, "", cx);
            app.update_find(0);
            assert_eq!(app.find.count, "1 of 10");
            path
        })
        .unwrap();
    // Check the largest count that can appear for a one-byte match.
    handle
        .update(cx, |app, _, cx| {
            app.find.count = "1048576 of 1048576".into();
            cx.notify();
        })
        .unwrap();
    draw(cx);
    let case = crate::keys::hint("cmd-shift-c", "ctrl-shift-c");
    let word = crate::keys::hint("cmd-shift-b", "ctrl-shift-b");
    list_key(handle, cx, case);
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.find.count, "1 of 9", "Match case did not exclude PORT");
            assert!(app.find.field.focused(w, cx));
            app.act(Command::Find(find::Command::ShowReplace), w, cx);
            let field = app.find.replacement.as_ref().unwrap();
            field.set("dock", (11, "Replace with"), 4, "", cx);
            w.focus(&field.view.focus_handle(cx), cx);
        })
        .unwrap();
    draw(cx);
    list_key(handle, cx, word);
    click_filter(handle, cx, 0);
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.find.count, "1 of 4");
            let field = app.find.replacement.as_ref().unwrap();
            assert!(field.focused(w, cx), "filter stole replacement focus");
            assert_eq!(field.text(), "dock");
        })
        .unwrap();
    click_filter(handle, cx, 0);
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(
                app.find.count, "1 of 3",
                "Word boundaries missed a code identifier"
            );
            app.act(Command::Find(find::Command::Previous), w, cx);
            assert_eq!(app.find.count, "3 of 3");
            let i = SOURCE.rfind("port").unwrap();
            assert_eq!(app.document.selection(), Some(i..i + 4));
            app.act(Command::Find(find::Command::ReplaceAll), w, cx);
            assert_eq!(app.document.text(), EDIT);
            assert_eq!(app.find.count, "No matches");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), SOURCE);
            app.act(Command::Files(files::Command::Review), w, cx);
            assert!(app.project().review);
            app.act(Command::Find(find::Command::Show), w, cx);
            app.update_find(0);
            assert_eq!(app.find.count, "1 of 3");
            let review = app.document.text();
            app.act(Command::Find(find::Command::ReplaceAll), w, cx);
            assert_eq!(app.document.text(), review);
            app.act(Command::Files(files::Command::Review), w, cx);
            assert_eq!(app.document.text(), EDIT);
            #[cfg(axio_appkit)]
            // SAFETY: only this trial's editor on the main thread.
            unsafe {
                super::axio_trial_undo(app.document.raw.as_ptr())
            };
            #[cfg(not(axio_appkit))]
            app.document.raw.borrow_mut().history(false);
            assert_eq!(app.document.text(), SOURCE);
            assert_eq!(
                app.document.selection(),
                Some(i..i + 4),
                "undo lost chosen occurrence"
            );
            app.capture();
            assert_eq!(std::fs::read_to_string(&path).unwrap(), SOURCE);
        })
        .unwrap();
    super::step("Filtered project search");
    project_search(handle, cx).await;
    eprintln!(
        "Precise Find passed. Case and word filters governed navigation, review, replace and undo."
    );
}

async fn project_search(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let case = crate::keys::hint("cmd-shift-c", "ctrl-shift-c");
    const SAMPLE: &str = "prelitmus\nLITMUS\nlitmus_tag 🌊 litmus\nlitmus next\n";
    handle
        .update(cx, |app, w, cx| {
            std::fs::write(app.project().root.join("test-query.rs"), SAMPLE).unwrap();
            app.act(Command::ProjectSearch(search::Command::Open), w, cx);
            app.field
                .set("litmus", (12, "Find text in project"), 6, "", cx);
            app.update_picker(0, w, cx);
        })
        .unwrap();
    super::settle(handle, cx).await;
    gpui::AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
    let stale = handle
        .read_with(cx, |app, _| {
            let p = app.picker.as_ref().unwrap();
            assert_eq!(p.total, 4);
            p.entries[0].command.clone()
        })
        .unwrap();
    list_key(handle, cx, case);
    super::settle(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(
                app.picker.as_ref().unwrap().total,
                3,
                "Project search ignored Match case"
            );
            app.select_entry(stale, w, cx);
            assert!(app.picker.is_some());
        })
        .unwrap();
    click_filter(handle, cx, 1);
    // Change the filter before the requested scan can finish, even on slow hosts.
    handle
        .update(cx, |app, w, cx| {
            app.choose(w, cx);
            assert!(app.picker.as_ref().unwrap().pending_open.is_some());
            app.act(Command::Find(find::Command::MatchCase), w, cx);
            assert!(app.picker.as_ref().unwrap().pending_open.is_none());
        })
        .unwrap();
    super::settle(handle, cx).await;
    handle
        .read_with(cx, |app, _| {
            let p = app.picker.as_ref().expect("old Return opened a new result");
            assert_eq!(p.total, 3);
        })
        .unwrap();
    list_key(handle, cx, case);
    super::settle(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.picker.as_ref().unwrap().total, 2);
            app.choose(w, cx);
            assert_eq!(app.project().active.as_deref(), Some("test-query.rs"));
            assert_eq!(app.document.line(), 3);
            let selected = app.document.selection().unwrap();
            assert_eq!(selected.start, SAMPLE.find("🌊 ").unwrap() + "🌊 ".len());
            assert_eq!(app.find.count, "1 of 2");
            app.act(Command::Find(find::Command::MatchCase), w, cx);
            assert_eq!(app.find.count, "2 of 3");
            app.act(Command::ProjectSearch(search::Command::Next), w, cx);
            assert_eq!(app.document.line(), 4);
            assert_eq!(app.find.count, "2 of 2");
            app.act(Command::ProjectSearch(search::Command::Open), w, cx);
        })
        .unwrap();
    super::settle(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            let p = app.picker.as_ref().unwrap();
            assert_eq!((p.total, p.selected), (2, 1));
            app.act(Command::CancelField, w, cx);
        })
        .unwrap();
    eprintln!(
        "Filtered project search passed. Stale choices cancelled and exact locations restored."
    );
}
