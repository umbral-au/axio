//! Reading a reply as evidence and accepting one have different limits.

/// Escaping can double a decline note.
pub const NATIVE_LIMIT: usize = 2 * crate::review_text::NOTE_LIMIT + 128;
/// How much a follower reads to find out whether a reply was given.
pub const OBSERVATION_LIMIT: u64 = 4096;
/// The longest answer in the user's own words, in bytes.
pub const WORDS: usize = 4096;
/// Room for four answers with every byte escaped.
pub const AGENT_LIMIT: usize = 4 * 2 * WORDS + 1024;
