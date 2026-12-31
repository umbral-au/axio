//! A list lies above what was open. That stays where it was, so that nobody
//! loses the place, but it is dimmed and nothing gets to it: no press, no wheel,
//! no Tab and no screen reader.
use super::*;
use gpui::FocusHandle;

/// Where a key goes that starts from a control below a list.
const COVERED: &str = "Covered";
/// Between the edge of the box of a list and what it has in it.
const EDGE: f32 = 12.;

/// The first and the last stop of Tab below a list. Neither does anything.
pub(crate) struct Ends([FocusHandle; 2]);

impl Ends {
    pub fn new(cx: &App) -> Self {
        Self([0, 1].map(|_| cx.focus_handle().tab_stop(true)))
    }

    /// Goes to the next control, or to the one before. Tab passes what a list
    /// covers as if it was not drawn.
    pub fn step(&self, forward: bool, window: &mut Window, cx: &mut App) {
        let below = |window: &Window| {
            let contexts = window.context_stack();
            contexts.iter().any(|it| it.contains(COVERED))
        };
        let go = |window: &mut Window, cx: &mut App| {
            if forward {
                window.focus_next(cx);
            } else {
                window.focus_prev(cx);
            }
        };
        // The list has just closed, and the frame that shows it is still there.
        if below(window) {
            window.blur(cx);
        }
        go(window, cx);
        if below(window) {
            window.focus(&self.0[usize::from(forward)], cx);
            go(window, cx);
        }
    }
}

/// The room of a list, which has one [`list_box`] in it.
pub(crate) fn list_room() -> Div {
    let room = column().flex_1().items_center().p(px(18. - EDGE));
    #[cfg(feature = "navigation-trial")]
    let room = room.on_children_prepainted(runner::watch("list-box".into()));
    room
}

/// The box of a list, whose content is up to `width` wide. Together with the
/// space around it, it takes 18 px on each side.
pub(crate) fn list_box(width: f32) -> Div {
    column()
        .w_full()
        .max_w(px(width + 2. * EDGE))
        .p(px(EDGE - 1.))
        .rounded(px(12.))
        .bg(SURFACE_PANEL)
        .border_1()
        .border_color(BORDER_STRONG)
}

/// The height of a box for `content`.
pub(crate) fn list_height(content: f32) -> gpui::Pixels {
    px(content + 2. * EDGE)
}

/// Something in a row that may get too narrow for all of it. What has a higher
/// `turn` is cut first, and only then the rest.
pub(super) fn gives_way<S: Styled>(turn: i32, mut it: S) -> S {
    // Room is taken in proportion to this number. What is to stay whole must not
    // lose even a hundredth of a pixel, or its last letters become an ellipsis.
    it.style().flex_shrink = Some(1e6f32.powi(turn));
    it.min_w_0().truncate()
}

impl Axio {
    /// Lays `list` over what is `below`, which keeps its place.
    pub(super) fn cover(
        &self,
        below: impl IntoElement,
        list: impl IntoElement,
        cx: &mut Context<Self>,
    ) -> Div {
        let [first, last] = &self.ends.0;
        let covered = column().size_full();
        #[cfg(feature = "navigation-trial")]
        let covered = runner::below(covered);
        let below = covered
            .id("covered")
            .key_context(COVERED)
            .role(Role::Group)
            .a11y_synthetic_children(|it| it.parent_node().set_hidden())
            .child(div().track_focus(first))
            .child(below)
            .child(div().track_focus(last));
        // The pointer meets nothing behind this, not even the window's own
        // listeners, so it has those for the mouse too.
        let layer = question::followed_mouse(column())
            .capture_any_mouse_down(|event, _, cx| turns::stop::any_mouse_down(event, cx))
            .on_any_mouse_down(cx.listener(|app, _, window, cx| {
                if !window.default_prevented() {
                    window.focus(&app.focus, cx);
                }
            }))
            .absolute()
            .inset_0()
            .occlude()
            .rounded_b(px(11.))
            .bg(DIM)
            .child(list);
        column()
            .relative()
            .flex_1()
            .w_full()
            .child(below)
            .child(layer)
    }
}
