//! Projects and their chats, also the saved ones.
pub(crate) mod asked;
mod automatic;
mod chat;
mod choose;
mod history;
pub(crate) mod move_draft;
pub(crate) mod names;
mod page;
mod recent;
mod showing;
pub(crate) mod sidebar;
mod switch;
use super::*;
pub use chat::{Added, Chat, ChatData, Earlier, FollowUp, MAX_FOLLOW_UPS, Queued};
pub use history::SavedRead;
pub use move_draft::DraftTarget;
use rules::{On, OnField, OnList, OnPage, Rules};

#[derive(Clone)]
pub enum Command {
    RememberProject(usize),
    Resume(drafts::recent::Entry),
    ResumeAll(Vec<drafts::recent::Entry>),
    ForgetRecent(drafts::recent::Entry),
    Reopen,
    Latest,
    RecentProjects,
    Pick,
    New,
    // In the folder on screen, not in the project's main one.
    NewHere,
    Show(usize, usize),
    Pin,
    ChatOrganization,
    Archive,
    Delete,
    Archived,
    Rename,
    ApplyTitle,
    Search,
    LoadSaved(usize),
    ShowMore(usize, String),
    SearchSaved,
    SearchMessages,
    SavedPage(usize, saved::Direction),
    Restore(usize, String),
    Refresh,
    Manage,
    CopyAnswer(u64),
    CopySession,
    Project(usize),
    CloseProject,
    RemoveProject,
    Reveal,
}

impl areas::Act for Command {
    fn rules(&self, open: &rules::Open) -> Rules {
        Rules {
            list: match self {
                Command::RecentProjects => OnList::Stays,
                _ => OnList::Closes,
            },
            page: match self {
                // Folds the project whose chat is under the page.
                Command::Project(i) if *i == open.project && *i != 0 => OnPage::Stays,
                Command::RecentProjects
                | Command::Pick
                | Command::Search
                | Command::SearchSaved
                | Command::SearchMessages
                | Command::SavedPage(..)
                | Command::LoadSaved(_)
                | Command::ShowMore(..)
                | Command::Archived
                | Command::Reveal => OnPage::Stays,
                _ => OnPage::Closes,
            },
            #[cfg(any(test, feature = "voice-local"))]
            stops_reply: matches!(
                self,
                Command::Show(..)
                    | Command::New
                    | Command::NewHere
                    | Command::Archive
                    | Command::Delete
                    | Command::Project(_)
                    | Command::CloseProject
                    | Command::RemoveProject
                    | Command::ChatOrganization
                    | Command::Pick
                    | Command::Restore(..)
            ),
            field: match self {
                Command::Show(..) | Command::Restore(..) => OnField::KeepsSearch,
                // These use what the text field in the sidebar holds.
                Command::Search
                | Command::SearchSaved
                | Command::SearchMessages
                | Command::SavedPage(..)
                | Command::Rename
                | Command::ApplyTitle => OnField::Stays,
                _ => OnField::Clears,
            },
            keeps_manage: matches!(self, Command::Manage | Command::Pin),
            acts: matches!(self, Command::Archive).then_some(On::Chat),
            ..Rules::default()
        }
    }

    fn icon(&self) -> ui::Icon {
        match self {
            Command::RecentProjects
            | Command::Pick
            | Command::Resume(_)
            | Command::RememberProject(_) => ui::Icon::Folder,
            Command::ForgetRecent(_) => ui::Icon::Close,
            Command::New | Command::NewHere => ui::Icon::Note,
            Command::Show(..) => ui::Icon::Chat,
            Command::Latest => ui::Icon::Down,
            Command::Rename => ui::Icon::Pen,
            Command::Archived | Command::ChatOrganization => ui::Icon::Archive,
            _ => ui::Icon::Search,
        }
    }

    fn ready(&self, app: &mut Axio, window: &mut Window, _: &mut Context<Axio>) -> Option<Held> {
        // Leave the question and the keyboard alone, even for the shortcut.
        if matches!(self, Command::Latest) {
            let agent = &app.project().chat().agent;
            if app.decision_pending(window)
                || app.transcript.events.covers_question(agent.asks())
                || agent.pending_review().is_some_and(|(_, r)| r.open)
            {
                return None;
            }
        }
        let search = (matches!(
            self,
            Command::Show(..)
                | Command::Restore(..)
                | Command::SearchSaved
                | Command::SearchMessages
                | Command::SavedPage(..)
        ) && app.input == Some(Field::Search))
        .then(|| app.field.text().trim().to_owned())
        .filter(|s| !s.is_empty());
        Some(Held {
            search,
            voice_chat: app.voice_chat(),
            ..Held::default()
        })
    }
}

pub struct Here;

impl areas::Area for Here {}

/// The saved chats of one project that this window has read.
#[derive(Default)]
pub struct History {
    // Independent of a transcript or a search the person asked for.
    listing: Option<automatic::Reading>,
    retry: bool,
    refreshing: bool,
    pub full: bool,
    pub catalog: Option<crate::saved::Page>,
    pub saved_matches: Option<(crate::saved::Search, crate::saved::Page)>,
    // Set while a search for replies is open. A late answer to one that ended
    // is dropped, even if the same text is typed again.
    pub reply_search: bool,
    pub message_scan: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pub loading: bool,
}

