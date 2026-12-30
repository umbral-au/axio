//! What the search in a project shows: the additions to its list, and the bar
//! above a file that one of its matches opened.
use super::*;
use crate::Command;
use crate::theme::*;
use crate::ui::{Icon, button, muted, row};
use gpui::{Div, div};

impl Found {
    pub(super) fn replacing(title: Div, app: &Axio, cx: &mut Context<Axio>) -> Div {
        let start = app.picker.as_ref().and_then(|p| p.start_replace());
        title.when_some(start, |s, cmd| {
            s.child(
                button("project-replace", "Replace…", Icon::Pen, cmd, cx)
                    .child(muted(keys::hint("⌥⌘F", "Ctrl+Alt+F"))),
            )
        })
    }

    pub(super) fn switches(&self, field: Div, cx: &mut Context<Axio>) -> Div {
        let field = find::filters(field, self.options, true, cx);
        #[cfg(feature = "navigation-trial")]
        let field = field.on_children_prepainted(|items, w, _| runner::measure_find(items, 1, w));
        field
    }

    pub(super) fn warnings(&self, notes: Div) -> Div {
        notes
            .when_some(self.problem, |s, msg| {
                s.child(muted(msg).text_color(STATUS_WARNING_FG))
            })
            .when(self.outdated, |s| {
                s.child(
                    muted("That result changed. Choose a line from the new search.")
                        .text_color(STATUS_WARNING_FG),
                )
            })
    }

    pub(super) fn quick_open(foot: Div, cx: &mut Context<Axio>) -> Div {
        foot.child(
            button(
                "project-quick-open",
                "Quick open",
                Icon::Search,
                Command::Files(files::Command::QuickOpen),
                cx,
            )
            .child(muted(keys::hint("⌘P", "Ctrl+P"))),
        )
    }
}

impl Axio {
    /// Steps through the matches while the file of the current one is open and
    /// Find still looks for the same phrase.
    pub fn results_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        let p = self.project();
        let results = p.search.results.as_ref().filter(|r| {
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
