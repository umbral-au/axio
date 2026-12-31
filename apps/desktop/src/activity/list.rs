//! The activity list keeps its original order while chat states change.
use crate::picker::{Entry, List, Picker, Place, ROW_LIMIT, Rows, list::Fill};
use crate::theme::{BORDER_STRONG, SURFACE_ACTIVE};
use crate::ui::{Icon, button, row};
use crate::*;
use std::borrow::Cow;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    All,
    Running,
    Review,
    Unread,
    Failed,
    Queued,
}

impl Filter {
    pub fn includes(self, chat: &project::Chat) -> bool {
        match self {
            Self::All => true,
            Self::Running => state::turn(chat).is_some_and(state::State::works),
            Self::Review => state::turn(chat) == Some(state::State::NeedsYou),
            Self::Unread => chat.unread,
            Self::Failed => chat.failed(),
            Self::Queued => !chat.follow_ups.is_empty(),
        }
    }
}

/// The chat of a turn whose project is not open.
pub fn turn_chat(returned: &[meanwhile::Returned], turn: u64) -> Option<&project::Chat> {
    let chats = returned.iter().map(|r| &r.chat);
    chats.into_iter().find(|c| c.agent.latest_id == turn)
}

/// Whether a chat has something for a list of what agents did.
pub fn in_activity(chat: &project::Chat) -> bool {
    !chat.archived && !(chat.agent.history.is_empty() && chat.follow_ups.is_empty())
}

/// A draft is the normal sidebar title for a new chat. Do not expose it in a
/// window-wide list just because a queue exists.
pub fn chat_title(chat: &project::Chat) -> String {
    if chat.agent.history.is_empty() && chat.custom_title.is_empty() {
        "Queued follow-ups".into()
    } else {
        chat.label()
    }
}

struct Activity {
    filter: Filter,
    hidden: Vec<bool>,
}

impl List for Activity {
    fn title(&self, _: &Axio) -> Cow<'static, str> {
        "Agent activity".into()
    }

    fn field(&self) -> (i32, &'static str) {
        (10, "Search agent activity")
    }

    fn nothing(&self, rows: &Rows, app: &Axio) -> &'static str {
        if rows.entries.is_empty() {
            return "No agent turns in this window yet.";
        }
        if !app.field.text().trim().is_empty() {
            return "Try a shorter search or clear the field.";
        }
        match self.filter {
            Filter::Queued => "No chats with queued follow-ups.",
            Filter::All => "No agent turns in this window yet.",
            Filter::Unread => "All replies have been read.",
            Filter::Failed => "No failed or blocked turns.",
            Filter::Running => "No agents are running.",
            Filter::Review => "Nothing needs you.",
        }
    }

    fn fill(&self) -> Option<Fill> {
        Some(|app, _, _| {
            if let Some(picker) = &mut app.picker {
                picker.search_activity(&app.field.text());
            }
        })
    }

    fn add(&self, place: Place, to: gpui::Div, _: &Axio, cx: &mut Context<Axio>) -> gpui::Div {
        if place != Place::Note {
            return to;
        }
        let mut filters = row().gap(px(4.)).flex_shrink_0().flex_wrap();
        for (filter, label, glyph) in [
            (Filter::All, "All", Icon::History),
            (Filter::Running, "Running", Icon::Chat),
            (Filter::Review, "Needs you", Icon::Diff),
            (Filter::Unread, "Unread", Icon::Down),
            (Filter::Failed, "Failed", Icon::Stop),
            (Filter::Queued, "Queued", Icon::History),
        ] {
            let selected = self.filter == filter;
            filters = filters.child(
                button(
                    label,
                    label,
                    glyph,
                    Command::Activity(crate::activity::Command::Filter(filter)),
                    cx,
                )
                .aria_selected(selected)
                .when(selected, |s| {
                    s.bg(SURFACE_ACTIVE).border_color(BORDER_STRONG)
                }),
            );
        }
        to.child(filters)
    }
}

