//! Keyboard decisions made before the directory scan or field change lands.
use super::list_key;
use crate::{Axio, Command, chats, files, find, search};
#[cfg(not(axio_appkit))]
use gpui::EntityInputHandler;
use gpui::{AsyncApp, Focusable, Pixels, Size, WindowHandle};
#[cfg(axio_appkit)]
unsafe extern "C" {
    fn axio_trial_type(view: *mut std::ffi::c_void, undo: bool);
    fn axio_trial_undo(view: *mut std::ffi::c_void);
    fn axio_trial_redo(view: *mut std::ffi::c_void);
    fn axio_trial_reader(view: *mut std::ffi::c_void, scroll_down: bool) -> usize;
}
use std::time::{Duration, Instant};

async fn settle(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while handle
        .read_with(cx, |app, _| {
            app.picker.as_ref().is_some_and(|p| p.loading.is_some())
        })
        .unwrap()
    {
        assert!(Instant::now() < deadline, "search did not finish");
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
}

pub(super) fn step(name: &str) {
    static START: std::sync::LazyLock<Instant> = std::sync::LazyLock::new(Instant::now);
    eprintln!("[{:.3}s] Starting {name}", START.elapsed().as_secs_f64());
}

pub async fn run(handle: WindowHandle<Axio>, available: Size<Pixels>, cx: &mut AsyncApp) {
    step("Fields that open");
    let original = handle.read_with(cx, |app, _| app.index).unwrap();
    for (what, command) in [
        ("the list", Command::Commands),
        ("the name", Command::Chats(chats::Command::Rename)),
        ("the search", Command::Chats(chats::Command::Search)),
    ] {
        handle
            .update(cx, |app, w, cx| {
                let draft = app.editor.text();
                app.act(command, w, cx);
                assert!(
                    app.field.focused(w, cx),
                    "{what} waited for a draw to take focus"
                );
                let (text, before) = (app.field.text(), app.field.revision());
                #[cfg(axio_appkit)]
                // SAFETY: this trial owns the field on the main thread.
                unsafe {
                    axio_trial_type(app.field.raw.as_ptr(), false)
                };
                #[cfg(not(axio_appkit))]
                app.field.view.update(cx, |field, cx| {
                    field.replace_text_in_range(None, "lagoon", w, cx);
                });
                assert_eq!(app.field.text(), format!("{text}lagoon"));
                assert_eq!(
                    app.field.revision(),
                    before + 1,
                    "one edit changed the revision of {what} twice"
                );
                assert_eq!(app.editor.text(), draft);
                app.act(Command::CancelField, w, cx);
            })
            .unwrap();
    }
    step("Insert path");
    paths::run(handle, cx).await;
    step("Early Return");
    handle
        .update(cx, |app, w, cx| {
            app.act(
                Command::Files(files::Command::Open("domain.rs".into())),
                w,
                cx,
            );
            app.act(Command::Files(files::Command::QuickOpen), w, cx);
            app.field.set(
                "main:2",
                (7, "File name or path, optional line and column"),
                6,
                "",
                cx,
            );
            app.choose(w, cx);
            assert!(
                app.picker.is_some(),
                "a partial match won before the scan finished"
            );
        })
        .unwrap();
    settle(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            assert!(app.picker.is_none());
            assert_eq!(app.project().active.as_deref(), Some("main.rs"));
            assert_eq!(app.document.line(), 2);
            app.act(Command::ProjectSearch(search::Command::Open), w, cx);
            app.field
                .set("ocean", (12, "Find text in project"), 5, "", cx);
            app.choose(w, cx);
        })
        .unwrap();
    settle(handle, cx).await;
    handle
        .read_with(cx, |app, _| {
            assert!(
                app.picker.is_none(),
                "Return was dropped during project search"
            );
            assert_eq!(app.project().active.as_deref(), Some("domain.rs"));
            assert_eq!(app.document.selection(), Some(0..5));
        })
        .unwrap();
    for action in ["edit", "navigate", "escape", "undo", "focus"] {
        let mut lost = false;
        handle
            .update(cx, |app, w, cx| {
                app.act(Command::ProjectSearch(search::Command::Open), w, cx);
                app.field
                    .set("find me", (12, "Find text in project"), 7, "", cx);
                app.choose(w, cx);
                match action {
                    "edit" => app
                        .field
                        .set("three", (12, "Find text in project"), 5, "", cx),
                    "undo" => {
                        let before = app.field.revision();
                        #[cfg(not(axio_appkit))]
                        {
                            app.field.raw.borrow_mut().insert("!");
                            app.field.raw.borrow_mut().history(false);
                        }
                        #[cfg(axio_appkit)]
                        // SAFETY: the fixture owns the AppKit field on the main thread.
                        unsafe {
                            axio_trial_type(app.field.raw.as_ptr(), true)
                        };
                        assert_eq!(app.field.text(), "find me");
                        assert_ne!(app.field.revision(), before);
                    }
                    "navigate" => app.update_picker(1, w, cx),
                    "focus" => {
                        app.focus_surface(w, cx);
                        // Nothing is drawn there, so the field gets the
                        // keyboard back. The Return from before stays gone.
                        lost = true;
                    }
                    _ => app.act(Command::CancelField, w, cx),
                }
            })
            .unwrap();
        if lost {
            clicks::draw(handle, cx);
        }
        settle(handle, cx).await;
        handle
            .read_with(cx, |app, _| {
                assert_eq!(
                    app.project().active.as_deref(),
                    Some("domain.rs"),
                    "{action}"
                );
                assert_eq!(app.picker.is_none(), action == "escape");
            })
            .unwrap();
        if action != "escape" {
            handle
                .update(cx, |app, w, cx| app.act(Command::CancelField, w, cx))
                .unwrap();
        }
    }
    eprintln!("Early Return passed. Waited for the best file and cancelled stale choices.");
    step("Region keys");
    keep_writing(handle, cx);
    step("Mouse selection");
    stale_click(handle, cx).await;
    step("Reopen tab");
    reopen(handle, cx);
    step("Replace");
    replace(handle, cx).await;
    step("Picker pages");
    page(handle, cx);
    step("Disk refresh");
    refresh(handle, cx).await;
    step("Separate edits");
    combine(handle, cx);
    step("Conversation reading");
    reading::run(handle, cx);
    step("After sending");
    reading::after_sending(handle, available, cx).await;
    step("Conversation confirmations");
    reading::confirmations(handle, available, cx).await;
    step("Terminal excerpt");
    output::run(handle, cx).await;
    step("Move draft");
    transfer::run(handle, cx).await;
    step("Precise Find");
    precision::run(handle, cx).await;
    step("Symbol navigation");
    symbols::run(handle, cx);
    step("Line commands");
    lines::run(handle, cx).await;
    step("Project replacement");
    project_replace::run(handle, cx).await;
    step("Keys after clicks");
    clicks::run(handle, original, available, cx).await;
    step("Worktree switching");
    worktrees::run(handle, original, cx).await;
    step("Rights");
    rights::run(handle, cx).await;
}

