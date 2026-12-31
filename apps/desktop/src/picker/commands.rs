//! Everything Axio can do now, then projects and chats by name.
use super::*;
use activity::Filter;
use std::borrow::Cow;
use worktrees::branches;

pub struct Commands;

fn visit(label: &str) -> Command {
    Command::Settings(settings::Command::Visit(label.into()))
}

impl List for Commands {
    fn title(&self, _: &Axio) -> Cow<'static, str> {
        "Commands".into()
    }

    fn field(&self) -> (i32, &'static str) {
        (8, "Search commands")
    }

    fn nothing(&self, _: &Rows, _: &Axio) -> &'static str {
        "Try a shorter search or clear the field."
    }
}

impl Commands {
    /// Those that are always there, and those for any open project.
    fn rows(project: usize) -> Rows {
        let mut choices = vec![
            ("Keyboard shortcuts…", "", Command::Shortcuts),
            (
                "Settings…",
                keys::hint("⌘,", "Ctrl+,"),
                Command::Settings(settings::Command::Open),
            ),
            (
                "Next chat that needs you",
                keys::hint("⌥⌘A", "Ctrl+Alt+A"),
                Command::Activity(activity::Command::NextReview),
            ),
            (
                "Next unread reply",
                keys::hint("⌥⌘U", "Ctrl+Alt+U"),
                Command::Activity(activity::Command::NextUnread),
            ),
            (
                "Larger text",
                keys::hint("⌘+", "Ctrl++"),
                Command::LargerText,
            ),
            (
                "Smaller text",
                keys::hint("⌘−", "Ctrl+−"),
                Command::SmallerText,
            ),
            (
                "Actual size (100%)",
                keys::hint("⌘0", "Ctrl+0"),
                Command::DefaultText,
            ),
            ("Reset window layout", "", visit("Reset window layout")),
            (
                "Open project…",
                keys::hint("⌘O", "Ctrl+O"),
                Command::Chats(chats::Command::Pick),
            ),
            (
                "Agent activity",
                keys::hint("⇧⌘A", "Ctrl+Shift+A"),
                Command::Activity(activity::Command::List),
            ),
            (
                "Activity: search",
                "",
                Command::Activity(activity::Command::Filter(Filter::All)),
            ),
            (
                "Activity: running agents",
                "",
                Command::Activity(activity::Command::Filter(Filter::Running)),
            ),
            (
                "Activity: needs you",
                "",
                Command::Activity(activity::Command::Filter(Filter::Review)),
            ),
            (
                "Activity: unread replies",
                "",
                Command::Activity(activity::Command::Filter(Filter::Unread)),
            ),
            (
                "Activity: failed or blocked turns",
                "",
                Command::Activity(activity::Command::Filter(Filter::Failed)),
            ),
            (
                "Activity: queued follow-ups",
                "",
                Command::Activity(activity::Command::Filter(Filter::Queued)),
            ),
            (
                "Save draft copy…",
                "",
                Command::Prompt(prompt::Command::SaveDraft),
            ),
            (
                "Recover draft…",
                "",
                Command::Prompt(prompt::Command::RecoverDraft),
            ),
            (
                "Toggle sidebar",
                keys::hint("⌘B", "Ctrl+B"),
                Command::Sidebar,
            ),
            terminal::TOGGLE,
            (
                "Focus prompt",
                keys::hint("⌘L", "Ctrl+L"),
                Command::Prompt(prompt::Command::Draft),
            ),
        ];
        if project != 0 {
            choices.splice(
                0..0,
                [
                    (
                        "Save All Files",
                        keys::hint("⌥⌘S", "Ctrl+Alt+S"),
                        Command::Files(files::Command::SaveAll),
                    ),
                    (
                        "Review queued follow-ups…",
                        "",
                        Command::Prompt(prompt::Command::FollowUps),
                    ),
                    (
                        "Queue follow-up in this chat",
                        "",
                        Command::Prompt(prompt::Command::QueueFollowUp),
                    ),
                    (
                        "Load next follow-up for review",
                        "",
                        Command::Prompt(prompt::Command::NextFollowUp),
                    ),
                    (
                        "Send next queued follow-up",
                        "",
                        Command::Prompt(prompt::Command::SendQueued),
                    ),
                    (
                        "Toggle line wrapping",
                        "",
                        Command::Files(files::Command::ToggleWrap),
                    ),
                    (
                        "Close Other Saved Tabs",
                        "",
                        Command::Files(files::Command::CloseOtherSaved),
                    ),
                    (
                        "Switch worktree…",
                        keys::hint("⇧⌘X", "Ctrl+Shift+X"),
                        Command::Worktrees(crate::worktrees::Command::Switch),
                    ),
                    (
                        "Remove worktree…",
                        "",
                        Command::Worktrees(crate::worktrees::Command::Remove),
                    ),
                    (
                        "Set up new worktrees…",
                        if cfg!(unix) {
                            "Files and a command"
                        } else {
                            "Files to copy"
                        },
                        Command::Worktrees(crate::worktrees::Command::SetUp),
                    ),
                    (
                        "New task worktree…",
                        "New branch",
                        Command::Worktrees(crate::worktrees::Command::Branches(
                            branches::Purpose::NewTask,
                        )),
                    ),
                    (
                        "Compare with branch…",
                        "Since split",
                        Command::Worktrees(crate::worktrees::Command::Branches(
                            branches::Purpose::Compare,
                        )),
                    ),
                    commits::OPEN,
                    (
                        "Quick open file",
                        keys::hint("⌘P", "Ctrl+P"),
                        Command::Files(files::Command::QuickOpen),
                    ),
                    crate::search::FIND,
                    crate::search::NEXT,
                    crate::search::PREVIOUS,
                    (
                        "New file…",
                        keys::hint("⌥⌘N", "Ctrl+Alt+N"),
                        Command::Files(files::Command::New),
                    ),
                    ("New folder…", "", Command::Files(files::Command::NewFolder)),
                    (
                        "Rename or move file…",
                        "F2 in Files",
                        Command::Files(files::Command::Move),
                    ),
                    (
                        "Delete file…",
                        keys::hint("⌘⌫ in Files", "Delete in Files"),
                        Command::Files(files::Command::Delete),
                    ),
                    (
                        "New chat",
                        keys::hint("⌘N", "Ctrl+N"),
                        Command::Chats(chats::Command::New),
                    ),
                    (
                        "Search chats and prompts",
                        keys::hint("⌘K", "Ctrl+K"),
                        Command::Chats(chats::Command::Search),
                    ),
                    (
                        "Refresh history",
                        "",
                        Command::Chats(chats::Command::LoadSaved(project)),
                    ),
                    (
                        "Toggle files",
                        keys::hint("⌘1", "Ctrl+1"),
                        Command::Files(files::Command::Toggle),
                    ),
                    (
                        "Recover File Edits…",
                        "",
                        Command::Prompt(prompt::Command::Recover),
                    ),
                    (
                        "Draft recovery…",
                        "",
                        Command::Prompt(prompt::Command::DraftRecovery),
                    ),
                    (
                        "Delete names and pins…",
                        "",
                        Command::Chats(chats::Command::ChatOrganization),
                    ),
                    (
                        "Close project…",
                        "",
                        Command::Chats(chats::Command::CloseProject),
                    ),
                    (
                        "Follow-up recovery…",
                        "",
                        Command::Prompt(prompt::Command::FollowUpRecovery),
                    ),
                    (
                        "Remove project…",
                        "",
                        Command::Chats(chats::Command::RemoveProject),
                    ),
                    (
                        "Go to line and column…",
                        keys::hint("⇧⌘O", "Ctrl+Shift+O"),
                        Command::Files(files::Command::GoToLine),
                    ),
                    (
                        "Go back in editor",
                        keys::hint("⌘[", "Alt+←"),
                        Command::Files(files::Command::LocationBack),
                    ),
                    (
                        "Go forward in editor",
                        keys::hint("⌘]", "Alt+→"),
                        Command::Files(files::Command::LocationForward),
                    ),
                    (
                        "Next File",
                        keys::hint("⇧⌘]", "Ctrl+Shift+]"),
                        Command::Files(files::Command::Next),
                    ),
                    (
                        "Previous File",
                        keys::hint("⇧⌘[", "Ctrl+Shift+["),
                        Command::Files(files::Command::Previous),
                    ),
                    (
                        "Close File",
                        keys::hint("⌥⌘W", "Ctrl+Alt+W"),
                        Command::Files(files::Command::Close),
                    ),
                    (
                        "Reopen Closed File",
                        keys::hint("⇧⌘T", "Ctrl+Shift+T"),
                        Command::Files(files::Command::Reopen),
                    ),
                    (
                        "Toggle changes",
                        keys::hint("⌘2", "Ctrl+2"),
                        Command::Changes(changes::Command::Toggle),
                    ),
                    (
                        "Review all changes",
                        "",
                        Command::Changes(changes::Command::CompareScope(changes::Scope::All)),
                    ),
                    (
                        "Review staged files",
                        "",
                        Command::Changes(changes::Command::CompareScope(changes::Scope::Staged)),
                    ),
                    (
                        "Review unstaged files",
                        "",
                        Command::Changes(changes::Command::CompareScope(changes::Scope::Unstaged)),
                    ),
                    (
                        "Review untracked files",
                        "",
                        Command::Changes(changes::Command::CompareScope(changes::Scope::Untracked)),
                    ),
                    (
                        "Review tracked files",
                        "",
                        Command::Changes(changes::Command::CompareScope(changes::Scope::Tracked)),
                    ),
                    (
                        "Add file selection to draft",
                        "",
                        Command::Prompt(prompt::Command::AddSelection),
                    ),
                    (
                        "Focus file",
                        keys::hint("⇧⌘E", "Ctrl+Shift+E"),
                        Command::Files(files::Command::Focus),
                    ),
                    find::FIND,
                    find::REPLACE,
                    (
                        "Jump to latest reply",
                        keys::hint("⇧⌘L", "Ctrl+Shift+L"),
                        Command::Chats(chats::Command::Latest),
                    ),
                    ("Rename chat", "", Command::Chats(chats::Command::Rename)),
                    ("Delete chat…", "", Command::Chats(chats::Command::Delete)),
                    (
                        "Toggle archived chats",
                        "",
                        Command::Chats(chats::Command::Archived),
                    ),
                ],
            );
        }
        let entries = choices
            .into_iter()
            .map(|(label, hint, command)| Entry::new(label.to_owned(), hint, command))
            .collect();
        Rows {
            entries,
            ..Rows::default()
        }
    }
}

