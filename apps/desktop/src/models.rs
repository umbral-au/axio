//! Which model answers in a chat and how hard it thinks.
use super::*;
pub mod choice;
mod view;

#[derive(Clone)]
pub enum Command {
    Open,
    Choose(choice::Pick),
}

impl Axio {
    pub fn run_models(&mut self, cmd: Command, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            Command::Open => self.choose_model(None, window, cx),
            Command::Choose(pick) => self.choose_for_chat(pick, window, cx),
        }
    }
}
