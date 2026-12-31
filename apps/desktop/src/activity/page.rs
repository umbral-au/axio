//! The page with every chat that agents worked in, grouped by what it needs.
use super::*;
use crate::page::Open;
use crate::state::{self, State};

// The most urgent first. Each chat is in one group.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) enum Group {
    NeedsYou,
    CantTell,
    Failed,
    Running,
    Waiting,
    Done,
}

impl Group {
    fn title(self) -> &'static str {
        match self {
            Self::NeedsYou => "Needs you",
            Self::CantTell => "Can’t tell",
            Self::Failed => "Failed",
            Self::Running => "Running",
            Self::Waiting => "Waiting",
            Self::Done => "Done",
        }
    }

    // The state is the one that the row shows. A queue counts once the user
    // has seen how the turn before it ended.
    fn of(chat: &project::Chat) -> Option<(Self, State)> {
        let turn = state::turn(chat);
        let queue = || {
            let mut states = state::all(chat).into_iter();
            states.find(|state| matches!(state, State::Waiting | State::Queued(_)))
        };
        Some(match turn {
            Some(state @ State::NeedsYou) => (Self::NeedsYou, state),
            Some(state @ State::CantTell) => (Self::CantTell, state),
            Some(state @ State::Running) => (Self::Running, state),
            Some(state) if state.failed() => (Self::Failed, state),
            Some(state @ State::Ended { word, seen: false }) if word != "New" => {
                (Self::Done, state)
            }
            _ => match queue() {
                Some(state) => (Self::Waiting, state),
                None => (Self::Done, turn?),
            },
        })
    }
}

pub(crate) struct Row {
    pub cmd: Command,
    pub project: String,
    title: String,
    state: State,
    // What else is known, shown after the project.
    facts: String,
    time: String,
    heard: String,
}

impl Row {
    fn new(
        chat: &project::Chat,
        (group, state): (Group, State),
        project: String,
        cmd: Command,
    ) -> Self {
        let title = crate::activity::chat_title(chat);
        let states = state::all(chat);
        let word = state.word();
        let mut facts: Vec<_> = (word != group.title())
            .then_some(word)
            .into_iter()
            .collect();
        let others = states.iter().filter(|other| **other != state);
        facts.extend(
            others
                .filter(|other| other.shows())
                .map(|other| other.word()),
        );
        facts.extend(chat.agent.facts(false));
        let facts = facts.join(" · ");
        let time = if chat.agent.history.is_empty() {
            String::new()
        } else {
            chat.agent.elapsed()
        };
        let mut heard = format!("Open {title}{}", state::spoken(&states));
        if chat.unread {
            heard.push_str(" · unread");
        }
        heard.push_str(&format!(" · {project}"));
        for fact in chat.agent.facts(true) {
            heard.push_str(&format!(" · {fact}"));
        }
        Self {
            cmd,
            project,
            title,
            state,
            facts,
            time,
            heard,
        }
    }
}

/// Every chat with a turn or a queue, also those of turns whose project is not
/// open. A group without any is left out.
pub(crate) fn groups(
    projects: &[Project],
    returned: &[meanwhile::Returned],
) -> Vec<(Group, Vec<Row>)> {
    let mut rows = Vec::new();
    let mut add = |chat: &project::Chat, project: String, cmd: Command| {
        if let Some(at) = Group::of(chat).filter(|_| crate::activity::in_activity(chat)) {
            let order = (at.0, !chat.unread, std::cmp::Reverse(chat.agent.latest_id));
            rows.push((order, Row::new(chat, at, project, cmd)));
        }
    };
    for turn in returned {
        let cmd = Command::Activity(crate::activity::Command::Returned(
            turn.chat.agent.latest_id,
        ));
        add(&turn.chat, turn.project(), cmd);
    }
    for (i, p) in projects.iter().enumerate().skip(1) {
        let project = project_label(projects, i);
        for (n, chat) in p.work.chats.iter().enumerate() {
            add(
                chat,
                project.clone(),
                Command::Chats(chats::Command::Show(i, n)),
            );
        }
    }
    rows.sort_by_key(|(order, _)| *order);
    let mut groups: Vec<(Group, Vec<Row>)> = Vec::new();
    for ((group, ..), row) in rows {
        match groups.last_mut() {
            Some((last, rows)) if *last == group => rows.push(row),
            _ => groups.push((group, vec![row])),
        }
    }
    groups
}

