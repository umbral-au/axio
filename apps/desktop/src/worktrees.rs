//! Worktrees: switch to one, make one for a task, set new ones up, remove them.
use super::*;
use rules::{OnList, OnPage, Rules};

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
                Command::SetUpAct(act) if *act != picker::setup::Act::Start => OnPage::Stays,
                _ => OnPage::Closes,
            },
            ..Rules::default()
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

#[cfg(test)]
mod tests {
    use super::*;
    use picker::setup::Act;

    #[test]
    fn the_steps_of_a_set_up_lie_above_a_page() {
        let open = rules::Open {
            settings: false,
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
