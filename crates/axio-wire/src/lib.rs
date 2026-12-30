//! Shared stream framing and bounds for provider codecs.
//! Provider formats and network I/O stay outside this crate.

pub mod fields;
pub mod sse;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Limit,
    Protocol,
}