// Fills the width up to a point where lines stay easy to follow.
fn wide(content: impl IntoElement) -> Div {
    div()
        .w_full()
        .max_w(px(1240.))
        .flex_shrink_0()
        .child(content)
}

fn heading(group: Group, count: usize) -> Stateful<Div> {
    let title = group.title();
    let items = if count == 1 { "item" } else { "items" };
    row()
        .id(title)
        .role(Role::Heading)
        .aria_level(2)
        .aria_label(format!("{title}, {count} {items}"))
        .gap(px(7.))
        .px(px(9.))
        .pt(px(14.))
        .pb(px(5.))
        .child(
            muted(title)
                .text_color(TEXT_SECONDARY)
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(muted(count.to_string()))
}

impl Axio {
    pub(super) fn activity_page(
        &self,
        open: &Open,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let groups = groups(&self.projects, &self.returned);
        let list = column()
            .id("activity-list")
            .role(Role::List)
            .aria_label(format!(
                "Activity{}",
                sidebar::counted(&state::tally(self.chats()))
            ))
            .flex_1()
            .items_center()
            .overflow_y_scroll()
            .px(px(18.))
            .pb(px(18.));
        let mut items = browse::Rows::new(self.picker.is_some());
        if groups.is_empty() {
            items.info(
                column()
                    .items_center()
                    .gap(px(10.))
                    .pt(px(40.))
                    .child(muted(
                        "No agents have worked in this window yet. Start one from any chat.",
                    ))
                    .child(named_button(
                        "page-new",
                        "New chat",
                        "New chat",
                        Icon::Note,
                        Command::Chats(chats::Command::New),
                        cx,
                    )),
            );
        } else if groups[0].0 != Group::NeedsYou {
            items.info(wide(heading(Group::NeedsYou, 0)));
            items.info(wide(muted("Nothing needs you.").px(px(9.)).pb(px(5.))));
        }
        for (group, rows) in groups {
            items.info(wide(heading(group, rows.len())));
            for row in rows {
                items.push(self.activity_row(row, cx), false);
            }
        }
        items
            .render(list, &open.list, window, cx)
            .into_any_element()
    }

    fn activity_row(&self, line: Row, cx: &mut Context<Self>) -> Stateful<Div> {
        // Named by its chat, so the keyboard stays on it when it moves.
        let id = match line.cmd {
            Command::Chats(chats::Command::Show(i, n)) => format!("activity-{i}-{n}"),
            Command::Activity(crate::activity::Command::Returned(turn)) => {
                format!("activity-turn-{turn}")
            }
            _ => unreachable!(),
        };
        let cmd = line.cmd;
        let entry = row();
        #[cfg(feature = "navigation-trial")]
        let entry = entry.on_children_prepainted(runner::watch(id.clone().into()));
        entry
            .id(id)
            .w_full()
            .max_w(px(1240.))
            .h(sidebar::row_height(true, self.text_size.factor()))
            .px(px(7.))
            .gap(px(9.))
            .flex_shrink_0()
            .rounded(px(7.))
            .border_2()
            .border_color(CLEAR)
            .role(Role::Button)
            .tab_stop(true)
            .focusable()
            .aria_label(line.heard)
            .cursor_pointer()
            .hover(|s| s.bg(SURFACE_HOVER))
            .focus_visible(|s| s.border_color(FOCUS_RING))
            .child(
                row()
                    .w(px(7.))
                    .flex_shrink_0()
                    .children(parts::shape(line.state)),
            )
            .child(
                column()
                    .flex_1()
                    .child(
                        row()
                            .gap(px(9.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(line.title),
                            )
                            .child(muted(line.time).flex_shrink_0()),
                    )
                    .child(
                        row()
                            .gap(px(9.))
                            .child(muted(line.project).min_w_0().truncate())
                            .child(muted(line.facts).flex_1().min_w_0().truncate()),
                    ),
            )
            .on_click(cx.listener(move |app, _, window, cx| app.act(cmd.clone(), window, cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::Mode;
    use crate::state::tests::{at_work, ended};

    fn shown(groups: &[(Group, Vec<Row>)]) -> Vec<(Group, Vec<&str>)> {
        groups
            .iter()
            .map(|(group, rows)| (*group, rows.iter().map(|r| r.title.as_str()).collect()))
            .collect()
    }

    fn named(name: &str, mut chat: project::Chat) -> project::Chat {
        chat.custom_title = name.into();
        chat
    }

    fn queued(mut chat: project::Chat) -> project::Chat {
        chat.follow_ups
            .push_back(project::FollowUp::new("private follow-up", 0));
        chat
    }

    #[test]
    fn each_chat_is_in_one_group_by_what_it_needs() {
        let data = project::fixture();
        let folder = project::fixture();
        let mut projects = vec![Project::default(), Project::open(&folder).unwrap()];
        let (asks, _asks) = at_work(&data, Some(Mode::Review), true);
        let (runs, _runs) = at_work(&data, Some(Mode::ReadOnly), false);
        let (foreign, _foreign) = at_work(&data, None, false);
        let mut archived = named("archived", ended("Complete", true));
        archived.archived = true;
        projects[1].work.chats = vec![
            named("read", ended("Complete", false)),
            named("new", ended("Complete", true)),
            named("stopped", ended("Stopped", false)),
            named("new with a queue", queued(ended("Complete", true))),
            named("read with a queue", queued(ended("Complete", false))),
            named("only a queue", queued(project::Chat::default())),
            named("runs", runs),
            named("refused", queued(ended("Tool refused", false))),
            named("foreign", foreign),
            named("asks", asks),
            project::Chat::default(),
            archived,
        ];
        let groups = groups(&projects, &[]);
        assert_eq!(
            shown(&groups),
            [
                (Group::NeedsYou, vec!["asks"]),
                (Group::CantTell, vec!["foreign"]),
                (Group::Failed, vec!["refused"]),
                (Group::Running, vec!["runs"]),
                (Group::Waiting, vec!["read with a queue", "only a queue"]),
                (
                    Group::Done,
                    vec!["new", "new with a queue", "read", "stopped"]
                ),
            ]
        );
        let row = |name: &str| {
            let mut rows = groups.iter().flat_map(|(_, rows)| rows);
            rows.find(|row| row.title == name).unwrap()
        };
        // The heading has the word already. A row adds what the heading lacks.
        assert_eq!(row("read").facts, "");
        assert_eq!(row("stopped").facts, "Stopped");
        assert_eq!(row("refused").facts, "Blocked · 1 queued");
        assert_eq!(row("only a queue").facts, "1 queued");
        assert_eq!(row("only a queue").time, "");
        assert!(row("asks").heard.starts_with("Open asks · needs you · "));
        assert!(matches!(
            row("asks").cmd,
            Command::Chats(chats::Command::Show(1, 9))
        ));
    }

    #[test]
    fn no_text_of_a_draft_or_a_queue_is_listed_or_spoken() {
        let folder = project::fixture();
        let mut projects = vec![Project::default(), Project::open(&folder).unwrap()];
        projects[1].chat_mut().note = "private draft".into();
        assert!(groups(&projects, &[]).is_empty());
        let chat = projects[1].chat_mut();
        *chat = queued(std::mem::take(chat));
        chat.note = "private draft".into();
        let groups = groups(&projects, &[]);
        let row = &groups[0].1[0];
        assert_eq!(row.title, "Queued follow-ups");
        for text in [&row.title, &row.facts, &row.heard, &row.project] {
            assert!(!text.contains("private"), "{text}");
        }
        assert!(row.heard.contains(" · draft"), "{}", row.heard);
    }

    #[test]
    fn a_turn_whose_project_is_not_open_leads_to_it() {
        let data = project::fixture();
        let (chat, engine) = at_work(&data, Some(Mode::Review), true);
        let turn = chat.agent.latest_id;
        let away = [meanwhile::Returned {
            root: "/work/shore".into(),
            linked: None,
            chat,
        }];
        let groups = groups(&[Project::default()], &away);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].0, Group::NeedsYou);
        let row = &groups[0].1[0];
        assert_eq!(row.project, "shore");
        assert!(
            matches!(row.cmd, Command::Activity(crate::activity::Command::Returned(id)) if id == turn)
        );
        engine.unlock().unwrap();
    }
}
