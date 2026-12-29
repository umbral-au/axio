//! The branch at the top of Changes, and its pull request on GitHub.
use super::*;
use crate::changes::pull_request::{Action, Note, Pull, SHOW, branch};

fn line(pull: &Pull) -> String {
    format!("#{} {} · {}", pull.number, pull.title, pull.state.word())
}

impl Axio {
    fn pull_button(
        &self,
        id: &'static str,
        label: impl Into<String>,
        action: Action,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        button(id, label, None, Command::PullRequest(action), cx)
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
    fn pull_trouble(&self, note: &Note, cx: &mut Context<Self>) -> Div {
        let mut all = column().gap(px(4.)).flex_shrink_0().child(
            div()
                .text_color(TEXT_MUTED)
                .text_size(type_size(12.))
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
        let label = if note.unusable {
            "Check again"
        } else {
            "Try again"
        };
        ways = ways.child(self.pull_button("read-pull", label, Action::Look, cx));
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
            None => Some(SHOW),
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
            top = top.child(
                muted(line.clone())
                    .id("pull-state")
                    .role(Role::Label)
                    .aria_label(format!("Pull request {}", line.trim_start_matches('#')))
                    .min_w_0()
                    .truncate(),
            );
        } else if known.is_some_and(|row| row.without(branch)) {
            top = top.child(muted("No pull request"));
        }
        top = top.child(div().flex_1());
        if let Some(offer) = offer {
            top = top.child(self.pull_button("show-pull", offer, Action::Look, cx));
        }
        if pull.is_some_and(|pull| pull.address.is_some()) {
            top = top.child(
                self.pull_button("browse-pull", "Open in browser", Action::Browse, cx)
                    .aria_label("Open pull request in browser"),
            );
        }
        let mut all = column().gap(px(4.)).flex_shrink_0().child(top);
        all = all.children(work);
        if let Some(known) = known {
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
                            Command::PullRequest(Action::Remote(name.clone())),
                            cx,
                        )
                        .bg(ACTION_SECONDARY),
                    );
                }
                all = all.child(names);
            }
            if let Some(note) = &known.note {
                all = all.child(self.pull_trouble(note, cx));
            }
        }
        Some(all)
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
        pull.state = crate::changes::pull_request::State::Merged;
        assert_eq!(line(&pull), "#12 feat: follow the tide · Merged");
    }
}
