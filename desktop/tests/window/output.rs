//! Both text renderers, with a disposable shell and synthetic terminal rows.
use super::list_key;
use crate::{Axio, Command, keys, terminal::Terminal};
use gpui::{
    AnyWindowHandle, AsyncApp, Bounds, MouseDownEvent, MouseUpEvent, Pixels, PlatformInput,
    WindowHandle,
};

thread_local! {
    static ADD: std::cell::Cell<Option<Bounds<Pixels>>> = const { std::cell::Cell::new(None) };
    static OPEN: std::cell::Cell<Option<Bounds<Pixels>>> = const { std::cell::Cell::new(None) };
}
pub fn grid_controls(items: Vec<Bounds<Pixels>>, w: &mut gpui::Window, _: &mut gpui::App) {
    assert!(
        items.last().unwrap().right() <= w.viewport_size().width,
        "terminal actions overflow"
    );
    // Leave room for the widest shell name even when this runner uses zsh.
    let open = items[items.len() - 6];
    let title = open.left() - items[1].left();
    assert!(
        title >= gpui::px(100.),
        "terminal title squeezed to {title:?}"
    );
    OPEN.set(Some(open));
    ADD.set(Some(items[items.len() - 5]));
}
pub fn snapshot_controls(items: Vec<Bounds<Pixels>>, w: &mut gpui::Window, _: &mut gpui::App) {
    assert!(
        items.last().unwrap().right() <= w.viewport_size().width,
        "snapshot actions overflow"
    );
    OPEN.set(Some(items[items.len() - 4]));
    ADD.set(Some(items[items.len() - 3]));
}