/// The keys that go to another region would close the list, and the text with it.
fn keep_writing(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    const TEXT: &str = "Name the reefs";
    handle
        .update(cx, |app, w, cx| {
            let back = app.leave_list(w, cx).unwrap();
            app.show_list(crate::changes::CommitMessage::default(), "", back, w, cx);
            app.field
                .set(TEXT, (28, "Commit message"), TEXT.len(), "", cx);
        })
        .unwrap();
    for key in ["ctrl-tab", "ctrl-shift-tab"] {
        list_key(handle, cx, key);
        handle
            .update(cx, |app, w, cx| {
                assert!(app.picker.is_some(), "{key} closed the commit message");
                assert_eq!(app.field.text(), TEXT, "{key}");
                assert!(app.field.focused(w, cx), "{key} took the keyboard");
            })
            .unwrap();
    }
    handle
        .update(cx, |app, w, cx| app.act(Command::CancelField, w, cx))
        .unwrap();
    eprintln!("Region keys passed. A commit message stayed.");
}

fn combine(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    const BASE: &str = "one\ntwo\nthree\n🌊 coast\nfive\nsix\nseven\n";
    const DRAFT: &str = "one\ntwo\nTHREE\n🌊 coast\nfive\nsix\nSEVEN\n";
    const DISK: &str = "top\none\ntwo\nthree\n🌊 coast\nFIVE\nsix\nseven\n";
    const BOTH: &str = "top\none\ntwo\nTHREE\n🌊 coast\nFIVE\nsix\nSEVEN\n";
    let span = |s: &str| {
        let i = s.find("🌊").unwrap();
        i..i + "🌊".len()
    };
    handle
        .update(cx, |app, w, cx| {
            let path = app.project().root.join("edits.txt");
            std::fs::write(&path, BASE).unwrap();
            app.act(
                Command::Files(files::Command::Open("edits.txt".into())),
                w,
                cx,
            );
            assert!(app.document.recover(app.document.revision(), DRAFT));
            let selection =
                crate::project::Selection::surviving(DRAFT, DRAFT, span(DRAFT), false).unwrap();
            assert!(app.document.restore_location(selection));
            std::fs::write(&path, DISK).unwrap();
            assert!(app.project_mut().check_disk());
            let command =
                Command::Files(files::Command::CombineEdits(app.index, "edits.txt".into()));
            app.act(command.clone(), w, cx);
            assert_eq!(
                app.document.text(),
                BOTH,
                "separate changes could not be combined"
            );
            assert_eq!(
                app.document.selection(),
                Some(span(BOTH)),
                "selection did not follow the draft"
            );
            assert_eq!(std::fs::read_to_string(&path).unwrap(), DISK);

            #[cfg(axio_appkit)]
            // SAFETY: this window owns the editor and its private history.
            unsafe {
                axio_trial_undo(app.document.raw.as_ptr())
            };
            #[cfg(not(axio_appkit))]
            app.document.raw.borrow_mut().history(false);
            assert_eq!(app.document.text(), DRAFT);
            assert_eq!(
                app.document.selection(),
                Some(span(DRAFT)),
                "undo lost the original selection"
            );
            app.act(Command::Files(files::Command::Save), w, cx);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), DISK);
            assert!(app.project().current().unwrap().conflict.is_some());
            app.act(Command::Dismiss, w, cx);

            #[cfg(axio_appkit)]
            // SAFETY: redo targets only the same trial's editor.
            unsafe {
                axio_trial_redo(app.document.raw.as_ptr())
            };
            #[cfg(not(axio_appkit))]
            app.document.raw.borrow_mut().history(true);
            assert_eq!(app.document.text(), BOTH);
            assert_eq!(
                app.document.selection(),
                Some(span(BOTH)),
                "redo lost the mapped selection"
            );
            app.capture_file();
            assert!(app.project().current().unwrap().conflict.is_none());
            let newer = DISK.replace("top", "newer");
            std::fs::write(&path, &newer).unwrap();
            app.act(Command::Files(files::Command::Save), w, cx);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), newer);
            assert_eq!(app.document.text(), BOTH);
            app.act(Command::Dismiss, w, cx);
            app.act(command, w, cx);
            assert_eq!(app.document.text(), BOTH.replace("top", "newer"));
            assert_eq!(std::fs::read_to_string(&path).unwrap(), newer);
            app.act(Command::Files(files::Command::Save), w, cx);
            assert_eq!(
                std::fs::read_to_string(&path).unwrap(),
                BOTH.replace("top", "newer")
            );
            app.act(Command::Files(files::Command::Close), w, cx);
        })
        .unwrap();
    eprintln!("Separate edits passed. Selection, undo, redo and newer disk content survived.");
}

