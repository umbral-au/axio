//! Both text renderers, with a disposable shell and synthetic terminal rows.
use super::list_key;
use crate::{Axio, Command, chats, files, find, keys, terminal, terminal::Terminal};
use gpui::{
    AnyWindowHandle, AsyncApp, Bounds, MouseDownEvent, MouseUpEvent, Pixels, PlatformInput,
    WindowHandle,
};

thread_local! {
    static PANES: std::cell::RefCell<Vec<Bounds<Pixels>>> = const { std::cell::RefCell::new(Vec::new()) };
    static TABS: std::cell::RefCell<Vec<Bounds<Pixels>>> = const { std::cell::RefCell::new(Vec::new()) };
    static ADD: std::cell::Cell<Option<Bounds<Pixels>>> = const { std::cell::Cell::new(None) };
    static OPEN: std::cell::Cell<Option<Bounds<Pixels>>> = const { std::cell::Cell::new(None) };
}
pub fn terminal_panes(items: Vec<Bounds<Pixels>>, _: &mut gpui::Window, _: &mut gpui::App) {
    PANES.set(items);
}

pub fn terminal_tabs(items: Vec<Bounds<Pixels>>, _: &mut gpui::Window, _: &mut gpui::App) {
    TABS.set(items);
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

/// Tab stays in the bar over the text of a terminal: Find, Previous, Next, Done.
fn goes_round(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let found = |cx: &mut AsyncApp| {
        let state = |app: &mut Axio, w: &mut gpui::Window, cx: &mut gpui::Context<Axio>| {
            let open = app.find.output.is_some();
            (open, app.find.field.focused(w, cx))
        };
        handle.update(cx, state).unwrap()
    };
    for key in ["tab", "shift-tab"] {
        for step in 1..=4 {
            list_key(handle, cx, key);
            assert_eq!(found(cx), (true, step == 4), "{key}, step {step}");
        }
    }
    list_key(handle, cx, "shift-tab");
    list_key(handle, cx, keys::hint("cmd-f", "ctrl-f"));
    assert_eq!(found(cx), (true, true), "the Find key on Done");
    list_key(handle, cx, "shift-tab");
    list_key(handle, cx, "escape");
    assert_eq!(found(cx), (false, false), "Escape on Done");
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
            app.act(Command::Chats(chats::Command::New), w, cx);
            app.project_mut().chat_mut().note = "Explain".into();
            app.display_chat(w, cx);
            let shell = Terminal::launch(&app.project().root, &home, 16, 80).unwrap();
            app.work_mut().terminals.fixture(shell);
            app.work_mut().panel = true;
            app.act(Command::Terminal(terminal::Command::Expand), w, cx);
        })
        .unwrap();
    draw(cx);
    handle
        .update(cx, |app, w, cx| {
            let shell = app.work_mut().shell_mut().unwrap();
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
            let shell = app.work_mut().shell_mut().unwrap();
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
                assert!(
                    app.find.output.is_none() && app.find.surface.is_none() && !app.work().expanded
                );
                assert!(app.work().panel && app.editor.focused(w, cx));
                assert!(!app.confirming && !app.work().running());
                let shell = app.work().shell().unwrap();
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
        .update(cx, |app, _, _| {
            let shell = app.work_mut().shell_mut().unwrap();
            shell
                .parser
                .process("other\r\npassword=example\r\ncompiler 🪸\r\n".as_bytes());
        })
        .unwrap();
    let find_example = |cx: &mut AsyncApp| {
        handle
            .update(cx, |app, w, cx| {
                app.act(Command::Find(find::Command::Output), w, cx);
                app.find.field.set("example", (6, "Find"), 0, "", cx);
                app.update_find(0);
                assert_eq!(app.find.count, "1 of 1");
            })
            .unwrap();
        draw(cx);
    };
    find_example(cx);
    goes_round(handle, cx);
    find_example(cx);
    add(cx);
    handle
        .update(cx, |app, w, cx| {
            assert!(app.find.output.is_some() && app.find.field.focused(w, cx));
            assert_eq!(app.editor.text(), "Explain", "unsafe output was added");
            app.find.field.set("compiler 🪸", (6, "Find"), 0, "", cx);
            app.update_find(0);
            assert_eq!(app.find.count, "1 of 1");
            let stale = app.output_target(cx);
            app.act(Command::Find(find::Command::Output), w, cx);
            app.update_find(0);
            app.act(
                Command::Terminal(terminal::Command::AddOutput(stale)),
                w,
                cx,
            );
            assert_eq!(
                app.editor.text(),
                "Explain",
                "a stale snapshot added a new match"
            );
            app.find.field.set("not present", (6, "Find"), 0, "", cx);
            app.update_find(0);
            assert_eq!(app.find.count, "No matches");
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
            assert!(app.find.output.is_some() && app.find.field.focused(w, cx));
            app.find.field.set("compiler 🪸", (6, "Find"), 0, "", cx);
            app.update_find(0);
            app.find.field.set("something else", (6, "Find"), 0, "", cx);
            app.act(
                Command::Terminal(terminal::Command::AddOutput(app.output_target(cx))),
                w,
                cx,
            );
            assert_eq!(
                app.editor.text(),
                "Explain",
                "a field edit arrived before the query"
            );
            app.find.field.set("compiler 🪸", (6, "Find"), 0, "", cx);
            app.update_find(0);
            let shell = app.work_mut().shell_mut().unwrap();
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
            app.act(Command::Chats(chats::Command::New), w, cx);
            let shell = app.work_mut().shell_mut().unwrap();
            shell.parser.process(b"\x1b[2J\x1b[Hfresh");
            shell.selected.press(shell.parser.screen(), (0, 1), true);
            shell.selected.release();
            app.act(
                Command::Terminal(terminal::Command::AddOutput(source)),
                w,
                cx,
            );
            assert!(
                app.editor.text().is_empty(),
                "a stale click reached a different chat"
            );
            app.act(Command::Chats(chats::Command::Show(app.index, chat)), w, cx);
            app.confirming = true;
            app.act(
                Command::Terminal(terminal::Command::AddOutput(app.output_target(cx))),
                w,
                cx,
            );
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
            let shell = app.work_mut().shell_mut().unwrap();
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
            let shell = app.work().shell().unwrap();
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
    super::step("Terminal location");
    locations(handle, cx, draw).await;
    super::step("Terminal tabs");
    terminal_sessions(handle, cx, draw).await;
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Terminal(terminal::Command::Toggle), w, cx);
            app.work_mut().terminals = Default::default();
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
        let shell = app.work_mut().shell_mut().unwrap();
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
            app.act(
                Command::Files(files::Command::Open("other.txt".into())),
                w,
                cx,
            );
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
            app.act(Command::Terminal(terminal::Command::Expand), w, cx);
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
            let shell = app.work().shell().unwrap();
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
            app.act(Command::Files(files::Command::LocationBack), w, cx);
            assert_eq!(app.project().active.as_deref(), Some("other.txt"));
            assert_eq!(app.document.text(), "thlagoonree");
            assert_eq!((app.document.line(), app.document.column()), (1, 3));
            app.act(Command::Files(files::Command::LocationForward), w, cx);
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
            app.layout.sidebar = true;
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
            app.act(Command::Find(find::Command::Output), w, cx);
            app.find.field.set("other.txt:1:8", (6, "Find"), 0, "", cx);
            app.update_find(0);
            assert_eq!(app.find.count, "1 of 1");
            let old = app.output_target(cx);
            app.act(Command::Find(find::Command::Output), w, cx);
            app.update_find(0);
            app.act(Command::Terminal(terminal::Command::OpenOutput(old)), w, cx);
            assert!(app.find.output.is_some());
            app.find.field.set("absent", (6, "Find"), 0, "", cx);
            app.act(
                Command::Terminal(terminal::Command::OpenOutput(app.output_target(cx))),
                w,
                cx,
            );
            assert!(app.find.output.is_some());
            app.update_find(0);
            assert_eq!(app.find.count, "No matches");
        })
        .unwrap();
    draw(cx);
    open(cx);
    handle
        .update(cx, |app, w, cx| {
            assert!(app.find.output.is_some() && app.find.field.focused(w, cx));
            assert_eq!(app.project().active.as_deref(), Some("book.txt"));
            app.find.field.set("other.txt:1:8", (6, "Find"), 0, "", cx);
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
            assert!(app.find.output.is_none() && app.find.surface.is_none());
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
    super::step("Diagnostic clicks");
    diagnostic_clicks(handle, cx, draw);
}

fn diagnostic_clicks(handle: WindowHandle<Axio>, cx: &mut AsyncApp, draw: impl Fn(&mut AsyncApp)) {
    let show = |cx: &mut AsyncApp, text: &str| {
        handle
            .update(cx, |app, _, _| {
                let t = app.work_mut().shell_mut().unwrap();
                t.parser.process(b"\x1b[2J\x1b[H");
                t.parser.process(text.as_bytes());
            })
            .unwrap();
    };
    let point = |cx: &AsyncApp, x: f32| {
        handle
            .read_with(cx, |app, cx| {
                let cell = crate::terminal::terminal_cell(cx, app.text_size.factor());
                app.grid_origin.get() + gpui::point(cell.width * x, cell.height * 0.45)
            })
            .unwrap()
    };
    let hover = |cx: &mut AsyncApp, x: f32, modified: bool, linked| {
        let position = point(cx, x);
        AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| {
                let modifiers = if modified {
                    gpui::Modifiers::secondary_key(cx)
                } else {
                    gpui::Modifiers::default()
                };
                w.dispatch_event(
                    PlatformInput::MouseMove(gpui::MouseMoveEvent {
                        position,
                        modifiers,
                        pressed_button: None,
                    }),
                    cx,
                );
            })
            .unwrap();
        handle
            .read_with(cx, |app, _| {
                assert_eq!(app.grid_link, linked, "wrong pointer at {x}")
            })
            .unwrap();
    };
    let pointer = |cx: &mut AsyncApp, x: f32, down: bool, modified: bool, shift: bool| {
        let position = point(cx, x);
        AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| {
                let mut modifiers = if modified {
                    gpui::Modifiers::secondary_key(cx)
                } else {
                    gpui::Modifiers::default()
                };
                modifiers.shift = shift;
                let event = if down {
                    PlatformInput::MouseDown(MouseDownEvent {
                        position,
                        modifiers,
                        click_count: 1,
                        ..Default::default()
                    })
                } else {
                    PlatformInput::MouseUp(MouseUpEvent {
                        position,
                        modifiers,
                        click_count: 1,
                        ..Default::default()
                    })
                };
                w.dispatch_event(event, cx);
            })
            .unwrap();
    };
    let click = |cx: &mut AsyncApp, x, modified, shift| {
        pointer(cx, x, true, modified, shift);
        pointer(cx, x, false, modified, shift);
    };
    let check = |cx: &AsyncApp, name: &str, line, col| {
        handle
            .read_with(cx, |app, _| {
                assert_eq!(app.project().active.as_deref(), Some(name));
                assert_eq!((app.document.line(), app.document.column()), (line, col));
                assert_eq!(app.editor.text(), "Explain");
            })
            .unwrap();
    };
    const FROM: &str = "other.txt:1:2: see book.txt:1";
    const NEW: &str = "other.txt:1:3: see book.txt:1";
    show(cx, FROM);
    draw(cx);
    hover(cx, 2.5, true, true);
    hover(cx, 20.25, true, false);
    hover(cx, 2.5, true, true);
    hover(cx, 2.5, false, false);
    // Modifier-only changes should work without first focusing the grid.
    let change_modifier = |cx: &mut AsyncApp, modified| {
        AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| {
                let modifiers = if modified {
                    gpui::Modifiers::secondary_key(cx)
                } else {
                    gpui::Modifiers::default()
                };
                w.dispatch_event(
                    PlatformInput::ModifiersChanged(gpui::ModifiersChangedEvent {
                        modifiers,
                        ..Default::default()
                    }),
                    cx,
                );
            })
            .unwrap();
        handle
            .read_with(cx, |app, _| {
                assert_eq!(app.grid_link, modified, "modifier missed over grid")
            })
            .unwrap();
    };
    change_modifier(cx, true);
    change_modifier(cx, false);
    // Restoring a released modifier must not re-arm the cancelled press.
    change_modifier(cx, true);
    pointer(cx, 2.5, true, true, false);
    change_modifier(cx, false);
    change_modifier(cx, true);
    pointer(cx, 2.5, false, true, false);
    draw(cx);
    check(cx, "book.txt", 42, 1);
    change_modifier(cx, false);
    click(cx, 20.25, true, false);
    handle
        .update(cx, |app, w, _| {
            assert!(
                app.terminal_focus.is_focused(w),
                "a miss did not focus the terminal"
            )
        })
        .unwrap();
    click(cx, 1.25, false, false);
    click(cx, 1.25, true, true);
    click(cx, -0.4, true, false);
    click(cx, 20.25, true, false);
    check(cx, "book.txt", 42, 1);
    // The terminal can advance between the paint and the mouse press.
    show(cx, NEW);
    click(cx, 1.25, true, false);
    check(cx, "book.txt", 42, 1);
    draw(cx);
    pointer(cx, 1.25, true, true, false);
    check(cx, "book.txt", 42, 1);
    show(cx, FROM);
    draw(cx);
    pointer(cx, 1.25, false, true, false);
    check(cx, "book.txt", 42, 1);
    pointer(cx, 1.25, true, true, false);
    pointer(cx, 8.25, false, true, false);
    check(cx, "book.txt", 42, 1);
    let drag = |cx: &mut AsyncApp, x| {
        let position = point(cx, x);
        AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| {
                let modifiers = gpui::Modifiers::secondary_key(cx);
                w.dispatch_event(
                    PlatformInput::MouseMove(gpui::MouseMoveEvent {
                        position,
                        modifiers,
                        pressed_button: Some(gpui::MouseButton::Left),
                    }),
                    cx,
                );
            })
            .unwrap();
    };
    pointer(cx, 1.25, true, true, false);
    drag(cx, 8.25);
    pointer(cx, 1.25, false, true, false);
    check(cx, "book.txt", 42, 1);
    // Trackpads can move slightly during a click.
    pointer(cx, 10.25, true, true, false);
    drag(cx, 10.25);
    drag(cx, 10.30);
    pointer(cx, 10.32, false, true, false);
    draw(cx);
    draw(cx);
    check(cx, "other.txt", 1, 2);
    handle
        .update(cx, |app, w, cx| {
            assert!(app.document.focused(w, cx));
            app.act(Command::Files(files::Command::LocationBack), w, cx);
        })
        .unwrap();
    check(cx, "book.txt", 42, 1);
    click(cx, 10.25, true, false);
    draw(cx);
    check(cx, "other.txt", 1, 2);
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Files(files::Command::LocationBack), w, cx)
        })
        .unwrap();
    check(cx, "book.txt", 42, 1);
    show(cx, "../outside.rs:1");
    handle
        .update(cx, |app, _, _| {
            let t = app.work_mut().shell_mut().unwrap();
            t.selected.press(t.parser.screen(), (0, 5), true);
            t.selected.release();
        })
        .unwrap();
    draw(cx);
    click(cx, 4.25, true, false);
    check(cx, "book.txt", 42, 1);
    handle
        .update(cx, |app, _, _| {
            let t = app.work_mut().shell_mut().unwrap();
            assert_eq!(t.selected.copy(t.parser.screen_mut()).unwrap(), "outside");
            t.selected.clear();
        })
        .unwrap();
    eprintln!(
        "Diagnostic clicks passed. Checked changed output, modifiers, focus, Back and selection."
    );
}

