//! The buttons. Each one runs a command.
use super::*;

// A button as it looks and reads, before it does anything.
pub(super) fn face(
    id: impl Into<gpui::ElementId>,
    label: impl Into<String>,
    glyph: impl Into<Option<Icon>>,
    fill: Option<Fill>,
) -> Stateful<Div> {
    let label = label.into();
    let id = id.into();
    let control = row();
    #[cfg(feature = "navigation-trial")]
    let control = control.on_children_prepainted(runner::watch(id.clone()));
    control
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .focusable()
        .tab_stop(true)
        .border_2()
        .border_color(CLEAR)
        .focus_visible(|s| s.border_color(FOCUS_RING))
        .gap(px(8.))
        .h(px(32.))
        .px(px(7.))
        .rounded(px(7.))
        .flex_shrink_0()
        .cursor_pointer()
        .hover(move |s| s.bg(fill.map_or(SURFACE_HOVER, |fill| fill.hover)))
        .active(move |s| s.bg(fill.map_or(SURFACE_ACTIVE, |fill| fill.press)))
        .when_some(fill, |s, fill| {
            s.bg(fill.rest)
                .text_color(fill.text)
                .font_weight(FontWeight::MEDIUM)
        })
        .when_some(glyph.into(), |s, glyph| s.child(icon(glyph)))
        .when(!label.is_empty(), |d| {
            d.child(div().min_w_0().truncate().child(label))
        })
}

pub(crate) fn button(
    id: impl Into<gpui::ElementId>,
    label: impl Into<String>,
    glyph: impl Into<Option<Icon>>,
    cmd: Command,
    cx: &mut Context<Axio>,
) -> Stateful<Div> {
    button_in(None, id, label, glyph, cmd, cx)
}

pub(crate) fn button_in(
    fill: impl Into<Option<Fill>>,
    id: impl Into<gpui::ElementId>,
    label: impl Into<String>,
    glyph: impl Into<Option<Icon>>,
    cmd: Command,
    cx: &mut Context<Axio>,
) -> Stateful<Div> {
    // Stop is not one of them. It never waits for a second click.
    let sends = prompt::send_key::sends(&cmd);
    let control = face(id, label, glyph, fill.into())
        .when(sends, |s| s.capture_any_mouse_down(only_to_front));
    control.on_click(
        cx.listener(move |app, event: &gpui::ClickEvent, window, cx| {
            if turns::stop::goes_on(event, cx) {
                return;
            }
            if sends && event.is_keyboard() && !question::pressed(cx) {
                return;
            }
            // Review and Apply occupy the same space after a repaint.
            if event.click_count() > 1 && cmd.rules(&rules::Open::now(app)).once {
                return;
            }
            // Send can be where Stop was a moment ago.
            if matches!(cmd, Command::Turns(turns::Command::Ask))
                && !turns::stop::may_send(event, cx)
            {
                app.tell("Click Send again.");
                cx.notify();
                return;
            }
            app.use_button(event, cmd.clone(), window, cx)
        }),
    )
}

// Stops the turn on screen with a click, which leaves the keyboard where it is.
pub(crate) fn stop_button(
    fill: impl Into<Option<Fill>>,
    id: &'static str,
    label: &str,
    cx: &mut Context<Axio>,
) -> Stateful<Div> {
    face(id, label, Icon::Stop, fill.into())
        .track_focus(&turns::stop::focus(cx))
        .on_any_mouse_down(|event, window, cx| {
            window.prevent_default();
            if event.button == gpui::MouseButton::Left {
                turns::stop::mouse_down(true, event, cx);
            }
        })
        .on_click(cx.listener(|app, event: &gpui::ClickEvent, window, cx| {
            if event.is_keyboard() {
                app.use_button(event, Command::Turns(turns::Command::Stop), window, cx);
            } else {
                app.click_stop(event, window, cx);
            }
        }))
}

impl Axio {
    /// Does what a button says. That can open something which takes the
    /// keyboard before the next draw, so the card notes its button first.
    pub(super) fn use_button(
        &mut self,
        event: &gpui::ClickEvent,
        cmd: Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        question::used(event, cx);
        self.note_card(window, cx);
        self.act(cmd, window, cx);
    }
}

/// What answers a request: its buttons and choices. Only a press that began once
/// the request could be answered does. The time alone decides, not `ready`, which
/// is only as new as the last draw.
pub(super) fn answers(
    mut control: Stateful<Div>,
    ready: bool,
    (run, request): (u64, u64),
    answer: turns::Command,
    cx: &mut Context<Axio>,
) -> Stateful<Div> {
    let id = control.interactivity().element_id.clone();
    let id = id.expect("a control has an id");
    let on = id.clone();
    let control = control
        .when(!ready, |control| control.opacity(0.6))
        // Any button takes the keyboard along.
        .on_any_mouse_down(cx.listener(move |app, _, window, cx| {
            let began = question::mouse_went_down(&on, cx);
            if !app.takes(run, request, began) {
                window.prevent_default();
                // The next key is meant for the answer. On it, it could give it
                // later. Where the keyboard was, it can send or run something.
                app.focus_conversation(window, cx);
            }
        }))
        // Also while it is dimmed. GPUI forgets an old press only where a click
        // can end.
        .on_click(
            cx.listener(move |app, event: &gpui::ClickEvent, window, cx| {
                let began = question::began(event, &id, cx);
                if !turns::stop::goes_on(event, cx) && app.takes(run, request, began) {
                    app.use_button(event, Command::Turns(answer.clone()), window, cx);
                }
            }),
        );
    question::for_readers(control)
}

/// Goes on the parts of a question. Its time starts again when one of them is
/// drawn in another place.
pub(super) fn placed(
    part: question::Part,
    cx: &Context<Axio>,
) -> impl Fn(&[gpui::Bounds<gpui::Pixels>], &mut Window, &mut gpui::App) + 'static {
    let app = cx.weak_entity();
    move |items, window, cx| {
        let now = std::time::Instant::now();
        let stale = app.update(cx, |app, _| {
            let asked = app.asked.as_mut();
            asked.is_some_and(|asked| asked.placed(part, items, now))
        });
        if let Ok(true) = stale {
            let app = app.clone();
            window.on_next_frame(move |_, cx| {
                let _ = app.update(cx, |_, cx| cx.notify());
            });
        }
    }
}

// A small button inside a row that does something itself.
pub(super) fn row_action(
    id: &'static str,
    label: String,
    glyph: Icon,
    cmd: Command,
    cx: &mut Context<Axio>,
) -> Stateful<Div> {
    row()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .h(px(24.))
        .px(px(4.))
        .flex_shrink_0()
        .rounded(px(6.))
        .cursor_pointer()
        .hover(|s| s.bg(SURFACE_ACTIVE))
        .child(icon(glyph))
        // Keep the press away from the row, which would open the file.
        .on_mouse_down(gpui::MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
        .on_click(cx.listener(move |app, _, window, cx| {
            cx.stop_propagation();
            app.act(cmd.clone(), window, cx);
        }))
}
