//! The activity list keeps its original order while chat states change.
use crate::picker::{Entry, List, Picker, Place, ROW_LIMIT, Rows, list::Fill};
use crate::theme::{BORDER_STRONG, SURFACE_ACTIVE};
use crate::ui::{Icon, button, row};
use crate::*;
use std::borrow::Cow;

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

struct Activity {
    filter: Filter,
    hidden: Vec<bool>,
}

impl List for Activity {
    fn title(&self, _: &Axio) -> Cow<'static, str> {
        "Agent activity".into()
    }

    fn field(&self) -> (i32, &'static str) {
        (10, "Search agent activity")
    }

    fn nothing(&self, rows: &Rows, app: &Axio) -> &'static str {
        if rows.entries.is_empty() {
            return "No agent turns in this window yet.";
        }
        if !app.field.text().trim().is_empty() {
            return "Try a shorter search or clear the field.";
        }
        match self.filter {
            Filter::Queued => "No chats with queued follow-ups.",
            Filter::All => "No agent turns in this window yet.",
            Filter::Unread => "All replies have been read.",
            Filter::Failed => "No failed or blocked turns.",
            Filter::Running => "No agents are running.",
            Filter::Review => "Nothing needs you.",
        }
    }

    fn fill(&self) -> Option<Fill> {
        Some(|app, _, _| {
            if let Some(picker) = &mut app.picker {
                picker.search_activity(&app.field.text());
            }
        })
    }

    fn add(&self, place: Place, to: gpui::Div, _: &Axio, cx: &mut Context<Axio>) -> gpui::Div {
        if place != Place::Note {
            return to;
        }
        let mut filters = row().gap(px(4.)).flex_shrink_0().flex_wrap();
        for (filter, label, glyph) in [
            (Filter::All, "All", Icon::History),
            (Filter::Running, "Running", Icon::Chat),
            (Filter::Review, "Needs you", Icon::Diff),
            (Filter::Unread, "Unread", Icon::Down),
            (Filter::Failed, "Failed", Icon::Stop),
            (Filter::Queued, "Queued", Icon::History),
        ] {
            let selected = self.filter == filter;
            filters = filters.child(
                button(
                    label,
                    label,
                    glyph,
                    Command::Activity(crate::activity::Command::Filter(filter)),
                    cx,
                )
                .aria_selected(selected)
                .when(selected, |s| {
                    s.bg(SURFACE_ACTIVE).border_color(BORDER_STRONG)
                }),
            );
        }
        to.child(filters)
    }
}

impl Activity {
    fn prepare(projects: &[Project], returned: &[meanwhile::Returned]) -> (Self, Rows) {
        let order =
            |chat: &project::Chat| (state::rank(chat), std::cmp::Reverse(chat.agent.latest_id));
        let mut ranked = Vec::new();
        for turn in returned {
            let label = format!("{} · {}", turn.project(), turn.chat.label());
            let command = Command::Activity(activity::Command::Returned(turn.chat.agent.latest_id));
            ranked.push((order(&turn.chat), Entry::new(label, "", command)));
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
                ranked.push((order(chat), entry));
            }
        }
        // Keep row order stable while navigating, even as a run finishes.
        ranked.sort_by_key(|r| r.0);
        let list = Self {
            filter: Filter::All,
            hidden: vec![false; ranked.len()],
        };
        let mut rows = Rows::default();
        rows.entries
            .extend(ranked.into_iter().map(|(_, entry)| entry));
        list.search(&mut rows, "");
        (list, rows)
    }

    fn search(&self, rows: &mut Rows, text: &str) {
        let query = text.trim().to_lowercase();
        if rows.query.as_ref() == Some(&query) {
            return;
        }
        // Keep the ranking from opening. A fuzzy match can cross title and project.
        let mut matches: Vec<_> = rows
            .entries
            .iter()
            .enumerate()
            .filter(|(i, entry)| !self.hidden[*i] && entry.searchable.contains(&query))
            .map(|(i, _)| i)
            .collect();
        let total = matches.len();
        matches.truncate(ROW_LIMIT);
        rows.show(query, matches, total);
    }

    fn apply(
        &mut self,
        rows: &mut Rows,
        filter: Filter,
        projects: &[Project],
        returned: &[meanwhile::Returned],
    ) {
        let previous = std::mem::replace(&mut self.filter, filter);
        let mut changed = false;
        for (entry, was_hidden) in rows.entries.iter().zip(&mut self.hidden) {
            let chat = match entry.command {
                Command::Chats(chats::Command::Show(i, n)) => Some(&projects[i].work.chats[n]),
                Command::Activity(activity::Command::Returned(turn)) => turn_chat(returned, turn),
                _ => continue,
            };
            let hidden = chat.is_none_or(|chat| chat.archived || !filter.includes(chat));
            changed |= hidden != *was_hidden;
            *was_hidden = hidden;
        }
        if changed {
            // A reply may arrive while the user is about to press Return.
            // Anchor the selection to its chat when earlier rows change.
            let anchor = rows.matches.get(rows.selected).copied();
            let query = rows.query.take().unwrap_or_default();
            self.search(rows, &query);
            if previous == filter
                && let Some(index) = anchor
                && let Some(row) = rows.matches.iter().position(|&i| i == index)
            {
                rows.selected = row;
                rows.scroll.scroll_to_item(row);
            }
        }
    }
}

impl Picker {
    #[cfg(test)]
    pub(crate) fn activity(projects: &[Project], returned: &[meanwhile::Returned]) -> Self {
        let (list, rows) = Activity::prepare(projects, returned);
        Self::with(list, rows)
    }

    pub(crate) fn activity_filter(&self) -> Option<Filter> {
        self.shown::<Activity>().map(|(list, _)| list.filter)
    }

    pub(crate) fn search_activity(&mut self, text: &str) {
        if let Some((list, rows)) = self.shown_mut::<Activity>() {
            list.search(rows, text);
        }
    }

    pub(crate) fn filter_activity(
        &mut self,
        filter: Filter,
        projects: &[Project],
        returned: &[meanwhile::Returned],
    ) {
        if let Some((list, rows)) = self.shown_mut::<Activity>() {
            list.apply(rows, filter, projects, returned);
        }
    }
}

impl Axio {
    pub(super) fn open_activity(
        &mut self,
        filter: Filter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.confirming
            && let Some((list, rows)) = self.picker.as_mut().and_then(|p| p.shown_mut::<Activity>())
        {
            list.apply(rows, filter, &self.projects, &self.returned);
            window.focus(&self.field.view.focus_handle(cx), cx);
            self.field.focus_text();
            cx.notify();
            return;
        }
        let Some(back) = self.leave_list(window, cx) else {
            return;
        };
        let (mut list, mut rows) = Activity::prepare(&self.projects, &self.returned);
        list.apply(&mut rows, filter, &self.projects, &self.returned);
        self.show_rows(list, rows, "", back, window, cx);
    }
}
