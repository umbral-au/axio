//! Shared stream framing and bounds for provider codecs.
//! Provider formats and network I/O stay outside this crate.

pub mod fields;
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