async fn refresh(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let book: String = (1..=400).map(|n| format!("Row {n} 🦀\n")).collect();
    let header = "New 🪸\n".repeat(20);
    let draw = |cx: &mut AsyncApp| {
        gpui::AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| w.draw(cx).clear(cx))
            .unwrap()
    };
    let top = |cx: &mut AsyncApp, scroll: bool| {
        #[cfg(not(axio_appkit))]
        if scroll {
            handle
                .update(cx, |app, _, cx| {
                    let mut d = app.document.raw.borrow_mut();
                    d.scroll = 4607;
                    d.reveal = false;
                    cx.notify();
                })
                .unwrap();
        }
        draw(cx);
        handle
            .read_with(cx, |app, _| {
                #[cfg(axio_appkit)]
                // SAFETY: the hidden fixture owns this view on the main thread.
                unsafe {
                    axio_trial_reader(app.document.raw.as_ptr(), scroll)
                }
                #[cfg(not(axio_appkit))]
                {
                    app.document.raw.borrow().top_row.unwrap().0
                }
            })
            .unwrap()
    };
    let path = handle
        .update(cx, |app, w, cx| {
            let path = app.project().root.join("book.txt");
            std::fs::write(&path, &book).unwrap();
            app.act(
                Command::Files(files::Command::Open("book.txt".into())),
                w,
                cx,
            );
            assert!(app.document.jump_to(2, 3));
            path
        })
        .unwrap();
    draw(cx);
    let before = top(cx, true);
    assert!(before > 1000 && before < book.len());
    std::fs::write(&path, format!("{header}{book}")).unwrap();
    handle
        .update(cx, |app, w, cx| app.refresh_visible(w, cx))
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while handle
        .read_with(cx, |app, _| app.project().editor_scan.is_some())
        .unwrap()
    {
        assert!(Instant::now() < deadline);
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    assert_eq!(
        top(cx, false),
        before + header.len(),
        "the reader jumped to the caret"
    );
    handle
        .update(cx, |app, w, cx| {
            assert_eq!((app.document.line(), app.document.column()), (22, 3));
            assert!(app.document.focused(w, cx));
            app.act(
                Command::Files(files::Command::Open("other.txt".into())),
                w,
                cx,
            );
            assert_eq!(app.project().active.as_deref(), Some("other.txt"));
            std::fs::write(&path, &book).unwrap();
            app.act(
                Command::Files(files::Command::Open("book.txt".into())),
                w,
                cx,
            );
            assert_eq!((app.document.line(), app.document.column()), (2, 3));
            assert_eq!(app.document.text(), book);
            app.act(Command::Files(files::Command::LocationBack), w, cx);
            assert_eq!(app.project().active.as_deref(), Some("other.txt"));
            app.act(Command::Files(files::Command::LocationBack), w, cx);
            assert_eq!(app.project().active.as_deref(), Some("book.txt"));
            assert_eq!((app.document.line(), app.document.column()), (2, 3));
            assert!(app.document.jump_to(2, 8));
            app.act(
                Command::Files(files::Command::Open("other.txt".into())),
                w,
                cx,
            );
            let edited = book.replacen("Row 2 🦀\n", "Row 2 🦀\ninserted below\n", 1);
            std::fs::write(&path, &edited).unwrap();
            app.act(
                Command::Files(files::Command::Open("book.txt".into())),
                w,
                cx,
            );
            assert_eq!(app.document.text(), edited);
            assert_eq!((app.document.line(), app.document.column()), (2, 8));
        })
        .unwrap();
    eprintln!("Disk refresh kept the reading row, focus and Unicode cursor across tab changes.");
}

