//! Worktrees: switch to one, make one for a task, set new ones up, remove them.
use super::*;

#[derive(Clone)]
pub enum Command {
    Switch,
    Visit(std::sync::Arc<picker::worktrees::Destination>),
    Remove,
    ReviewRemoval(std::sync::Arc<picker::worktrees::Destination>),
    RemoveThis,
    GetBack,
    SetUp,
    ChangeSetUp(picker::setup::Change),
    ShowSetUp,
    SetUpAct(picker::setup::Act),
    Branches(picker::branches::Purpose),
    PickBase(std::sync::Arc<picker::branches::Choice>),
    ReviewTask(std::sync::Arc<picker::branches::Choice>, String),
    Send,
}
