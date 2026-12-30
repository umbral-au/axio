//! Move a prompt between open chats without sending or changing their sessions.
use super::*;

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

impl Picker {
    pub(super) fn draft_targets(index: usize, project: &Project, revision: u64) -> Self {
        let mut picker = Self {
            moving_draft: true,
            ..Default::default()
        };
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
            picker.entries.push(Entry::new(
                label,
                &chat.agent.choice.label(),
                Command::Prompt(prompt::Command::MoveDraftTo(Arc::new(row))),
            ));
        }
        picker.search("");
        picker
    }
}

impl Axio {
    pub fn can_move_draft(&self) -> bool {
        let p = self.project();
        self.project_composer()
            && !p.loading
            && self.checking.is_none()
            && p.chat().draft_idle()
            && !p.chat().note.trim().is_empty()
    }

    pub fn current_transfer(&self, row: &Arc<DraftTarget>) -> bool {
        self.picker.as_ref().is_some_and(|picker| {
            picker.moving_draft
                && picker.query.as_ref() == Some(&self.field.text().trim().to_lowercase())
                && picker.matches.iter().any(|&i| {
                    matches!(&picker.entries[i].command,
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
    let mut list = Picker::draft_targets(1, &p, 12);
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
