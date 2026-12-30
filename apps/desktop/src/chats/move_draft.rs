//! Move a prompt between open chats without sending or changing their sessions.
use crate::*;
use gpui::Div;
use picker::{Entry, List, Rows, list::Place};
use std::{borrow::Cow, sync::Arc};

/// The chats of this project that can take the draft on screen.
pub(crate) struct MoveDraft;

impl List for MoveDraft {
    fn title(&self, _: &Axio) -> Cow<'static, str> {
        "Move draft to another chat".into()
    }

    fn field(&self) -> (i32, &'static str) {
        (4, "Search chats")
    }

    fn keys(&self) -> &'static str {
        "Picker DraftPicker"
    }

    fn nothing(&self, rows: &Rows, _: &Axio) -> &'static str {
        if rows.entries.is_empty() {
            "Open another idle chat with an empty prompt in this project."
        } else {
            "Try a shorter search or clear the field."
        }
    }

    // Held Return from Commands must not move a draft.
    fn choice(&self, rows: &Rows) -> Option<Command> {
        rows.command().filter(|_| !rows.untouched())
    }

    fn returns(&self) -> Option<&'static str> {
        Some("↵  Move draft")
    }

    fn leads_on(&self) -> bool {
        false
    }

    fn add(&self, place: Place, to: Div, app: &Axio, _: &mut Context<Axio>) -> Div {
        let empty = app.picker.as_ref().is_none_or(|p| p.entries.is_empty());
        if place != Place::Note || empty {
            return to;
        }
        to.child(ui::muted("Empty prompts in this project · Type or select a chat").truncate())
    }
}

pub struct DraftTarget {
    project: usize,
    source: Arc<()>,
    revision: u64,
    target: usize,
    owner: Arc<()>,
    choice: choice::Choice,
}

#[cfg(test)]
impl DraftTarget {
    pub fn sample() -> Self {
        Self {
            project: 1,
            source: Arc::default(),
            revision: 0,
            target: 1,
            owner: Arc::default(),
            choice: choice::Choice::default(),
        }
    }
}

fn targets(index: usize, project: &Project, revision: u64) -> Rows {
    let mut rows = Rows::default();
    let chats = &project.work.chats;
    for (target, label) in ui::chat_names(chats).into_iter().enumerate() {
        let chat = &chats[target];
        if target == project.selected || !chat.draft_idle() || chat.has_draft() {
            continue;
        }
        let row = DraftTarget {
            project: index,
            source: project.chat().queue_version.clone(),
            revision,
            target,
            owner: chat.queue_version.clone(),
            choice: chat.agent.choice.clone(),
        };
        rows.entries.push(Entry::new(
            label,
            &chat.agent.choice.label(),
            Command::Prompt(prompt::Command::MoveDraftTo(Arc::new(row))),
        ));
    }
    rows
}

impl Axio {
    pub fn choose_draft_target(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut back) = self.leave_list(window, cx) else {
            return;
        };
        back.restore = Some(self.editor.view.focus_handle(cx));
        let rows = targets(self.index, self.project(), self.editor.revision());
        self.show_rows(MoveDraft, rows, "", back, window, cx);
    }

    pub fn can_move_draft(&self) -> bool {
        let p = self.project();
        self.project_composer()
            && !p.history.loading
            && self.checking.is_none()
            && p.chat().draft_idle()
            && !p.chat().note.trim().is_empty()
    }

    pub fn current_transfer(&self, row: &Arc<DraftTarget>) -> bool {
        let shown = self.picker.as_ref().and_then(|p| p.shown::<MoveDraft>());
        shown.is_some_and(|(_, rows)| {
            rows.query.as_ref() == Some(&self.field.text().trim().to_lowercase())
                && rows.matches.iter().any(|&i| {
                    matches!(&rows.entries[i].command,
                    Command::Prompt(prompt::Command::MoveDraftTo(item)) if Arc::ptr_eq(item, row))
                })
        })
    }

    pub fn move_to_chat(&mut self, row: &DraftTarget, window: &mut Window, cx: &mut Context<Self>) {
        let p = self.project();
        let from = p.selected;
        let to = row.target;
        // Queue versions are unique to a chat and change on queue edits.
        if row.project != self.index
            || self.editor.revision() != row.revision
            || !Arc::ptr_eq(&row.source, &p.chat().queue_version)
            || !p.work.chats.get(to).is_some_and(|chat| {
                Arc::ptr_eq(&row.owner, &chat.queue_version) && row.choice == chat.agent.choice
            })
            || !self.project_mut().move_draft(to)
        {
            self.dismiss_picker(window, cx);
            self.tell("A chat changed. The draft stayed in its original chat.");
            return;
        }
        self.finish_picker();
        self.editor.rename(
            &format!("chat {} {from}", self.index),
            &format!("chat {} {to}", self.index),
        );
        self.switch_to_chat(window, cx);
        self.tell("Draft moved. Nothing sent.");
        cx.notify();
    }
}

