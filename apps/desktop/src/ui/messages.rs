//! What Axio last did and what it could not do.
use super::*;

/// The link that was pressed to copy something, and what it stood for.
pub(crate) struct Copied {
    chat: (usize, usize),
    link: String,
    // The turn of the reply, and how long that was.
    reply: Option<(u64, usize)>,
}

impl Copied {
    pub(crate) fn new(
        chat: (usize, usize),
        link: String,
        turn: Option<u64>,
        turns: &[agent::Answer],
    ) -> Self {
        let turn = turn.and_then(|turn| turns.iter().find(|it| it.id == turn));
        let reply = turn.map(|it| (it.id, it.text.len()));
        Self { chat, link, reply }
    }

    /// The link, while its chat is on screen and the reply hasn't grown.
    pub(crate) fn link(&self, chat: (usize, usize), turns: &[agent::Answer]) -> Option<&str> {
        let same = |reply| turns.iter().any(|it| (it.id, it.text.len()) == reply);
        (self.chat == chat && self.reply.is_none_or(same)).then_some(&self.link)
    }
}

pub(super) struct Said {
    pub(super) problem: Option<Stateful<Div>>,
    pub(super) notice: Option<Stateful<Div>>,
    /// The most that both take together.
    pub(super) height: gpui::Pixels,
}

impl Axio {
    pub(crate) fn mark_copied(&mut self, link: String, turn: Option<u64>) {
        let chat = (self.index, self.project().selected);
        let turns = &self.project().chat().agent.history;
        self.notice.copied = Some(Copied::new(chat, link, turn, turns));
    }

    pub(super) fn copied(&self) -> Option<&str> {
        let chat = (self.index, self.project().selected);
        let turns = &self.project().chat().agent.history;
        self.notice.copied.as_ref()?.link(chat, turns)
    }

    pub(super) fn status(&self) -> Stateful<Div> {
        let text = div();
        #[cfg(feature = "navigation-trial")]
        let text = text.on_children_prepainted(runner::watch("notice-text".into()));
        text.id("notice-text")
            .role(Role::Status)
            .aria_label(self.notice.text.clone())
            .overflow_y_scroll()
            .bg(STATUS_INFO_BG)
            .child(self.notice.text.clone())
    }

    /// Where a confirmation shows whole in the header above a conversation,
    /// beside buttons with this many marks.
    pub(super) fn heading(
        &self,
        space: gpui::Pixels,
        head: gpui::Pixels,
        marks: usize,
        window: &Window,
    ) -> Option<Heading> {
        let scale = self.text_size.factor();
        let shape = |text: &str, room| {
            let run = window.text_style().to_run(text.len());
            let text = text.to_owned().into();
            let system = window.text_system();
            system.shape_text(text, px(13.) * scale, &[run], room, None)
        };
        let labels = shape("Files Changes Terminal", None).ok()?;
        let labels: gpui::Pixels = labels.iter().map(|line| line.width()).sum();
        let lines = |room| match shape(&self.notice.text, Some(room)) {
            Ok(lines) => lines.iter().map(|it| it.wrap_boundaries().len() + 1).sum(),
            Err(_) => usize::MAX,
        };
        // A mark is 7 wide, with the gap before it.
        let labels = labels + px(15.) * marks;
        Heading::new((space, head), self.layout.sidebar, scale, labels, lines)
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
                        .map(leaves_keyboard)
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
        let height = fit.said(Rows {
            problem: problem.is_some(),
            notice: show_notice,
            ..Default::default()
        });
        Said {
            problem,
            notice,
            height,
        }
    }
}
