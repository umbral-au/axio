//! What every host of a turn shares: which provider answers, opening a session,
//! the context and its compaction, what a call may do and the words for all of
//! it.
//!
//! A host brings the arguments, the settings that apply, the streams and the
//! screen. None of them comes in here, and neither does a loop that runs a turn.

pub mod compaction;
pub mod context;
pub mod environment;
pub mod models;
pub mod provider;
pub mod reasoning;
pub mod redact;
pub mod saved;
pub mod session;
pub mod turn;
pub mod usage;

use axio_runtime::{Cancel, Runtime, process};
use axio_settings::launcher;

#[cfg(test)]
use axio_runtime::Config;

pub const MAX_PROMPT: usize = 65_536;
