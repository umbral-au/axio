use super::*;
use crate::picker::setup::SetUp;

/// How far the set-up of a worktree is, and what its command wrote last.
pub(super) fn set_up_steps(set_up: &SetUp) -> impl IntoElement {
    let steps = set_up.steps().into_iter().enumerate();
    column()
        .id("set-up-steps")
        .flex_shrink_0()
        .max_h(px(260.))
        .overflow_y_scroll()
        .gap(px(4.))
        .children(steps.map(|(n, (what, word))| {
            row()
                .id(("set-up-step", n))
                .role(Role::Label)
                .aria_label(format!("{what}. {word}"))
                .items_start()
                .gap(px(9.))
                .child(div().flex_1().min_w_0().child(what))
                .child(muted(word).flex_shrink_0())
        }))
        .when_some(set_up.problem().map(str::to_owned), |s, why| {
            s.child(muted(why).text_color(STATUS_WARNING_FG))
        })
        .when(!set_up.output().is_empty(), |s| {
            s.child(
                column()
                    .p(px(10.))
                    .rounded(px(7.))
                    .bg(SURFACE_INPUT)
                    .font_family(mono_family())
                    .children(set_up.output().lines().map(|line| muted(line.to_owned()))),
            )
        })
}