#[test]
fn move_draft_filters_unavailable_chats_and_keeps_sidebar_names() {
    let mut p = Project::default();
    p.chat_mut().note = "private draft".into();
    p.new_chat();
    p.chat_mut().title = "Lagoon".into();
    p.chat_mut().archived = true;
    p.new_chat();
    p.chat_mut().note = "private destination".into();
    p.new_chat();
    p.chat_mut().title = "Lagoon".into();
    p.new_chat();
    p.chat_mut().title = "Lagoon".into();
    p.choose_chat(0);
    let mut list = picker::Picker::with(MoveDraft, targets(1, &p, 12));
    list.search("");
    assert_eq!(
        list.entries
            .iter()
            .map(|e| e.label.as_str())
            .collect::<Vec<_>>(),
        ["Lagoon 2", "Lagoon 3"]
    );
    assert!(list.choice().is_none());
    list.step(true);
    assert!(
        matches!(list.choice(),Some(Command::Prompt(prompt::Command::MoveDraftTo(r))) if r.target==4)
    );
    list.search("private");
    assert_eq!(list.total, 0);
    list.search("");
    assert!(list.choice().is_none());
}

impl Project {
    pub fn take_draft(&mut self, scratch: &mut Project) -> bool {
        if self.chat().has_draft() {
            return false;
        }
        self.chat_mut().note = std::mem::take(&mut scratch.chat_mut().note);
        true
    }

    pub fn prompt_slot(&self, chat: usize) -> usize {
        self.prompt_order
            .iter()
            .position(|&n| n == chat)
            .unwrap_or(chat)
    }

    pub fn move_draft(&mut self, target: usize) -> bool {
        let from = self.selected;
        if self.history.loading
            || from == target
            || !self.chat().draft_idle()
            || self.chat().note.trim().is_empty()
            || !self
                .work
                .chats
                .get(target)
                .is_some_and(|c| c.draft_idle() && !c.has_draft())
        {
            return false;
        }
        self.shift_draft(target);
        true
    }

    pub(super) fn shift_draft(&mut self, target: usize) {
        let from = self.selected;
        // Keep the original expiry and budget priority. No new recovery
        // record, session identifier or intermediate copy goes to disk.
        let a = self.prompt_slot(from);
        let b = self.prompt_slot(target);
        self.prompt_order
            .extend(self.prompt_order.len()..self.work.chats.len());
        self.prompt_order.swap(a, b);
        let (note, cursor, pictures) = self.chat_mut().release_draft();
        self.choose_chat(target);
        let chat = self.chat_mut();
        chat.note = note;
        chat.cursor = cursor;
        chat.pictures = pictures;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn move_draft_leaves_queues_titles_and_session_choices_in_place() {
        let mut p = Project::default();
        p.chat_mut().title = "Recovered · unsent".into();
        p.chat_mut().custom_title = "Notes".into();
        p.chat_mut().note = "🌊 unsent".into();
        p.chat_mut().cursor = 3;
        p.new_chat();
        p.chat_mut().agent.session = Some("destination".into());
        p.chat_mut().note = "waiting".into();
        p.chat_mut().queue().unwrap();
        p.choose_chat(0);
        for n in [0, 2] {
            assert!(!p.move_draft(n));
        }
        p.work.chats[1].archived = true;
        assert!(!p.move_draft(1));
        p.work.chats[1].archived = false;
        p.work.chats[1].note = " ".into();
        assert!(!p.move_draft(1));
        assert_eq!(p.work.chats[1].note, " ");
        assert_eq!(p.chat().note, "🌊 unsent");
        p.work.chats[1].note.clear();
        assert!(p.move_draft(1));
        assert_eq!(p.selected, 1);
        assert_eq!(p.chat().note, "🌊 unsent");
        assert_eq!(p.chat().cursor, 3);
        assert_eq!(p.chat().agent.session.as_deref(), Some("destination"));
        assert_eq!(p.chat().follow_ups[0].text.as_ref(), "waiting");
        assert!(p.work.chats[0].note.is_empty());
        assert!(p.work.chats[0].title.is_empty());
        assert_eq!(p.work.chats[0].custom_title, "Notes");
        assert!(p.drafts.is_none());
    }

    #[test]
    fn moving_the_scratch_draft_into_a_project_never_overwrites_another_draft() {
        let mut scratch = Project::default();
        scratch.chat_mut().note = "question".into();
        let mut target = Project::default();
        target.chat_mut().note = "other".into();
        assert!(!target.take_draft(&mut scratch));
        assert_eq!(target.chat().note, "other");
        assert_eq!(scratch.chat().note, "question");
        target.chat_mut().note.clear();
        assert!(target.take_draft(&mut scratch));
        assert_eq!(target.chat().note, "question");
        assert!(scratch.chat().note.is_empty());
    }
}
