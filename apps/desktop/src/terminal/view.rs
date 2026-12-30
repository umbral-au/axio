//! The panel with the tabs, the shell's screen and what a pointer or a key does there.
use super::*;
use crate::Command;
use crate::theme::*;
use crate::ui::{Icon, button, clamp_height, column, icon, mono_family, muted, name, row};
use gpui::{AnyElement, FontWeight, Role, Toggled, canvas, div, rgb};

const NOTHING_RAN: &str = crate::keys::hint(
    "Nothing ran. Return came right after a click on an answer. Press it again.",
    "Nothing ran. Enter came right after a click on an answer. Press it again.",
);

pub(crate) fn grid_size(
    width: gpui::Pixels,
    height: gpui::Pixels,
    cell: gpui::Size<gpui::Pixels>,
) -> (u16, u16) {
    (
        ((height - px(48.)) / cell.height).clamp(2., 120.) as u16,
        (width / cell.width).clamp(25., 320.) as u16,
    )
}

pub(crate) fn terminal_cell(cx: &App, scale: f32) -> gpui::Size<gpui::Pixels> {
    let system = cx.text_system();
    let font = system.resolve_font(&gpui::font(mono_family()));
    let font_size = px(13.) * scale;
    let width = system
        .advance(font, font_size, '0')
        .map_or(px(8.) * scale, |s| s.width);
    let height = system.ascent(font, font_size) + system.descent(font, font_size).abs();
    size(
        width.max(px(1.)),
        px(f32::from(height).max(18. * scale).ceil()),
    )
}

struct ResizeTerminal;

fn ansi_color(color: vt100::Color, base: gpui::Rgba) -> gpui::Rgba {
    const PALETTE: [u32; 16] = [
        0x282c36, 0xff8895, 0x81dcb1, 0xe7c075, 0x78aaff, 0xcba4ff, 0x72d6e3, 0xdadfe8, 0x8590a7,
        0xffa8a5, 0xa7f2ca, 0xffda89, 0x98c0ff, 0xe1bfff, 0xadf4f5, 0xffffff,
    ];
    rgb(match color {
        vt100::Color::Default => return base,
        vt100::Color::Rgb(r, g, b) => (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b),
        vt100::Color::Idx(n) if n < 16 => PALETTE[n as usize],
        vt100::Color::Idx(n) if n >= 232 => u32::from(8 + (n - 232) * 10) * 0x010101,
        vt100::Color::Idx(n) => {
            let c = |k: u8| if k == 0 { 0 } else { 55 + 40 * u32::from(k) };
            let v = n - 16;
            c(v / 36) << 16 | c(v / 6 % 6) << 8 | c(v % 6)
        }
    })
}

pub(super) fn terminal_line(
    screen: &vt100::Screen,
    y: u16,
    focused: bool,
    selection: Option<terminal::Selection>,
) -> gpui::StyledText {
    let mut s = String::new();
    let mut styles: Vec<(std::ops::Range<usize>, gpui::HighlightStyle)> = Vec::new();
    let cursor = screen.cursor_position();
    for x in 0..screen.size().1.get() {
        let Some(c) = screen.cell(y, x) else { continue };
        if c.is_wide_continuation() {
            continue;
        }
        let from = s.len();
        s.push_str(if c.has_contents() { c.contents() } else { " " });
        let mut fg = ansi_color(c.fgcolor(), TEXT_TERMINAL);
        let mut bg = ansi_color(c.bgcolor(), SURFACE_TERMINAL);
        if c.inverse() {
            std::mem::swap(&mut fg, &mut bg);
        }
        if selection.is_some_and(|sel| sel.contains(screen, (y, x))) {
            fg = ACTION_PRIMARY_TEXT;
            bg = ACTION_PRIMARY;
        } else if focused && screen.scrollback() == 0 && !screen.hide_cursor() && cursor == (y, x) {
            fg = SURFACE_TERMINAL;
            bg = STATUS_INFO_FG;
        }
        let style = gpui::HighlightStyle {
            color: Some(fg.into()),
            background_color: Some(bg.into()),
            font_weight: c.bold().then_some(FontWeight::BOLD),
            ..Default::default()
        };
        if let Some((range, prev)) = styles.last_mut()
            && *prev == style
        {
            range.end = s.len();
        } else {
            styles.push((from..s.len(), style));
        }
    }
    gpui::StyledText::new(s).with_highlights(styles)
}

