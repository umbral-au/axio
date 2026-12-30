//! Keyboard navigation in the current window. A picker owns its directory
//! walk. Closing or replacing it makes late results ineligible.
use super::*;
use std::sync::Arc;
#[path = "worktrees/branches.rs"]
pub mod branches;
mod decline;
mod dictionary;
#[path = "worktrees/launch.rs"]
mod launch;
pub mod list;
pub mod models;
mod outline;
mod paths;
mod quick;
#[path = "worktrees/removal.rs"]
mod removal;
pub mod search;
#[path = "worktrees/setup.rs"]
pub mod setup;
mod shortcuts;
pub use list::{Back, List, Look, Place};
pub use outline::{SymbolJump, folded};
mod transfer;
#[path = "worktrees/switch.rs"]
pub mod worktrees;
pub use transfer::DraftTarget;

const ROW_LIMIT: usize = 80;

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

pub struct Entry {
    pub label: String,
    pub hint: String,
    pub command: Command,
    pub searchable: String,
    hidden: bool,
}

impl Entry {
    pub(crate) fn new(label: String, hint: &str, command: Command) -> Self {
        Self {
            searchable: label.to_lowercase(),
            hidden: false,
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

#[derive(Default)]
pub struct Picker {
    pub rows: Rows,
    list: Option<Box<dyn List>>,
    pub recent: bool,
    pub worktrees: bool,
    /// The worktrees are listed to remove one.
    pub removal: bool,
    pub branches: Option<branches::Purpose>,
    pub task: Option<Arc<branches::Choice>>,
    // The prompt that waits for this task's name.
    launch: Option<Arc<launch::Launch>>,
    pub terminal_name: Option<u64>,
    pub commit: bool,
    pub commit_error: Option<(u64, String)>,
    pub task_error: Option<(String, &'static str)>,
    pub decline: Option<(u64, u64)>,
    pub position: Option<(usize, usize)>,
    file_query: Option<String>,
    active_file: Option<String>,
    pub files: bool,
    destination: Option<paths::Destination>,
    pub activity: Option<Filter>,
    pub settings: bool,
    pub dictionary: Option<Vec<dictation::text::Entry>>,
    /// What new worktrees get, to choose from.
    pub setup: Option<setup::Chooser>,
    /// The steps of the newest set-up are shown above the list.
    pub setting_up: bool,
    pub shortcuts: bool,
    pub queue: bool,
    pub moving_draft: bool,
    pub changed_lines: bool,
    pub choosing: Option<models::List>,
    catalogue: Option<Arc<choice::Catalogue>>,
    listed: usize,
    pub creating: Option<usize>,
    pub naming: Option<files::Naming>,
    pub row: Option<(String, bool)>,
    pub go_to: Option<(usize, String)>,
    pub symbols: Option<Arc<project::lines::Target>>,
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
        self.commit || self.decline.is_some() || !text.is_empty()
    }
}

pub fn line_column(input: &str) -> Option<(usize, usize)> {
    if input.len() > 48 || input.chars().any(char::is_control) {
        return None;
    }
    let input = input.trim();
    let target = format!(":{}", input.strip_prefix(':').unwrap_or(input));
    let (path, line, column) = project::position_suffix(&target)?;
    path.is_empty().then_some((line, column))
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

impl Picker {
    pub fn is_dictionary(&self) -> bool {
        self.dictionary.is_some()
    }

    pub fn reject_position(&mut self) {
        self.matches.clear();
        self.entries.clear();
        self.total = 0;
    }
    fn changes(owner: usize, snapshot: &changes::Snapshot) -> Self {
        let mut picker = Self {
            changed_lines: true,
            rows: Rows {
                partial: snapshot.truncated,
                ..Default::default()
            },
            ..Default::default()
        };
        'files: for file in &snapshot.files {
            picker.partial |= file.pages.held();
            for row in file.readable() {
                let (Some(content), Some(line)) = (row.text.strip_prefix('+'), row.new) else {
                    continue;
                };
                if picker.entries.len() == 1000 {
                    picker.partial = true;
                    break 'files;
                }
                if let Some(at) = file.location(line) {
                    let preview = content.trim().chars().take(160).collect::<String>();
                    picker.entries.push(Entry::new(
                        format!("{}:{line}  {preview}", file.path),
                        "",
                        Command::Changes(changes::Command::Open(owner, at)),
                    ));
                }
            }
        }
        picker.search("");
        picker
    }

    /// Adds what a person looks for by name: open projects and their chats,
    /// then projects to open again. Commands come first for the same words.
    fn add_places(&mut self, projects: &[Project], recent: &[drafts::recent::Entry]) {
        for (i, p) in projects.iter().enumerate().skip(1) {
            if p.root.as_os_str().is_empty() {
                continue;
            }
            let label = ui::project_label(projects, i);
            let hint = match group::branch(projects, i) {
                Some(_) => "Worktree",
                None => "Project",
            };
            self.entries.push(Entry::new(
                label.clone(),
                hint,
                Command::Chats(chats::Command::Project(i)),
            ));
            for (n, chat) in p.work.chats.iter().enumerate() {
                // A new chat goes by its draft, which stays out of such lists.
                let named = !chat.agent.history.is_empty()
                    || chat.agent.session.is_some()
                    || !chat.custom_title.is_empty();
                if named && !chat.archived {
                    let title = format!("{label} · {}", chat.label());
                    self.entries.push(Entry::new(
                        title,
                        "Chat",
                        Command::Chats(chats::Command::Show(i, n)),
                    ));
                }
            }
        }
        for entry in recent {
            if projects.iter().any(|p| p.root == entry.path) {
                continue;
            }
            let name = entry.path.file_name().unwrap_or(entry.path.as_os_str());
            self.entries.push(Entry::new(
                format!("Open {}", name.to_string_lossy()),
                "Recent project",
                Command::Chats(chats::Command::Resume(entry.clone())),
            ));
        }
    }

    fn follow_ups(chat: &project::Chat) -> Self {
        let mut picker = Self {
            queue: true,
            ..Default::default()
        };
        for (index, item) in chat.follow_ups.iter().enumerate() {
            let words = item.text.split_whitespace().collect::<Vec<_>>().join(" ");
            let preview: String = words
                .chars()
                .filter(|c| !c.is_control())
                .take(160)
                .collect();
            let mut entry = Entry::new(
                format!("{}. {preview}", index + 1),
                if index == 0 { "Next" } else { "" },
                Command::Prompt(prompt::Command::LoadFollowUp(chat.queued(index))),
            );
            entry.searchable = words.to_lowercase();
            picker.entries.push(entry);
        }
        picker.search("");
        picker
    }

    fn activity(projects: &[Project], returned: &[meanwhile::Returned]) -> Self {
        let order =
            |chat: &project::Chat| (state::rank(chat), std::cmp::Reverse(chat.agent.latest_id));
        let mut rows = Vec::new();
        for turn in returned {
            let label = format!("{} · {}", turn.project(), turn.chat.label());
            let command = Command::Activity(activity::Command::Returned(turn.chat.agent.latest_id));
            rows.push((order(&turn.chat), Entry::new(label, "", command)));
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
                rows.push((order(chat), entry));
            }
        }
        // Keep row order stable while navigating, even as a run finishes.
        rows.sort_by_key(|r| r.0);
        let mut picker = Self {
            activity: Some(Filter::All),
            rows: Rows {
                entries: rows.into_iter().map(|r| r.1).collect(),
                ..Default::default()
            },
            ..Default::default()
        };
        picker.search("");
        picker
    }

    pub fn filter_activity(
        &mut self,
        filter: Filter,
        projects: &[Project],
        returned: &[meanwhile::Returned],
    ) {
        let Some(previous) = self.activity else {
            return;
        };
        self.activity = Some(filter);
        let mut changed = false;
        for entry in &mut self.entries {
            let chat = match entry.command {
                Command::Chats(chats::Command::Show(i, n)) => Some(&projects[i].work.chats[n]),
                Command::Activity(activity::Command::Returned(turn)) => turn_chat(returned, turn),
                _ => continue,
            };
            let hidden = chat.is_none_or(|chat| chat.archived || !filter.includes(chat));
            changed |= hidden != entry.hidden;
            entry.hidden = hidden;
        }
        if changed {
            // A reply may arrive while the user is about to press Return.
            // Anchor the selection to its chat when earlier rows change.
            let anchor = self.matches.get(self.selected).copied();
            let query = self.query.take().unwrap_or_default();
            self.search(&query);
            if previous == filter
                && let Some(index) = anchor
                && let Some(row) = self.matches.iter().position(|&i| i == index)
            {
                self.selected = row;
                self.scroll.scroll_to_item(row);
            }
        }
    }

    fn commands(project: bool) -> Self {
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
            ("Reset window layout", "", Command::ResetLayout),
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
            (
                "Toggle terminal",
                keys::hint("⌘J", "Ctrl+J"),
                Command::Terminal(terminal::Command::Toggle),
            ),
            (
                "Focus prompt",
                keys::hint("⌘L", "Ctrl+L"),
                Command::Prompt(prompt::Command::Draft),
            ),
        ];
        if project {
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
                        "Names and pins…",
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
        let mut picker = Self {
            rows: Rows {
                entries,
                ..Default::default()
            },
            ..Self::default()
        };
        picker.search("");
        picker
    }

    fn search(&mut self, query: &str) {
        if let Some(words) = self.dictionary.take() {
            self.search_dictionary(&words, query);
            self.dictionary = Some(words);
            return;
        }
        if let Some(chooser) = self.setup.take() {
            self.search_setup(&chooser, query);
            self.setup = Some(chooser);
            return;
        }
        if let Some(id) = self.terminal_name {
            self.entries.clear();
            if let Some(name) = work::terminal_label(query) {
                let title = if name.is_empty() {
                    "Restore terminal number"
                } else {
                    "Rename terminal"
                };
                self.entries.push(Entry::new(
                    title.to_owned(),
                    "This tab only",
                    Command::Terminal(terminal::Command::SetName(id, query.to_owned())),
                ));
            }
            self.selected = 0;
            self.total = self.entries.len();
            self.matches = (0..self.total).collect();
            return;
        }
        if self.commit {
            self.entries.clear();
            self.matches.clear();
            self.selected = 0;
            if !query.trim().is_empty() && !query.chars().any(char::is_control) {
                self.entries.push(Entry::new(
                    "Review staged changes…".into(),
                    "Confirm first",
                    Command::Changes(changes::Command::ReviewCommit(query.to_owned())),
                ));
                self.matches.push(0);
            }
            self.total = self.matches.len();
            return;
        }
        if let Some(base) = &self.task {
            self.rows.entries.clear();
            if !query.is_empty() && self.loading.is_none() && !query.chars().any(char::is_control) {
                self.rows.entries.push(Entry::new(
                    format!("Review new worktree from {}…", base.label()),
                    "Confirm first",
                    Command::Worktrees(crate::worktrees::Command::ReviewTask(
                        base.clone(),
                        query.to_owned(),
                    )),
                ));
            }
            self.selected = 0;
            self.total = self.entries.len();
            self.matches = (0..self.total).collect();
            return;
        }
        if self.decline.is_some() {
            return;
        }
        if let Some((owner, path)) = &self.go_to {
            if self.query.as_deref() == Some(query) {
                return;
            }
            self.rows.query = Some(query.to_owned());
            self.rows.selected = 0;
            self.rows.entries.clear();
            self.rows.matches.clear();
            if let Some((line, column)) = line_column(query) {
                self.rows.entries.push(Entry::new(
                    format!("Line {line}, column {column}"),
                    "",
                    Command::Files(files::Command::JumpTo(*owner, path.clone(), line, column)),
                ));
                self.matches.push(0);
            }
            self.total = self.matches.len();
            return;
        }
        if let Some(owner) = self.creating {
            self.selected = 0;
            self.entries.clear();
            self.matches.clear();
            if !query.trim().is_empty()
                && !query.ends_with('/')
                && !query.chars().any(char::is_control)
            {
                self.entries.push(Entry::new(
                    format!("Create {query}"),
                    "Empty file",
                    Command::Files(files::Command::Create(owner, query.into())),
                ));
                self.matches.push(0);
            }
            self.total = self.matches.len();
            return;
        }
        if let Some(naming) = &self.naming {
            let choice = naming.choice(query);
            self.selected = 0;
            self.entries.clear();
            self.entries
                .extend(choice.map(|(label, hint, cmd)| Entry::new(label, hint, cmd)));
            self.total = self.entries.len();
            self.matches = (0..self.total).collect();
            return;
        }
        self.offer_typed(query);
        let query = if self.symbols.is_some() || self.worktrees || self.branches.is_some() {
            outline::folded(query)
        } else {
            query.trim().to_lowercase()
        };
        if self.query.as_ref() == Some(&query) {
            return;
        }
        self.position = None;
        let normalized;
        let mut search = query.as_str();
        let mut symbol_line = None;
        if self.symbols.is_some()
            && let Some((name, suffix)) = search.rsplit_once(':')
            && let Ok(line) = suffix.parse::<usize>()
            && !self.entries.iter().any(|e| e.searchable == search)
        {
            symbol_line = Some(line);
            search = name.trim_end();
        }
        if self.files {
            normalized = query.replace('\\', "/");
            search = normalized.strip_prefix("./").unwrap_or(&normalized);
            if search.contains(':') && !self.entries.iter().any(|e| e.searchable == search) {
                search = search
                    .strip_suffix(':')
                    .filter(|s| !s.is_empty())
                    .unwrap_or(search);
                if let Some((path, line, column)) = project::position_suffix(search) {
                    self.position = Some((line, column));
                    search = path;
                }
            }
            // Editing just a line or column leaves the ranked files and
            // the user's explicit selection unchanged. A rescan must rerank.
            if !search.is_empty()
                && self.query.is_some()
                && self.file_query.as_deref() == Some(search)
            {
                self.query = Some(query);
                return;
            }
            self.file_query = Some(search.into());
        } else if self.worktrees {
            normalized = search.replace('\\', "/");
            search = &normalized;
        }
        let current_only = self.position.is_some() && search.is_empty();
        let exact_title = |entry: &Entry| {
            entry
                .label
                .split_once(" · ")
                .is_some_and(|(title, _)| title.eq_ignore_ascii_case(search))
        };
        let exact = self.shortcuts && self.entries.iter().any(exact_title);
        let mut hits: Vec<_> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                !e.hidden && (!current_only || self.active_file.as_ref() == Some(&e.label))
            })
            .filter_map(|(i, e)| {
                if let (Some(line), Command::Files(files::Command::JumpToSymbol(jump))) =
                    (symbol_line, &e.command)
                    && line != jump.line
                {
                    return None;
                }
                // Fuzzy matching across a project and a title, or a path
                // and source text, can assemble an unrelated match.
                let score = if exact {
                    exact_title(e).then_some(quick::Score::default())
                } else if self.branches.is_some() {
                    e.searchable.contains(search).then_some((
                        u8::from(!search.is_empty() && search != e.searchable),
                        0,
                        false,
                        0,
                    ))
                } else if let Command::Worktrees(crate::worktrees::Command::Visit(at))
                | Command::Worktrees(crate::worktrees::Command::ReviewRemoval(at)) =
                    &e.command
                {
                    let exact = !search.is_empty() && outline::folded(&at.row.branch) == search;
                    search
                        .split_whitespace()
                        .all(|word| {
                            e.searchable.contains(word)
                                || (word.len() >= 4 && at.row.head.starts_with(word))
                        })
                        .then_some((u8::from(!exact), 0, false, 0))
                } else if self.shortcuts || self.choosing.is_some() {
                    search
                        .split_whitespace()
                        .all(|word| e.searchable.contains(word))
                        .then_some(quick::Score::default())
                } else if self.activity.is_some() || self.changed_lines || self.queue {
                    e.searchable
                        .contains(search)
                        .then_some(quick::Score::default())
                } else if self.files {
                    quick::score(&e.label, &e.searchable, search)
                } else {
                    rank(&e.searchable, search).map(|rank| (rank, 0, false, 0))
                };
                score.map(|score| (score, i))
            })
            .collect();
        hits.sort_unstable();
        let total = hits.len();
        let limit = if self.shortcuts { total } else { ROW_LIMIT };
        let matches = hits.into_iter().take(limit).map(|(_, i)| i).collect();
        self.show(query, matches, total);
    }

