//! Which agent and model answer in a chat and how hard it thinks.
use super::*;
pub mod agents;
pub mod choice;
pub mod list;
mod view;

#[derive(Clone)]
pub enum Command {
    Open,
    Choose(choice::Pick),
    CheckAgents,
    /// The agent's name and what its own program takes to sign in.
    SignInAgent(String, String),
}

impl areas::Act for Command {
    fn rules(&self, _: &rules::Open) -> rules::Rules {
        match self {
            // The list stays open and shows the answer.
            Command::CheckAgents => rules::Rules {
                list: rules::OnList::Stays,
                ..Default::default()
            },
            _ => Default::default(),
        }
    }

    fn icon(&self) -> ui::Icon {
        match self {
            Command::Choose(_) => ui::Icon::Chat,
            Command::CheckAgents => ui::Icon::Reload,
            Command::Open | Command::SignInAgent(..) => ui::Icon::Search,
        }
    }
}

pub struct Here;

impl areas::Area for Here {}

impl Axio {
    pub fn run_models(&mut self, cmd: Command, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            Command::Open => self.choose_model(None, window, cx),
            Command::Choose(pick) => self.choose_for_chat(pick, window, cx),
            Command::CheckAgents => self.check_agents(window, cx),
            Command::SignInAgent(name, typed) => self.sign_in_agent(&name, &typed, window, cx),
        }
    }
}