impl Activity {
    fn prepare(projects: &[Project], returned: &[meanwhile::Returned]) -> (Self, Rows) {
        let order =
            |chat: &project::Chat| (state::rank(chat), std::cmp::Reverse(chat.agent.latest_id));
        let mut ranked = Vec::new();
        for turn in returned {
            let label = format!("{} · {}", turn.project(), turn.chat.label());
            let command = Command::Activity(activity::Command::Returned(turn.chat.agent.latest_id));
            ranked.push((order(&turn.chat), Entry::new(label, "", command)));
        }
        for (i, p) in projects.iter().enumerate().skip(1) {
            let label = ui::project_label(projects, i);
            for (n, chat) in p.work.chats.iter().enumerate() {
                if !in_activity(chat) {
                    continue;
                }
                let title = chat_title(chat);
                let entry = Entry::new(
                    format!("{label} · {title}"),
                    "",
                    Command::Chats(chats::Command::Show(i, n)),
                );
                ranked.push((order(chat), entry));
            }
        }
        // Keep row order stable while navigating, even as a run finishes.
        ranked.sort_by_key(|r| r.0);
        let list = Self {
            filter: Filter::All,
            hidden: vec![false; ranked.len()],
        };
        let mut rows = Rows::default();
        rows.entries
            .extend(ranked.into_iter().map(|(_, entry)| entry));
        list.search(&mut rows, "");
        (list, rows)
    }

    fn search(&self, rows: &mut Rows, text: &str) {
        let query = text.trim().to_lowercase();
        if rows.query.as_ref() == Some(&query) {
            return;
        }
        // Keep the ranking from opening. A fuzzy match can cross title and project.
        let mut matches: Vec<_> = rows
            .entries
            .iter()
            .enumerate()
            .filter(|(i, entry)| !self.hidden[*i] && entry.searchable.contains(&query))
            .map(|(i, _)| i)
            .collect();
        let total = matches.len();
        matches.truncate(ROW_LIMIT);
        rows.show(query, matches, total);
    }

    fn apply(
        &mut self,
        rows: &mut Rows,
        filter: Filter,
        projects: &[Project],
        returned: &[meanwhile::Returned],
    ) {
        let previous = std::mem::replace(&mut self.filter, filter);
        let mut changed = false;
        for (entry, was_hidden) in rows.entries.iter().zip(&mut self.hidden) {
            let chat = match entry.command {
                Command::Chats(chats::Command::Show(i, n)) => Some(&projects[i].work.chats[n]),
                Command::Activity(activity::Command::Returned(turn)) => turn_chat(returned, turn),
                _ => continue,
            };
            let hidden = chat.is_none_or(|chat| chat.archived || !filter.includes(chat));
            changed |= hidden != *was_hidden;
            *was_hidden = hidden;
        }
        if changed {
            // A reply may arrive while the user is about to press Return.
            // Anchor the selection to its chat when earlier rows change.
            let anchor = rows.matches.get(rows.selected).copied();
            let query = rows.query.take().unwrap_or_default();
            self.search(rows, &query);
            if previous == filter
                && let Some(index) = anchor
                && let Some(row) = rows.matches.iter().position(|&i| i == index)
            {
                rows.selected = row;
                rows.scroll.scroll_to_item(row);
            }
        }
    }
}

impl Picker {
    #[cfg(test)]
    pub(crate) fn activity(projects: &[Project], returned: &[meanwhile::Returned]) -> Self {
        let (list, rows) = Activity::prepare(projects, returned);
        Self::with(list, rows)
    }

    pub(crate) fn activity_filter(&self) -> Option<Filter> {
        self.shown::<Activity>().map(|(list, _)| list.filter)
    }

    pub(crate) fn search_activity(&mut self, text: &str) {
        if let Some((list, rows)) = self.shown_mut::<Activity>() {
            list.search(rows, text);
        }
    }

    pub(crate) fn filter_activity(
        &mut self,
        filter: Filter,
        projects: &[Project],
        returned: &[meanwhile::Returned],
    ) {
        if let Some((list, rows)) = self.shown_mut::<Activity>() {
            list.apply(rows, filter, projects, returned);
        }
    }
}

