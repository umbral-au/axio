//! What the agents do, which chats need somebody and what gets announced.
use super::*;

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
    Filter(picker::Filter),
}