    fn finish_files(&mut self, query: &str) {
        // The walk appends entries. Their indices stay stable even if a
        // better filename match sorts ahead of a manually selected tab.
        let anchor = self
            .matches
            .get(self.selected)
            .copied()
            .filter(|_| self.moved);
        self.query = None;
        let previous = self.file_query.take();
        let had_position = self.position.is_some();
        self.loading = None;
        self.search(query);
        if let Some(index) = anchor
            && self.file_query == previous
            && (had_position == self.position.is_some()
                || previous.as_ref().is_some_and(|path| !path.is_empty()))
        {
            // Keep the chosen tab visible even if it fell past the row limit.
            if self.matches.len() == ROW_LIMIT && !self.matches.contains(&index) {
                self.matches[ROW_LIMIT - 1] = index;
            }
            if let Some(row) = self.matches.iter().position(|i| *i == index) {
                self.selected = row;
                self.moved = true;
                self.scroll.scroll_to_item(row);
            }
        }
    }

    fn step(&mut self, forward: bool) {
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
            if self.symbols.is_some() {
                transcript::announce(&format!("{}, {}", entry.label, entry.hint));
            } else {
                transcript::announce(&entry.label);
            }
        }
    }

    pub fn shows_queued(&self, index: usize, query: &str) -> bool {
        self.queue
            && self.matches.contains(&index)
            && self
                .query
                .as_ref()
                .is_some_and(|q| *q == query.trim().to_lowercase())
    }

    pub fn selected_follow_up(&self) -> Option<project::Queued> {
        match self.choice()? {
            Command::Prompt(prompt::Command::LoadFollowUp(item)) if self.queue => Some(item),
            _ => None,
        }
    }

    pub fn prioritize(&self) -> Option<Command> {
        self.selected_follow_up()
            .filter(|item| item.index > 0)
            .map(|it| Command::Prompt(prompt::Command::MakeNext(it)))
    }

    fn choice(&self) -> Option<Command> {
        if let Some(list) = self.list() {
            return list.choice(self);
        }
        // Held Return from Commands must not move a draft or pick a branch.
        if self.shortcuts
            || ((self.moving_draft || self.branches == Some(branches::Purpose::Compare))
                && self.untouched())
        {
            return None;
        }
        self.command()
    }
}