fn click_add(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    click(handle, cx, ADD.take().expect("missing Add to draft"));
}
fn click_open(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    click(handle, cx, OPEN.take().expect("missing Open location"));
}
pub(super) fn click(handle: WindowHandle<Axio>, cx: &mut AsyncApp, bounds: Bounds<Pixels>) {
    click_count(handle, cx, bounds, 1);
}
pub(super) fn click_count(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    bounds: Bounds<Pixels>,
    count: usize,
) {
    let position = bounds.center();
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| {
            w.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    position,
                    click_count: count,
                    ..Default::default()
                }),
                cx,
            );
            w.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    position,
                    click_count: count,
                    ..Default::default()
                }),
                cx,
            );
        })
        .unwrap();
}

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let draw = |cx: &mut AsyncApp| {
        gpui::AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
    };
    let add = |cx: &mut AsyncApp| list_key(handle, cx, keys::hint("cmd-shift-j", "ctrl-shift-j"));
    let home = std::path::PathBuf::from(std::env::var_os("AXIO_DIR").unwrap());
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::NewChat, w, cx);
            app.project_mut().chat_mut().note = "Explain".into();
            app.display_chat(w, cx);
            let shell = Terminal::launch(&app.project().root, &home, 16, 80).unwrap();
            app.work_mut().shell = Some(shell);
            app.work_mut().panel = true;
            app.act(Command::Expand, w, cx);
        })
        .unwrap();
    draw(cx);
    handle
        .update(cx, |app, w, cx| {
            let shell = app.work_mut().shell.as_mut().unwrap();
            shell
                .parser
                .process(b"\x1b[2J\x1b[Hignored\r\nerror: reef\r\nother\r\n");
            w.focus(&app.terminal_focus, cx);
            cx.notify();
        })
        .unwrap();
    draw(cx);
    add(cx);
    handle
        .update(cx, |app, _, cx| {
            assert!(app.work().expanded);
            assert_eq!(
                app.editor.text(),
                "Explain",
                "no selection added the screen"
            );
            let shell = app.work_mut().shell.as_mut().unwrap();
            shell.selected.press(shell.parser.screen(), (1, 8), true);
            shell.selected.release();
            assert_eq!(
                shell.selected.copy(shell.parser.screen_mut()).unwrap(),
                "reef"
            );
            cx.notify();
        })
        .unwrap();
    draw(cx);
    add(cx);
    draw(cx);
    let check = |cx: &mut AsyncApp, expected: &str| {
        handle
            .update(cx, |app, w, cx| {
                let want = format!("Explain\n\nTerminal output\n```text\n{expected}\n```\n");
                assert_eq!(
                    app.editor.text(),
                    want,
                    "missing or overbroad terminal excerpt"
                );
                assert_eq!(app.project().chat().note, want);
                assert!(app.output.is_none() && app.find.is_none() && !app.work().expanded);
                assert!(app.work().panel && app.editor.focused(w, cx));
                assert!(!app.confirming && !app.work().running());
                let shell = app.work().shell.as_ref().unwrap();
                assert!(!shell.selected.lost() && shell.selected.range().is_none());
                #[cfg(axio_appkit)]
                // SAFETY: undo belongs to this fixture's draft on the main thread.
                unsafe {
                    super::axio_trial_undo(app.editor.raw.as_ptr())
                };
                #[cfg(not(axio_appkit))]
                app.editor.raw.borrow_mut().history(false);
                assert_eq!(
                    app.editor.text(),
                    "Explain",
                    "Undo must remove only the excerpt"
                );
                app.capture_prompt();
            })
            .unwrap()
    };
    check(cx, "reef");
    handle
        .update(cx, |app, w, cx| {
            let shell = app.work_mut().shell.as_mut().unwrap();
            shell
                .parser
                .process("other\r\npassword=example\r\ncompiler 🪸\r\n".as_bytes());
            app.act(Command::FindOutput, w, cx);
            app.find_box.set("example", 6, 0, "", cx);
            app.update_find(0);
            assert_eq!(app.find_count, "1 of 1");
        })
        .unwrap();
    draw(cx);
    add(cx);
    handle
        .update(cx, |app, w, cx| {
            assert!(app.output.is_some() && app.find_box.focused(w, cx));
            assert_eq!(app.editor.text(), "Explain", "unsafe output was added");
            app.find_box.set("compiler 🪸", 6, 0, "", cx);
            app.update_find(0);
            assert_eq!(app.find_count, "1 of 1");
            let stale = app.output_target(cx);
            app.act(Command::FindOutput, w, cx);
            app.update_find(0);
            app.act(Command::AddOutput(stale), w, cx);
            assert_eq!(
                app.editor.text(),
                "Explain",
                "a stale snapshot added a new match"
            );
            app.find_box.set("not present", 6, 0, "", cx);
            app.update_find(0);
            assert_eq!(app.find_count, "No matches");
        })
        .unwrap();
    draw(cx);
    add(cx);
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(
                app.editor.text(),
                "Explain",
                "a previous search hit was added after a miss"
            );
            assert!(app.output.is_some() && app.find_box.focused(w, cx));
            app.find_box.set("compiler 🪸", 6, 0, "", cx);
            app.update_find(0);
            app.find_box.set("something else", 6, 0, "", cx);
            app.act(Command::AddOutput(app.output_target(cx)), w, cx);
            assert_eq!(
                app.editor.text(),
                "Explain",
                "a field edit arrived before the query"
            );
            app.find_box.set("compiler 🪸", 6, 0, "", cx);
            app.update_find(0);
            let shell = app.work_mut().shell.as_mut().unwrap();
            shell.parser.process(b"\x1b[2J\x1b[Hlatest");
            shell.selected.press(shell.parser.screen(), (0, 1), true);
            shell.selected.release();
        })
        .unwrap();
    draw(cx);
    click_add(handle, cx);
    draw(cx);
    check(cx, "compiler 🪸");
    handle
        .update(cx, |app, w, cx| {
            let source = app.output_target(cx);
            let chat = app.project().selected;
            app.act(Command::NewChat, w, cx);
            let shell = app.work_mut().shell.as_mut().unwrap();
            shell.parser.process(b"\x1b[2J\x1b[Hfresh");
            shell.selected.press(shell.parser.screen(), (0, 1), true);
            shell.selected.release();
            app.act(Command::AddOutput(source), w, cx);
            assert!(
                app.editor.text().is_empty(),
                "a stale click reached a different chat"
            );
            app.act(Command::Chat(app.index, chat), w, cx);
            app.confirming = true;
            app.act(Command::AddOutput(app.output_target(cx)), w, cx);
            app.confirming = false;
            assert_eq!(app.editor.text(), "Explain");
            cx.notify();
        })
        .unwrap();
    // One frame measures the restored composer. The second applies its
    // height to the live grid before a new selection starts.
    draw(cx);
    draw(cx);
    let size = handle
        .update(cx, |app, _, cx| {
            let shell = app.work_mut().shell.as_mut().unwrap();
            shell.parser.process(b"\x1b[2J\x1b[Hfresh");
            shell.selected.press(shell.parser.screen(), (0, 1), true);
            shell.selected.release();
            cx.notify();
            shell.parser.screen().size()
        })
        .unwrap();
    draw(cx);
    handle
        .read_with(cx, |app, _| {
            let shell = app.work().shell.as_ref().unwrap();
            assert_eq!(size, shell.parser.screen().size());
            assert!(
                shell.selected.range().is_some(),
                "selection lost after layout"
            );
        })
        .unwrap();
    click_add(handle, cx);
    draw(cx);
    check(cx, "fresh");
    locations(handle, cx, draw).await;
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Terminal, w, cx);
            app.work_mut().shell = None;
            // The hidden macOS window must have no unsaved draft on Quit.
            app.project_mut().chat_mut().note.clear();
            app.fill_chat(cx);
            assert!(!app.project().dirty());
        })
        .unwrap();
    eprintln!(
        "Terminal excerpt passed. Only selected output entered the draft and Undo removed it."
    );
}

