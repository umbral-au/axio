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
pub(super) fn state_mark(state: State) -> Div {
    marked(state, state.word())
}

/// The mark of a state beside other words for it, such as a count. Both keep
/// their size, so what stands next to them is cut first.
pub(super) fn marked(state: State, label: String) -> Div {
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
pub(super) fn segments() -> Div {
    row()
        .gap(px(2.))
        .p(px(3.))
        .bg(SURFACE_RAISED)
        .rounded(px(8.))
        .flex_shrink_0()
}

/// One of a few choices, with the name that is read aloud.
pub(super) fn segment(
    label: &'static str,
    name: String,
    selected: bool,
    cmd: Command,
    cx: &mut Context<Axio>,
) -> Stateful<Div> {
    div()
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
