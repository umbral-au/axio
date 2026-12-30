//! Which model answers in a chat and how hard it thinks.
use super::*;
pub mod choice;
mod view;

#[derive(Clone)]
pub enum Command {
    Open,
    Choose(choice::Pick),
}
