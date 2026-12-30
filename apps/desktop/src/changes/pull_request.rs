//! The pull request of the branch a person works on, as the window has it: the
//! form, the question before anything leaves this computer and when GitHub is
//! read again. Looking, pushing and opening are in axio-git.
mod control;
pub mod pace;
mod programs;
mod question;
#[cfg(all(test, unix))]
#[path = "../../../../crates/axio-git/src/changes/pull_request/sea.rs"]
mod sea;

#[cfg(all(test, unix))]
pub use axio_git::changes::pull_request::Decision;
use axio_git::changes::pull_request::{
    Done, Glance, LISTED, Looked, Place, Plan, QUOTED, Seen, Stop, Tools, Trouble, Words,
    carry_out, check_words, clean, glance, look, plural, read, short,
};
pub use axio_git::changes::pull_request::{Pull, State};
pub use control::{Action, Note, OPEN, Pulls, branch};
pub use question::{says, verb};

#[cfg(test)]
pub fn sample() -> Pull {
    Pull {
        number: 12,
        title: "feat: follow the tide".into(),
        address: None,
        state: State::Open,
        base: "main".into(),
        head: "a".repeat(40),
        merges: None,
        review: None,
        checks: Default::default(),
    }
}
