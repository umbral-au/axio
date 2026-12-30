//! The plan of another agent at work, as a line above the message box.
use super::*;
use crate::agent::{Other, Progress, Task};
use crate::ui::{Icon, column, icon, muted, row};
use gpui::{Div, Role, Stateful, div};
use theme::*;

impl Axio {
    /// The plan of the agent at work, and whether its list is open.
    pub fn plan(&self) -> Option<(&Other, bool)> {
        let agent = &self.project().chat().agent;
        let other = agent.history.last()?.other.as_ref()?;
        (agent.running() && !other.plan.is_empty()).then_some((other, other.plan_open))
    }

    pub fn plan_strip(&self, open: bool, cx: &mut Context<Self>) -> Option<Div> {
        let (other, _) = self.plan()?;
        let (done, all) = other.progress()?;
        let now = other.at().unwrap_or_default().to_owned();
        let steps = open.then(|| other.plan_rows());
        let title = format!("Plan · {done} of {all}");
        Some(strip(
            title,
            now,
            steps,
            &self.strip_scroll,
            crate::Command::Turns(Command::TogglePlan),
            cx,
        ))
    }
}

/// One step of a list, such as a plan, with a mark for how far it is.
fn step_row(at: usize, progress: Progress, text: String) -> Stateful<Div> {
    let (mark, color, said) = match progress {
        Progress::Done => ("✓", STATUS_SUCCESS_FG, "done"),
        Progress::Active => ("●", STATUS_INFO_FG, "now"),
        Progress::Open => ("○", TEXT_MUTED, "to do"),
    };
    row()
        .id(("step", at))
        .role(Role::ListItem)
        .aria_label(format!("{text} · {said}"))
        .h(type_size(STEP_ROW))
        .flex_shrink_0()
        .gap(px(6.))
        .text_size(type_size(13.))
        .child(
            div()
                .w(type_size(14.))
                .flex_shrink_0()
                .text_color(color)
                .child(mark),
        )
        .child(
            div()
                .min_w_0()
                .truncate()
                .when(progress == Progress::Done, |s| s.text_color(TEXT_MUTED))
                .child(text),
        )
}

const STEP_ROW: f32 = 26.;
/// More rows than this scroll.
const STRIP_ROWS: usize = 8;

// How many rows show. Half a row at the edge says that the list goes on.
fn shown_rows(rows: usize) -> f32 {
    if rows > STRIP_ROWS {
        STRIP_ROWS as f32 - 0.5
    } else {
        rows as f32
    }
}

/// How much of the window a strip takes, with the gap below it.
pub fn strip_height(open: Option<usize>, scale: f32) -> gpui::Pixels {
    let list = open.map_or(px(0.), |rows| {
        px(STEP_ROW * scale) * shown_rows(rows) + px(6.)
    });
    // A line of text, its edges and the gap.
    px(26.).max(px(20. * scale)) + px(6. + 4.) + list
}

/// A line above the message box about something that goes on, which opens
/// into its steps. `now` stands at the right and gives way first.
fn strip(
    title: String,
    now: String,
    open: Option<Vec<Task>>,
    scroll: &gpui::ScrollHandle,
    cmd: crate::Command,
    cx: &mut Context<Axio>,
) -> Div {
    let state = if open.is_some() { "open" } else { "closed" };
    let line = row()
        .id("strip")
        .role(Role::Button)
        .aria_label(match now.as_str() {
            "" => format!("{title}, {state}"),
            now => format!("{title}, now {now}, {state}"),
        })
        .aria_expanded(open.is_some())
        .focusable()
        .tab_stop(true)
        .min_h(px(30.))
        .flex_shrink_0()
        .px(px(8.))
        .gap(px(8.))
        .rounded(px(7.))
        .border_2()
        .border_color(CLEAR)
        .focus_visible(|s| s.border_color(FOCUS_RING))
        .cursor_pointer()
        .hover(|s| s.bg(SURFACE_HOVER))
        .text_size(type_size(13.))
        .child(icon(if open.is_some() {
            Icon::Down
        } else {
            Icon::Right
        }))
        .child(div().flex_shrink_0().child(title))
        .child(div().flex_1())
        .child(muted(now).min_w_0().truncate())
        .on_click(cx.listener(move |app, _, window, cx| app.act(cmd.clone(), window, cx)));
    column()
        .flex_shrink_0()
        .mb(px(4.))
        .border_1()
        .border_color(BORDER_DEFAULT)
        .rounded(px(8.))
        .bg(SURFACE_RAISED)
        .child(line)
        .children(open.map(|steps| {
            div()
                .id("strip-steps")
                .role(Role::List)
                .track_scroll(scroll)
                .when(steps.len() > STRIP_ROWS, |list| {
                    let scroll = scroll.clone();
                    list.focusable()
                        .tab_stop(true)
                        .aria_label("Steps, scroll with the arrow keys")
                        .rounded(px(6.))
                        .border_2()
                        .border_color(CLEAR)
                        .focus_visible(|s| s.border_color(FOCUS_RING))
                        .on_key_down(cx.listener(move |_, e: &gpui::KeyDownEvent, _, cx| {
                            let key = &e.keystroke;
                            if key.modifiers == Default::default()
                                && crate::decision::scroll_key(&scroll, &key.key)
                            {
                                cx.stop_propagation();
                                cx.notify();
                            }
                        }))
                })
                .max_h(type_size(STEP_ROW * shown_rows(steps.len())))
                .overflow_y_scroll()
                .px(px(10.))
                .mb(px(6.))
                .children(
                    (steps.into_iter().enumerate())
                        .map(|(at, step)| step_row(at, step.progress, step.text)),
                )
        }))
}

#[test]
fn a_list_that_goes_on_ends_in_part_of_a_row() {
    let list = |rows| strip_height(Some(rows), 1.) - strip_height(None, 1.) - px(6.);
    assert_eq!(list(3), px(3. * STEP_ROW));
    assert_eq!(list(8), px(8. * STEP_ROW));
    assert_eq!(list(9), px(7.5 * STEP_ROW));
    assert_eq!(list(100), list(9));
}
