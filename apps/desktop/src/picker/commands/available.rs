//! Only what is known when Commands opens. Each action still checks its own target.
use super::*;
use crate::{files::Command as File, prompt::Command as Prompt, search};

pub(super) fn in_project(cmd: &Command, p: &Project, row: Option<&(String, bool)>) -> bool {
    let chat = p.chat();
    let editor = p.editing() && !p.review && !p.work.expanded;
    match cmd {
        Command::Prompt(Prompt::SaveDraft) => !chat.note.is_empty(),
        Command::Prompt(Prompt::RecoverDraft) => !chat.has_draft(),
        Command::Prompt(Prompt::QueueFollowUp) => {
            p.awaiting != Some(p.selected) && chat.can_queue().is_ok()
        }
        Command::Prompt(Prompt::NextFollowUp) => !chat.follow_ups.is_empty() && !chat.has_draft(),
        Command::Prompt(Prompt::SendQueued) => {
            !chat.follow_ups.is_empty()
                && chat.queue_paused()
                && !chat.edits_queued()
                && chat.queued_for(0).is_none()
        }
        Command::Prompt(Prompt::Recover) => editor && p.current().is_some_and(|b| !b.dirty()),
        Command::Prompt(Prompt::AddSelection)
        | Command::Files(File::GoToLine | File::ToggleWrap)
        | Command::Find(find::Command::ShowReplace) => editor,
        Command::Files(File::SaveAll) => p.buffers.values().any(project::Buffer::dirty),
        Command::Files(File::Move | File::Delete) => {
            row.map_or(p.active.is_some(), |(_, folder)| !folder)
        }
        Command::Files(File::Focus) => p.active.is_some(),
        Command::Files(File::Close) => p.editing(),
        Command::Files(File::Next | File::Previous) => p.tabs.len() > 1,
        Command::Files(File::CloseOtherSaved) => p.tabs.iter().any(|tab| {
            Some(tab) != p.active.as_ref()
                && p.buffers
                    .get(tab)
                    .is_some_and(|b| !b.dirty() && b.conflict.is_none())
        }),
        Command::Files(File::Reopen) => !p.closed.is_empty(),
        Command::Files(File::LocationBack) => p.navigation.can_go(false),
        Command::Files(File::LocationForward) => p.navigation.can_go(true),
        Command::ProjectSearch(search::Command::Next | search::Command::Previous) => {
            p.search.results.is_some()
        }
        Command::Chats(chats::Command::LoadSaved(_)) => !p.history.loading,
        Command::Chats(chats::Command::ChatOrganization) => {
            !p.history.loading && (p.organized_chats() != 0 || p.organization_unavailable)
        }
        Command::Chats(chats::Command::Delete) => p.deletable(p.selected).is_ok(),
        Command::Chats(chats::Command::Latest) => {
            chat.transcript.is_some() || !chat.agent.history.is_empty()
        }
        _ => true,
    }
}

// Move up, move down, duplicate. A selection ending at the start of a
// line leaves that line where it is. A trailing newline has no source below.
pub(super) fn line_actions(text: &str, at: project::Selection) -> [bool; 3] {
    let (start, end) = (at.anchor.min(at.caret), at.anchor.max(at.caret));
    #[cfg(axio_appkit)]
    let (start, end) = (
        project::position::utf8(text, start),
        project::position::utf8(text, end),
    );
    let mut lines = project::position::lines(text).peekable();
    let mut first = lines.next().unwrap();
    while lines.peek().is_some_and(|r| r.start <= start) {
        first = lines.next().unwrap();
    }
    if first.start == text.len() {
        return [false; 3];
    }
    [
        first.start > 0,
        lines.any(|r| r.start >= end && r.start < text.len()),
        true,
    ]
}

impl Axio {
    pub(super) fn offers(&self, cmd: &Command, window: &Window, cx: &App) -> bool {
        match cmd {
            Command::Settings(settings::Command::Open) => !self.settings_open(),
            Command::Activity(activity::Command::List) => !self.lists_activity(),
            Command::Activity(activity::Command::NextReview) => {
                self.chats().any(|c| c.waiting().review.is_some())
            }
            Command::Activity(activity::Command::NextUnread) => {
                self.chats().any(|c| c.waiting().unread)
            }
            Command::LargerText => self.text_size.step(true) != self.text_size,
            Command::SmallerText => self.text_size.step(false) != self.text_size,
            Command::DefaultText => self.text_size != theme::TextSize::default(),
            Command::ResetLayout => {
                self.current_panes() != drafts::Panes::default() || self.work().expanded
            }
            Command::Wider | Command::Narrower if self.layout.sidebar => {
                let viewport = window.viewport_size().width;
                let width = ui::sidebar_width(self.layout.sidebar_width, viewport);
                let delta = if matches!(cmd, Command::Wider) {
                    24.
                } else {
                    -24.
                };
                ui::sidebar_width(width + px(delta), viewport) != width
            }
            Command::Prompt(Prompt::Draft) => {
                self.page.is_none() && !self.editor.focused(window, cx)
            }
            Command::Prompt(Prompt::AddSelection) => self.document.selection().is_some(),
            Command::Chats(chats::Command::Latest) => {
                let agent = &self.project().chat().agent;
                !self.transcript.events.covers_question(agent.asks())
                    && !agent.pending_review().is_some_and(|(_, r)| r.open)
            }
            Command::Files(File::Close) => self.page.is_none(),
            Command::Files(File::Focus) => !self.document.focused(window, cx),
            Command::Terminal(terminal::Command::Select(id)) => {
                !self.terminal_focus.is_focused(window)
                    || self.work().terminals.current() != Some(*id)
            }
            _ => true,
        }
    }
}
