use super::setup::SetUp;
use crate::Axio;
use crate::picker::{List, Place, Rows};
use crate::theme::{STATUS_WARNING_FG, SURFACE_INPUT};
use crate::ui::{column, mono_family, muted, row};
use gpui::{Context, Div, Role, div, prelude::*, px};
use std::borrow::Cow;

pub(crate) struct Steps;

impl List for Steps {
    fn title(&self, app: &Axio) -> Cow<'static, str> {
        match &app.setting_up {
            Some(set_up) => set_up.title().into(),
            None => "Commands".into(),
        }
    }

    fn field(&self) -> (i32, &'static str) {
        (35, "Search choices for this set-up")
    }

    fn nothing(&self, _: &Rows, _: &Axio) -> &'static str {
        "Try a shorter search or clear the field."
    }

    fn returns(&self) -> Option<&'static str> {
        Some("↵  Choose")
    }

    fn add(&self, place: Place, to: Div, app: &Axio, _: &mut Context<Axio>) -> Div {
        if place == Place::Note
            && let Some(set_up) = &app.setting_up
        {
            to.child(set_up_steps(set_up))
        } else {
            to
        }
    }
}

/// How far the set-up of a worktree is, and what its command wrote last.
fn set_up_steps(set_up: &SetUp) -> impl IntoElement {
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
