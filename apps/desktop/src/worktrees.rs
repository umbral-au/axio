//! Worktrees: switch to one, make one for a task, set new ones up, remove them.
use super::*;

pub(crate) mod group;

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
    /// The projects under the heading of the one on screen.
    pub fn folders_here(&self) -> Vec<usize> {
        group::members(&self.projects, group::home(&self.projects, self.index))
    }

    /// Reads whose worktree a folder is and on which branch, after something
    /// that could have changed it. Git isn't started for this. The disk may be
    /// slow, so the window doesn't wait for it.
    pub fn refresh_branch(&mut self, index: usize, cx: &mut Context<Self>) {
        let p = &mut self.projects[index];
        if !p.git || !p.linking.begin() {
            return;
        }
        let (root, folder) = (p.root.clone(), p.root.clone());
        let read = cx
            .background_executor()
            .spawn(async move { group::Linked::read(&folder) });
        cx.spawn(async move |this, cx| {
            let found = read.await;
            let _ = this.update(cx, |app, cx| {
                let p = &mut app.projects[index];
                if p.root != root {
                    return;
                }
                if p.linking.end() {
                    app.refresh_branch(index, cx);
                }
                if group::relate(&mut app.projects, index, found, app.index) {
                    cx.notify();
                }
            });
        })
        .detach();
    }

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
