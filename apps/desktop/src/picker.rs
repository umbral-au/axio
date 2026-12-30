//! Keyboard navigation in the current window. A picker owns its directory
//! walk. Closing or replacing it makes late results ineligible.
use super::*;
pub(crate) use crate::activity::Filter;
pub(crate) use crate::files::quick::{files, line_column};
pub(crate) use crate::worktrees::branches;
#[cfg(any(test, feature = "window-trial"))]
pub(crate) use crate::worktrees::setup;
use std::sync::Arc;
mod commands;
pub mod list;
mod outline;
mod shortcuts;
pub use crate::files::SymbolJump;
#[cfg(test)]
pub(crate) use crate::worktrees::switch as worktrees;
pub use commands::Commands;
pub use list::{Back, List, Look, Place};
pub use outline::folded;
use shortcuts::Shortcuts;

pub(crate) const ROW_LIMIT: usize = 80;

pub struct Entry {
    pub label: String,
    pub hint: String,
    pub command: Command,
    pub searchable: String,
}

impl Entry {
    pub(crate) fn new(label: String, hint: &str, command: Command) -> Self {
        Self {
            searchable: label.to_lowercase(),
            label,
            hint: hint.into(),
            command,
        }
    }
}

#[derive(Clone, Copy)]
pub enum Pending {
    Choice,
    Replace,
}

/// The rows of a list, whatever it lists.
#[derive(Default)]
pub struct Rows {
    pub entries: Vec<Entry>,
    pub matches: Vec<usize>,
    pub selected: usize,
    moved: bool,
    pub total: usize,
    pub partial: bool,
    pub scroll: gpui::ScrollHandle,
    pub loading: Option<Arc<()>>,
    pub pending_open: Option<(u64, Pending)>,
    pub query: Option<String>,
}

pub struct Picker {
    pub rows: Rows,
    list: Box<dyn List>,
    pub row: Option<(String, bool)>,
    pub preview: Option<search::replace::Panel>,
    restore: Option<gpui::FocusHandle>,
}

impl std::ops::Deref for Picker {
    type Target = Rows;
    fn deref(&self) -> &Rows {
        &self.rows
    }
}
impl std::ops::DerefMut for Picker {
    fn deref_mut(&mut self) -> &mut Rows {
        &mut self.rows
    }
}

impl Picker {
    /// Whether closing it would lose something the user types.
    pub fn holds(&self, text: &str) -> bool {
        self.written().is_some() || !text.is_empty()
    }

    /// The field, if its text is something a person writes.
    fn written(&self) -> Option<(i32, &'static str)> {
        self.list().filter(|list| list.writes()).map(List::field)
    }
}

impl Picker {
    pub(crate) fn search(&mut self, query: &str) {
        let query = query.trim().to_lowercase();
        if self.query.as_ref() == Some(&query) {
            return;
        }
        let mut hits: Vec<_> = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| Some((rank(&e.searchable, &query)?, i)))
            .collect();
        hits.sort_unstable();
        let total = hits.len();
        let matches = hits.into_iter().take(ROW_LIMIT).map(|(_, i)| i).collect();
        self.show(query, matches, total);
    }

    pub(crate) fn step(&mut self, forward: bool) {
        let n = self.matches.len().max(1);
        self.highlight((self.selected + if forward { 1 } else { n - 1 }) % n);
    }

    fn highlight(&mut self, row: usize) {
        self.pending_open = None;
        self.moved = !self.matches.is_empty();
        self.selected = row;
        self.scroll.scroll_to_item(row);
    }

    #[cfg(axio_appkit)]
    fn announce_selection(&self) {
        if let Some(index) = self.matches.get(self.selected) {
            let entry = &self.entries[*index];
            if matches!(
                entry.command,
                Command::Files(files::Command::JumpToSymbol(_))
            ) {
                transcript::announce(&format!("{}, {}", entry.label, entry.hint));
            } else {
                transcript::announce(&entry.label);
            }
        }
    }

    pub(crate) fn choice(&self) -> Option<Command> {
        self.kind().choice(self)
    }
}