impl Axio {
    /// Whether the file has to be shown again.
    pub fn run_chats(
        &mut self,
        cmd: Command,
        held: Held,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let search = held.search;
        let mut reload = false;
        match cmd {
            Command::Refresh => self.read_saved_page(workspace::SavedRead::Refresh, window, cx),
            Command::Latest => {
                self.act(crate::Command::Prompt(prompt::Command::Draft), window, cx);
                if let Some(cursor) = &self.project().chat().saved_cursor
                    && cursor.page < cursor.pages
                {
                    self.read_saved_page(workspace::SavedRead::Page(cursor.pages), window, cx);
                } else {
                    self.transcript.latest();
                }
            }
            Command::RecentProjects => self.open_recent(window, cx),
            Command::Pick => self.pick(false, window, cx),
            Command::RememberProject(owner) => self.remember_project(owner, window, cx),
            Command::ResumeAll(entries) => self.resume_all(entries, window, cx),
            Command::Resume(entry) => self.resume_project(entry, window, cx),
            Command::ForgetRecent(entry) => self.forget_recent(entry),
            Command::Reopen => self.reopen(window, cx),
            Command::Manage => self.manage = !self.manage,
            Command::Search => self.show_field(Field::Search, window, cx),
            Command::Rename => self.show_field(Field::Rename, window, cx),
            Command::ApplyTitle => self.apply_title(window, cx),
            Command::Pin => {
                self.project_mut().chat_mut().pinned = !self.project().chat().pinned;
                self.remember_current(self.project().selected);
            }
            Command::Archive if !self.project().chat().follow_ups.is_empty() => {
                self.tell("Finish queued follow-ups before archiving this chat.")
            }
            Command::Archive => {
                let archived = self.project().selected;
                self.project_mut().archive_chat();
                if self.project().work.chats[archived].archived {
                    self.remember_current(archived);
                    self.show_next_chat(window, cx);
                }
                self.switch_to_chat(window, cx);
            }
            Command::Delete => self.confirm_delete_chat(window, cx),
            Command::Archived => self.archived = !self.archived,
            Command::Show(i, n) if self.projects[i].work.chats[n].deleted => {
                self.tell("That chat was deleted.");
            }
            Command::Show(i, n) => {
                let switched = self.index != i;
                self.index = i;
                let restoring = self.project().work.chats[n].archived;
                self.project_mut().choose_chat(n);
                if restoring {
                    self.remember_current(n);
                }
                if switched {
                    self.display(window, cx);
                }
                self.switch_to_chat(window, cx);
                if let Some(query) = search {
                    self.open_match(query, window, cx);
                    self.end_message_search();
                }
            }
            Command::New if self.index == 0 => self.pick(false, window, cx),
            Command::New | Command::NewHere => {
                let from = self.index;
                let here = matches!(cmd, Command::NewHere);
                self.index = group::start_chat(&mut self.projects, from, here, held.voice_chat);
                if self.index != from {
                    self.display(window, cx);
                }
                self.switch_to_chat(window, cx);
                // It can stand where another empty chat stood.
                self.send_key.came();
            }
            Command::LoadSaved(i) => {
                let p = &self.projects[i];
                if !p.root.as_os_str().is_empty() && !p.history.listing() {
                    self.load_saved(i, None, None, None, window, cx);
                }
            }
            Command::ShowMore(home, next) => {
                self.projects[home].history.full = true;
                self.chat_browser.focus_row(next);
            }
            Command::SavedPage(owner, direction) => {
                let home = group::home(&self.projects, owner);
                if self.folders_here().contains(&owner)
                    || search.is_none() && self.projects[home].history.full
                {
                    self.load_saved(owner, None, search, Some(direction), window, cx);
                }
            }
            Command::SearchSaved => {
                if let Some(query) = search {
                    for i in self.folders_here() {
                        self.load_saved(i, None, Some(query.clone()), None, window, cx);
                    }
                }
            }
            Command::SearchMessages => {
                if let Some(query) = search {
                    self.search_messages(query, window, cx);
                }
            }
            Command::Restore(index, id) => {
                if index != self.index {
                    self.act(crate::Command::Chats(Command::Project(index)), window, cx);
                }
                if index == self.index {
                    self.load_saved(index, Some(id), search, None, window, cx);
                }
                self.end_message_search();
            }
            Command::CopyAnswer(turn) => {
                let turns = &self.project().chat().agent.history;
                if let Some(a) = turns.iter().find(|a| a.id == turn) {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(a.text.clone()));
                    self.tell("Reply copied");
                    self.mark_copied(format!("axio:copy/{turn}"), Some(turn));
                }
            }
            Command::CopySession => {
                if let Some(id) = &self.project().chat().agent.session {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(id.clone()));
                    self.tell("Session ID copied");
                }
            }
            Command::Project(i) => {
                let home = group::home(&self.projects, i);
                let p = &mut self.projects[home];
                if self.index == i && i != 0 {
                    p.collapsed = !p.collapsed;
                } else {
                    p.collapsed = false;
                    self.index = i;
                    reload = true
                }
                self.list_chats(i, cx);
            }
            Command::ChatOrganization => self.manage_organization(window, cx),
            Command::CloseProject => self.close_project(window, cx),
            Command::RemoveProject => self.manage_drafts(true, window, cx),
            Command::Reveal => {
                if self.index != 0 {
                    cx.reveal_path(&self.project().root)
                }
            }
        }
        reload
    }
}
