use super::Filter;
use crate::project::Chat;
use crate::*;

impl Chat {
    pub fn failed(&self) -> bool {
        state::turn(self).is_some_and(state::State::failed)
    }

    /// Archived chats wait for nothing, as in the sidebar's Activity counts.
    pub fn waiting(&self) -> attention::Waiting {
        if self.archived {
            return attention::Waiting::default();
        }
        attention::Waiting {
            review: self.agent.asks(),
            unread: self.unread,
        }
    }
}

impl Axio {
    /// Keeps the count in the window title current. A covered window may not
    /// draw, so the work loop calls this as well as each draw.
    pub fn show_waiting(&mut self, window: &Window, cx: &mut Context<Self>) {
        let count = self.chats().filter(|c| c.waiting().any()).count();
        if let Some(title) = self.badge.show(count) {
            // Setting a native title in the middle of a draw could re-enter it.
            cx.defer_in(window, move |_, window, _| window.set_window_title(&title));
        }
    }
    /// Whether the user can see the selected chat, so that a reply there needs
    /// no mark.
    pub fn shows_chat(&self, window: &Window) -> bool {
        window.is_window_active() && self.has_chat(window)
    }

    /// Whether the chat is in the window. In a narrow one a side pane covers it.
    pub fn has_chat(&self, window: &Window) -> bool {
        !self.covered()
            && !self.work().expanded
            && (self.project().dock.is_none() || !self.compact(window))
    }

    pub fn next_activity(&mut self, filter: Filter, window: &mut Window, cx: &mut Context<Self>) {
        let here = (self.index, self.project().selected);
        let waits = |&(i, n): &(usize, usize)| filter.includes(&self.projects[i].work.chats[n]);
        let Some((i, n)) = group::after(&self.projects, here).into_iter().find(waits) else {
            let away = self.returned.iter().find(|r| filter.includes(&r.chat));
            if let Some(turn) = away.map(|r| r.chat.agent.latest_id) {
                return self.open_returned(turn, window, cx);
            }
            self.tell(if filter == Filter::Unread {
                "No unread replies."
            } else {
                "Nothing needs you."
            });
            return;
        };
        let agent = &mut self.projects[i].work.chats[n].agent;
        if filter == Filter::Review
            && let Some((run, r)) = agent.pending_review()
        {
            agent.show_review(run, r.request, true);
        }
        self.act(Command::Chats(chats::Command::Show(i, n)), window, cx);
    }
}