fn rank(path: &str, query: &str) -> Option<u8> {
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

// Breadth first so a deep tree cannot hide all top-level files. Inspect
// metadata only. Project::select rechecks the path before opening any bytes.
pub(crate) fn files(root: &Path, cancelled: impl Fn() -> bool) -> (Vec<String>, bool) {
    use std::collections::VecDeque;
    let mut dirs = VecDeque::from([PathBuf::new()]);
    let mut partial = false;
    let mut names = vec![];
    let mut remaining = 20_000;
    'scan: while let Some(folder) = dirs.pop_front() {
        if cancelled() {
            break;
        }
        let path = root.join(&folder);
        if !path.canonicalize().is_ok_and(|real| real == path) {
            partial = true;
            continue;
        }
        let Ok(entries) = std::fs::read_dir(path) else {
            partial = true;
            continue;
        };
        for item in entries {
            if cancelled() {
                break 'scan;
            }
            if remaining == 0 {
                partial = true;
                break 'scan;
            }
            remaining -= 1;
            let Ok(item) = item else {
                partial = true;
                continue;
            };
            let relative = folder.join(item.file_name());
            if !project::visible(&relative) {
                continue;
            }
            match item.file_type() {
                Ok(t) if t.is_file() => names.push(project::relative_name(&relative)),
                Ok(t) if t.is_dir() => {
                    if !matches!(
                        item.file_name().to_str(),
                        Some("node_modules" | "target" | "dist" | "build")
                    ) {
                        dirs.push_back(relative);
                    }
                }
                Err(_) => partial = true,
                _ => {}
            }
        }
    }
    names.sort_unstable();
    (names, partial)
}