async fn terminal_sessions(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp),
) {
    use std::time::{Duration, Instant};
    let (first, second) = handle
        .update(cx, |app, w, cx| {
            let first = app.work().terminals.current().unwrap();
            let target = app.output_target(cx);
            app.act(Command::Commands, w, cx);
            app.field.set("New terminal", (6, "Find"), 12, "", cx);
            app.update_picker(0, w, cx);
            assert_eq!(
                app.picker.as_ref().unwrap().total,
                1,
                "Missing New terminal command"
            );
            app.choose(w, cx);
            assert!(app.work().panel && app.terminal_focus.is_focused(w));
            let second = app.work().terminals.current().unwrap();
            assert_ne!(first, second);
            assert!(
                target != app.output_target(cx),
                "the first shell still owns this output"
            );
            let mark = app.work().shell().unwrap().mark.clone();
            mark.borrow_mut().text = "編".into();
            app.act(Command::Terminal(terminal::Command::Select(first)), w, cx);
            assert_eq!(app.work().terminals.current(), Some(second));
            mark.borrow_mut().text.clear();
            app.act(Command::Terminal(terminal::Command::Close(first)), w, cx);
            assert!(!app.confirming);
            assert!(!app.terminal_action_current(&terminal::Command::Interrupt(first), w));
            let draft = app.editor.text();
            let shell = app.work_mut().shell_mut().unwrap();
            shell.parser.process(b"\x1b[2J\x1b[Hother tab");
            shell.selected.press(shell.parser.screen(), (0, 0), false);
            shell.selected.drag(shell.parser.screen(), (0, 7));
            shell.selected.release();
            app.act(
                Command::Terminal(terminal::Command::AddOutput(target)),
                w,
                cx,
            );
            assert_eq!(draft, app.editor.text());
            assert!(app.work().shell().unwrap().selected.range().is_some());
            (first, second)
        })
        .unwrap();
    draw(cx);
    super::step("Terminal panes");
    exercise_pair(handle, cx, &draw, first, second).await;
    draw(cx);
    let buttons = TABS.take();
    assert_eq!(buttons.len(), 4, "two tabs, new and close");
    handle
        .update(cx, |app, w, cx| {
            app.send_keys(b"exit 17\r", w, cx);
        })
        .unwrap();
    click(handle, cx, buttons[0]);
    let end = Instant::now() + Duration::from_secs(8);
    while handle
        .read_with(cx, |app, _| {
            assert_eq!(app.work().terminals.current(), Some(first));
            app.work()
                .terminals
                .list()
                .any(|(_, id, running)| id == second && running)
        })
        .unwrap()
    {
        assert!(Instant::now() < end, "hidden shell not drained");
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
    }
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Terminal(terminal::Command::Select(second)), w, cx);
            assert_eq!(app.work().shell().unwrap().exit, Some(17));
            assert!(app.work().busy(), "the first terminal is still running");
            app.act(Command::Terminal(terminal::Command::Restart(second)), w, cx);
            let next = app.work().terminals.current();
            assert_ne!(next, Some(second));
            assert_eq!(app.work().terminals.label(next.unwrap()), Some("Server"));
            app.act(
                Command::Terminal(terminal::Command::SetName(second, "stale".into())),
                w,
                cx,
            );
            assert_eq!(app.work().terminals.label(next.unwrap()), Some("Server"));
            app.act(Command::Terminal(terminal::Command::Close(second)), w, cx);
            assert!(!app.confirming && app.work().terminals.current() == next);
        })
        .unwrap();
    for n in [2, 3] {
        draw(cx);
        let buttons = TABS.take();
        assert_eq!(buttons.len(), n + 2);
        click(handle, cx, buttons[n]);
    }
    let last = handle
        .update(cx, |app, w, cx| {
            let id = app.work().terminals.current().unwrap();
            assert!(app.work().terminals.full());
            app.act(
                Command::Terminal(terminal::Command::New(app.index, Some(id))),
                w,
                cx,
            );
            assert_eq!(app.work().terminals.current(), Some(id));
            let t = app.work_mut().shell_mut().unwrap();
            t.parser.process(b"\x1b[2J\x1b[Hfour terminal tabs");
            t.selected.press(t.parser.screen(), (0, 0), false);
            t.selected.drag(t.parser.screen(), (0, 5));
            t.selected.release();
            id
        })
        .unwrap();
    draw(cx);
    let buttons = TABS.take();
    assert_eq!(buttons.len(), 5, "four tabs and close");
    let previous = handle
        .update(cx, |app, _, cx| {
            let previous = app.text_size;
            app.set_text_size(crate::theme::TextSize::read(150).unwrap());
            cx.notify();
            previous
        })
        .unwrap();
    draw(cx);
    handle
        .update(cx, |app, _, cx| {
            let t = app.work_mut().shell_mut().unwrap();
            t.parser.process(b"\x1b[2J\x1b[Htab layout");
            t.selected.press(t.parser.screen(), (0, 0), false);
            t.selected.drag(t.parser.screen(), (0, 4));
            t.selected.release();
            cx.notify();
        })
        .unwrap();
    OPEN.take();
    draw(cx);
    let enlarged = TABS.take();
    assert_eq!(enlarged.len(), 5);
    let open = OPEN.take().unwrap();
    assert!(
        enlarged.last().unwrap().right() <= open.left(),
        "tabs cover selection controls"
    );
    assert!(enlarged.iter().all(|item| item.size.width >= gpui::px(20.)));
    handle
        .update(cx, |app, _, cx| {
            app.set_text_size(previous);
            cx.notify();
        })
        .unwrap();
    draw(cx);
    #[cfg(feature = "window-trial")]
    for allow in [false, true] {
        draw(cx);
        click(handle, cx, TABS.take()[4]);
        handle
            .read_with(cx, |app, _| assert!(app.confirming))
            .unwrap();
        draw(cx);
        if allow {
            list_key(handle, cx, "tab");
        }
        list_key(handle, cx, "enter");
        crate::window_trial::interaction::wait_for_answer(handle, cx).await;
        handle
            .read_with(cx, |app, _| {
                assert_eq!(app.work().terminals.current() == Some(last), !allow);
                assert_eq!(
                    app.work().terminals.list().count(),
                    if allow { 3 } else { 4 }
                );
                assert!(app.work().busy());
            })
            .unwrap();
    }
    #[cfg(feature = "window-trial")]
    {
        handle
            .update(cx, |app, w, cx| {
                app.act(Command::Terminal(terminal::Command::Toggle), w, cx);
                assert!(!app.work().panel);
                app.act(Command::Commands, w, cx);
                app.field.set("Close terminal", (6, "Find"), 14, "", cx);
                app.update_picker(0, w, cx);
                assert_eq!(app.picker.as_ref().unwrap().total, 1);
                app.choose(w, cx);
                assert!(app.confirming);
            })
            .unwrap();
        draw(cx);
        list_key(handle, cx, "tab");
        list_key(handle, cx, "enter");
        crate::window_trial::interaction::wait_for_answer(handle, cx).await;
        handle
            .update(cx, |app, w, cx| {
                assert_eq!(app.work().terminals.list().count(), 2);
                assert!(
                    !app.work().panel,
                    "closing a hidden terminal opened the panel"
                );
                assert!(!app.terminal_focus.is_focused(w));
                app.show_terminal(w, cx);
            })
            .unwrap();
    }
    #[cfg(not(feature = "window-trial"))]
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.work().terminals.current(), Some(last))
        })
        .unwrap();
    eprintln!(
        "Terminal tabs passed. Checked hidden exit, restart, stale actions, IME, capacity and busy state."
    );
}

