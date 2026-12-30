//! The follow-ups waiting in one chat, in the order they will be sent.
use super::*;
use crate::Command;
use crate::picker::{Entry, List, Picker, Place, ROW_LIMIT, Rows, list::Fill};
use crate::ui::{Icon, button, muted};
use gpui::Div;
use std::borrow::Cow;

pub(crate) struct FollowUps;

impl List for FollowUps {
    fn title(&self, _: &Axio) -> Cow<'static, str> {
        "Queued follow-ups".into()
    }

    fn field(&self) -> (i32, &'static str) {
        (19, "Search queued follow-ups")
    }

    fn keys(&self) -> &'static str {
        "Picker FollowUps"
    }

    fn returns(&self) -> Option<&'static str> {
        Some("↵  Load draft")
    }

    fn nothing(&self, rows: &Rows, _: &Axio) -> &'static str {
        if rows.entries.is_empty() {
            "No queued follow-ups in this chat."
        } else {
            "Try a shorter search or clear the field."
        }
    }

    fn fill(&self) -> Option<Fill> {
        Some(|app, _, _| {
            if let Some((_, rows)) = app.picker.as_mut().and_then(|p| p.shown_mut::<Self>()) {
                Self::search(rows, &app.field.text());
            }
        })
    }

    fn leads_on(&self) -> bool {
        false
    }

    fn add(&self, place: Place, to: Div, app: &Axio, cx: &mut Context<Axio>) -> Div {
        let Some(picker) = &app.picker else {
            return to;
        };
        match place {
            Place::Title => to.when_some(picker.selected_follow_up(), |s, item| {
                s.child(
                    button(
                        "remove-follow-up",
                        "Remove…",
                        None,
                        Command::Prompt(prompt::Command::RemoveFollowUp(item)),
                        cx,
                    )
                    .child(muted(keys::hint("⇧⌘⌫", "Ctrl+Shift+Del"))),
                )
            }),
            Place::Note => to.child(muted(if app.project().chat().note.is_empty() {
                "This chat only · Load a draft to edit it before sending."
            } else {
                "Finish or queue the current draft before loading another."
            })),
            Place::Foot => to.when_some(picker.prioritize(), |s, cmd| {
                s.child(
                    button("make-next", "Make next", Icon::Up, cmd, cx)
                        .child(muted(keys::hint("⇧↵", "Shift+Enter"))),
                )
            }),
            Place::Field => to,
        }
    }
}

impl FollowUps {
    // Keep the queue version from when the list opened. Typing filters those
    // messages even if the chat has since sent one of them.
    pub(crate) fn rows(chat: &project::Chat) -> Rows {
        let mut rows = Rows::default();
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
            if let Some(names) = chat.queued_for(index) {
                entry.hint = if index == 0 {
                    format!("Next · {names}")
                } else {
                    names
                };
            }
            entry.searchable = words.to_lowercase();
            rows.entries.push(entry);
        }
        rows
    }

    pub(crate) fn search(rows: &mut Rows, typed: &str) {
        let query = typed.trim().to_lowercase();
        if rows.query.as_ref() == Some(&query) {
            return;
        }
        let mut matches: Vec<_> = (0..rows.entries.len())
            .filter(|&i| rows.entries[i].searchable.contains(&query))
            .collect();
        let total = matches.len();
        matches.truncate(ROW_LIMIT);
        rows.show(query, matches, total);
    }
}

impl Picker {
    pub fn shows_queued(&self, index: usize, query: &str) -> bool {
        self.shown::<FollowUps>().is_some()
            && self.matches.contains(&index)
            && self
                .query
                .as_ref()
                .is_some_and(|q| *q == query.trim().to_lowercase())
    }

    pub fn selected_follow_up(&self) -> Option<project::Queued> {
        let (_, rows) = self.shown::<FollowUps>()?;
        match rows.command()? {
            Command::Prompt(prompt::Command::LoadFollowUp(item)) => Some(item),
            _ => None,
        }
    }

    pub fn prioritize(&self) -> Option<Command> {
        self.selected_follow_up()
            .filter(|item| item.index > 0)
            .map(|it| Command::Prompt(prompt::Command::MakeNext(it)))
    }
}

impl Axio {
    pub(crate) fn open_follow_ups(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(back) = self.leave_list(window, cx) else {
            return;
        };
        let rows = FollowUps::rows(self.project().chat());
        self.show_rows(FollowUps, rows, "", back, window, cx);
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
            let mut next = FollowUps::rows(self.project().chat());
            FollowUps::search(&mut next, &self.field.text());
            if next.matches.is_empty() {
                self.dismiss_picker(window, cx);
                return;
            }
            let picker = self.picker.as_mut().unwrap();
            next.selected = picker.selected.min(next.matches.len() - 1);
            next.scroll.scroll_to_item(next.selected);
            picker.row = None;
            picker.rows = next;
        }
        window.focus(&self.field.view.focus_handle(cx), cx);
        self.field.focus_text();
    }
}

#[test]
fn a_follow_up_names_its_agent_and_the_one_the_chat_uses_now() {
    let mut chat = project::Chat {
        note: "message".into(),
        ..Default::default()
    };
    chat.queue().unwrap();
    chat.agent.choice.agent = Some(crate::agents::Other {
        id: "codex".into(),
        name: "Codex".into(),
    });
    chat.note = "next".into();
    chat.queue().unwrap();
    let shown = FollowUps::rows(&chat);
    assert_eq!(shown.entries[0].hint, "Next · For Axio · Chat uses Codex");
    assert!(shown.entries[1].hint.is_empty());
    chat.agent.choice.agent = None;
    let shown = FollowUps::rows(&chat);
    assert_eq!(shown.entries[0].hint, "Next");
    assert_eq!(shown.entries[1].hint, "For Codex · Chat uses Axio");
}
