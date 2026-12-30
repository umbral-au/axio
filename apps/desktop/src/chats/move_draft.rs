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
