//! The branch at the top of Changes, and the review before it goes to GitHub.
use super::*;
use crate::changes::pull_request::{Action, Note, Pull, branch, says, verb};

const TITLES: &str = "Title";
const TEXTS: &str = "Text";

/// The pull request in one line, with only what a person may have to act on.
fn line(pull: &Pull) -> String {
    let parts = [
        Some(format!("#{} {}", pull.number, pull.title)),
        Some(pull.state.word().into()),
        pull.checked(),
        pull.state.open().then(|| pull.needs()).flatten(),
    ];
    parts.into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

impl Axio {
    fn pull_button(
        &self,
        id: &'static str,
        label: impl Into<String>,
        action: Action,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        button(
            id,
            label,
            None,
            Command::Changes(changes::Command::PullRequest(action)),
            cx,
        )
    }

    fn pull_work(&self, cx: &mut Context<Self>) -> Option<Div> {
        let work = self.pulls.work(&self.project().root)?;
        Some(
            row()
                .flex_wrap()
                .gap(px(6.))
                .child(muted(work.says.clone()).min_w_0())
                .when(!work.stop.asked(), |s| {
                    s.child(self.pull_button("stop-pull", "Stop", Action::Stop, cx))
                }),
        )
    }

    /// What went wrong, with what a person can do about it here.
    fn pull_trouble(&self, note: &Note, in_form: bool, cx: &mut Context<Self>) -> Div {
        let mut all = column().gap(px(4.)).flex_shrink_0().child(
            div()
                .when(in_form, |s| s.text_color(STATUS_WARNING_FG))
                .when(!in_form, |s| {
                    s.text_color(TEXT_MUTED).text_size(type_size(12.))
                })
                .child(note.text.clone()),
        );
        let mut ways = row().flex_wrap().gap(px(6.));
        match &note.sign_in {
            Some(command) if note.by_hand => {
                all = all
                    .child(muted(if cfg!(windows) {
                        "Run this in a terminal outside Axio, then check again:"
                    } else {
                        "Type this in a terminal, then press Return:"
                    }))
                    .child(div().font_family(mono_family()).child(command.clone()));
                ways = ways.child(
                    self.pull_button("copy-sign-in", "Copy", Action::CopySignIn, cx)
                        .aria_label("Copy sign-in command"),
                );
            }
            Some(_) => {
                ways = ways.child(self.pull_button(
                    "sign-in-gh",
                    "Sign in in the terminal…",
                    Action::SignIn,
                    cx,
                ));
            }
            None => {}
        }
        if !in_form {
            let label = if note.unusable {
                "Check again"
            } else {
                "Try again"
            };
            ways = ways.child(self.pull_button("read-pull", label, Action::Read, cx));
        }
        all.child(ways)
    }

    /// One quiet row for the branch. It asks GitHub nothing by itself.
    pub(super) fn pull_row(&self, cx: &mut Context<Self>) -> Option<Div> {
        let p = self.project();
        let branch = branch(p)?;
        let known = self.pulls.row(&p.root);
        let pull = known.and_then(|row| row.pull(branch));
        let work = self.pull_work(cx);
        let offer = match known {
            _ if work.is_some() => None,
            Some(row) => row.offer(branch),
            None => Some(crate::changes::pull_request::OPEN.into()),
        };
        let mut top = row().flex_wrap().gap(px(6.)).child(
            row()
                .gap(px(7.))
                .min_w_0()
                .max_w_full()
                .child(icon(Icon::Branch))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .child(branch.to_owned()),
                ),
        );
        if let Some(pull) = pull {
            let line = line(pull);
            let broken = pull.checks.failed > 0;
            top = top.child(
                muted(line.clone())
                    .id("pull-state")
                    .role(Role::Label)
                    .aria_label(format!(
                        "Pull request {} · {}",
                        line.trim_start_matches('#'),
                        pull.checks.all()
                    ))
                    .min_w_0()
                    .truncate()
                    .when(broken, |s| s.text_color(STATUS_DANGER_FG)),
            );
        } else if known.is_some_and(|row| row.without(branch)) {
            top = top.child(muted("No pull request"));
        }
        top = top.child(div().flex_1());
        if let Some(offer) = offer {
            let open = self.pull_button("open-pull", offer, Action::Look, cx);
            top = top.child(open.bg(SURFACE_TINT));
        }
        if pull.is_some_and(|pull| pull.address.is_some()) {
            top = top.child(
                self.pull_button("browse-pull", "Open in browser", Action::Browse, cx)
                    .bg(SURFACE_TINT)
                    .aria_label("Open pull request in browser"),
            );
        }
        let mut all = column().gap(px(4.)).flex_shrink_0().child(top);
        let failed = pull.map_or(0, |pull| pull.checks.failed);
        let broken = pull.map_or(&[][..], |pull| &pull.checks.broken);
        if !broken.is_empty() {
            let mut links = row().flex_wrap().gap(px(4.));
            for (n, check) in broken.iter().enumerate().take(5) {
                if check.address.is_some() {
                    links = links.child(
                        button(
                            ("failed-check", n),
                            check.name.clone(),
                            Icon::Reveal,
                            Command::Changes(changes::Command::PullRequest(Action::BrowseCheck(n))),
                            cx,
                        )
                        .max_w_full()
                        .aria_label(format!("Open failed check {} in browser", check.name)),
                    );
                } else {
                    links = links.child(muted(check.name.clone()).truncate());
                }
            }
            if broken.len() > 5 {
                links = links.child(muted(format!("and {} more", failed - 5)));
            }
            all = all.child(links);
        }
        all = all.children(work);
        if let Some(known) = known {
            if known.behind(branch) {
                all = all.child(muted(
                    "GitHub has commits that this branch doesn’t have. Bring them in with git pull.",
                ));
            }
            if !known.choices.is_empty() {
                let mut names = row()
                    .flex_wrap()
                    .gap(px(6.))
                    .child(muted("Which remote does this branch go to?"));
                for name in &known.choices {
                    names = names.child(
                        button(
                            format!("remote-{name}"),
                            name.clone(),
                            None,
                            Command::Changes(changes::Command::PullRequest(Action::Remote(
                                name.clone(),
                            ))),
                            cx,
                        )
                        .bg(ACTION_SECONDARY),
                    );
                }
                all = all.child(names);
            }
            if let Some(note) = &known.note {
                all = all.child(self.pull_trouble(note, false, cx));
            }
        }
        Some(all)
    }

    /// What leaves this computer and where it goes, before it does.
    pub(super) fn pull_form(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let form = self.pulls.form(&self.project().root)?;
        let plan = &form.plan;
        let heading = match plan.pull() {
            Some(pull) => format!("Push to pull request #{}", pull.number),
            None => "Open a pull request".into(),
        };
        let mut panel = column()
            .id("pull-form")
            .flex_1()
            .overflow_y_scroll()
            .p(px(15.))
            .gap(px(8.))
            .child(
                div()
                    .flex_shrink_0()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(heading),
            );
        // The question lists every commit, so a few are enough here.
        for line in says(plan, 5) {
            panel = panel.child(if line.starts_with('•') {
                muted(line).truncate().flex_shrink_0()
            } else {
                div().flex_shrink_0().child(line)
            });
        }
        if let Some(fields) = &form.fields {
            let framed = |height, view: AnyElement| {
                div()
                    .h(height)
                    .flex_shrink_0()
                    .p(px(4.))
                    .rounded(px(9.))
                    .border_2()
                    .border_color(BORDER_DEFAULT)
                    .bg(SURFACE_INPUT)
                    .child(view)
            };
            let on = form.draft;
            panel = panel
                .child(muted(TITLES).flex_shrink_0())
                .child(framed(
                    type_size(42.),
                    fields.title.view.clone().into_any_element(),
                ))
                .child(muted(TEXTS).flex_shrink_0())
                .child(framed(
                    type_size(170.),
                    fields.text.view.clone().into_any_element(),
                ))
                .child(
                    row().flex_shrink_0().child(
                        button(
                            "pull-draft",
                            "As a draft",
                            on.then_some(Icon::Check),
                            Command::Changes(changes::Command::PullRequest(Action::Draft(!on))),
                            cx,
                        )
                        .aria_toggled(if on { Toggled::True } else { Toggled::False })
                        .bg(if on {
                            SURFACE_SELECTED
                        } else {
                            SURFACE_RAISED
                        }),
                    ),
                );
        }
        panel = panel.children(
            form.problem
                .as_ref()
                .map(|note| self.pull_trouble(note, true, cx)),
        );
        let actions = match self.pull_work(cx) {
            Some(work) => work.flex_shrink_0(),
            None => row()
                .flex_wrap()
                .flex_shrink_0()
                .gap(px(6.))
                .child(self.pull_button("cancel-pull", "Cancel", Action::Cancel, cx))
                .child(if form.spent {
                    button_in(
                        PRIMARY,
                        "look-pull",
                        "Look again",
                        None,
                        Command::Changes(changes::Command::PullRequest(Action::Look)),
                        cx,
                    )
                } else {
                    button_in(
                        PRIMARY,
                        "send-pull",
                        if form.agreed.is_some() {
                            "Try again".into()
                        } else {
                            format!("{}…", verb(plan))
                        },
                        None,
                        Command::Changes(changes::Command::PullRequest(Action::Send)),
                        cx,
                    )
                }),
        };
        Some(panel.child(actions).into_any_element())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::changes::pull_request::sample;

    #[test]
    fn a_pull_request_is_told_in_one_line() {
        let mut pull = sample();
        assert_eq!(line(&pull), "#12 feat: follow the tide · Open");
        pull.checks.passed = 7;
        assert_eq!(
            line(&pull),
            "#12 feat: follow the tide · Open · All 7 checks passed on aaaaaaaaaa"
        );
        pull.checks.running = 2;
        pull.merges = Some(false);
        assert!(
            line(&pull).ends_with(" · Checks running · 7 of 9 on aaaaaaaaaa · Conflicts with main")
        );
        pull.review = Some(crate::changes::pull_request::Decision::Approved);
        pull.merges = Some(true);
        assert!(line(&pull).ends_with(" · Approved"));
        pull.state = crate::changes::pull_request::State::Merged;
        assert!(line(&pull).ends_with(" · Merged · Checks running · 7 of 9 on aaaaaaaaaa"));
    }
}
