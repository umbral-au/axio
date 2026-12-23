//! Use two disposable checkouts with separate composers and editor histories.
use super::{AsyncApp, Axio, Command, WindowHandle, list_key, settle};
use crate::keys::hint;

pub async fn run(handle: WindowHandle<Axio>, original: usize, cx: &mut AsyncApp) {
    let shortcut = hint("cmd-shift-x", "ctrl-shift-x");
    #[cfg(feature = "window-trial")]
    {
        use crate::window_trial::interaction::{draw, wait_for_answer};
        handle
            .update(cx, |app, w, cx| {
                if app.index != original {
                    app.act(Command::Project(original), w, cx);
                }
            })
            .unwrap();
        list_key(handle, cx, shortcut);
        settle(handle, cx).await;
        let count = handle.read_with(cx, |app, _| app.projects.len()).unwrap();
        for allow in [false, true] {
            handle
                .update(cx, |app, w, cx| {
                    app.field.set("reef-branch", 24, 11, "", cx);
                    app.update_picker(0, w, cx);
                    app.choose(w, cx);
                    assert!(w.has_active_prompt());
                    assert_eq!(app.projects.len(), count);
                })
                .unwrap();
            draw(handle, cx);
            if allow {
                list_key(handle, cx, "tab");
            }
            list_key(handle, cx, "enter");
            wait_for_answer(handle, cx).await;
            settle(handle, cx).await;
            handle
                .read_with(cx, |app, _| {
                    assert_eq!(
                        app.projects.len(),
                        count + usize::from(allow),
                        "{}",
                        app.notice.text
                    );
                    assert_eq!(app.index != original, allow);
                    assert_eq!(app.picker.is_none(), allow);
                    assert!(!app.work().busy());
                })
                .unwrap();
        }
        eprintln!(
            "Opening another worktree required explicit confirmation. Enter alone cancelled."
        );
    }
    let (first, other) = handle
        .update(cx, |app, w, cx| {
            if app.index != original {
                app.act(Command::Project(original), w, cx);
            }
            let source = app.project().root.clone();
            let other = source.with_file_name(format!(
                "{}-linked",
                source.file_name().unwrap().to_str().unwrap()
            ));

            app.capture();
            assert!(app.open(&other));
            app.display(w, cx);
            app.act(Command::Draft, w, cx);
            assert!(
                app.editor
                    .recover(app.editor.revision(), "Keep this prompt here")
            );
            app.act(Command::Project(original), w, cx);
            app.act(Command::File("wave.txt".into()), w, cx);
            assert!(
                app.document
                    .recover(app.document.revision(), "Look after the unsaved tab")
            );
            (source, other)
        })
        .unwrap();
    list_key(handle, cx, shortcut);
    settle(handle, cx).await;
    let old = handle
        .update(cx, |app, w, cx| {
            assert!(
                app.picker.is_some(),
                "Worktree shortcut did not open the picker"
            );
            app.field.set("reef-branch", 24, 11, "", cx);
            app.update_picker(0, w, cx);
            let p = app.picker.as_ref().unwrap();
            assert_eq!(p.total, 1, "Find the linked branch");
            let old = p.entries[p.matches[0]].command.clone();
            app.act(Command::CancelField, w, cx);
            old
        })
        .unwrap();
    list_key(handle, cx, shortcut);
    settle(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            app.field.set("reef-branch", 24, 11, "", cx);
            app.update_picker(0, w, cx);
            app.act(old, w, cx);
            assert_eq!(app.project().root, first);
            assert!(app.picker.as_ref().is_some_and(|p| p.loading.is_none()));
            app.choose(w, cx);
            app.act(Command::CancelField, w, cx);
            assert!(app.picker.is_none());
        })
        .unwrap();
    list_key(handle, cx, shortcut);
    settle(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            app.field.set("reef-branch", 24, 11, "", cx);
            app.update_picker(0, w, cx);
            app.choose(w, cx);
            assert!(app.picker.as_ref().unwrap().loading.is_some());
            app.field.set("shore", 24, 5, "", cx);
            app.update_picker(0, w, cx);
        })
        .unwrap();
    settle(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.index, original);
            assert_eq!(app.field.text(), "shore");
            assert_eq!(app.picker.as_ref().unwrap().total, 1);
            assert!(!app.confirming);
            app.act(Command::CancelField, w, cx);
        })
        .unwrap();
    for (branch, path) in [("reef-branch", &other), ("shore-main", &first)] {
        list_key(handle, cx, shortcut);
        settle(handle, cx).await;
        handle
            .update(cx, |app, w, cx| {
                app.field.set(branch, 24, branch.len(), "", cx);
                app.update_picker(0, w, cx);
                assert_eq!(app.picker.as_ref().unwrap().total, 1);
                app.choose(w, cx);
            })
            .unwrap();
        settle(handle, cx).await;
        handle
            .update(cx, |app, _, _| {
                assert_eq!(&app.project().root, path, "{}", app.notice.text);
                assert!(app.picker.is_none());
                assert!(!app.work().busy());
                if path == &other {
                    assert_eq!(app.editor.text(), "Keep this prompt here")
                } else {
                    assert_eq!(app.document.text(), "Look after the unsaved tab")
                }
            })
            .unwrap();
    }
    handle
        .update(cx, |app, w, cx| {
            super::lines::history(app, false);
            app.capture();
            assert!(!app.project().current().unwrap().dirty());
            let i = app.projects.iter().position(|p| p.root == other).unwrap();
            app.act(Command::Project(i), w, cx);
            app.editor.set("", 3, 0, "", cx);
            app.capture();
        })
        .unwrap();
    eprintln!(
        "Worktree switching passed. Checked branch filtering, cancellation, stale clicks and independent drafts."
    );
}