impl Axio {
    pub(super) fn command_rows(&self) -> Rows {
        let mut rows = Commands::rows(self.index);
        // New chat starts in the project's main folder.
        if group::branch(&self.projects, self.index).is_some() {
            rows.entries.push(Entry::new(
                "New chat in this worktree".into(),
                "",
                Command::Chats(chats::Command::NewHere),
            ));
        }
        if self.kept_words.is_some() {
            rows.entries.push(Entry::new(
                "Copy the last dictated words".into(),
                "Not inserted",
                Command::Voice(voice::Command::KeptWords(true)),
            ));
        }
        if let Some(set_up) = &self.setting_up {
            rows.entries.push(set_up.command());
        }
        // Git keeps a file here in a worktree and a folder in the main one.
        if self.index != 0 && self.project().root.join(".git").is_file() {
            let lost = changes::worktrees::lost::lost(&self.project().root);
            let (label, command) = match lost {
                true => (
                    "Get this worktree back…",
                    Command::Worktrees(crate::worktrees::Command::GetBack),
                ),
                false => (
                    "Remove this worktree…",
                    Command::Worktrees(crate::worktrees::Command::RemoveThis),
                ),
            };
            rows.entries.push(Entry::new(label.into(), "", command));
        }
        let chat = self.project().chat();
        if self.index != 0
            && !chat.archived
            && let Some(target) = chat.agent.turn_files()
        {
            use crate::turn_files::Action;
            rows.entries.push(Entry::new(
                "Review this turn".into(),
                "File edits",
                Command::Turns(turns::Command::Files(Action::Review, target.run)),
            ));
            if chat
                .agent
                .turn_review
                .as_ref()
                .is_some_and(|r| r.can_undo())
            {
                rows.entries.push(Entry::new(
                    "Undo file edits…".into(),
                    "Latest turn",
                    Command::Turns(turns::Command::Files(Action::Undo, target.run)),
                ));
            }
        }
        let asked = self.project().chat().agent.pending_review();
        if let Some((run, r)) = asked.filter(|(_, r)| r.takes_note()) {
            rows.entries.push(Entry::new(
                "Decline with note…".into(),
                "Needs you",
                Command::Turns(turns::Command::DeclineNote(run, r.request)),
            ));
        }
        if let Some(allowed) = self.project().chat().agent.allowed() {
            rows.entries.push(Entry::new(
                "Ask before every command again".into(),
                &allowed,
                Command::Turns(turns::Command::ForgetAllowed),
            ));
        }
        rows.entries.extend(self.terminal_rows());
        rows.entries.extend(self.undo_replace_row());
        if let Some(target) = self.line_target() {
            if symbols::supported(&target.path) {
                rows.entries.push(Entry::new(
                    "Go to symbol…".into(),
                    keys::hint("⌘R", "Ctrl+R"),
                    Command::Files(files::Command::GoToSymbol),
                ));
            }
            use project::lines::Action::*;
            for (name, hint, action) in [
                ("Move lines up", keys::hint("⌃⌘↑", "Alt+↑"), Up),
                ("Move lines down", keys::hint("⌃⌘↓", "Alt+↓"), Down),
                ("Duplicate lines", keys::hint("⌘D", "Ctrl+D"), Duplicate),
                ("Toggle line comment", keys::hint("⌘/", "Ctrl+/"), Comment),
            ] {
                if action != Comment || project::lines::marker(&target.path).is_some() {
                    rows.entries.push(Entry::new(
                        name.into(),
                        hint,
                        Command::Files(files::Command::EditLines(action, target.clone())),
                    ));
                }
            }
        }
        if self.project_composer() {
            rows.entries.push(Entry::new(
                "Insert file path into prompt".into(),
                keys::hint("⇧⌘M", "Ctrl+Shift+M"),
                Command::Prompt(prompt::Command::InsertPath),
            ));
            rows.entries.push(Entry::new(
                "Add picture to prompt…".into(),
                "",
                Command::Prompt(prompt::Command::AddPicture),
            ));
        }
        if self.can_move_draft() {
            rows.entries.push(Entry::new(
                "Move draft to another chat…".into(),
                "",
                Command::Prompt(prompt::Command::MoveDraft),
            ));
            rows.entries.push(Entry::new(
                "Send in a new worktree…".into(),
                "Review first",
                Command::Worktrees(crate::worktrees::Command::Send),
            ));
        }
        if self.project().chat().can_refresh() && !self.project().history.loading {
            rows.entries.push(Entry::new(
                "Refresh saved chat".into(),
                "Latest messages",
                Command::Chats(chats::Command::Refresh),
            ));
        }
        if !self.recent.is_empty() {
            rows.entries.push(Entry::new(
                "Resume recent project…".into(),
                "",
                Command::Chats(chats::Command::RecentProjects),
            ));
        }
        // Choosing it says why, if these files cannot be committed.
        if self.project().can_commit() || self.project().commit_refusal().is_some() {
            rows.entries.push(Entry::new(
                "Commit staged changes…".into(),
                "Local",
                Command::Changes(changes::Command::CommitStaged),
            ));
        }
        for (label, hint, command) in self.pull_commands() {
            rows.entries.push(Entry::new(label, hint, command));
        }
        if let Some(target) = self.project().index_target(self.index) {
            rows.entries.push(Entry::new(
                target.label().into(),
                "Whole file",
                Command::Changes(changes::Command::IndexFile(Arc::new(target))),
            ));
        }
        if let Some(target) = self.project().patch_target(self.index) {
            rows.entries.push(Entry::new(
                "Add patch to draft".into(),
                "",
                Command::Changes(changes::Command::AddPatch(target)),
            ));
        }
        let page = self.project().patch_page();
        for (label, page) in [
            ("Next patch lines", Some(page + 1)),
            ("Previous patch lines", page.checked_sub(1)),
        ] {
            if let Some(target) = page.and_then(|page| self.project().page_target(self.index, page))
            {
                rows.entries.push(Entry::new(
                    label.into(),
                    "",
                    Command::Changes(changes::Command::PatchPage(target)),
                ));
            }
        }
        if self.project().has_changed_lines() {
            rows.entries.push(Entry::new(
                "Jump to changed line".into(),
                "",
                Command::Changes(changes::Command::Lines),
            ));
        }
        rows.link_settings(self.setting_sections());
        rows.add_places(&self.projects, &self.recent);
        rows
    }
}