impl Terminals {
    // A key held since a list opened a new shell must not submit the
    // command that was just typed there.
    fn accepts_key(&mut self, id: u64, event: &gpui::KeyDownEvent, down: question::Down) -> bool {
        let key = event.keystroke.key.as_str();
        // An uncertain press must not run a command Axio put at the prompt.
        if key == "enter" && down == question::Down::Unsure && self.command_waiting() {
            self.last_key = None;
            return false;
        }
        if event.is_held || key == "enter" && down == question::Down::Held {
            return self
                .last_key
                .as_ref()
                .is_some_and(|(tab, last)| *tab == id && last == key);
        }
        self.last_key = Some((id, key.to_owned()));
        true
    }

    // A click on an answer that came too early leaves the keyboard here, and
    // the Return after it was meant for the answer. Its repeats run nothing
    // later either.
    fn refuses_return(&mut self, event: &gpui::KeyDownEvent, answer_pressed: bool) -> bool {
        let refuses = answer_pressed && event.keystroke.key == "enter";
        if refuses {
            self.last_key = None;
        }
        refuses
    }
}

impl Axio {
    pub(crate) fn terminal_panel(
        &self,
        height: gpui::Pixels,
        width: gpui::Pixels,
        window: &Window,
        cx: &mut Context<Self>,
        grid: &mut Option<std::rc::Rc<Frame>>,
    ) -> AnyElement {
        let shell = self.work().shell().unwrap();
        let id = self.work().terminals.current().unwrap();
        let screen = shell.parser.screen();
        let focused = self.terminal_focus.is_focused(window) && shell.running();
        let composing = shell.mark.borrow().text.clone();
        let open = |cx: &mut Context<Self>| {
            let label = if width >= px(760.) * self.text_size.factor() {
                "Open location"
            } else {
                ""
            };
            button(
                "open-output",
                label,
                Icon::Location,
                Command::Terminal(terminal::Command::OpenOutput(self.output_target(cx))),
                cx,
            )
            .aria_label("Open selected terminal location in the project editor")
        };
        let add = |cx: &mut Context<Self>| {
            let label = if width >= px(640.) * self.text_size.factor() {
                "Add to draft"
            } else {
                ""
            };
            button(
                "add-output",
                label,
                Icon::Chat,
                Command::Terminal(terminal::Command::AddOutput(self.output_target(cx))),
                cx,
            )
            .aria_label("Add selected terminal output to the draft")
        };
        let compact = width < px(610.) * self.text_size.factor();
        let tabs = &self.work().terminals;
        let room = width / self.text_size.factor();
        let named = tabs
            .list()
            .filter(|(_, tab, _)| tabs.label(*tab).is_some())
            .count();
        let show_names = named > 0 && room >= px(840. + 80. * named as f32);
        let mut switches = row().flex_shrink_0().gap(px(2.));
        for (n, tab, running) in tabs.list() {
            let shell = tabs.shell_name(tab);
            let state = if running { shell } else { "exited" };
            let name = tabs
                .label(tab)
                .map_or_else(|| n.to_string(), |label| format!("{n} · {label}"));
            let label = if show_names {
                name.clone()
            } else if !compact && tabs.list().count() == 1 && named == 0 {
                format!("{shell} {n}")
            } else {
                n.to_string()
            };
            switches = switches.child(
                button(
                    ("shell", tab),
                    label,
                    None,
                    Command::Terminal(terminal::Command::Select(tab)),
                    cx,
                )
                .max_w(px(110.) * self.text_size.factor())
                .aria_label(format!("Terminal {name}, {state}"))
                .aria_toggled(if tab == id {
                    Toggled::True
                } else {
                    Toggled::False
                })
                .px(px(6.))
                .when(tab == id, |s| s.bg(SURFACE_SELECTED))
                .when(!running, |s| s.text_color(TEXT_MUTED)),
            );
        }
        if !tabs.full() {
            switches = switches.child(
                button(
                    "new-terminal",
                    "+",
                    None,
                    Command::Terminal(terminal::Command::New(self.index, Some(id))),
                    cx,
                )
                .aria_label("New terminal")
                .px(px(6.)),
            );
        }
        switches = switches.child(
            button(
                "close-terminal",
                "",
                Icon::Close,
                Command::Terminal(terminal::Command::Close(id)),
                cx,
            )
            .aria_label("Close current terminal")
            .px(px(4.)),
        );
        #[cfg(feature = "navigation-trial")]
        let switches = switches.on_children_prepainted(runner::terminal_tabs);
        let mut title = row()
            .px(px(12.))
            .h(px(40.))
            .flex_shrink_0()
            .gap(px(if compact { 5. } else { 7. }))
            .child(icon(Icon::Terminal))
            .child(switches)
            .when(
                room >= px(760.) && shell.selected.range().is_none() && !shell.selected.lost(),
                |s| {
                    let s = if let Some(other) = tabs.partner() {
                        s.child(
                            button(
                                "unsplit-terminal",
                                "Unsplit",
                                None,
                                Command::Terminal(terminal::Command::Single(id, other)),
                                cx,
                            )
                            .aria_label("Unsplit terminal and keep both tabs"),
                        )
                    } else if !tabs.full()
                        && split_width(width, terminal_cell(cx, self.text_size.factor())).is_some()
                    {
                        s.child(
                            button(
                                "split-terminal",
                                "Split",
                                None,
                                Command::Terminal(terminal::Command::Split(id, None)),
                                cx,
                            )
                            .aria_label("Split terminal with a new shell"),
                        )
                    } else {
                        s
                    };
                    s.child(
                        button(
                            "rename-terminal",
                            "Rename",
                            None,
                            Command::Terminal(terminal::Command::Rename(id)),
                            cx,
                        )
                        .aria_label("Rename current terminal"),
                    )
                },
            )
            .when(focused && !composing.is_empty(), |s| {
                s.child(muted(composing).text_color(STATUS_INFO_FG).truncate())
            })
            .child(
                muted(match shell.exit {
                    _ if self.grid_link => {
                        keys::hint("⌘-click to open location", "Ctrl-click to open location")
                            .to_owned()
                    }
                    Some(code) => format!("Exited {code}"),
                    None if shell.selected.lost() => "Selection changed · select again".to_owned(),
                    None if screen.scrollback() > 0 => format!("{} lines up", screen.scrollback()),
                    None if tabs.pair().is_some()
                        && split_width(width, terminal_cell(cx, self.text_size.factor()))
                            .is_none() =>
                    {
                        "Widen to show both panes".to_owned()
                    }
                    None => tabs
                        .label(id)
                        .map(str::to_owned)
                        .unwrap_or_else(|| name(&self.project().root)),
                })
                .truncate(),
            )
            .child(div().flex_1());
        if let Some(reader) = &self.find.output {
            let controls = row();
            #[cfg(feature = "navigation-trial")]
            let controls = controls.on_children_prepainted(runner::snapshot_controls);
            return column()
                .h(height)
                .w_full()
                .flex_shrink_0()
                .bg(SURFACE_SUNKEN)
                .border_t_2()
                .border_color(FOCUS_RING)
                .child(
                    controls
                        .h(px(40.))
                        .px(px(10.))
                        .gap(px(6.))
                        .flex_shrink_0()
                        .child(icon(Icon::Terminal))
                        .child(
                            muted(if shell.running() {
                                "Snapshot · shell running"
                            } else {
                                "Snapshot · exited"
                            })
                            .truncate(),
                        )
                        .child(div().flex_1())
                        .child(open(cx))
                        .child(add(cx))
                        .child(button(
                            "refresh-output",
                            "Refresh",
                            Icon::Reload,
                            Command::Find(find::Command::Output),
                            cx,
                        ))
                        .child(button(
                            "live-output",
                            "Back to shell",
                            Icon::Terminal,
                            Command::Find(find::Command::Close),
                            cx,
                        )),
                )
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .key_context("TerminalReader")
                        .child(reader.view.clone()),
                )
                .into_any_element();
        }
        title = title
            .when(
                shell.selected.range().is_some() || shell.selected.lost(),
                |s| s.child(open(cx)).child(add(cx)),
            )
            .child(
                button(
                    "find-output",
                    if compact { "" } else { "Find" },
                    Icon::Search,
                    Command::Find(find::Command::Output),
                    cx,
                )
                .aria_label("Find and copy terminal output"),
            )
            .child(if shell.running() {
                button(
                    "int",
                    if compact { "" } else { "Interrupt" },
                    Icon::Stop,
                    Command::Terminal(terminal::Command::Interrupt(id)),
                    cx,
                )
                .aria_label("Interrupt the current command")
            } else {
                button(
                    "newsh",
                    if compact { "" } else { "Restart" },
                    Icon::Reload,
                    Command::Terminal(terminal::Command::Restart(id)),
                    cx,
                )
                .aria_label("Restart this shell")
            })
            .child(
                button(
                    "max",
                    "",
                    Icon::Expand,
                    Command::Terminal(terminal::Command::Expand),
                    cx,
                )
                .aria_label(if self.work().expanded {
                    "Restore split"
                } else {
                    "Expand terminal"
                }),
            )
            .child(
                button(
                    "hide-term",
                    "",
                    Icon::Down,
                    Command::Terminal(terminal::Command::Toggle),
                    cx,
                )
                .aria_label("Hide terminal"),
            );
        #[cfg(feature = "navigation-trial")]
        if shell.selected.range().is_some() {
            title = title.on_children_prepainted(runner::grid_controls);
        }
        let cell = terminal_cell(cx, self.text_size.factor());
        let origin = self.grid_origin.clone();
        let live = move |app: &Axio| {
            app.work().panel
                && app.find.output.is_none()
                && app.work().terminals.current() == Some(id)
        };
        let app = cx.weak_entity();
        let focus = self.terminal_focus.clone();
        let mark = shell.mark.clone();
        let (y, x) = screen.cursor_position();
        let (rows, cols) = screen.size();
        let locate = move |app: &Axio, position: gpui::Point<gpui::Pixels>| {
            let delta = position - app.grid_origin.get();
            (
                ((delta.y / cell.height) as u16).min(rows.get() - 1),
                ((delta.x / cell.width) as u16).min(cols.get() - 1),
            )
        };
        let mut layouts = Vec::with_capacity(usize::from(rows.get()));
        let lines = (0..rows.get())
            .map(|y| {
                let line = terminal_line(screen, y, focused, shell.selected.range());
                layouts.push(line.layout().clone());
                div()
                    .h(cell.height)
                    .flex_shrink_0()
                    .whitespace_nowrap()
                    .child(line)
            })
            .collect::<Vec<_>>();
        let frame = std::rc::Rc::new(Frame::new(self, layouts, cx));
        let down = frame.clone();
        let hover = frame.clone();
        *grid = Some(frame.clone());
        let content = column()
            .id(("terminal-grid", id))
            .track_focus(&self.terminal_focus)
            // Tab goes to the shell here, so ⌃Tab is the way out.
            .key_context("Terminal TerminalGrid")
            .role(Role::Terminal)
            .aria_label("Project shell")
            .when(window.is_a11y_active(), |s| s.aria_value(screen.contents()))
            .flex_1()
            .px(px(13.))
            .overflow_hidden()
            .font_family(mono_family())
            .text_size(type_size(13.))
            .line_height(cell.height)
            .cursor_text()
            .when(self.grid_link, |s| s.cursor_pointer())
            .on_hover(cx.listener(|app, over: &bool, _, cx| {
                if !*over && app.grid_link {
                    app.grid_link = false;
                    cx.notify();
                }
            }))
            .child(
                canvas(
                    move |bounds, _, _| origin.set(bounds.origin),
                    move |b, _, w, cx| {
                        if focused {
                            let caret = Bounds::new(
                                gpui::point(
                                    b.origin.x + cell.width * f32::from(x),
                                    b.origin.y + cell.height * f32::from(y),
                                ),
                                cell,
                            );
                            w.handle_input(
                                &focus,
                                terminal::composition::Input {
                                    app: app.clone(),
                                    mark: mark.clone(),
                                    caret,
                                },
                                cx,
                            );
                        }
                    },
                )
                .w_full()
                .h(px(0.)),
            )
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |app, e: &gpui::MouseDownEvent, window, cx| {
                    if !live(app) {
                        return;
                    }
                    app.grid_press = None;
                    if e.modifiers == gpui::Modifiers::secondary_key(cx) {
                        if e.click_count == 1 {
                            app.grid_press = down.press(app, e.position, cx);
                        }
                        if e.click_count != 1 || app.grid_press.is_some() {
                            window.prevent_default();
                            cx.stop_propagation();
                            return;
                        }
                    }
                    let at = locate(app, e.position);
                    if let Some(t) = app.work_mut().shell_mut() {
                        t.selected.press(t.parser.screen(), at, e.click_count >= 2);
                    }
                    window.focus(&app.terminal_focus, cx);
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |app, e: &gpui::MouseMoveEvent, _, cx| {
                if !live(app) {
                    return;
                }
                if !e.dragging() {
                    hover.hover(app, e.position, e.modifiers, cx);
                    return;
                }
                if let Some(press) = &app.grid_press {
                    if e.modifiers != gpui::Modifiers::secondary_key(cx) || !press.near(e.position)
                    {
                        app.grid_press = None;
                    }
                    return;
                }
                let at = locate(app, e.position);
                if let Some(t) = app.work_mut().shell_mut()
                    && t.selected.drag(t.parser.screen(), at)
                {
                    cx.notify();
                }
            }))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(move |app, e: &gpui::MouseUpEvent, window, cx| {
                    if !live(app) {
                        return;
                    }
                    if let Some(press) = app.grid_press.take() {
                        window.prevent_default();
                        cx.stop_propagation();
                        if e.modifiers == gpui::Modifiers::secondary_key(cx)
                            && frame
                                .press(app, e.position, cx)
                                .is_some_and(|up| press.matches(&up))
                        {
                            app.act(press.command(), window, cx);
                        }
                        return;
                    }
                    if let Some(t) = app.work_mut().shell_mut() {
                        t.selected.release();
                    }
                }),
            )
            .on_mouse_up_out(
                gpui::MouseButton::Left,
                cx.listener(move |app, _, _, _| {
                    if !live(app) {
                        return;
                    }
                    app.grid_press = None;
                    if let Some(t) = app.work_mut().shell_mut() {
                        t.selected.release();
                    }
                }),
            )
            .on_key_down(cx.listener(move |app, e: &gpui::KeyDownEvent, window, cx| {
                let pressed = question::answer_pressed(cx);
                if live(app) && app.work_mut().terminals.refuses_return(e, pressed) {
                    if question::went_down(e, cx) != question::Down::Held {
                        app.say_quietly(NOTHING_RAN);
                        cx.notify();
                    }
                    cx.stop_propagation();
                    return;
                }
                if !live(app)
                    || !app
                        .work_mut()
                        .terminals
                        .accepts_key(id, e, question::went_down(e, cx))
                {
                    cx.stop_propagation();
                    return;
                }
                if let Some(t) = app.work_mut().shell_mut()
                    && !t.mark.borrow().text.is_empty()
                {
                    if e.keystroke.key == "escape"
                        || (e.keystroke.modifiers.control && e.keystroke.key == "c")
                    {
                        t.mark = Default::default();
                        cx.notify();
                        cx.stop_propagation();
                    }
                    return;
                }
                if let Some(t) = app.work_mut().shell_mut()
                    && t.scroll_key(&e.keystroke)
                {
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                if let Some(bytes) = app.work().shell().and_then(|t| t.key_bytes(&e.keystroke)) {
                    app.send_keys(&bytes, window, cx);
                    cx.stop_propagation();
                }
            }))
            .on_action(cx.listener(|app, _: &SelectAll, window, cx| {
                app.act(Command::Find(find::Command::SelectOutput), window, cx)
            }))
            .on_action(cx.listener(|app, _: &Paste, window, cx| {
                let Some(t) = app.work().shell() else {
                    return;
                };
                let bytes = cx
                    .read_from_clipboard()
                    .and_then(|item| item.text())
                    .ok_or("The clipboard has no text. Copy some text, then paste again.")
                    .and_then(|text| {
                        let composing = !t.mark.borrow().text.is_empty();
                        terminal::paste_bytes(&text, composing, t.parser.screen())
                    });
                match bytes {
                    Ok(bytes) => app.send_keys(&bytes, window, cx),
                    Err(reason) => {
                        app.fail(reason);
                        cx.notify();
                    }
                }
            }))
            .on_action(cx.listener(|app, _: &Copy, _, cx| {
                if let Some(t) = app.work_mut().shell_mut() {
                    match t.selected.copy(t.parser.screen_mut()) {
                        Ok(text) => cx.write_to_clipboard(gpui::ClipboardItem::new_string(text)),
                        Err(reason) => {
                            app.fail(reason);
                            cx.notify();
                        }
                    }
                }
            }))
            .on_scroll(cx.listener(move |app, e: &gpui::ScrollEvent, _, cx| {
                if !live(app) {
                    return;
                }
                app.grid_press = None;
                let dy = f32::from(e.delta.pixel_delta(cell.height).y);
                if let Some(t) = app.work_mut().shell_mut()
                    && t.scroll_pixels(dy, cell.height.into())
                {
                    app.grid_link = false;
                    cx.notify();
                }
            }))
            .children(lines);
        let content =
            self.terminal_panes(content.into_any_element(), width, height, cell, window, cx);
        column()
            .w_full()
            .h(height)
            .flex_shrink_0()
            .bg(SURFACE_TERMINAL)
            .border_t_2()
            .border_color(if self.terminal_focus.is_focused(window) {
                FOCUS_RING
            } else {
                BORDER_DEFAULT
            })
            .when(!self.work().expanded, |panel| {
                panel.child(
                    div()
                        .id("resize-terminal")
                        .w_full()
                        .h(px(6.))
                        .flex_shrink_0()
                        .cursor_row_resize()
                        .hover(|s| s.bg(SURFACE_GRIP))
                        .on_click(cx.listener(|app, e: &gpui::ClickEvent, _, cx| {
                            if e.click_count() == 2 {
                                app.layout.terminal_height = None;
                                cx.notify();
                            }
                        }))
                        .on_drag(ResizeTerminal, |_, _, _, cx| cx.new(|_| gpui::EmptyView))
                        .on_drag_move::<ResizeTerminal>(cx.listener(
                            |app, ev: &gpui::DragMoveEvent<ResizeTerminal>, w, cx| {
                                let height = w.viewport_size().height;
                                app.layout.terminal_height = Some(clamp_height(
                                    height,
                                    height - ev.event.position.y - px(4.),
                                ));
                                cx.notify();
                            },
                        )),
                )
            })
            .child(title)
            .child(content)
            .into_any_element()
    }
}