async fn exercise_pair(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    draw: &impl Fn(&mut AsyncApp),
    first: u64,
    second: u64,
) {
    use gpui::{ScrollDelta, ScrollEvent, point, px};
    let (sidebar, zoom) = handle
        .update(cx, |app, w, cx| {
            let prev = (app.layout.sidebar, app.text_size);
            app.layout.sidebar = false;
            app.set_text_size(crate::theme::TextSize::read(85).unwrap());
            app.act(Command::Commands, w, cx);
            app.field
                .set("Rename terminal", (8, "Search commands"), 15, "", cx);
            app.choose(w, cx);
            assert!(app.names_terminal(second));
            app.field.set(
                "overly long name for a terminal",
                (29, "Terminal name"),
                0,
                "",
                cx,
            );
            app.choose(w, cx);
            assert!(app.picker.is_some());
            app.field.set("Server", (29, "Terminal name"), 6, "", cx);
            app.act(
                Command::Terminal(terminal::Command::SetName(second, "Old".into())),
                w,
                cx,
            );
            assert!(app.picker.is_some());
            app.choose(w, cx);
            assert_eq!(app.work().terminals.label(second), Some("Server"));
            assert!(app.terminal_focus.is_focused(w));
            app.act(Command::Commands, w, cx);
            app.field
                .set("Show terminal 1 beside", (8, "Search commands"), 0, "", cx);
            app.choose(w, cx);
            assert_eq!(app.work().terminals.pair(), Some([second, first]));
            assert_eq!(app.work().terminals.current(), Some(first));
            app.act(
                Command::Terminal(terminal::Command::Split(first, None)),
                w,
                cx,
            );
            assert_eq!(app.work().terminals.list().count(), 2);
            prev
        })
        .unwrap();
    draw(cx);
    let panes = PANES.take();
    assert_eq!(panes.len(), 3);
    assert!((panes[0].size.width - panes[2].size.width).abs() <= px(1.));
    let before = handle
        .update(cx, |app, _, _| {
            let left = app.work_mut().terminals.partner_mut().unwrap();
            left.parser.process(&b"server\r\n".repeat(60));
            let size = left.parser.screen().size();
            let right = app.work().shell().unwrap();
            assert_eq!(size, right.parser.screen().size());
            assert!(app.grid_origin.get().x >= panes[2].left());
            right.mark.borrow_mut().text = "編".into();
            right.parser.screen().scrollback()
        })
        .unwrap();
    click(handle, cx, panes[0]);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(
                app.work().terminals.current(),
                Some(first),
                "switched during composition"
            );
            app.work().shell().unwrap().mark.borrow_mut().text.clear();
        })
        .unwrap();
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| {
            w.dispatch_event(
                PlatformInput::Scroll(ScrollEvent {
                    position: panes[0].center(),
                    delta: ScrollDelta::Pixels(point(px(0.), px(124.))),
                    ..Default::default()
                }),
                cx,
            );
        })
        .unwrap();
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.work().terminals.current(), Some(first));
            assert_eq!(
                app.work().shell().unwrap().parser.screen().scrollback(),
                before
            );
            assert!(
                app.work()
                    .terminals
                    .partner_shell()
                    .unwrap()
                    .parser
                    .screen()
                    .scrollback()
                    > 0
            );
        })
        .unwrap();
    click(handle, cx, panes[0]);
    draw(cx);
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.work().terminals.current(), Some(second));
            assert!(app.grid_origin.get().x < panes[0].right());
            assert!(app.terminal_focus.is_focused(w));
            assert!(!app.terminal_action_current(&terminal::Command::Interrupt(first), w));
            assert!(app.terminal_action_current(&terminal::Command::Interrupt(second), w));
            app.act(
                Command::Terminal(terminal::Command::Single(first, second)),
                w,
                cx,
            );
            assert_eq!(app.work().terminals.pair(), Some([second, first]));
            app.layout.sidebar = true;
            app.set_text_size(crate::theme::TextSize::read(150).unwrap());
            cx.notify();
        })
        .unwrap();
    PANES.take();
    draw(cx);
    assert!(PANES.take().is_empty());
    handle
        .update(cx, |app, _, cx| {
            app.layout.sidebar = false;
            app.set_text_size(crate::theme::TextSize::read(85).unwrap());
            cx.notify();
        })
        .unwrap();
    draw(cx);
    assert_eq!(PANES.take().len(), 3);
    handle
        .update(cx, |app, w, cx| {
            app.act(
                Command::Terminal(terminal::Command::Single(second, first)),
                w,
                cx,
            );
            assert!(app.work().terminals.pair().is_none());
            assert_eq!(app.work().terminals.list().count(), 2);
            app.act(Command::Commands, w, cx);
            app.field
                .set("Split terminal", (8, "Search commands"), 0, "", cx);
            app.choose(w, cx);
            assert_eq!(app.work().terminals.list().count(), 3);
            assert_eq!(app.work().terminals.partner(), Some(second));
            app.act(Command::Commands, w, cx);
            app.field.set(
                "Focus other terminal pane",
                (8, "Search commands"),
                0,
                "",
                cx,
            );
            app.choose(w, cx);
            assert_eq!(app.work().terminals.current(), Some(second));
            app.act(Command::Find(find::Command::Output), w, cx);
            assert!(app.find.output.is_some());
        })
        .unwrap();
    PANES.take();
    draw(cx);
    assert!(PANES.take().is_empty(), "snapshot must replace both panes");
    let new = handle
        .update(cx, |app, w, cx| {
            app.act(Command::Find(find::Command::Close), w, cx);
            app.work().terminals.partner().unwrap()
        })
        .unwrap();
    draw(cx);
    // Dispatch the first key after the click without waiting for a new frame.
    click(handle, cx, PANES.take()[2]);
    for key in ["e", "x", "i", "t", "space", "2", "3", "enter"] {
        list_key(handle, cx, key);
    }
    let end = std::time::Instant::now() + std::time::Duration::from_secs(8);
    while handle
        .read_with(cx, |app, _| {
            assert_eq!(app.work().terminals.current(), Some(new));
            assert!(app.work().terminals.partner_shell().unwrap().running());
            app.work().shell().unwrap().running()
        })
        .unwrap()
    {
        assert!(std::time::Instant::now() < end, "split shell did not exit");
        cx.background_executor()
            .timer(std::time::Duration::from_millis(20))
            .await;
    }
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.work().shell().unwrap().exit, Some(23));
            app.act(Command::Terminal(terminal::Command::Close(new)), w, cx);
            assert_eq!(app.work().terminals.current(), Some(second));
            assert!(app.work().terminals.pair().is_none());
            app.layout.sidebar = sidebar;
            app.set_text_size(zoom);
            cx.notify();
        })
        .unwrap();
    eprintln!(
        "Terminal panes passed. Checked names, keyboard input, pointer focus, composition, wheel, zoom, snapshot and close."
    );
}