impl Rows {
    pub(crate) fn link_settings(&mut self, sections: Vec<settings::Section>) {
        for section in sections {
            for setting in section.rows {
                if self.entries.iter().any(|e| e.label == setting.label) {
                    continue;
                }
                let cmd = match setting.command {
                    Command::Sidebar | Command::Wider | Command::Narrower => setting.command,
                    _ => visit(&setting.label),
                };
                self.entries
                    .push(Entry::new(setting.label, section.title, cmd));
            }
        }
    }
}

#[cfg(test)]
impl Picker {
    pub(crate) fn commands(project: bool) -> Self {
        let mut picker = Self::with(Commands, Commands::rows(usize::from(project)));
        picker.search("");
        picker
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
                data: crate::chats::ChatData {
                    custom_title: title.into(),
                    note: "an unsent draft".into(),
                    archived: title.starts_with("Files"),
                    ..Default::default()
                },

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
    fn refresh_history_is_for_the_project_on_screen() {
        let mut picker = Picker::commands(true);
        picker.search("Refresh history");
        assert!(matches!(
            picker.choice(),
            Some(Command::Chats(chats::Command::LoadSaved(1)))
        ));
        let mut scratch = Picker::commands(false);
        scratch.search("Refresh history");
        assert!(!matches!(
            scratch.choice(),
            Some(Command::Chats(chats::Command::LoadSaved(_)))
        ));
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
