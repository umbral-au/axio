//! A turn: ask, stop, answer what an agent wants to do.
use super::*;

#[derive(Clone)]
pub enum Command {
    Files(turn_files::Action, u64),
    Ask,
    ReviewAction(u64, u64, bool),
    DecideAction(u64, u64, bool),
    AllowInChat(u64, u64),
    ForgetAllowed,
    DeclineNote(u64, u64),
    SendDecline(u64, u64),
    Stop,
    Access,
    WebSearch,
    GoOn(u64),
}
