//! Everything Axio can do now, then projects and chats by name.
mod available;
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

    fn count(&self, rows: &Rows, _: &Axio) -> Option<Cow<'static, str>> {
        (!rows.matches.is_empty() && rows.selected == rows.matches.len())
            .then_some("Select a command".into())
    }

    fn returns(&self) -> Option<&'static str> {
        Some("↵  Run")
    }

    fn nothing(&self, _: &Rows, _: &Axio) -> &'static str {
        "Try a shorter search or clear the field."
    }
}

impl Commands {
    pub(crate) fn icon(command: &Command) -> Option<ui::Icon> {
        use crate::{
            chats::Command as Chat, files::Command as File, prompt::Command as Prompt, ui::Icon,
        };
        Some(match command {
            c if c.stops() => Icon::Stop,
            Command::Shortcuts | Command::LargerText | Command::SmallerText => return None,
            Command::DefaultText
            | Command::ResetLayout
            | Command::Chats(Chat::Refresh | Chat::LoadSaved(_)) => Icon::Reload,
            Command::Narrower | Command::Wider | Command::Sidebar => Icon::Sidebar,
            Command::Files(File::SaveAll) | Command::Prompt(Prompt::SaveDraft) => Icon::Save,
            Command::Files(File::Close | File::CloseOtherSaved)
            | Command::Chats(Chat::CloseProject)
            | Command::Terminal(terminal::Command::Close(_)) => Icon::Close,
            Command::Files(File::Delete)
            | Command::Chats(Chat::Delete | Chat::RemoveProject | Chat::ChatOrganization)
            | Command::Worktrees(worktrees::Command::Remove | worktrees::Command::RemoveThis) => {
                Icon::Trash
            }
            Command::Files(File::QuickOpen | File::Focus | File::Next | File::Previous) => {
                Icon::File
            }
            Command::Files(File::Reopen)
            | Command::Prompt(Prompt::Recover | Prompt::RecoverDraft | Prompt::FollowUpRecovery) => {
                Icon::History
            }
            Command::Prompt(
                Prompt::FollowUps
                | Prompt::QueueFollowUp
                | Prompt::NextFollowUp
                | Prompt::SendQueued,
            )
            | Command::Activity(activity::Command::Filter(Filter::Queued)) => Icon::Chat,
            Command::Terminal(_) => Icon::Terminal,
            Command::Voice(voice::Command::KeptWords(true)) => Icon::Copy,
            Command::ProjectSearch(crate::search::Command::Edit(
                crate::search::replace::Action::Undo(_),
            )) => Icon::Back,
            Command::Find(_)
            | Command::ProjectSearch(
                crate::search::Command::Open
                | crate::search::Command::Next
                | crate::search::Command::Previous,
            )
            | Command::Chats(Chat::Search)
            | Command::Activity(activity::Command::Filter(Filter::All)) => Icon::Search,
            _ => match command.of()?.icon() {
                Icon::Search => return None,
                icon => icon,
            },
        })
    }

    // A fuzzy match can make “stop” find “Send next queued follow-up”.
    // Skip unsafe defaults without changing the rank of eligible matches.
    pub(super) fn select_first(hits: &mut [(u8, usize)], entries: &[Entry], query: &str) -> bool {
        let word = query.split_whitespace().next().unwrap_or_default();
        let first = hits.iter().position(|&(_, i)| {
            let entry = &entries[i];
            match entry.command {
                Command::ResetLayout => word == "reset",
                Command::Chats(chats::Command::ChatOrganization)
                    if matches!(word, "names" | "pins") =>
                {
                    true
                }
                Command::Prompt(prompt::Command::SendQueued)
                | Command::Worktrees(
                    worktrees::Command::Send
                    | worktrees::Command::Remove
                    | worktrees::Command::RemoveThis,
                )
                | Command::Files(files::Command::Delete)
                | Command::Chats(
                    chats::Command::Delete
                    | chats::Command::RemoveProject
                    | chats::Command::ChatOrganization,
                ) => word.len() >= 2 && entry.searchable.starts_with(word),
                _ => true,
            }
        });
        let Some(first) = first else { return false };
        hits[..=first].rotate_right(1);
        true
    }