pub(crate) fn rank(path: &str, query: &str) -> Option<u8> {
    let file = path.rsplit('/').next()?;
    if query.is_empty() || file == query || path == query {
        Some(0)
    } else if file.starts_with(query) {
        Some(1)
    } else if file.contains(query) {
        Some(2)
    } else if path.contains(query) {
        Some(3)
    } else {
        let mut chars = path.chars();
        query.chars().all(|c| chars.any(|p| p == c)).then_some(4)
    }
}

impl Axio {
    pub fn open_picker(&mut self, kind: Command, window: &mut Window, cx: &mut Context<Self>) {
        let Some(back) = self.leave_list(window, cx) else {
            return;
        };
        if matches!(kind, Command::Shortcuts) {
            return self.show_rows(Shortcuts, Shortcuts::rows(), "", back, window, cx);
        }
        let rows = self.command_rows();
        self.show_rows(Commands, rows, "", back, window, cx);
    }

    pub fn update_picker(&mut self, step: i32, window: &mut Window, cx: &mut Context<Self>) {
        let fill = self.picker.as_ref().and_then(|p| p.list()?.fill());
        if let Some(fill) = fill {
            fill(self, window, cx);
        }
        if let Some(picker) = &mut self.picker {
            if picker
                .pending_open
                .is_some_and(|(r, _)| r != self.field.revision())
            {
                picker.pending_open = None;
            }
            if picker.preview.is_some() {
                picker.update_preview(&self.field.text(), self.field.revision());
            } else if fill.is_none() {
                picker.search(&self.field.text());
            }
            if step != 0 {
                picker.step(step > 0);
                #[cfg(axio_appkit)]
                picker.announce_selection();
            }
        }
    }

    pub fn page_picker(&mut self, down: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.update_picker(0, window, cx);
        let Some(picker) = &mut self.picker else {
            return;
        };
        let page = picker
            .scroll
            .bottom_item()
            .saturating_sub(picker.scroll.top_item())
            .max(1);
        let row = if down {
            (picker.selected + page).min(picker.matches.len().saturating_sub(1))
        } else {
            picker.selected.saturating_sub(page)
        };
        picker.highlight(row);
        #[cfg(axio_appkit)]
        picker.announce_selection();
        cx.notify();
    }

