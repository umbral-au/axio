//! Pieces that more than one place draws. None keeps a state of its own.
use super::*;
use crate::state::{Mark, State};

/// The mark of a state, for a place where its word stands nearby.
pub(super) fn shape(state: State) -> Option<Div> {
    let (mark, color) = state.mark()?;
    Some(match mark {
        Mark::Circle => dot(color),
        Mark::Square => div().size(px(7.)).flex_shrink_0().rounded(px(1.)).bg(color),
        Mark::Ring => div()
            .size(px(7.))
            .flex_shrink_0()
            .rounded_full()
            .border(px(1.5))
            .border_color(color),
    })
}

/// The mark of a state and its word.
pub(crate) fn state_mark(state: State) -> Div {
    marked(state, state.word())
}

/// The mark of a state beside other words for it, such as a count. Both keep
/// their size, so what stands next to them is cut first.
pub(crate) fn marked(state: State, label: String) -> Div {
    row()
        .gap(px(6.))
        .flex_shrink_0()
        .children(shape(state))
        .child(
            muted(label)
                .text_color(state.color())
                .whitespace_nowrap()
                .flex_shrink_0(),
        )
}

/// Holds a few choices side by side. Each is a `segment`.
pub(crate) fn segments() -> Div {
    row()
        .gap(px(2.))
        .p(px(3.))
        .bg(SURFACE_RAISED)
        .rounded(px(8.))
        .flex_shrink_0()
}

/// One of a few choices, with the name that is read aloud.
pub(crate) fn segment(
    label: &'static str,
    name: String,
    selected: bool,
    cmd: Command,
    cx: &mut Context<Axio>,
) -> Stateful<Div> {
    let choice = div();
    #[cfg(feature = "navigation-trial")]
    let choice = choice.on_children_prepainted(runner::watch(name.clone().into()));
    choice
        .id(label)
        .role(Role::Button)
        .aria_label(name)
        .aria_selected(selected)
        .focusable()
        .tab_stop(true)
        .flex_1()
        .text_center()
        .text_size(type_size(12.))
        .py(px(5.))
        .rounded(px(6.))
        .border_2()
        .border_color(CLEAR)
        .focus_visible(|s| s.border_color(FOCUS_RING))
        .cursor_pointer()
        .hover(|s| s.bg(SURFACE_HOVER))
        .when(selected, |s| {
            s.bg(SURFACE_SELECTED).font_weight(FontWeight::SEMIBOLD)
        })
        .child(label)
        .on_click(cx.listener(move |app, _, window, cx| app.act(cmd.clone(), window, cx)))
}

pub(crate) fn row() -> Div {
    div().flex().items_center()
}

pub(crate) fn column() -> Div {
    div().flex().flex_col().min_h_0().min_w_0()
}

pub(crate) fn muted(label: impl Into<gpui::SharedString>) -> Div {
    div()
        .text_size(type_size(12.))
        .text_color(TEXT_MUTED)
        .child(label.into())
}

pub(crate) fn dot(color: gpui::Rgba) -> Div {
    div().size(px(7.)).flex_shrink_0().rounded_full().bg(color)
}

pub(crate) fn mark(d: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let at = |x: f32, y: f32| bounds.origin + point(px(x * d / 48.), px(y * d / 48.));
            // The product mark keeps its own colours on every surface.
            for (color, pts) in [
                (0xb7d3ff, [(0., 41.), (19., 7.), (29., 7.), (10., 41.)]),
                (0x507df8, [(19., 7.), (29., 7.), (48., 41.), (38., 41.)]),
                (0x81a9ff, [(14., 41.), (24., 23.), (34., 41.), (24., 38.)]),
            ] {
                let mut b = PathBuilder::fill();
                b.move_to(at(pts[0].0, pts[0].1));
                for (x, y) in &pts[1..] {
                    b.line_to(at(*x, *y));
                }
                b.close();
                if let Ok(path) = b.build() {
                    window.paint_path(path, rgb(color))
                }
            }
        },
    )
    .size(px(d))
    .flex_shrink_0()
}

// The edge of a text input. The ring is a pixel wider than the resting edge
// and the padding gives that pixel back, so nothing moves when focus arrives.
pub(crate) fn input(padding: f32, focused: bool) -> Div {
    let d = column().bg(SURFACE_INPUT);
    if focused {
        d.border_2().border_color(FOCUS_RING).p(px(padding - 1.))
    } else {
        d.border_1().border_color(BORDER_STRONG).p(px(padding))
    }
}

pub(crate) fn drag() -> Div {
    row()
        .min_w_0()
        .flex_1()
        .h_full()
        .window_control_area(WindowControlArea::Drag)
}

pub(crate) fn name(p: &Path) -> String {
    p.file_name()
        .unwrap_or(p.as_os_str())
        .to_string_lossy()
        .into_owned()
}

pub(crate) fn mono_family() -> &'static str {
    if cfg!(target_os = "windows") {
        "Consolas"
    } else if cfg!(target_os = "macos") {
        "Menlo"
    } else {
        "DejaVu Sans Mono"
    }
}

pub(super) fn diff_colors(line: &str) -> (gpui::Rgba, gpui::Rgba) {
    match line.as_bytes().first() {
        Some(b'+') => (STATUS_SUCCESS_FG, DIFF_ADDED_BG),
        Some(b'-') => (STATUS_DANGER_FG, DIFF_REMOVED_BG),
        Some(b'@') => (STATUS_INFO_FG, DIFF_HUNK_BG),
        _ => (TEXT_SECONDARY, DIFF_CONTEXT_BG),
    }
}
