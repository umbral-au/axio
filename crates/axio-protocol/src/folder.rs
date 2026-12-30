//! Names in the data directory and the values that identify a turn.
//! Each reader decides which formats it can use and how to interpret a lock.
use std::time::Duration;

pub const FORMAT: u64 = 1;
pub const AGENT_FORMAT: u64 = 2;
pub const ABOUT_LIMIT: u64 = 1024 * 1024;
pub const START: Duration = Duration::from_secs(60);