    pub fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.update_picker(0, window, cx);
        if let Some(cmd) = self
            .picker
            .as_ref()
            .and_then(|p| p.preview.as_ref()?.apply())
        {
            self.act(cmd, window, cx);
            return;
        }
        if let Some(picker) = &mut self.picker
            && picker.loading.is_some()
            && picker.list().is_some_and(|list| list.waits(&picker.rows))
        {
            picker.pending_open = Some((self.field.revision(), Pending::Choice));
            cx.notify();
            return;
        }
        if let Some(command) = self.picker.as_ref().and_then(Picker::choice) {
            self.select_entry(command, window, cx);
        }
    }

    pub(crate) fn finish_pending_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(picker) = &mut self.picker else {
            return;
        };
        let Some((revision, pending)) = picker.pending_open.take() else {
            return;
        };
        let command = match pending {
            Pending::Replace => picker.start_replace(),
            Pending::Choice => picker.choice(),
        };
        if let Some(command) = command
            && revision == self.field.revision()
            && self.field.focused(window, cx)
            && !self.decision_pending(window)
        {
            self.select_entry(command, window, cx);
        }
    }

    pub fn select_entry(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        // Picking a zoom command closes the list. A keyboard shortcut while
        // filtering any picker keeps the field, selection and query.
        if command.changes_text_size() {
            self.dismiss_picker(window, cx);
        }
        self.act(command, window, cx);
    }

    pub fn finish_picker(&mut self) -> Option<gpui::FocusHandle> {
        let picker = self.picker.take()?;
        if let Some(list) = picker.list() {
            list.closed(self);
        }
        picker.restore
    }

    pub fn dismiss_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(field) = self.picker.as_ref().and_then(Picker::written) {
            self.field.set("", field, 0, "", cx);
        }
        if let Some(restore) = self.finish_picker() {
            window.focus(&restore, cx);
        } else {
            self.focus_surface(window, cx);
        }
        cx.notify();
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn go_to_line_only_accepts_positive_positions_in_the_current_file() {
        assert_eq!(line_column("42"), Some((42, 1)));
        assert_eq!(line_column("42:8"), Some((42, 8)));
        assert_eq!(line_column(" :42:8 "), Some((42, 8)));
        for invalid in [
            "",
            "0",
            "12:0",
            "0:3",
            "-1",
            "file:42",
            "1:2:3",
            ":1x",
            "1\n",
            "1\u{200b}2",
            "18446744073709551616",
        ] {
            assert_eq!(line_column(invalid), None, "{invalid:?}");
        }
    }

    #[test]
    fn a_path_field_never_falls_back_to_a_file_or_command() {
        let root = project::fixture();
        let target = Project::open(&root).unwrap().target("README.md").unwrap();
        let mut picker = Picker::with(files::Naming::Move(1, target), Rows::default());
        picker.fill_naming("README.md");
        assert!(picker.choice().is_none());
        picker.fill_naming("docs.md");
        assert!(
            matches!(picker.choice(), Some(Command::Files(files::Command::MoveTo(1, _, to))) if to == "docs.md")
        );
        picker.fill_naming("src/");
        assert!(picker.choice().is_none() && picker.total == 0);
    }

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

    #[test]
    fn matching_favors_filenames_and_accepts_path_fragments() {
        assert!(rank("src/clock.rs", "clock.rs") < rank("clock.rs/test", "clock.rs"));
        assert!(rank("clock.rs", "clkr").is_some());
        assert!(rank("src/clock.rs", "src/cl").is_some());
        assert!(rank("src/clock.rs", "clock/").is_none());
        assert!(rank("名前/雪.rs", "名雪").is_some());
    }

    #[test]
    fn commands_find_projects_and_chats_by_name_after_the_commands() {
        let root = project::fixture();
        let mut projects = Vec::new();
        for name in ["", "shore-files", "reef"] {
            let mut p = Project::default();
            if !name.is_empty() {
                p.root = root.join(name);
            }
            projects.push(p);
        }
        for title in ["Count the waves", "", "Files of the reef"] {
            let chat = project::Chat {
                custom_title: title.into(),
                note: "an unsent draft".into(),
                archived: title.starts_with("Files"),
                ..Default::default()
            };
            projects[2].work.chats.push(chat);
        }
        let mut menu = Picker::commands(true);
        menu.add_places(&projects, &[]);
        let mut found = |query: &str| -> Vec<String> {
            menu.search(query);
            let entries = menu.matches.iter().map(|&i| &menu.entries[i]);
            entries.map(|e| e.label.clone()).collect()
        };
        assert_eq!(found("reef")[..2], ["reef", "reef · Count the waves"]);
        assert_eq!(found("count the")[0], "reef · Count the waves");
        let all = found("");
        assert!(
            !all.iter()
                .any(|label| label.contains("draft") && label.contains('·'))
        );
        assert!(
            !all.iter().any(|label| label.contains("Files of")),
            "archived"
        );
        // A command with the same word stays above a project.
        let files = found("files");
        let at = |label: &str| files.iter().position(|l| l == label).unwrap();
        assert!(at("Toggle files") < at("shore-files"));
        menu.search("waves");
        assert!(matches!(
            menu.choice(),
            Some(Command::Chats(chats::Command::Show(2, _)))
        ));
        menu.search("reef");
        assert!(matches!(
            menu.choice(),
            Some(Command::Chats(chats::Command::Project(2)))
        ));
    }

    #[test]
    fn a_chat_in_a_worktree_goes_by_its_project_and_branch() {
        let chat = |title: &str| {
            let mut chat = project::Chat {
                custom_title: title.into(),
                ..Default::default()
            };
            chat.agent.history.push(agent::Answer::default());
            chat
        };
        let linked = |name| Some(group::tests::linked("/work/reef", name));
        let mut projects = vec![Project::default()];
        for (root, linked) in [("/work/reef", None), ("/trees/one", linked("fix-tide"))] {
            projects.push(Project {
                root: root.into(),
                linked,
                ..Default::default()
            });
        }
        projects[1].work.chats.push(chat("Count the waves"));
        projects[2].work.chats.push(chat("Mend the lamp"));
        let mut menu = Picker::with(Commands, Rows::default());
        menu.add_places(&projects, &[]);
        let labels = |picker: &Picker| {
            let entries = picker.entries.iter();
            entries.map(|e| e.label.clone()).collect::<Vec<_>>()
        };
        assert_eq!(
            labels(&menu),
            [
                "reef",
                "reef · Count the waves",
                "reef · fix-tide",
                "reef · fix-tide · Mend the lamp"
            ]
        );
        assert_eq!(menu.entries[2].hint, "Worktree");
        menu.search("mend");
        assert!(matches!(
            menu.choice(),
            Some(Command::Chats(chats::Command::Show(2, 1)))
        ));
        let activity = labels(&Picker::activity(&projects, &[]));
        assert!(activity.contains(&"reef · fix-tide · Mend the lamp".into()));
        projects[1] = Project::default();
        let mut menu = Picker::with(Commands, Rows::default());
        menu.add_places(&projects, &[]);
        assert_eq!(labels(&menu), ["one", "one · Mend the lamp"]);
    }

    #[test]
    fn keyboard_moves_wrap_and_a_changed_query_resets_the_choice() {
        let mut picker = Picker::commands(true);
        let count = picker.matches.len();
        assert!(count > 6);
        picker.step(false);
        assert_eq!(picker.selected, count - 1);
        picker.step(true);
        assert_eq!(picker.selected, 0);
        picker.step(true);
        picker.search("TERM");
        assert_eq!(picker.selected, 0);
        assert!(matches!(
            picker.choice(),
            Some(Command::Terminal(terminal::Command::Toggle))
        ));
        picker.search("none of these");
        picker.step(false);
        assert!(picker.choice().is_none());
        assert!(Picker::commands(false).entries.iter().all(|e| !matches!(
            e.command,
            Command::Files(files::Command::Open(_)) | Command::Files(files::Command::QuickOpen)
        )));
    }

    #[test]
    fn quick_open_indexes_names_only_and_skips_links_hidden_and_build_trees() {
        let root = project::fixture();
        let root = root.canonicalize().unwrap();
        for dir in ["target", ".hidden", "node_modules"] {
            std::fs::create_dir(root.join(dir)).unwrap();
            std::fs::write(root.join(dir).join("other"), "data").unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("src"), root.join("alias")).unwrap();
        std::fs::write(root.join(".env"), "fixture").unwrap();
        let (names, partial) = files(&root, || false);
        assert_eq!(names, ["README.md", "src/clock.rs"]);
        assert!(!partial);
        assert!(files(&root, || true).0.is_empty());
    }

    #[test]
    fn held_return_cannot_choose_an_arbitrary_comparison() {
        let rows = Rows {
            entries: vec![Entry::new(
                "main".into(),
                "",
                Command::Changes(changes::Command::Compare),
            )],
            ..Default::default()
        };
        let mut p = Picker::with(branches::Purpose::Compare, rows);
        branches::sift(&mut p.rows, "");
        assert!(p.choice().is_none());
        p.step(true);
        assert!(p.choice().is_some());
        branches::sift(&mut p.rows, "main");
        assert!(p.choice().is_some());
    }

    #[test]
    fn branch_actions_are_separate_project_commands() {
        for active in [true, false] {
            let mut picker = Picker::commands(active);
            for label in ["New task worktree…", "Compare with branch…"] {
                picker.search(label.trim_end_matches('…'));
                assert_eq!(
                    picker
                        .matches
                        .iter()
                        .filter(|&&i| picker.entries[i].label == label)
                        .count(),
                    usize::from(active),
                    "{label}",
                );
            }
        }
    }

    #[test]
    fn worktree_switching_is_discoverable_only_in_a_project() {
        for active in [true, false] {
            let mut menu = Picker::commands(active);
            menu.search("worktree");
            assert_eq!(menu.total, 4 * usize::from(active));
            let count = |wanted: fn(&Command) -> bool| {
                let entries = menu.matches.iter().map(|&i| &menu.entries[i].command);
                entries.filter(|command| wanted(command)).count()
            };
            let switch = count(|command| {
                matches!(
                    command,
                    Command::Worktrees(crate::worktrees::Command::Switch)
                )
            });
            let remove = count(|command| {
                matches!(
                    command,
                    Command::Worktrees(crate::worktrees::Command::Remove)
                )
            });
            let setup = count(|command| {
                matches!(
                    command,
                    Command::Worktrees(crate::worktrees::Command::SetUp)
                )
            });
            assert_eq!([switch, remove, setup], [usize::from(active); 3]);
        }
    }
}
