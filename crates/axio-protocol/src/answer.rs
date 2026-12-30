//! Whoever reads a reply reads it with the same limit and the same strictness.

/// Escaping can double a decline note.
pub const NATIVE_LIMIT: usize = 2 * crate::review_text::NOTE_LIMIT + 128;
/// The longest answer in the user's own words, in bytes.
pub const WORDS: usize = 4096;
/// Room for four answers with every byte escaped.
pub const AGENT_LIMIT: usize = 4 * 2 * WORDS + 1024;

/// Whether `bytes` are one whole line that says nothing twice. `again` is what
/// they were read as, written out as short as possible.
///
/// Parsing keeps only the last of two equal keys. A repeated key or an escaped
/// spelling makes the line longer than that.
pub fn exact(bytes: &[u8], again: &str) -> bool {
    let (mut quoted, mut escaped) = (false, false);
    let size = bytes
        .iter()
        .filter(|&&byte| {
            let inside = quoted;
            if escaped {
                escaped = false;
            } else if byte == b'"' {
                quoted = !quoted;
            } else {
                escaped = quoted && byte == b'\\';
            }
            inside || !byte.is_ascii_whitespace()
        })
        .count();
    bytes.ends_with(b"\n") && size == again.len()
}
