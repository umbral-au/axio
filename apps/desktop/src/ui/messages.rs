//! What Axio last did and what it could not do.
use super::*;

pub(super) struct Said {
    pub(super) problem: Option<Stateful<Div>>,
    pub(super) notice: Option<Stateful<Div>>,
}

impl Axio {
    pub(super) fn status(&self) -> Stateful<Div> {
        div()
            .id("notice-text")
            .role(Role::Status)
            .aria_label(self.notice.text.clone())
            .overflow_y_scroll()
            .bg(STATUS_INFO_BG)
            .child(self.notice.text.clone())
    }

    /// What Axio last did and what it could not do. `near` puts them beside
    /// the composer. Both places take the height that `fit` counts, so the gap
    /// to the composer comes out of the padding.
    pub(super) fn messages(
        &self,
        fit: &Fit,
        near: bool,
        show_notice: bool,
        cx: &mut Context<Self>,
    ) -> Said {
        let gap = |pad: gpui::Pixels| {
            if near { (pad * 2.).min(px(6.)) } else { px(0.) }
        };
        let problem = self.notice.problem.as_ref().map(|problem| {
            let gap = gap(fit.problem_pad);
            row()
                .id("error")
                .role(Role::Alert)
                .flex_shrink_0()
                .pl(px(if near { 12. } else { 18. }))
                .pr(px(8.))
                .py(fit.problem_pad - gap / 2.)
                .mb(gap)
                .gap(px(10.))
                .bg(STATUS_DANGER_BG)
                .border_color(STATUS_DANGER_FG)
                .map(|s| {
                    if near {
                        s.border_1().rounded(px(9.))
                    } else {
                        s.border_t_1()
                    }
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .id("error-text")
                        .max_h(fit.problem)
                        .overflow_y_scroll()
                        .text_color(STATUS_DANGER_FG)
                        .child(problem.clone()),
                )
                .when(fit.beside, |s| {
                    s.child(
                        self.status()
                            .flex_1()
                            .min_w_0()
                            .max_h(fit.problem)
                            .px(px(8.)),
                    )
                })
                .child(
                    button("dismiss", "Dismiss", Icon::Close, Command::Dismiss, cx)
                        .aria_label("Dismiss error"),
                )
        });
        let notice = (show_notice && !fit.beside).then(|| {
            let gap = gap(fit.notice_pad);
            let said = self
                .status()
                .flex_shrink_0()
                .max_h(fit.notice - gap)
                .py(fit.notice_pad - gap / 2.)
                .px(px(if near { 12. } else { 18. }))
                .when(near, |s| s.rounded(px(9.)));
            if !self.notice.offers {
                return said.mb(gap);
            }
            row()
                .id("notice")
                .flex_shrink_0()
                .mb(gap)
                .bg(STATUS_INFO_BG)
                .when(near, |s| s.rounded(px(9.)))
                .child(said.flex_1().min_w_0())
                .child(button(
                    "choose-notifications",
                    "Choose…",
                    None,
                    Command::Activity(crate::activity::Command::ChooseNotifications),
                    cx,
                ))
        });
        Said { problem, notice }
    }
}