async fn locations(handle: WindowHandle<Axio>, cx: &mut AsyncApp, draw: impl Fn(&mut AsyncApp)) {
    let open = |cx: &mut AsyncApp| list_key(handle, cx, keys::hint("cmd-shift-k", "ctrl-shift-k"));
    let select = |app: &mut Axio, text: &str| {
        let shell = app.work_mut().shell.as_mut().unwrap();
        shell.parser.process(b"\x1b[2J\x1b[H");
        shell.parser.process(text.as_bytes());
        shell.selected.press(shell.parser.screen(), (0, 0), false);
        shell
            .selected
            .drag(shell.parser.screen(), (0, text.len() as u16 - 1));
        shell.selected.release();
    };
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::File("other.txt".into()), w, cx);
            assert_eq!(app.project().active.as_deref(), Some("other.txt"));
            assert!(app.document.jump_to(1, 3));
            #[cfg(axio_appkit)]
            // SAFETY: only the disposable file's editor receives input.
            unsafe {
                super::axio_trial_type(app.document.raw.as_ptr(), false)
            };
            #[cfg(not(axio_appkit))]
            app.document.view.update(cx, |field, cx| {
                use gpui::EntityInputHandler;
                field.replace_text_in_range(None, "lagoon", w, cx);
            });
            assert_eq!(app.document.text(), "thlagoonree");
            assert!(app.document.jump_to(1, 3));
            app.act(Command::Expand, w, cx);
        })
        .unwrap();
    draw(cx);
    draw(cx);
    handle
        .update(cx, |app, w, cx| {
            assert!(app.work().expanded);
            select(app, "book.txt:220:3: error: unsupported type");
            w.focus(&app.terminal_focus, cx);
            cx.notify();
        })
        .unwrap();
    draw(cx);
    open(cx);
    draw(cx);
    draw(cx);
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(
                app.project().active.as_deref(),
                Some("book.txt"),
                "terminal location did not open"
            );
            assert_eq!((app.document.line(), app.document.column()), (220, 3));
            assert!(app.work().panel && !app.work().expanded && app.document.focused(w, cx));
            assert_eq!(app.editor.text(), "Explain");
            let shell = app.work().shell.as_ref().unwrap();
            assert!(!shell.selected.lost() && shell.selected.range().is_none());
            #[cfg(axio_appkit)]
            // SAFETY: the hidden trial owns the attached editor on the main thread.
            let top = unsafe { super::axio_trial_reader(app.document.raw.as_ptr(), false) };
            #[cfg(not(axio_appkit))]
            let top = app.document.raw.borrow().top_row.unwrap().0;
            let book = app.document.text();
            assert!(
                (book.find("Row 150 ").unwrap()..book.find("Row 221 ").unwrap()).contains(&top),
                "target line outside terminal split, top byte {top}"
            );
            app.act(Command::LocationBack, w, cx);
            assert_eq!(app.project().active.as_deref(), Some("other.txt"));
            assert_eq!(app.document.text(), "thlagoonree");
            assert_eq!((app.document.line(), app.document.column()), (1, 3));
            app.act(Command::LocationForward, w, cx);
            assert_eq!(app.project().active.as_deref(), Some("book.txt"));
            assert_eq!(app.document.line(), 220);
        })
        .unwrap();
    super::super::prepare_viewport(
        handle.into(),
        gpui::size(gpui::px(730.), gpui::px(470.)),
        cx,
    )
    .await;
    handle
        .update(cx, |app, w, cx| {
            app.sidebar = true;
            app.set_text_size(crate::theme::TextSize::read(150).unwrap());
            w.focus(&app.terminal_focus, cx);
            cx.notify();
        })
        .unwrap();
    draw(cx);
    draw(cx);
    handle
        .update(cx, |app, w, cx| {
            select(app, "other.txt:1:8");
            app.act(Command::FindOutput, w, cx);
            app.find_box.set("other.txt:1:8", 6, 0, "", cx);
            app.update_find(0);
            assert_eq!(app.find_count, "1 of 1");
            let old = app.output_target(cx);
            app.act(Command::FindOutput, w, cx);
            app.update_find(0);
            app.act(Command::OpenOutput(old), w, cx);
            assert!(app.output.is_some());
            app.find_box.set("absent", 6, 0, "", cx);
            app.act(Command::OpenOutput(app.output_target(cx)), w, cx);
            assert!(app.output.is_some());
            app.update_find(0);
            assert_eq!(app.find_count, "No matches");
        })
        .unwrap();
    draw(cx);
    open(cx);
    handle
        .update(cx, |app, w, cx| {
            assert!(app.output.is_some() && app.find_box.focused(w, cx));
            assert_eq!(app.project().active.as_deref(), Some("book.txt"));
            app.find_box.set("other.txt:1:8", 6, 0, "", cx);
            app.update_find(0);
            select(app, "book.txt:42:1");
            cx.notify();
        })
        .unwrap();
    draw(cx);
    click_open(handle, cx);
    draw(cx);
    draw(cx);
    handle
        .update(cx, |app, w, cx| {
            assert!(app.output.is_none() && app.find.is_none());
            assert_eq!(app.project().active.as_deref(), Some("other.txt"));
            assert_eq!((app.document.line(), app.document.column()), (1, 8));
            assert!(app.document.focused(w, cx));
            assert_eq!(app.document.text(), "thlagoonree");
            #[cfg(axio_appkit)]
            // SAFETY: undo the edit made by this fixture on the main thread.
            unsafe {
                super::axio_trial_undo(app.document.raw.as_ptr())
            };
            #[cfg(not(axio_appkit))]
            app.document.raw.borrow_mut().history(false);
            assert_eq!(app.document.text(), "three");
            app.capture();
            select(app, "book.txt:42:1");
            cx.notify();
        })
        .unwrap();
    draw(cx);
    click_open(handle, cx);
    draw(cx);
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.project().active.as_deref(), Some("book.txt"));
            assert_eq!(app.document.line(), 42);
            assert_eq!(app.editor.text(), "Explain");
            assert_eq!(
                std::fs::read_to_string(app.project().root.join("other.txt")).unwrap(),
                "three"
            );
        })
        .unwrap();
    eprintln!("Terminal location passed. Reached a line in the editor and retraced the jump.");
}
