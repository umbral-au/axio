//! Recover an unsent prompt into a different open chat without sending.
use super::{AsyncApp, Axio, Command, WindowHandle, list_key};
use crate::{chats, prompt};

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let initial = "draft\nkeep this unsent";
    let draft = "🌊 draft\nkeep this unsent";
    let (source, target) = handle
        .update(cx, |app, w, cx| {
            app.act(Command::Chats(chats::Command::New), w, cx);
            app.project_mut().chat_mut().custom_title = "Lagoon notes".into();
            let target = app.project().selected;
            app.act(Command::Chats(chats::Command::New), w, cx);
            let chat = app.project_mut().chat_mut();
            chat.title = "Recovered · draft".into();
            chat.custom_title = "Original chat".into();
            chat.note = initial.into();
            chat.cursor = 0;
            app.display_chat(w, cx);
            assert!(app.editor.complete_path(app.editor.revision(), "", "🌊 "));
            assert_eq!(app.editor.text(), draft);
            (app.project().selected, target)
        })
        .unwrap();
    let draw = |cx: &mut AsyncApp| {
        gpui::AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| w.draw(cx).clear(cx))
            .unwrap()
    };
    let open = |cx: &mut AsyncApp| {
        handle
            .update(cx, |app, w, cx| {
                app.act(Command::Commands, w, cx);
                app.field
                    .set("move draft", (8, "Search commands"), 10, "", cx);
                app.update_picker(0, w, cx);
                assert_eq!(
                    app.picker.as_ref().unwrap().total,
                    1,
                    "Move draft missing from Commands"
                );
                app.choose(w, cx);
                app.choose(w, cx);
                assert!(
                    app.picker
                        .as_ref()
                        .is_some_and(|p| p.shown::<chats::move_draft::MoveDraft>().is_some())
                );
                assert_eq!(
                    app.project().selected,
                    source,
                    "held Return moved the draft"
                );
                app.field
                    .set("lagoon notes", (4, "Search chats"), 12, "", cx);
                app.update_picker(0, w, cx);
                let p = app.picker.as_ref().unwrap();
                assert_eq!(p.matches.len(), 1);
                assert_eq!(p.entries[p.matches[0]].label, "Lagoon notes");
            })
            .unwrap();
        draw(cx);
    };
    draw(cx);
    open(cx);
    let stale = handle
        .read_with(cx, |app, _| {
            let p = app.picker.as_ref().unwrap();
            p.entries[p.matches[0]].command.clone()
        })
        .unwrap();
    list_key(handle, cx, "escape");
    handle
        .update(cx, |app, w, cx| {
            assert!(app.picker.is_none() && app.editor.focused(w, cx));
            assert_eq!(app.project().selected, source);
            assert_eq!(app.editor.text(), draft);
            assert_eq!(app.editor.cursor(), 3);
        })
        .unwrap();
    open(cx);
    handle
        .update(cx, |app, w, cx| {
            app.select_entry(stale, w, cx);
            assert_eq!(app.project().selected, source);
            assert!(app.picker.is_some());
            app.project_mut().work.chats[target].note = " ".into();
            app.choose(w, cx);
            assert!(app.picker.is_none());
            assert_eq!(app.project().work.chats[target].note, " ");
            assert_eq!(app.editor.text(), draft);
            app.project_mut().work.chats[target].note.clear();
        })
        .unwrap();
    open(cx);
    handle
        .update(cx, |app, w, cx| {
            assert!(app.editor.complete_path(app.editor.revision(), "🌊 ", "!"));
            app.choose(w, cx);
            assert_eq!(app.project().selected, source);
            assert!(app.picker.is_none());
            assert_eq!(app.project().chat().note, format!("🌊 !{initial}"));
            undo(app);
            assert_eq!(app.editor.text(), draft);
            assert_eq!(app.editor.cursor(), 3);
        })
        .unwrap();
    open(cx);
    list_key(handle, cx, crate::keys::hint("cmd-enter", "ctrl-enter"));
    assert!(
        handle
            .read_with(cx, |app, _| app.picker.is_some() && !app.confirming)
            .unwrap()
    );
    // A separate tap, outside the interval of an X11 repeat of Ctrl-Return.
    cx.background_executor()
        .timer(std::time::Duration::from_millis(120))
        .await;
    list_key(handle, cx, "enter");
    draw(cx);
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.project().selected, target);
            assert_eq!(app.editor.text(), draft);
            assert_eq!(app.project().chat().note, draft);
            assert!(app.project().work.chats[source].note.is_empty());
            assert!(app.picker.is_none() && app.editor.focused(w, cx));
            assert_eq!(app.editor.cursor(), 3);
            assert!(!app.confirming && !app.work().running());
            undo(app);
            assert_eq!(app.editor.text(), initial, "the undo stack stayed behind");
            #[cfg(axio_appkit)]
            // SAFETY: only the window trial's own prompt on the main thread.
            unsafe {
                super::axio_trial_redo(app.editor.raw.as_ptr())
            };
            #[cfg(not(axio_appkit))]
            app.editor.raw.borrow_mut().history(true);
            assert_eq!(app.editor.text(), draft);
            app.act(Command::Prompt(prompt::Command::MoveDraft), w, cx);
            app.field
                .set("original chat", (4, "Search chats"), 13, "", cx);
            app.update_picker(0, w, cx);
        })
        .unwrap();
    draw(cx);
    let bounds = handle
        .read_with(cx, |app, _| {
            let p = app.picker.as_ref().unwrap();
            assert_eq!(p.matches.len(), 1);
            p.scroll.bounds_for_item(0).unwrap()
        })
        .unwrap();
    super::output::click(handle, cx, bounds);
    draw(cx);
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.project().selected, source);
            assert!(app.project().work.chats[target].note.is_empty());
            assert_eq!(app.editor.text(), draft);
            assert!(app.editor.focused(w, cx) && !app.confirming && !app.work().running());
            app.project_mut().chat_mut().note.clear();
            app.display_chat(w, cx);
        })
        .unwrap();
    eprintln!("Move draft passed. Switched chats with the exact text and cursor, without sending.");
}

fn undo(app: &Axio) {
    #[cfg(axio_appkit)]
    // SAFETY: only the window trial's own prompt on the main thread.
    unsafe {
        super::axio_trial_undo(app.editor.raw.as_ptr())
    };
    #[cfg(not(axio_appkit))]
    app.editor.raw.borrow_mut().history(false);
}