    pub(super) fn rank(entry: &Entry, query: &str) -> Option<u8> {
        let old: &[&str] = match &entry.command {
            Command::Sidebar => &["toggle sidebar"],
            Command::Terminal(terminal::Command::Toggle) => &["toggle terminal"],
            Command::Files(files::Command::Toggle) => &["toggle files"],
            Command::Changes(changes::Command::Toggle) => &["toggle changes"],
            Command::Files(files::Command::QuickOpen) => &["quick open file"],
            Command::Files(files::Command::ToggleWrap) => &["toggle line wrapping", "word wrap"],
            Command::Settings(settings::Command::Visit(name)) if name == "Wrap editor lines" => {
                &["toggle line wrapping", "word wrap"]
            }
            Command::Chats(chats::Command::Search) => &["find chat", "search chats and prompts"],
            Command::Activity(activity::Command::List) => &["agent activity"],
            Command::Activity(activity::Command::Filter(Filter::All)) => &["activity: search"],
            Command::DefaultText => &["actual text size"],
            Command::Prompt(prompt::Command::DraftRecovery) => &["project recovery…"],
            _ => &[],
        };
        std::iter::once(entry.searchable.as_str())
            .chain(old.iter().copied())
            .filter_map(|name| super::rank(name, query))
            .min()
    }

