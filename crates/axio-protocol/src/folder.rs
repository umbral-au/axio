//! Names in the data directory and the values that identify a turn.
//! Each reader decides which formats it can use and how to interpret a lock.
use std::time::Duration;

/// The layout of the folder of a turn that Axio's own agent runs.
pub const FORMAT: u64 = 1;
/// The layout of the folder of a turn that another agent runs.
pub const AGENT_FORMAT: u64 = 2;
/// Room for the longest prompt with every byte escaped.
pub const ABOUT_LIMIT: u64 = 1024 * 1024;
/// Far longer than an engine takes to start.
pub const START: Duration = Duration::from_secs(60);

pub const DIR_VARIABLE: &str = "AXIO_DIR";
pub const NAME: &str = "axio";
pub const LOCAL_SHARE: &str = ".local/share";
pub const XDG_DATA_HOME: &str = "XDG_DATA_HOME";
pub const LOCAL_APP_DATA: &str = "LOCALAPPDATA";
pub const SESSIONS: &str = "sessions";

pub const RUNS: &str = "runs";
pub const ABOUT: &str = "about";
pub const LOCK: &str = "lock";
/// The file a window keeps locked while it follows the turn.
pub const PRESENCE: &str = "desktop";
pub const KEEP: &str = "keep";
pub const RECORD: &str = "record";
pub const STOP: &str = "stop";
pub const ANSWER_PREFIX: &str = "answer-";
pub const PICTURE_PREFIX: &str = "picture-";
pub const STEER_PREFIX: &str = "steer-";

pub const READ: &str = "read";
pub const REVIEW: &str = "review";
pub const ALONE: &str = "alone";
