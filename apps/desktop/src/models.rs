//! Which model answers in a chat and how hard it thinks.
use super::*;

#[derive(Clone)]
pub enum Command {
    Open,
    Choose(choice::Pick),
}