    /// Those that are always there, and those for any open project.
    fn rows(
        project: usize,
        p: &Project,
        row: Option<&(String, bool)>,
        sidebar: bool,
        page: bool,
    ) -> Rows {
        let dock = p.dock.filter(|_| !page && !p.work.expanded);
        let mut choices = vec![
            (
                "Open project…",
                keys::hint("⌘O", "Ctrl+O"),
                Command::Chats(chats::Command::Pick),
            ),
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
            ("Reset window layout", "", Command::ResetLayout),
            (
                "Activity",
                keys::hint("⇧⌘A", "Ctrl+Shift+A"),
                Command::Activity(activity::Command::List),
            ),
            (
                "Search activity",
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
                if sidebar {
                    "Hide sidebar"
                } else {
                    "Show sidebar"
                },
                keys::hint("⌘B", "Ctrl+B"),
                Command::Sidebar,
            ),
            ("Widen sidebar", "Look", Command::Wider),
            ("Narrow sidebar", "Look", Command::Narrower),
            (
                "Focus prompt",
                keys::hint("⌘L", "Ctrl+L"),
                Command::Prompt(prompt::Command::Draft),
            ),
        ];
        if project != 0 {
            if p.chat().agent.target().is_some() {
                choices.push((
                    "Stop turn…",
                    keys::hint("⌘.", "Ctrl+."),
                    Command::Turns(turns::Command::Stop),
                ));
            }
            choices.push(terminal::toggle(!page && p.work.panel));
            choices.splice(
                0..0,
                [
                    (
                        "Save all files",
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
                        "Wrap editor lines",
                        "",
                        Command::Files(files::Command::ToggleWrap),
                    ),
                    (
                        "Close other saved tabs",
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
                        "Quick open",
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
                        "Search chats",
                        keys::hint("⌘K", "Ctrl+K"),
                        Command::Chats(chats::Command::Search),
                    ),
                    (
                        "Refresh history",
                        "",
                        Command::Chats(chats::Command::LoadSaved(project)),
                    ),
                    (
                        if dock == Some(Dock::Files) {
                            "Hide files"
                        } else {
                            "Show files"
                        },
                        keys::hint("⌘1", "Ctrl+1"),
                        Command::Files(files::Command::Toggle),
                    ),
                    (
                        "Recover file edits…",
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
                        "Next file",
                        keys::hint("⇧⌘]", "Ctrl+Shift+]"),
                        Command::Files(files::Command::Next),
                    ),
                    (
                        "Previous file",
                        keys::hint("⇧⌘[", "Ctrl+Shift+["),
                        Command::Files(files::Command::Previous),
                    ),
                    (
                        "Close file",
                        keys::hint("⌥⌘W", "Ctrl+Alt+W"),
                        Command::Files(files::Command::Close),
                    ),
                    (
                        "Reopen closed file",
                        keys::hint("⇧⌘T", "Ctrl+Shift+T"),
                        Command::Files(files::Command::Reopen),
                    ),
                    (
                        if dock == Some(Dock::Changes) {
                            "Hide changes"
                        } else {
                            "Show changes"
                        },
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
            .filter(|(_, _, command)| {
                !page || !matches!(command, Command::Files(files::Command::ToggleWrap))
            })
            .filter(|(_, _, command)| available::in_project(command, p, row))
            .map(|(label, hint, command)| Entry::new(label.to_owned(), hint, command))
            .collect();
        Rows {
            entries,
            ..Rows::default()
        }
    }
}

impl Axio {
    pub(super) fn command_rows(&self, back: &Back, window: &Window, cx: &App) -> Rows {
        let mut rows = Commands::rows(
            self.index,
            self.project(),
            back.row.as_ref(),
            self.layout.sidebar,
            self.page.is_some(),
        );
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
        rows.entries
            .extend(self.work().terminals.command_rows(self.index));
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
            let [up, down, duplicate] =
                available::line_actions(&self.project().current().unwrap().text, target.selection);
            let comment = project::lines::marker(&target.path).is_some();
            for (name, hint, action, offered) in [
                ("Move lines up", keys::hint("⌃⌘↑", "Alt+↑"), Up, up),
                ("Move lines down", keys::hint("⌃⌘↓", "Alt+↓"), Down, down),
                (
                    "Duplicate lines",
                    keys::hint("⌘D", "Ctrl+D"),
                    Duplicate,
                    duplicate,
                ),
                (
                    "Toggle line comment",
                    keys::hint("⌘/", "Ctrl+/"),
                    Comment,
                    comment,
                ),
            ] {
                if offered {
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
        if self.project().can_commit() && self.project().commit_refusal().is_none() {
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
        rows.entries.retain(|e| self.offers(&e.command, window, cx));
        if self.index != 0 {
            rows.order_commands();
        }
        rows.add_places(&self.projects, &self.recent);
        rows
    }
}

impl Rows {
    fn order_commands(&mut self) {
        use crate::{
            chats::Command as Chat, files::Command as File, prompt::Command as Prompt,
            worktrees::Command as Tree,
        };
        self.entries.sort_by_key(|entry| match entry.command {
            Command::Chats(Chat::New | Chat::NewHere) => 0,
            Command::Chats(Chat::Search) => 1,
            Command::Files(File::Toggle) => 2,
            Command::Files(File::QuickOpen) => 3,
            Command::ProjectSearch(crate::search::Command::Open) => 4,
            Command::Changes(changes::Command::Toggle) => 5,
            Command::Turns(turns::Command::Stop) => 6,
            Command::Chats(Chat::Pick)
            | Command::Shortcuts
            | Command::Settings(settings::Command::Open) => 7,
            Command::Settings(settings::Command::Visit(_)) => 9,
            Command::Prompt(
                Prompt::Recover
                | Prompt::RecoverDraft
                | Prompt::DraftRecovery
                | Prompt::FollowUpRecovery,
            )
            | Command::Worktrees(Tree::GetBack | Tree::Remove | Tree::RemoveThis)
            | Command::Chats(
                Chat::CloseProject | Chat::RemoveProject | Chat::Delete | Chat::ChatOrganization,
            )
            | Command::Files(
                File::Delete
                | File::Next
                | File::Previous
                | File::Close
                | File::Reopen
                | File::CloseOtherSaved,
            ) => 10,
            _ => 8,
        });
    }

    pub(crate) fn link_settings(&mut self, sections: Vec<settings::Section>) {
        for section in sections {
            for setting in section.rows {
                // Wrapping is still a preference when there is no editor to change.
                if matches!(setting.command, Command::Files(files::Command::ToggleWrap))
                    && self
                        .entries
                        .iter()
                        .any(|e| matches!(e.command, Command::Files(files::Command::ToggleWrap)))
                {
                    continue;
                }
                if matches!(
                    setting.command,
                    Command::Sidebar
                        | Command::Wider
                        | Command::Narrower
                        | Command::LargerText
                        | Command::SmallerText
                        | Command::DefaultText
                        | Command::Shortcuts
                        | Command::ResetLayout
                        | Command::Chats(chats::Command::ChatOrganization)
                        | Command::Worktrees(worktrees::Command::SetUp)
                        | Command::Prompt(
                            prompt::Command::DraftRecovery | prompt::Command::FollowUpRecovery
                        )
                ) {
                    continue;
                }
                let cmd = visit(&setting.label);
                self.entries
                    .push(Entry::new(setting.label, section.title, cmd));
            }
        }
    }
}

#[cfg(test)]
impl Picker {
    pub(crate) fn commands(project: bool) -> Self {
        Self::commands_for(usize::from(project), &Project::default())
    }

    pub(crate) fn commands_for(index: usize, project: &Project) -> Self {
        let mut rows = Commands::rows(index, project, None, true, false);
        if index != 0 {
            rows.order_commands();
        }
        let mut picker = Self::with(Commands, rows);
        picker.search("");
        picker
    }
}

#[cfg(test)]
mod tests;
