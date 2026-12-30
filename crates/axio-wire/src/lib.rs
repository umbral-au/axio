//! Shared stream framing and bounds for provider codecs.
//! Provider formats and network I/O stay outside this crate.

pub mod fields;
pub mod request;
pub mod sse;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Limit,
    Protocol,
}

/// Why the provider could not take the request for now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Busy {
    RateLimit,
    Overloaded,
    /// An error of the provider's own, such as an internal server error.
    Server,
}

/// The most consumed body bytes of one response.
pub const BODY_LIMIT: usize = 4 * 1024 * 1024;
/// The same for a reply that could search the web.
pub const SEARCH_BODY_LIMIT: usize = 8 * 1024 * 1024;

/// Response, item and call identifiers: nonempty, at most 256 visible
/// ASCII bytes.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 256 && id.bytes().all(|byte| byte.is_ascii_graphic())
}

/// The API's rule for tool names.
pub fn valid_name(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}
