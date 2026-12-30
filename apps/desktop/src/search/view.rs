//! The bar above a file that a match of the search opened.
use super::*;
use crate::Command;
use crate::theme::*;
use crate::ui::{Icon, button, row};
use gpui::{Div, div};

impl Axio {
    /// Steps through the matches while the file of the current one is open and
    /// Find still looks for the same phrase.
    pub fn results_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        let p = self.project();
        let results = p.results.as_ref().filter(|r| {
            self.find.surface == Some(find::Surface::Document)
                && !p.review
                && p.active.as_deref() == Some(r.path())
                && self.find.field.text() == r.query
        })?;
        Some(
            row()
                .px(px(7.))
                .gap(px(4.))
                .h(px(36.))
                .flex_shrink_0()
                .bg(SURFACE_RAISED)
                .child(
                    button(
                        "show-results",
                        format!("Project results · {}", results.label()),
                        Icon::Search,
                        Command::ProjectSearch(super::Command::Open),
                        cx,
                    )
                    .min_w_0()
                    .flex_shrink(1.),
                )
                .child(div().flex_1())
                .child(
                    button(
                        "previous-result",
                        "",
                        Icon::Up,
                        Command::ProjectSearch(super::Command::Previous),
                        cx,
                    )
                    .aria_label("Previous project result, Shift F4"),
                )
                .child(
                    button(
                        "next-result",
                        "F4",
                        Icon::Down,
                        Command::ProjectSearch(super::Command::Next),
                        cx,
                    )
                    .aria_label("Next project result, F4"),
                ),
        )
    }
}