impl Axio {
    fn settings(&self) -> Picker {
        let mut picker = Picker {
            settings: true,
            ..Default::default()
        };
        let mut add =
            |label: &str, hint: &str, cmd| picker.entries.push(Entry::new(label.into(), hint, cmd));
        add("Keyboard shortcuts…", "", Command::Shortcuts);
        add(
            if cfg!(feature = "voice-local") {
                "Save window, editor and voice preferences"
            } else {
                "Save window, editor and dictation preferences"
            },
            "New windows",
            Command::Settings(settings::Command::SavePreferences),
        );
        add(
            "Clear saved preferences",
            "New windows",
            Command::Settings(settings::Command::ClearPreferences),
        );
        add(
            "Open where I left off…",
            if self.place.is_some() {
                "On"
            } else if self.place_unavailable {
                "Unavailable"
            } else {
                "Off"
            },
            Command::Settings(settings::Command::KeepPlace),
        );
        add(
            "Signal background reviews and replies",
            if self.quiet { "Off" } else { "On" },
            Command::Activity(activity::Command::ToggleAttention),
        );
        for kind in notify::KINDS {
            add(
                kind.row(),
                self.tell_me.hint(kind),
                Command::Activity(activity::Command::Notify(kind)),
            );
        }
        #[cfg(unix)]
        add(
            "Load shell startup files in the terminal",
            if self.bare_shell { "Off" } else { "On" },
            Command::Terminal(terminal::Command::ToggleStartup),
        );
        add(
            "Wrap editor lines",
            if self.unwrapped { "Off" } else { "On" },
            Command::Files(files::Command::ToggleWrap),
        );
        if self.index != 0 {
            let p = self.project();
            let state = if p.panes.is_some() {
                "Drafts + layout"
            } else if p.drafts.is_some() {
                "Drafts only"
            } else if p.recoverable {
                "Copies found"
            } else {
                "Off"
            };
            add(
                "Project recovery…",
                state,
                Command::Prompt(prompt::Command::DraftRecovery),
            );
            add(
                if self.recent.iter().any(|e| e.path == p.root) {
                    "Update recent project…"
                } else {
                    "Remember this project…"
                },
                "7 days",
                Command::Chats(chats::Command::RememberProject(self.index)),
            );
            let kept = match p.organized_keys().len() {
                _ if p.organization_unavailable => "Unavailable".into(),
                0 => "None saved".into(),
                1 => "1 chat".into(),
                n => format!("{n} chats"),
            };
            add(
                "Names and pins…",
                &kept,
                Command::Chats(chats::Command::ChatOrganization),
            );
            add(
                "Follow-up recovery…",
                &p.queue_summary(),
                Command::Prompt(prompt::Command::FollowUpRecovery),
            );
            if !p.chat().agent.running() {
                let access = p.chat().agent.access;
                add(
                    "What this chat may do…",
                    access.map_or("Asks when you send", agent::Mode::label),
                    Command::Turns(turns::Command::Access),
                );
                if p.chat().agent.offers_web_search() {
                    let on = p.chat().agent.web_search();
                    add(
                        "Search the web in this chat…",
                        if on { "On" } else { "Off" },
                        Command::Turns(turns::Command::WebSearch),
                    );
                }
            }
            if !work::scripted() && !p.chat().agent.running() {
                let choice = &p.chat().agent.choice;
                let model = choice.model.as_deref().unwrap_or("Default");
                add(
                    &format!("Chat model: {model}…"),
                    "",
                    Command::Models(crate::models::Command::Open),
                );
                add(
                    "Chat reasoning…",
                    choice.reasoning.unwrap_or("Default"),
                    Command::Models(crate::models::Command::Choose(choice::Pick::Levels)),
                );
            }
        }
        #[cfg(feature = "voice-local")]
        if cfg!(feature = "voice-integrated") {
            add(
                "Local voice controls",
                if self.voice_controls { "On" } else { "Off" },
                Command::Voice(voice::Command::Toggle),
            );
        }
        self.add_dictation_key(&mut add);
        add(
            "Dictation style",
            if self.writing.style == writing::Style::Symbols {
                "Commands and code"
            } else {
                "Sentences"
            },
            Command::Voice(voice::Command::ToggleStyle),
        );
        add(
            "Dictation spelling",
            writing::spelling_name(self.writing.spelling),
            Command::Voice(voice::Command::NextSpelling),
        );
        add(
            "Dictation words…",
            &self.words_hint(),
            Command::Voice(voice::Command::Words),
        );
        add(
            "Speech model…",
            &self.model_hint(),
            Command::Voice(voice::Command::Model),
        );
        add(
            "ChatGPT sign-in…",
            if self.signing_in.is_some() {
                "Waiting for your browser"
            } else {
                ""
            },
            Command::Settings(settings::Command::SignIn),
        );
        for provider in crate::api_key::PROVIDERS {
            add(
                &format!("{} key…", provider.name),
                "",
                Command::Settings(settings::Command::ApiKey(provider)),
            );
        }
        #[cfg(feature = "voice-local")]
        add(
            "Voice setup…",
            if speech::microphone() {
                "Mic"
            } else {
                "Sample"
            },
            Command::Voice(voice::Command::Setup),
        );
        #[cfg(feature = "voice-local")]
        add(
            "Spoken replies",
            if self.replies.muted { "Muted" } else { "On" },
            Command::Voice(voice::Command::ToggleReplies),
        );
        #[cfg(feature = "voice-local")]
        {
            add(
                "Spoken reply length",
                if self.replies.short {
                    "Short"
                } else {
                    "Standard"
                },
                Command::Voice(voice::Command::ToggleShortReplies),
            );
            if speech::interruption_available() {
                add(
                    "Speak to interrupt replies",
                    if self.voice.wait_for_playback {
                        "Off"
                    } else {
                        "On"
                    },
                    Command::Voice(voice::Command::ToggleInterruption),
                );
            }
        }
        add(
            if self.sidebar {
                "Hide sidebar"
            } else {
                "Show sidebar"
            },
            keys::hint("⌘B", "Ctrl+B"),
            Command::Sidebar,
        );
        add("Widen sidebar", "", Command::Wider);
        add("Narrow sidebar", "", Command::Narrower);
        if self.work().panel {
            add(
                "Increase terminal height",
                "",
                Command::Terminal(terminal::Command::Taller),
            );
            add(
                "Decrease terminal height",
                "",
                Command::Terminal(terminal::Command::Shorter),
            );
        }
        let mut zoom = |name: &str, shortcut, command| {
            add(
                &format!("{name} · {}%", self.text_size.percent()),
                shortcut,
                command,
            )
        };
        if self.text_size.percent() < 150 {
            zoom(
                "Larger text",
                keys::hint("⌘+", "Ctrl++"),
                Command::LargerText,
            );
        }
        if self.text_size.percent() > 85 {
            zoom(
                "Smaller text",
                keys::hint("⌘−", "Ctrl+−"),
                Command::SmallerText,
            );
        }
        add(
            "Actual size (100%)",
            keys::hint("⌘0", "Ctrl+0"),
            Command::DefaultText,
        );
        add("Reset window layout", "", Command::ResetLayout);
        for entry in &self.recent {
            let path = entry.path.display();
            add(
                &format!("Resume {path}"),
                if entry.chat.is_some() {
                    "With chat"
                } else {
                    "Project"
                },
                Command::Chats(chats::Command::Resume(entry.clone())),
            );
            add(
                &format!("Forget {path}"),
                "Recent projects",
                Command::Chats(chats::Command::ForgetRecent(entry.clone())),
            );
        }
        picker.search("");
        picker
    }