#[cfg(test)]
fn key_event(key: &'static str, is_held: bool) -> gpui::KeyDownEvent {
    gpui::KeyDownEvent {
        keystroke: gpui::Keystroke::parse(key).unwrap(),
        is_held,
        prefer_character_input: false,
    }
}

#[test]
fn a_repeat_belongs_to_the_terminal_that_got_the_press() {
    let mut tabs = Terminals::default();
    let id = 1;
    let mut keys = question::simulated_presses(true);
    assert_eq!(
        keys("enter", false),
        question::Down::New,
        "the list got the press"
    );
    let mut input = |id, key, is_held| {
        let pressed = keys(key, false);
        tabs.accepts_key(id, &key_event(key, is_held), pressed)
    };
    assert!(
        !input(id, "enter", true),
        "a marked repeat came from the list"
    );
    assert!(
        !input(id, "enter", false),
        "an unmarked repeat came from the list"
    );
    assert!(input(id, "left", false));
    assert!(input(id, "left", true));
    assert!(!input(id, "enter", true));
    assert!(!input(id, "enter", false), "an arrow let a repeat through");
    // Return came up in another window. Typing a command means the next
    // Return is a new press, even when no release reached this window.
    assert!(input(id, "l", false));
    assert!(input(id, "s", false));
    assert!(
        input(id, "enter", false),
        "the terminal lost the next Return"
    );
    assert!(input(id, "enter", true));
    assert!(!input(id + 1, "enter", true));
}