fn reopen(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, w, cx| {
            app.act(
                Command::Files(files::Command::Open("wave.txt".into())),
                w,
                cx,
            );
            app.act(
                Command::Files(files::Command::Open("main.rs".into())),
                w,
                cx,
            );
            assert!(app.document.restore_location(crate::project::Selection {
                anchor: 4,
                caret: 11
            }));
            app.act(Command::Files(files::Command::Close), w, cx);
            assert_eq!(app.project().active.as_deref(), Some("wave.txt"));
        })
        .unwrap();
    list_key(handle, cx, crate::keys::hint("cmd-shift-t", "ctrl-shift-t"));
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.project().active.as_deref(), Some("main.rs"));
            assert_eq!(app.project().tabs, ["domain.rs", "main.rs", "wave.txt"]);
            assert_eq!(app.document.selection(), Some(4..11));
            app.act(Command::Files(files::Command::LocationBack), w, cx);
            assert_eq!(app.project().active.as_deref(), Some("wave.txt"));
            app.act(Command::Files(files::Command::LocationForward), w, cx);
            assert_eq!(app.document.selection(), Some(4..11));
        })
        .unwrap();
    eprintln!("Reopened the middle tab in place with its selection and Back history.");
}

async fn stale_click(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    use gpui::{AnyWindowHandle, MouseDownEvent, MouseUpEvent, PlatformInput};
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Files(files::Command::QuickOpen), w, cx);
            app.field.set(
                "main.rs:2",
                (7, "File name or path, optional line and column"),
                9,
                "",
                cx,
            );
            app.update_picker(0, w, cx);
        })
        .unwrap();
    settle(handle, cx).await;
    let window = AnyWindowHandle::from(handle);
    window.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
    let position = handle
        .read_with(cx, |app, _| {
            let list = app.picker.as_ref().unwrap();
            assert_eq!(list.entries[list.matches[0]].label, "main.rs");
            list.scroll.bounds_for_item(0).unwrap().center()
        })
        .unwrap();
    let click = |cx: &mut AsyncApp| {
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
            .unwrap()
    };
    handle
        .update(cx, |app, _, cx| {
            app.field.set(
                "domain.rs",
                (7, "File name or path, optional line and column"),
                9,
                "",
                cx,
            )
        })
        .unwrap();
    click(cx);
    handle
        .update(cx, |app, w, cx| {
            assert!(
                app.picker.is_some(),
                "click opened the previous query's result"
            );
            assert_eq!(app.project().active.as_deref(), Some("domain.rs"));
            app.field.set(
                "main.rs:2",
                (7, "File name or path, optional line and column"),
                9,
                "",
                cx,
            );
            app.update_picker(0, w, cx);
        })
        .unwrap();
    window.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
    click(cx);
    handle
        .read_with(cx, |app, _| {
            assert!(app.picker.is_none());
            assert_eq!(app.project().active.as_deref(), Some("main.rs"));
            assert_eq!(app.document.line(), 2);
        })
        .unwrap();
    eprintln!("Mouse selection passed. Only a row from the current query opened.");
}