impl Axio {
    pub(super) fn open_activity(
        &mut self,
        filter: Filter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.confirming
            && let Some((list, rows)) = self.picker.as_mut().and_then(|p| p.shown_mut::<Activity>())
        {
            list.apply(rows, filter, &self.projects, &self.returned);
            self.wait_until_seen(picker::Lifts::Use);
            window.focus(&self.field.view.focus_handle(cx), cx);
            self.field.focus_text();
            cx.notify();
            return;
        }
        let Some(back) = self.leave_list(window, cx) else {
            return;
        };
        let (mut list, mut rows) = Activity::prepare(&self.projects, &self.returned);
        list.apply(&mut rows, filter, &self.projects, &self.returned);
        self.show_rows(list, rows, "", back, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_only_activity_never_indexes_unsent_words() {
        let folder = project::fixture();
        let mut projects = vec![Project::default(), Project::open(&folder).unwrap()];
        let chat = projects[1].chat_mut();
        chat.note = "unsubmitted queue text".into();
        chat.queue().unwrap();
        chat.note = "unsubmitted composer text".into();
        let mut list = Picker::activity(&projects, &[]);
        assert_eq!(list.total, 1);
        list.search_activity("unsubmitted");
        assert_eq!(list.total, 0);
        list.search_activity("");
        list.filter_activity(Filter::Queued, &projects, &[]);
        assert_eq!(list.total, 1);
        use crate::turns::queue::FollowUps;
        let mut queue = Picker::with(FollowUps, FollowUps::rows(projects[1].chat()));
        FollowUps::search(&mut queue, "queue text");
        assert_eq!(queue.total, 1);
        assert!(matches!(
            queue.choice(),
            Some(Command::Prompt(prompt::Command::LoadFollowUp(_)))
        ));
        FollowUps::search(&mut queue, "composer");
        assert_eq!(queue.total, 0);
    }

    #[test]
    fn failed_activity_includes_read_failures_and_excludes_stopped_and_archived() {
        let folder = project::fixture();
        let mut projects = vec![Project::default(), Project::open(&folder).unwrap()];
        for (n, status) in [
            "Incomplete reply",
            "Tool refused",
            "Finished with errors",
            "Stopped",
            "Complete",
            "Incomplete reply",
        ]
        .into_iter()
        .enumerate()
        {
            if n > 0 {
                projects[1].new_chat();
            }
            let chat = projects[1].chat_mut();
            let mut answer = agent::Answer::default();
            answer.prompt = format!("review {n}");
            answer.status = status;
            chat.agent.history.push(answer);
            chat.unread = n == 0;
            chat.archived = n == 5;
        }
        let mut menu = Picker::commands(true);
        menu.search("activity failed");
        let Some(Command::Activity(activity::Command::Filter(filter))) = menu.choice() else {
            panic!("missing failed activity filter")
        };
        let mut activity = Picker::activity(&projects, &[]);
        activity.filter_activity(filter, &projects, &[]);
        assert_eq!(activity.total, 3);
        activity.search_activity("review 1");
        assert_eq!(activity.total, 1);
        assert!(matches!(
            activity.choice(),
            Some(Command::Chats(chats::Command::Show(1, 1)))
        ));
        projects[1].work.chats[1]
            .agent
            .history
            .last_mut()
            .unwrap()
            .status = "Complete";
        activity.filter_activity(filter, &projects, &[]);
        assert_eq!(activity.total, 0);
    }

    #[test]
    fn activity_lists_turns_whose_project_is_not_open() {
        use crate::agent::{Mode, tests};
        let folder = project::fixture();
        let events = tests::whole_turn("bay", "Low.");
        let (dir, engine) = tests::left_behind(&folder, Some(Mode::ReadOnly), None, &events[..1]);
        let mut chat = project::Chat::default();
        chat.agent.attach(&dir).unwrap();
        let turn = chat.agent.latest_id;
        let mut away = vec![meanwhile::Returned {
            root: "/work/shore".into(),
            linked: None,
            chat,
        }];
        let projects = [Project::default()];
        let mut list = Picker::activity(&projects, &away);
        assert_eq!(list.entries[0].label, "shore · check the tide");
        assert!(
            matches!(list.choice(), Some(Command::Activity(activity::Command::Returned(id))) if id == turn)
        );
        // In a worktree it goes by the project's folder and the branch.
        away[0].linked = Some(group::tests::linked("/work/reef", "fix-tide"));
        let named = Picker::activity(&projects, &away);
        assert_eq!(named.entries[0].label, "reef · fix-tide · check the tide");
        for (filter, count) in [
            (Filter::Running, 1),
            (Filter::Review, 0),
            (Filter::Failed, 0),
            (Filter::All, 1),
        ] {
            list.filter_activity(filter, &projects, &away);
            assert_eq!(list.total, count);
        }
        engine.unlock().unwrap();
        while away[0].chat.agent.running() {
            away[0].pump();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        list.filter_activity(Filter::Unread, &projects, &away);
        assert_eq!(list.total, 1);
        // Its project was opened, so the row leads nowhere.
        away.clear();
        list.filter_activity(Filter::All, &projects, &away);
        assert_eq!(list.total, 0);
    }

    #[test]
    fn a_turn_that_cannot_be_read_is_not_among_the_running_ones() {
        use crate::{agent::Mode, state::tests::at_work};
        let data = project::fixture();
        let folder = project::fixture();
        let mut projects = vec![Project::default(), Project::open(&folder).unwrap()];
        let (other, _a) = at_work(&data, None, false);
        let (asks, _b) = at_work(&data, Some(Mode::Review), true);
        let (runs, _c) = at_work(&data, Some(Mode::ReadOnly), false);
        projects[1].work.chats = vec![runs, other, asks];
        let mut list = Picker::activity(&projects, &[]);
        let places = |list: &Picker| -> Vec<_> {
            let places = list.matches.iter().map(|&i| match list.entries[i].command {
                Command::Chats(chats::Command::Show(_, n)) => n,
                _ => unreachable!(),
            });
            places.collect()
        };
        assert_eq!(places(&list), [2, 1, 0], "not the order of the states");
        list.filter_activity(Filter::Running, &projects, &[]);
        assert_eq!(places(&list), [2, 0]);
    }

    #[test]
    fn activity_filters_preserve_the_query_and_target_as_other_replies_arrive() {
        let folder = project::fixture();
        let mut projects = vec![Project::default(), Project::open(&folder).unwrap()];
        for (n, prompt) in ["Check health", "Check files", "Check tests", "Write docs"]
            .into_iter()
            .enumerate()
        {
            if n != 0 {
                projects[1].new_chat();
            }
            let chat = projects[1].chat_mut();
            let mut answer = agent::Answer::default();
            answer.prompt = prompt.into();
            answer.status = "Complete";
            chat.agent.history.push(answer);
            chat.unread = n > 0;
        }
        let mut picker = Picker::activity(&projects, &[]);
        picker.search_activity("check");
        assert_eq!(picker.total, 3);
        picker.filter_activity(Filter::Unread, &projects, &[]);
        assert_eq!(picker.total, 2);
        picker.step(true);
        assert!(matches!(
            picker.choice(),
            Some(Command::Chats(chats::Command::Show(1, 2)))
        ));
        projects[1].work.chats[1].unread = false;
        picker.filter_activity(Filter::Unread, &projects, &[]);
        assert_eq!(picker.total, 1);
        assert!(matches!(
            picker.choice(),
            Some(Command::Chats(chats::Command::Show(1, 2)))
        ));
        picker.filter_activity(Filter::Review, &projects, &[]);
        assert!(picker.choice().is_none());
        picker.filter_activity(Filter::Running, &projects, &[]);
        assert!(picker.choice().is_none());
        picker.filter_activity(Filter::All, &projects, &[]);
        assert_eq!(picker.total, 3);
        picker.search_activity("");
        assert_eq!(picker.total, 4);
    }

    #[test]
    fn activity_ranks_live_and_unread_chats_and_never_uses_drafts_or_tool_arguments() {
        let one = project::fixture();
        let two = project::fixture();
        let mut projects = vec![
            Project::default(),
            Project::open(&one).unwrap(),
            Project::open(&two).unwrap(),
        ];
        projects[1].chat_mut().note = "private unsent draft".into();
        assert!(Picker::activity(&projects, &[]).choice().is_none());
        for p in &mut projects[1..] {
            let mut answer = agent::Answer::default();
            answer.prompt = "Check health".into();
            answer.status = "Complete";
            answer.tools.push(agent::Step {
                target: "private args".into(),
                ..Default::default()
            });
            p.chat_mut().agent.history.push(answer);
        }
        projects[2].chat_mut().unread = true;
        let mut picker = Picker::activity(&projects, &[]);
        assert!(matches!(
            picker.choice(),
            Some(Command::Chats(chats::Command::Show(2, 0)))
        ));
        picker.search_activity("private");
        assert_eq!(picker.total, 0);
        projects[1].new_chat();
        #[cfg(unix)]
        let mut command = std::process::Command::new("/bin/cat");
        #[cfg(windows)]
        let mut command = {
            let mut c = std::process::Command::new(std::env::current_exe().unwrap());
            c.arg("--list");
            c
        };
        command
            .env_clear()
            .env("AXIO_DIR", one.join("data"))
            .current_dir(&*one);
        projects[1]
            .chat_mut()
            .agent
            .start(
                command,
                agent::Mode::ReadOnly,
                String::new(),
                "Running tests",
            )
            .unwrap();
        let mut picker = Picker::activity(&projects, &[]);
        // A reply that is new comes before a turn that is still at work.
        assert!(matches!(
            picker.choice(),
            Some(Command::Chats(chats::Command::Show(2, 0)))
        ));
        picker.step(true);
        assert!(matches!(
            picker.choice(),
            Some(Command::Chats(chats::Command::Show(1, 1)))
        ));
        picker.search_activity("health");
        assert_eq!(picker.total, 2);
        projects[2].choose_chat(0);
        assert!(!projects[2].chat().unread);
        projects[2].archive_chat();
        assert_eq!(Picker::activity(&projects, &[]).total, 2);
    }
}
