//! Worktrees: switch to one, make one for a task, set new ones up, remove them.
use super::*;
use rules::{OnList, OnPage, Rules};
use setup::{Act, Change};

pub(crate) mod branches;
pub(crate) mod group;
mod launch;
mod name;
mod removal;
pub(crate) mod setup;
pub(crate) mod steps;
pub(crate) mod switch;
mod task;

#[derive(Clone)]
pub enum Command {
    Switch,
    Visit(std::sync::Arc<switch::Destination>),
    Remove,
    ReviewRemoval(std::sync::Arc<switch::Destination>),
    RemoveThis,
    GetBack,
    SetUp,
    ChangeSetUp(setup::Change),
    ShowSetUp,
    SetUpAct(setup::Act),
    Branches(branches::Purpose),
    PickBase(std::sync::Arc<branches::Choice>),
    ReviewTask(std::sync::Arc<branches::Choice>, String),
    Send,
}

impl areas::Act for Command {
    fn rules(&self, _: &rules::Open) -> Rules {
        Rules {
            list: match self {
                Command::Switch
                | Command::Remove
                | Command::SetUp
                | Command::ChangeSetUp(_)
                | Command::SetUpAct(_)
                | Command::Branches(_) => OnList::Stays,
                _ => OnList::Closes,
            },
            page: match self {
                // Starting shows the chat that the prompt goes to.
                Command::SetUpAct(act) if *act != setup::Act::Start => OnPage::Stays,
                _ => OnPage::Closes,
            },
            ..Rules::default()
        }
    }

    fn icon(&self) -> ui::Icon {
        match self {
            Command::Switch
            | Command::Visit(_)
            | Command::ReviewRemoval(_)
            | Command::Branches(_)
            | Command::PickBase(_)
            | Command::SetUp
            | Command::ShowSetUp
            | Command::ReviewTask(..) => ui::Icon::Branch,
            Command::GetBack => ui::Icon::Folder,
            Command::Remove
            | Command::RemoveThis
            | Command::ChangeSetUp(Change::Skip(_) | Change::RunNothing | Change::Forget)
            | Command::SetUpAct(Act::Cancel) => ui::Icon::Close,
            Command::ChangeSetUp(Change::Copy(_)) => ui::Icon::File,
            Command::ChangeSetUp(Change::Run(_)) => ui::Icon::Terminal,
            Command::SetUpAct(Act::Again) => ui::Icon::Reload,
            Command::SetUpAct(Act::Start) => ui::Icon::Chat,
            Command::SetUpAct(_) => ui::Icon::Check,
            _ => ui::Icon::Search,
        }
    }

    fn ready(&self, app: &mut Axio, window: &mut Window, cx: &mut Context<Axio>) -> Option<Held> {
        match self {
            Command::Visit(row) => {
                app.visit_worktree(row.clone(), window, cx);
                return None;
            }
            Command::ReviewRemoval(row) => {
                app.review_removal(row.clone(), window, cx);
                return None;
            }
            Command::PickBase(at) => {
                app.pick_base(at.clone(), window, cx);
                return None;
            }
            Command::ReviewTask(at, name) => {
                app.review_task(at.clone(), name.clone(), window, cx);
                return None;
            }
            Command::Switch | Command::Remove | Command::SetUp | Command::Branches(_)
                if app.index == 0 || app.decision_pending(window) =>
            {
                if app.index == 0 {
                    app.tell("Open a Git project to use branches and worktrees.");
                    cx.notify();
                }
                return None;
            }
            Command::Send if !app.draft_may_move(window) => return None,
            _ => {}
        }
        Some(Held::default())
    }
}

pub struct Here;

impl areas::Area for Here {}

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
                    app.list_chats(index, cx);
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
            Command::ShowSetUp => {
                self.show_set_up(window, cx);
                self.wait_until_seen(picker::asked_for(cx));
            }
            Command::SetUpAct(act) => self.set_up_act(act, window, cx),
            Command::Visit(_)
            | Command::ReviewRemoval(_)
            | Command::PickBase(_)
            | Command::ReviewTask(..) => unreachable!(),
            Command::SetUp => self.setup_picker(window, cx),
            Command::Branches(purpose) => self.open_branches(purpose, window, cx),
            Command::Switch => self.open_worktrees(switch::Worktrees::Switch, window, cx),
            Command::Remove => self.open_worktrees(switch::Worktrees::Remove, window, cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use setup::Act;

    #[test]
    fn the_steps_of_a_set_up_lie_above_a_page() {
        let open = rules::Open {
            settings: false,
            row: false,
            over: false,
            project: 1,
            dock: None,
            terminal: false,
            reader: false,
            editing: false,
            review: false,
        };
        let stays = |act| {
            let rules = areas::Act::rules(&Command::SetUpAct(act), &open);
            matches!(rules.page, OnPage::Stays)
        };
        for act in [Act::Hide, Act::Cancel, Act::Again, Act::Leave] {
            assert!(stays(act), "{act:?}");
        }
        // This one shows the chat that the prompt goes to.
        assert!(!stays(Act::Start));
    }
}