fn page(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let draw = |cx: &mut AsyncApp| {
        gpui::AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| w.draw(cx).clear(cx))
            .unwrap()
    };
    handle
        .update(cx, |app, w, cx| app.act(Command::Shortcuts, w, cx))
        .unwrap();
    draw(cx);
    let selected = |cx: &mut AsyncApp| {
        handle
            .read_with(cx, |app, _| {
                let list = app.picker.as_ref().unwrap();
                (list.selected, list.matches.len())
            })
            .unwrap()
    };
    let (start, len) = selected(cx);
    assert_eq!(start, 0);
    list_key(handle, cx, "pagedown");
    draw(cx);
    let (next, _) = selected(cx);
    assert!(
        next > 1 && next < len - 1,
        "one page should move several rows"
    );
    for _ in 0..=len / next + 2 {
        list_key(handle, cx, "pagedown");
    }
    draw(cx);
    assert_eq!(selected(cx).0, len - 1);
    for _ in 0..=len / next + 2 {
        list_key(handle, cx, "pageup");
    }
    draw(cx);
    assert_eq!(selected(cx).0, 0);
    list_key(handle, cx, "escape");
    eprintln!(
        "Picker pages passed. Page keys move through the visible list and stop at both ends."
    );
}

async fn replace(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, w, cx| {
            app.act(
                Command::Files(files::Command::Open("wave.txt".into())),
                w,
                cx,
            );
            app.act(Command::Find(find::Command::Show), w, cx);
            assert_eq!(app.find.field.text(), "ocean");
            assert_eq!(
                app.find.field.selection(),
                Some(0..5),
                "reopening Find must select the old query before the next keystroke"
            );
            #[cfg(axio_appkit)]
            // SAFETY: the fixture owns the AppKit field on the main thread.
            unsafe {
                axio_trial_type(app.find.field.raw.as_ptr(), false)
            };
            #[cfg(not(axio_appkit))]
            app.find.field.view.update(cx, |field, cx| {
                field.replace_text_in_range(None, "lagoon", w, cx);
            });
            assert_eq!(app.find.field.text(), "lagoon");
            app.act(Command::Find(find::Command::Next), w, cx);
            app.act(Command::Find(find::Command::Next), w, cx);
            assert_eq!(app.find.count, "2 of 2");
        })
        .unwrap();
    cx.background_executor()
        .timer(Duration::from_millis(35))
        .await;
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(
                app.find.count, "2 of 2",
                "late typing notification undid Find Next"
            );
            app.act(Command::Find(find::Command::ShowReplace), w, cx);
            assert_eq!(app.find.count, "2 of 2", "Replace moved the selected match");
            app.find
                .replacement
                .as_ref()
                .unwrap()
                .set("bay", (11, "Replace with"), 3, "", cx);
            w.focus(
                &app.find.replacement.as_ref().unwrap().view.focus_handle(cx),
                cx,
            );
            app.act(Command::Find(find::Command::Show), w, cx);
            assert_eq!(app.find.replacement.as_ref().unwrap().text(), "bay");
            app.act(Command::Find(find::Command::ReplaceOne), w, cx);
            assert_eq!(app.document.text(), "lagoon\nx\nbay\n");
            app.focus_surface(w, cx);
            app.act(Command::Find(find::Command::Selection), w, cx);
            assert_eq!(app.find.replacement.as_ref().unwrap().text(), "bay");
            #[cfg(axio_appkit)]
            // SAFETY: use only the disposable document's undo manager.
            unsafe {
                axio_trial_undo(app.document.raw.as_ptr())
            };
            #[cfg(not(axio_appkit))]
            app.document.raw.borrow_mut().history(false);
            assert_eq!(app.document.text(), "lagoon\nx\nlagoon\n");
            app.act(
                Command::Files(files::Command::Open("main.rs".into())),
                w,
                cx,
            );
            app.act(Command::Find(find::Command::ShowReplace), w, cx);
            assert_eq!(
                app.find.replacement.as_ref().unwrap().text(),
                "bay",
                "lost the replacement while keeping its query"
            );
            app.act(Command::Find(find::Command::Close), w, cx);
            app.find.field.set("three", (6, "Find"), 5, "", cx);
            app.act(Command::Find(find::Command::ShowReplace), w, cx);
            assert!(app.find.replacement.as_ref().unwrap().text().is_empty());
            app.find
                .replacement
                .as_ref()
                .unwrap()
                .set("private", (11, "Replace with"), 7, "", cx);
            let other = app.project().root.join("island");
            app.capture();
            assert!(app.open(&other, w, cx));
            app.display(w, cx);
            app.act(
                Command::Files(files::Command::Open("other.txt".into())),
                w,
                cx,
            );
            app.act(Command::Find(find::Command::ShowReplace), w, cx);
            assert!(
                app.find.replacement.as_ref().unwrap().text().is_empty(),
                "replacement text followed the query across projects"
            );
        })
        .unwrap();
    eprintln!("Replace kept the selected occurrence and the paired replacement.");
}

#[path = "clicks.rs"]
pub mod clicks;

#[path = "reading.rs"]
mod reading;

#[path = "output.rs"]
pub mod output;

#[path = "paths.rs"]
pub mod paths;

#[path = "transfer.rs"]
mod transfer;

#[path = "precision.rs"]
pub mod precision;

#[path = "symbols.rs"]
mod symbols;

#[path = "lines.rs"]
mod lines;

#[path = "project_replace.rs"]
pub mod project_replace;

#[path = "worktrees.rs"]
mod worktrees;

#[path = "rights.rs"]
pub mod rights;
