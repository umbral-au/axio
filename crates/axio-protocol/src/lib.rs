//! Values and text rules shared across processes. Each caller owns its
//! decisions, file access and handling of unknown or malformed input.

pub mod answer;
pub mod cause;
pub mod event;
pub mod folder;
pub mod item;
pub mod model;
pub mod picture;
pub mod provider;
pub mod review_text;
pub mod speech;
pub mod status;
pub mod token;
pub mod tool;
pub mod words;

/// The stream's version, in its first event and in the result.
pub const VERSION: u32 = 1;
/// The largest event line, in bytes.
pub const LINE_LIMIT: usize = 4 * 1024 * 1024;

pub mod exit {
    pub const SUCCESS: u8 = 0;
    pub const FAILURE: u8 = 1;
    pub const USAGE: u8 = 2;
    pub const INTERRUPTED: u8 = 130;
}

#[cfg(test)]
mod tests;
