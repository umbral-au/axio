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

impl Axio {
    pub fn run_worktrees(&mut self, cmd: Command, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            Command::Send => self.send_in_worktree(window, cx),
            Command::RemoveThis => self.check_removal(None, window, cx),
            Command::GetBack => self.show_way_back(window, cx),
            Command::ChangeSetUp(change) => self.change_set_up(change, window, cx),
            Command::ShowSetUp => self.show_set_up(window, cx),
            Command::SetUpAct(act) => self.set_up_act(act, window, cx),
            Command::Visit(_)
            | Command::ReviewRemoval(_)
            | Command::PickBase(_)
            | Command::ReviewTask(..) => unreachable!(),
            Command::Switch | Command::Remove | Command::SetUp | Command::Branches(_) => {
                self.open_picker(crate::Command::Worktrees(cmd), window, cx)
            }
        }
    }
}