    pub fn open_picker(&mut self, kind: Command, window: &mut Window, cx: &mut Context<Self>) {
        if let Command::Activity(activity::Command::Filter(filter)) = kind
            && !self.confirming
            && let Some(picker) = self.picker.as_mut().filter(|p| p.activity.is_some())
        {
            picker.filter_activity(filter, &self.projects, &self.returned);
            window.focus(&self.field.view.focus_handle(cx), cx);
            self.field.focus_text();
            cx.notify();
            return;
        }
        let Some(Back { row, mut restore }) = self.leave_list(window, cx) else {
            return;
        };
        let jumping = matches!(kind, Command::Files(files::Command::GoToLine));
        let outline = matches!(kind, Command::Files(files::Command::GoToSymbol));
        if jumping || outline {
            if !self.project().editing() || self.project().review || self.work().expanded {
                self.tell("Open a file in the editor to go to a line.");
                if let Some(handle) = restore {
                    window.focus(&handle, cx);
                }
                return;
            }
            restore = Some(self.document.view.focus_handle(cx));
        }
        let inserting = matches!(kind, Command::Prompt(prompt::Command::InsertPath));
        let files_only = inserting || matches!(kind, Command::Files(files::Command::QuickOpen));
        let activity = matches!(kind, Command::Activity(activity::Command::Filter(_)));
        let creating = matches!(kind, Command::Files(files::Command::New));
        let naming = files::Naming::from_command(&kind, self.index);
        let snapshot = self
            .project()
            .snapshot
            .as_ref()
            .and_then(|s| s.as_ref().ok())
            .filter(|s| !self.project().comparing && s.files.iter().any(|f| f.added > 0));
        let mut picker = if let Command::Terminal(terminal::Command::Rename(id)) = kind {
            Picker {
                terminal_name: Some(id),
                ..Default::default()
            }
        } else if matches!(kind, Command::Changes(changes::Command::CommitStaged)) {
            if !self.project().can_commit() {
                let reason = self.project().commit_refusal();
                self.tell(reason.unwrap_or_else(|| {
                    "Open Staged in Changes and review the files first.".into()
                }));
                self.focus_surface(window, cx);
                return;
            }
            Picker {
                commit: true,
                ..Default::default()
            }
        } else if let Command::Turns(turns::Command::DeclineNote(run, request)) = kind {
            Picker {
                decline: Some((run, request)),
                ..Default::default()
            }
        } else if matches!(kind, Command::Changes(changes::Command::Lines)) {
            let Some(snapshot) = snapshot else {
                self.tell("Open Changes and select a comparison with added lines first.");
                return;
            };
            Picker::changes(self.index, snapshot)
        } else if outline {
            let Some(target) = self.line_target() else {
                return;
            };
            let Some(list) = Picker::outline(target, &self.document.text()) else {
                self.tell(
                    "Symbol search supports Rust, Python, JavaScript, TypeScript and Markdown.",
                );
                self.focus_surface(window, cx);
                return;
            };
            list
        } else if jumping {
            Picker {
                go_to: Some((self.index, self.project().active.clone().unwrap())),
                ..Default::default()
            }
        } else if creating {
            Picker {
                creating: Some(self.index),
                ..Default::default()
            }
        } else if naming.is_some() {
            Picker {
                naming: naming.clone(),
                ..Default::default()
            }
        } else if let Command::Worktrees(crate::worktrees::Command::Branches(purpose)) = kind {
            self.branch_picker(purpose, window, cx)
        } else if matches!(
            kind,
            Command::Worktrees(crate::worktrees::Command::Switch)
                | Command::Worktrees(crate::worktrees::Command::Remove)
        ) {
            self.worktree_picker(
                matches!(kind, Command::Worktrees(crate::worktrees::Command::Remove)),
                window,
                cx,
            )
        } else if matches!(kind, Command::Worktrees(crate::worktrees::Command::SetUp)) {
            self.setup_picker(window, cx)
        } else if matches!(kind, Command::Chats(chats::Command::RecentProjects)) {
            let mut picker = Picker {
                recent: true,
                ..Default::default()
            };
            if self.recent.len() > 1 {
                picker.entries.push(Entry::new(
                    "Resume all remembered projects".into(),
                    "Restore copies",
                    Command::Chats(chats::Command::ResumeAll(self.recent.clone())),
                ));
            }
            for entry in &self.recent {
                let label = entry.path.display().to_string();
                picker.entries.push(Entry::new(
                    label,
                    if entry.chat.is_some() {
                        "With chat"
                    } else {
                        "Project"
                    },
                    Command::Chats(chats::Command::Resume(entry.clone())),
                ));
            }
            picker.search("");
            picker
        } else if matches!(kind, Command::Prompt(prompt::Command::MoveDraft)) {
            restore = Some(self.editor.view.focus_handle(cx));
            Picker::draft_targets(self.index, self.project(), self.editor.revision())
        } else if matches!(kind, Command::Prompt(prompt::Command::FollowUps)) {
            Picker::follow_ups(self.project().chat())
        } else if matches!(kind, Command::Shortcuts) {
            Picker::shortcuts()
        } else if matches!(kind, Command::Settings(settings::Command::Open)) {
            self.settings()
        } else if matches!(kind, Command::Voice(voice::Command::Words)) {
            Picker::dictionary(&self.writing.words)
        } else if activity {
            Picker::activity(&self.projects, &self.returned)
        } else if files_only {
            let destination = if inserting {
                let Some(at) = self.path_destination() else {
                    self.focus_editor(window, cx);
                    return;
                };
                restore = Some(self.editor.view.focus_handle(cx));
                Some(at)
            } else {
                None
            };
            let action = if inserting {
                |it| Command::Prompt(prompt::Command::PlacePath(it))
            } else {
                |it| Command::Files(files::Command::Open(it))
            };
            let data = if inserting { drafts::data_root() } else { None };
            let eligible = move |root: &Path, path: &str| {
                !inserting
                    || (paths::allowed(path)
                        && !data
                            .as_ref()
                            .is_some_and(|d| root.join(path).starts_with(d)))
            };
            let token = Arc::new(());
            let owner = Arc::downgrade(&token);
            let root = self.project().root.clone();
            let include = eligible.clone();
            let scan = cx.background_executor().spawn(async move {
                let (mut names, partial) = files(&root, || owner.strong_count() == 0);
                if inserting {
                    names.retain(|path| owner.strong_count() != 0 && include(&root, path));
                }
                (names, partial)
            });
            let weak = Arc::downgrade(&token);
            cx.spawn_in(window, async move |this, cx| {
                let (paths, partial) = scan.await;
                let _ = this.update_in(cx, |app, window, cx| {
                    if weak.upgrade().is_none() {
                        return;
                    }
                    let Some(picker) = app.picker.as_mut() else {
                        return;
                    };
                    let project = &app.projects[app.index];
                    picker.entries.extend(
                        paths
                            .into_iter()
                            .filter(|path| !project.buffers.contains_key(path))
                            .map(|path| Entry::new(path.clone(), "", action(path))),
                    );
                    picker.partial = partial;
                    picker.finish_files(&app.field.text());
                    app.finish_pending_open(window, cx);
                    cx.notify();
                });
            })
            .detach();
            let mut picker = Picker {
                files: true,
                destination,
                active_file: self.project().active.clone(),
                rows: Rows {
                    loading: Some(token),
                    ..Default::default()
                },
                ..Default::default()
            };
            for (path, buffer) in &self.project().buffers {
                if !eligible(&self.project().root, path) {
                    continue;
                }
                picker.entries.push(Entry::new(
                    path.clone(),
                    if buffer.dirty() { "Edited" } else { "Open" },
                    action(path.clone()),
                ));
            }
            picker
                .entries
                .sort_by_key(|e| self.project().quick_rank(&e.label));
            picker.search("");
            picker
        } else {
            let mut picker = Picker::commands(self.index != 0);
            // New chat starts in the project's main folder.
            if group::branch(&self.projects, self.index).is_some() {
                picker.entries.push(Entry::new(
                    "New chat in this worktree".into(),
                    "",
                    Command::Chats(chats::Command::NewHere),
                ));
            }
            if self.kept_words.is_some() {
                picker.entries.push(Entry::new(
                    "Copy the last dictated words".into(),
                    "Not inserted",
                    Command::Voice(voice::Command::KeptWords(true)),
                ));
            }
            if let Some(set_up) = &self.setting_up {
                picker.entries.push(set_up.command());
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
                picker.entries.push(Entry::new(label.into(), "", command));
            }
            let chat = self.project().chat();
            if self.index != 0
                && !chat.archived
                && let Some(target) = chat.agent.turn_files()
            {
                use crate::turn_files::Action;
                picker.entries.push(Entry::new(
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
                    picker.entries.push(Entry::new(
                        "Undo file edits…".into(),
                        "Latest turn",
                        Command::Turns(turns::Command::Files(Action::Undo, target.run)),
                    ));
                }
            }
            if let Some((run, r)) = self.project().chat().agent.pending_review() {
                picker.entries.push(Entry::new(
                    "Decline with note…".into(),
                    "Needs you",
                    Command::Turns(turns::Command::DeclineNote(run, r.request)),
                ));
            }
            if let Some(allowed) = self.project().chat().agent.allowed() {
                picker.entries.push(Entry::new(
                    "Ask before every command again".into(),
                    &allowed,
                    Command::Turns(turns::Command::ForgetAllowed),
                ));
            }
            let tabs = &self.work().terminals;
            if self.index != 0 && !tabs.full() {
                picker.entries.push(Entry::new(
                    "New terminal".into(),
                    "",
                    Command::Terminal(terminal::Command::New(self.index, tabs.current())),
                ));
            }
            if let Some(current) = tabs.current() {
                picker.entries.push(Entry::new(
                    "Rename terminal…".into(),
                    "",
                    Command::Terminal(terminal::Command::Rename(current)),
                ));
                if let Some(partner) = tabs.partner() {
                    picker.entries.push(Entry::new(
                        "Unsplit terminal".into(),
                        "Keep both tabs",
                        Command::Terminal(terminal::Command::Single(current, partner)),
                    ));
                    picker.entries.push(Entry::new(
                        "Focus other terminal pane".into(),
                        "",
                        Command::Terminal(terminal::Command::Select(partner)),
                    ));
                } else if !tabs.full() {
                    picker.entries.push(Entry::new(
                        "Split terminal".into(),
                        "Start another shell",
                        Command::Terminal(terminal::Command::Split(current, None)),
                    ));
                }
            }
            for (n, id, running) in tabs.list() {
                let name = tabs
                    .label(id)
                    .map_or_else(|| n.to_string(), |label| format!("{n} · {label}"));
                if let Some(current) = tabs.current()
                    && current != id
                    && tabs.pair().is_none()
                {
                    picker.entries.push(Entry::new(
                        format!("Show terminal {name} beside current"),
                        "Split view",
                        Command::Terminal(terminal::Command::Split(current, Some(id))),
                    ));
                }
                let hint = if running {
                    tabs.shell_name(id)
                } else {
                    "Exited"
                };
                picker.entries.push(Entry::new(
                    format!("Switch to terminal {name}"),
                    hint,
                    Command::Terminal(terminal::Command::Select(id)),
                ));
                if tabs.current() == Some(id) {
                    picker.entries.push(Entry::new(
                        format!("Close terminal {name}…"),
                        hint,
                        Command::Terminal(terminal::Command::Close(id)),
                    ));
                }
            }
            if let Some(batch) = &self.project().undo_replace {
                picker.entries.push(Entry::new(
                    "Undo project replacement".into(),
                    "Unsaved edits",
                    Command::ProjectEdit(search::replace::Action::Undo(batch.clone())),
                ));
            }
            if let Some(target) = self.line_target() {
                if symbols::supported(&target.path) {
                    picker.entries.push(Entry::new(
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
                        picker.entries.push(Entry::new(
                            name.into(),
                            hint,
                            Command::Files(files::Command::EditLines(action, target.clone())),
                        ));
                    }
                }
            }
            if self.project_composer() {
                picker.entries.push(Entry::new(
                    "Insert file path into prompt".into(),
                    keys::hint("⇧⌘M", "Ctrl+Shift+M"),
                    Command::Prompt(prompt::Command::InsertPath),
                ));
                picker.entries.push(Entry::new(
                    "Add picture to prompt…".into(),
                    "",
                    Command::Prompt(prompt::Command::AddPicture),
                ));
            }
            if self.can_move_draft() {
                picker.entries.push(Entry::new(
                    "Move draft to another chat…".into(),
                    "",
                    Command::Prompt(prompt::Command::MoveDraft),
                ));
                picker.entries.push(Entry::new(
                    "Send in a new worktree…".into(),
                    "Review first",
                    Command::Worktrees(crate::worktrees::Command::Send),
                ));
            }
            if self.project().chat().can_refresh() && !self.project().loading {
                picker.entries.push(Entry::new(
                    "Refresh saved chat".into(),
                    "Latest messages",
                    Command::Chats(chats::Command::Refresh),
                ));
            }
            if !self.recent.is_empty() {
                picker.entries.push(Entry::new(
                    "Resume recent project…".into(),
                    "",
                    Command::Chats(chats::Command::RecentProjects),
                ));
            }
            // Choosing it says why, if these files cannot be committed.
            if self.project().can_commit() || self.project().commit_refusal().is_some() {
                picker.entries.push(Entry::new(
                    "Commit staged changes…".into(),
                    "Local",
                    Command::Changes(changes::Command::CommitStaged),
                ));
            }
            for (label, hint, command) in self.pull_commands() {
                picker.entries.push(Entry::new(label, hint, command));
            }
            if let Some(target) = self.project().index_target(self.index) {
                picker.entries.push(Entry::new(
                    target.label().into(),
                    "Whole file",
                    Command::Changes(changes::Command::IndexFile(Arc::new(target))),
                ));
            }
            if let Some(target) = self.project().patch_target(self.index) {
                picker.entries.push(Entry::new(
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
                if let Some(target) =
                    page.and_then(|page| self.project().page_target(self.index, page))
                {
                    picker.entries.push(Entry::new(
                        label.into(),
                        "",
                        Command::Changes(changes::Command::PatchPage(target)),
                    ));
                }
            }
            if snapshot.is_some() {
                picker.entries.push(Entry::new(
                    "Jump to changed line".into(),
                    "",
                    Command::Changes(changes::Command::Lines),
                ));
            }
            picker.query = None;
            for entry in self.settings().rows.entries {
                if !picker.entries.iter().any(|e| e.label == entry.label) {
                    picker.entries.push(entry);
                }
            }
            picker.add_places(&self.projects, &self.recent);
            picker.search("");
            picker
        };
        if let Command::Activity(activity::Command::Filter(filter)) = kind {
            picker.filter_activity(filter, &self.projects, &self.returned);
        }
        picker.restore = restore;
        picker.row = row;
        let mut initial = picker
            .destination
            .as_ref()
            .map(|at| at.initial(&self.editor.text()))
            .unwrap_or_default();
        if let Some(id) = picker.terminal_name {
            initial = self
                .work()
                .terminals
                .label(id)
                .unwrap_or_default()
                .to_owned();
        }
        let words = picker.is_dictionary();
        self.picker = Some(picker);
        if jumping {
            initial = format!("{}:{}", self.document.line(), self.document.column());
        }
        if let Command::Files(files::Command::MoveTo(_, target, _)) = &kind {
            initial.clone_from(&target.path);
        }
        if creating || matches!(kind, Command::Files(files::Command::NewFolder)) {
            let focused = self.file_browser.focused_index(window, cx);
            let folder = self.project().new_file_folder(focused);
            if !folder.as_os_str().is_empty() {
                initial = format!("{}/", project::relative_name(folder));
            }
        }
        self.field.set(
            &initial,
            if matches!(kind, Command::Prompt(prompt::Command::MoveDraft)) {
                (4, "Search chats")
            } else if matches!(kind, Command::Prompt(prompt::Command::FollowUps)) {
                (19, "Search queued follow-ups")
            } else if matches!(kind, Command::Shortcuts) {
                (18, "Search keyboard shortcuts")
            } else if jumping {
                (17, "Line and optional column")
            } else if matches!(kind, Command::Turns(turns::Command::DeclineNote(..))) {
                (25, "Note for the agent")
            } else if matches!(kind, Command::Terminal(terminal::Command::Rename(_))) {
                (29, "Terminal name")
            } else if matches!(kind, Command::Changes(changes::Command::CommitStaged)) {
                (28, "Commit message")
            } else if matches!(
                kind,
                Command::Worktrees(crate::worktrees::Command::Branches(_))
            ) {
                (26, "Local branch")
            } else if matches!(
                kind,
                Command::Worktrees(crate::worktrees::Command::Switch)
                    | Command::Worktrees(crate::worktrees::Command::Remove)
            ) {
                (24, "Branch, folder or commit")
            } else if outline {
                (23, "Search symbols in this file")
            } else if matches!(kind, Command::Changes(changes::Command::Lines)) {
                (16, "Search changed lines")
            } else if creating {
                (14, "New file path")
            } else if matches!(naming, Some(files::Naming::Folder(_))) {
                (20, "New folder path")
            } else if naming.is_some() {
                (21, "New path for this file")
            } else if words {
                (31, "Dictation words")
            } else if matches!(kind, Command::Worktrees(crate::worktrees::Command::SetUp)) {
                (34, "What new worktrees get")
            } else if matches!(
                kind,
                Command::Settings(settings::Command::Open)
                    | Command::Chats(chats::Command::RecentProjects)
            ) {
                (15, "Search settings")
            } else if files_only {
                (7, "File name or path, optional line and column")
            } else if activity {
                (10, "Search agent activity")
            } else {
                (8, "Search commands")
            },
            if matches!(kind, Command::Files(files::Command::MoveTo(..))) {
                files::Naming::cursor(&initial)
            } else {
                initial.encode_utf16().count()
            },
            "",
            cx,
        );
        // Before a message is typed, not only after it is sent.
        if matches!(kind, Command::Changes(changes::Command::CommitStaged))
            && let Some(reason) = self.project().commit_refusal()
        {
            self.git_error(reason);
        }
        if jumping || inserting || matches!(kind, Command::Terminal(terminal::Command::Rename(_))) {
            self.update_picker(0, window, cx);
            if !inserting && !initial.is_empty() {
                self.field.select_all();
            }
        }
        self.type_in_list(window, cx);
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
        if let Some((run, request)) = self.picker.as_ref().and_then(|p| p.decline) {
            self.act(
                Command::Turns(turns::Command::SendDecline(run, request)),
                window,
                cx,
            );
            return;
        }
        self.update_picker(0, window, cx);
        if let Some(cmd) = self
            .picker
            .as_ref()
            .and_then(|p| p.preview.as_ref()?.apply())
        {
            self.act(cmd, window, cx);
            return;
        }
        // A partial list contains open tabs only. Explicit tab choices and
        // jumps within the current file don't depend on the directory walk.
        if let Some(picker) = &mut self.picker
            && picker.loading.is_some()
            && (picker.list().is_some_and(|list| list.waits(&picker.rows))
                || (!picker.moved && picker.file_query.as_ref().is_some_and(|q| !q.is_empty())))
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
            Pending::Choice => picker.choice().filter(|cmd| {
                picker.list().is_some()
                    || matches!(
                        cmd,
                        Command::Files(files::Command::Open(_))
                            | Command::Prompt(prompt::Command::PlacePath(_))
                    )
            }),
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

    fn removal_current(&self, item: &project::Queued) -> bool {
        self.project().chat().contains_queued(item)
            && self.picker.as_ref().is_some_and(|picker| {
                picker.shows_queued(item.index, &self.field.text())
                    && picker.matches.get(picker.selected) == Some(&item.index)
            })
    }

    pub fn confirm_removal(
        &mut self,
        item: project::Queued,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.decision_pending(window) || !self.removal_current(&item) {
            return;
        }
        let detail = if self.project().queues.is_some() {
            "This removes the selected message and any queue recovery copy. Your current draft stays as it is."
        } else {
            "This removes the selected message from this window. Your current draft stays as it is."
        };
        let title = format!("Remove follow-up {} from this chat?", item.index + 1);
        let answer = decision::ask(&title, detail, vec![("Remove", ())], window, cx);
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let accepted = answer.await.is_some();
            let _ = this.update_in(cx, move |app, window, cx| {
                app.confirming = false;
                app.finish_removal(&item, accepted, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn finish_removal(
        &mut self,
        item: &project::Queued,
        accepted: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.removal_current(item) {
            if accepted {
                self.tell("The queue or selection changed. Nothing removed.");
            }
            return;
        }
        if accepted {
            if let Err(reason) = self.project_mut().remove_follow_up(item) {
                self.dismiss_picker(window, cx);
                self.fail(reason);
                return;
            }
            self.tell("Follow-up removed. Draft unchanged.");
            let mut next = Picker::follow_ups(self.project().chat());
            next.search(&self.field.text());
            if next.matches.is_empty() {
                self.dismiss_picker(window, cx);
                return;
            }
            let old = self.picker.take().unwrap();
            next.restore = old.restore;
            next.selected = old.rows.selected.min(next.matches.len() - 1);
            next.scroll.scroll_to_item(next.selected);
            self.picker = Some(next);
        }
        window.focus(&self.field.view.focus_handle(cx), cx);
        self.field.focus_text();
    }

    pub fn refresh_settings(&mut self) {
        if let Some(old) = self.picker.take_if(|p| p.settings) {
            let mut settings = self.settings();
            settings.restore = old.restore;
            settings.search(&self.field.text());
            if let Some(entry) = old.rows.matches.get(old.rows.selected)
                && let Some(row) = settings
                    .matches
                    .iter()
                    .position(|i| settings.entries[*i].label == old.rows.entries[*entry].label)
            {
                settings.selected = row;
                settings.scroll.scroll_to_item(row);
            }
            self.picker = Some(settings);
        }
    }

    pub fn finish_picker(&mut self) -> Option<gpui::FocusHandle> {
        let picker = self.picker.take()?;
        if let Some(list) = picker.list() {
            list.closed(self);
        }
        picker.restore
    }

    pub fn dismiss_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.picker.as_ref().is_some_and(|p| p.commit) {
            self.field.set("", (28, "Commit message"), 0, "", cx);
        } else if self.picker.as_ref().is_some_and(|p| p.decline.is_some()) {
            self.field.set("", (25, "Note for the agent"), 0, "", cx);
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
    fn shortcuts_cover_the_keymap_and_never_execute_a_match() {
        let mut list = Picker::shortcuts();
        // The repeats of the dictation key are nothing to press.
        assert_eq!(list.matches.len(), keys::bindings().len() - 1);
        for entry in &list.entries {
            assert!(!entry.label.contains("SpaceDown"));
            assert!(!entry.hint.is_empty());
            assert!(!entry.label.contains("::"));
        }
        list.search("save all");
        assert_eq!(list.total, 1);
        assert!(list.choice().is_none());
        let save = &list.entries[list.matches[0]];
        assert_eq!(save.hint, keys::hint("⌥⌘S", "Ctrl+Alt+S"));
        for query in [
            keys::hint("cmd-alt-s", "ctrl-alt-s"),
            keys::hint("⌥⌘s", "Ctrl+Alt+S"),
            "terminal find",
            "picker enter",
            "minus",
        ] {
            list.search(query);
            assert!(list.total > 0, "{query}");
            assert!(list.choice().is_none());
        }
        list.search("impossible shortcut");
        assert!(list.matches.is_empty());
    }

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
        let mut picker = Picker {
            naming: Some(files::Naming::Move(1, target)),
            ..Default::default()
        };
        picker.search("README.md");
        assert!(picker.choice().is_none());
        picker.search("docs.md");
        assert!(
            matches!(picker.choice(), Some(Command::Files(files::Command::MoveTo(1, _, to))) if to == "docs.md")
        );
        picker.search("src/");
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
        list.search("unsubmitted");
        assert_eq!(list.total, 0);
        list.search("");
        list.filter_activity(Filter::Queued, &projects, &[]);
        assert_eq!(list.total, 1);
        let mut queue = Picker::follow_ups(projects[1].chat());
        queue.search("queue text");
        assert_eq!(queue.total, 1);
        assert!(matches!(
            queue.choice(),
            Some(Command::Prompt(prompt::Command::LoadFollowUp(_)))
        ));
        queue.search("composer");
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
        activity.search("review 1");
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
        picker.search("check");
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
        picker.search("");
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
        picker.search("private");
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
        picker.search("health");
        assert_eq!(picker.total, 2);
        projects[2].choose_chat(0);
        assert!(!projects[2].chat().unread);
        projects[2].archive_chat();
        assert_eq!(Picker::activity(&projects, &[]).total, 2);
    }

    #[test]
    fn bare_line_uses_only_the_current_tab_even_after_an_empty_query() {
        let mut picker = Picker {
            files: true,
            active_file: Some("two.rs".into()),
            ..Default::default()
        };
        for path in ["one.rs", "two.rs"] {
            picker.entries.push(Entry::new(
                path.into(),
                "",
                Command::Files(files::Command::Open(path.into())),
            ));
        }
        picker.search("");
        picker.search(":3");
        assert_eq!(picker.total, 1);
        assert!(
            matches!(picker.choice(), Some(Command::Files(files::Command::Open(s))) if s == "two.rs")
        );
        picker.search("");
        assert_eq!(picker.total, 2);
    }

    #[test]
    fn adding_a_line_and_column_keeps_the_file_chosen_by_arrow_keys() {
        let mut picker = Picker {
            files: true,
            ..Default::default()
        };
        for path in ["one/mod.rs", "two/mod.rs", "notes:42", "notes:"] {
            picker.entries.push(Entry::new(
                path.into(),
                "",
                Command::Files(files::Command::Open(path.into())),
            ));
        }
        picker.search("mod.rs");
        picker.step(true);
        // The scan can complete before the field's edit callback.
        picker.finish_files("mod.rs:4");
        assert!(
            matches!(picker.choice(), Some(Command::Files(files::Command::Open(s))) if s == "two/mod.rs")
        );
        assert_eq!(picker.position, Some((4, 1)));
        for (query, position) in [
            ("mod.rs:", None),
            ("mod.rs:4", Some((4, 1))),
            ("mod.rs:42", Some((42, 1))),
            ("mod.rs:42:", Some((42, 1))),
            ("mod.rs:42:8", Some((42, 8))),
            ("mod.rs:42:8:", Some((42, 8))),
            ("mod.rs:42", Some((42, 1))),
            ("mod.rs", None),
        ] {
            picker.search(query);
            assert!(
                matches!(picker.choice(), Some(Command::Files(files::Command::Open(s))) if s == "two/mod.rs"),
                "{query}"
            );
            assert_eq!(picker.position, position);
        }
        picker.search("mod");
        assert!(
            matches!(picker.choice(), Some(Command::Files(files::Command::Open(s))) if s == "one/mod.rs")
        );
        for query in ["notes:", "notes:42"] {
            picker.search(query);
            assert!(
                matches!(picker.choice(), Some(Command::Files(files::Command::Open(s))) if s == query)
            );
            assert_eq!(picker.position, None);
        }
    }

    #[test]
    fn quick_open_accepts_compiler_locations_and_windows_separators() {
        let mut picker = Picker {
            files: true,
            ..Default::default()
        };
        for path in ["lib/clock.rs", "src/clock.rs"] {
            picker.entries.push(Entry::new(
                path.into(),
                "",
                Command::Files(files::Command::Open(path.into())),
            ));
        }
        for query in [
            "src/clock.rs:42:8",
            r"src\clock.rs:42:8",
            "./src/clock.rs:42:8",
        ] {
            picker.search(query);
            assert!(
                matches!(picker.choice(), Some(Command::Files(files::Command::Open(path))) if path=="src/clock.rs"),
                "{query}"
            );
            assert_eq!(picker.position, Some((42, 8)));
        }
        for query in [
            ":5",
            "clock:0:2",
            "clock:3:0",
            "clock:2:9999999999999999999999999",
        ] {
            picker.search(query);
            assert!(picker.choice().is_none(), "{query}");
        }
        picker.active_file = Some("src/clock.rs".into());
        picker.search(":5:9");
        assert_eq!(picker.total, 1);
        assert!(
            matches!(picker.choice(), Some(Command::Files(files::Command::Open(path))) if path=="src/clock.rs")
        );
        assert_eq!(picker.position, Some((5, 9)));
        picker.entries.push(Entry::new(
            "notes:12".into(),
            "",
            Command::Files(files::Command::Open("notes:12".into())),
        ));
        picker.search("notes:12");
        assert_eq!(picker.position, None);
        assert!(
            matches!(picker.choice(), Some(Command::Files(files::Command::Open(path))) if path=="notes:12")
        );
    }

    #[test]
    fn line_numbers_are_optional_and_only_for_files() {
        let mut picker = Picker {
            files: true,
            ..Default::default()
        };
        picker.entries.push(Entry::new(
            "src/clock.rs".into(),
            "",
            Command::Files(files::Command::Open("src/clock.rs".into())),
        ));
        picker.search("clock:42");
        assert!(matches!(
            picker.choice(),
            Some(Command::Files(files::Command::Open(_)))
        ));
        assert_eq!(picker.position, Some((42, 1)));
        picker.search("clock");
        assert_eq!(picker.position, None);
        picker.search("clock:0");
        assert!(picker.choice().is_none());
    }

    #[test]
    fn a_late_scan_preserves_only_a_deliberate_choice_for_the_same_query() {
        let entry = |path: &str| {
            Entry::new(
                path.into(),
                "",
                Command::Files(files::Command::Open(path.into())),
            )
        };
        for moved in [true, false] {
            let mut picker = Picker {
                files: true,
                rows: Rows {
                    entries: vec![entry("a/sea.txt"), entry("b/sea.txt")],
                    ..Default::default()
                },
                ..Default::default()
            };
            picker.search("sea");
            if moved {
                picker.step(true);
            }
            for n in 0..100 {
                picker.entries.push(entry(&format!("file-{n}/sea")));
            }
            picker.finish_files("sea");
            assert_eq!(picker.matches.len(), ROW_LIMIT);
            let expected = if moved { "b/sea.txt" } else { "file-0/sea" };
            assert!(
                matches!(picker.choice(), Some(Command::Files(files::Command::Open(s))) if s == expected)
            );
            picker.step(true);
            picker.finish_files("file-41");
            assert!(
                matches!(picker.choice(), Some(Command::Files(files::Command::Open(s))) if s == "file-41/sea")
            );
        }
    }

    #[test]
    fn quick_open_ranks_abbreviations_and_keeps_locations_and_recent_order() {
        let entry = |path: &str| {
            Entry::new(
                path.into(),
                "",
                Command::Files(files::Command::Open(path.into())),
            )
        };
        let mut picker = Picker {
            files: true,
            rows: Rows {
                entries: vec![entry("src/svc.rs"), entry("docs/README.md")],
                ..Default::default()
            },
            ..Default::default()
        };
        // An empty query offers the previous tab, listed first.
        picker.search("");
        assert_eq!(picker.matches, [0, 1]);
        for path in ["README.md", "src/speech/voice_controller.rs"] {
            picker.entries.push(entry(path));
        }
        picker.finish_files("");
        assert_eq!(picker.matches, [0, 1, 2, 3]);
        for (query, path, position) in [
            ("vc", "src/speech/voice_controller.rs", None),
            (
                "VCtrl:42:8",
                "src/speech/voice_controller.rs",
                Some((42, 8)),
            ),
            (
                r"speech\vc:7",
                "src/speech/voice_controller.rs",
                Some((7, 1)),
            ),
            ("./readme.md", "README.md", None),
            ("svc", "src/svc.rs", None),
        ] {
            picker.search(query);
            assert!(
                matches!(picker.choice(), Some(Command::Files(files::Command::Open(s))) if s == path),
                "{query}"
            );
            assert_eq!(picker.position, position, "{query}");
        }
    }

    #[test]
    fn a_better_match_from_the_scan_leaves_a_moved_selection_alone() {
        let entry = |path: &str| {
            Entry::new(
                path.into(),
                "",
                Command::Files(files::Command::Open(path.into())),
            )
        };
        for moved in [true, false] {
            let mut picker = Picker {
                files: true,
                rows: Rows {
                    entries: vec![entry("src/svc.rs"), entry("src/mvc.rs")],
                    ..Default::default()
                },
                ..Default::default()
            };
            picker.search("vc");
            if moved {
                picker.step(true);
            }
            // Enough better matches to push the open tabs past the limit.
            for n in 0..ROW_LIMIT {
                picker
                    .entries
                    .push(entry(&format!("{n}/voice_controller.rs")));
            }
            picker.finish_files("vc");
            assert_eq!(picker.matches.len(), ROW_LIMIT);
            assert_eq!(picker.total, ROW_LIMIT + 2);
            let expected = if moved {
                "src/mvc.rs"
            } else {
                "0/voice_controller.rs"
            };
            assert!(
                matches!(picker.choice(), Some(Command::Files(files::Command::Open(s))) if s == expected)
            );
        }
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
        let mut menu = Picker::default();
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
        let mut menu = Picker::default();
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
        let mut p = Picker {
            branches: Some(branches::Purpose::Compare),
            rows: Rows {
                entries: vec![Entry::new(
                    "main".into(),
                    "",
                    Command::Changes(changes::Command::Compare),
                )],
                ..Default::default()
            },
            ..Picker::default()
        };
        p.search("");
        assert!(p.choice().is_none());
        p.step(true);
        assert!(p.choice().is_some());
        p.search("main");
        assert!(p.choice().is_some());
    }

    #[test]
    fn jumping_to_a_line_leaves_out_lines_hidden_for_credentials() {
        for (held, listed) in [(false, 900), (true, changes::PREVIEW_LINES - 1)] {
            let picker = Picker::changes(1, &changes::long_snapshot(held));
            assert_eq!(picker.entries.len(), listed);
            assert_eq!(picker.partial, held);
        }
    }

    #[test]
    fn a_commit_subject_only_opens_review() {
        let mut p = Picker {
            commit: true,
            ..Picker::default()
        };
        p.search("fix: spare the next draft");
        assert_eq!(p.matches.len(), 1);
        assert!(matches!(
            p.choice(),
            Some(Command::Changes(changes::Command::ReviewCommit(_)))
        ));
        p.search("");
        assert!(p.choice().is_none());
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
