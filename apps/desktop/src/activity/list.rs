use super::*;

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

impl Picker {
    pub(super) fn activity(projects: &[Project], returned: &[meanwhile::Returned]) -> Self {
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
}
