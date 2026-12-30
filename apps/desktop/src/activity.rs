//! What the agents do, which chats need somebody and what gets announced.
use super::*;
use rules::{OnList, OnPage, Rules};

pub(crate) mod attention;
mod list;
pub(crate) mod notify;
pub(crate) mod row;
pub(crate) mod state;
mod waiting;
pub(crate) use list::{Filter, chat_title, in_activity, turn_chat};

#[derive(Clone)]
pub enum Command {
    NextReview,
    NextUnread,
    Returned(u64),
    ToggleAttention,
    // Switches one kind of notification on or off.
    Notify(notify::Kind),
    ChooseNotifications,
    List,
    Filter(Filter),
}

impl areas::Act for Command {
    fn rules(&self, open: &rules::Open) -> Rules {
        Rules {
            list: match self {
                Command::ToggleAttention | Command::Notify(_) if open.settings => OnList::Refreshes,
                Command::List | Command::Filter(_) => OnList::Stays,
                _ => OnList::Closes,
            },
            page: OnPage::Stays,
            ..Rules::default()
        }
    }

    fn icon(&self) -> ui::Icon {
        match self {
            Command::Returned(_) | Command::NextUnread => ui::Icon::Chat,
            Command::List | Command::Filter(_) => ui::Icon::History,
            Command::NextReview => ui::Icon::Diff,
            _ => ui::Icon::Search,
        }
    }
}

pub struct Here;

impl areas::Area for Here {}

impl Axio {
    pub fn run_activity(&mut self, cmd: Command, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            Command::Filter(filter) => self.open_activity(filter, window, cx),
            Command::List => self.toggle_page(page::Page::Activity, window, cx),
            Command::Returned(turn) => self.open_returned(turn, window, cx),
            Command::ToggleAttention => {
                self.quiet = !self.quiet;
                self.keep(&["quiet"]);
            }
            Command::Notify(kind) => self.press_notifications(kind, window, cx),
            Command::ChooseNotifications => self.choose_notifications(window, cx),
            Command::NextReview => self.next_activity(Filter::Review, window, cx),
            Command::NextUnread => self.next_activity(Filter::Unread, window, cx),
        }
    }
}
