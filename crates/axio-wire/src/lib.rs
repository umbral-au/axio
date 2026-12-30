//! Shared stream framing and bounds for provider codecs.
//! Provider formats and network I/O stay outside this crate.

use std::ops::ControlFlow;

use axio_core::{Stop, Stream};

pub mod fields;
pub mod request;
pub mod sse;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Limit,
    Protocol,
    Stopped(Stop),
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

/// Frames one chunk of a body and hands each event to `accept`, within the
/// body limit, until `accept` returns the reply. It checks for a stop
/// during long chunks and before each event.
pub fn feed<R, E: From<Error>>(
    frame: &mut sse::Frame,
    remaining: &mut usize,
    chunk: &[u8],
    stream: &mut Stream<'_>,
    mut accept: impl FnMut(&str, &str, &mut Stream<'_>) -> Result<ControlFlow<R>, E>,
) -> Result<Option<R>, E> {
    // Even a large comment-only chunk must yield to a pending stop.
    for block in chunk.chunks(8192) {
        stream.check().map_err(Error::Stopped)?;
        for &byte in block {
            if *remaining == 0 {
                return Err(Error::Limit.into());
            }
            *remaining -= 1;
            if let Some((name, data)) = frame.push(byte)? {
                stream.check().map_err(Error::Stopped)?;
                if let ControlFlow::Break(reply) = accept(name, data, stream)? {
                    return Ok(Some(reply));
                }
            }
        }
    }
    Ok(None)
}