#[test]
#[cfg(unix)]
fn a_command_axio_typed_waits_for_a_new_return_even_after_an_edit() {
    let dir = crate::project::fixture();
    let mut tabs = Terminals::default();
    tabs.fixture(Terminal::launch(&dir, &dir, 12, 80).unwrap());
    let id = tabs.current().unwrap();
    let mut keys = question::simulated_presses(true);
    tabs.put_command(b"echo reef").unwrap();

    // A letter typed before switching windows says nothing about the
    // Return that was already down when this window came back.
    assert!(tabs.accepts_key(id, &key_event("a", false), keys("a", false)));
    tabs.sent(b"a", false);
    let back = keys("enter", true);
    assert_eq!(back, question::Down::Unsure);
    let enter = key_event("enter", false);
    assert!(!tabs.accepts_key(id, &enter, back));
    assert!(!tabs.accepts_key(id, &enter, keys("enter", false)));
    assert!(tabs.accepts_key(id, &key_event("b", false), keys("b", false)));
    assert!(tabs.accepts_key(id, &enter, keys("enter", false)));
    tabs.sent(b"\r", false);
    assert!(tabs.accepts_key(id, &enter, keys("enter", true)));
}

#[test]
fn return_runs_nothing_right_after_a_click_on_an_answer() {
    for x11 in [true, false] {
        let mut tabs = Terminals::default();
        let mut keys = question::simulated_presses(x11);
        for key in ["a", "ctrl-c"] {
            let event = key_event(key, false);
            assert!(!tabs.refuses_return(&event, true), "{key} waited");
            assert!(tabs.accepts_key(1, &event, keys(&event.keystroke.key, false)));
        }
        let enter = key_event("enter", false);
        assert!(tabs.refuses_return(&enter, true));
        keys("enter", false);
        // It is held until the time is over. X11 does not mark that.
        let repeat = key_event("enter", !x11);
        assert!(!tabs.refuses_return(&repeat, false));
        assert!(!tabs.accepts_key(1, &repeat, keys("enter", false)));
        assert!(tabs.accepts_key(1, &key_event("b", false), keys("b", false)));
        assert!(!tabs.refuses_return(&enter, false));
        assert!(tabs.accepts_key(1, &enter, keys("enter", false)));
    }
}

#[test]
fn returning_to_a_command_typed_by_hand_on_x11_takes_one_return() {
    let mut tabs = Terminals::default();
    let mut keys = question::simulated_presses(true);
    assert!(tabs.accepts_key(1, &key_event("a", false), keys("a", false)));
    let back = keys("enter", true);
    assert_eq!(back, question::Down::Unsure);
    assert!(tabs.accepts_key(1, &key_event("enter", false), back));
}

#[test]
fn typing_in_the_terminal_after_coming_back_allows_one_return() {
    for x11 in [true, false] {
        let mut tabs = Terminals::default();
        let mut keys = question::simulated_presses(x11);
        keys("enter", false); // The release went to the other window.
        for (key, back) in [("a", true), ("enter", false)] {
            let down = keys(key, back);
            assert!(
                tabs.accepts_key(1, &key_event(key, false), down),
                "lost {key} after coming back, X11: {x11}"
            );
        }
    }
}
