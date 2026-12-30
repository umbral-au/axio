//! Which model answers in a chat and how hard it thinks.
use super::*;
pub mod choice;
pub mod list;
mod view;

#[derive(Clone)]
pub enum Command {
    Open,
    Choose(choice::Pick),
}

impl areas::Act for Command {
    fn icon(&self) -> ui::Icon {
        match self {
            Command::Open => ui::Icon::Search,
            Command::Choose(_) => ui::Icon::Chat,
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
        }
    }
}
