//! Encoding and decoding of the Anthropic Messages API stream, without I/O.
//!
//! [`encode`] builds a request from a transcript and tool declarations.
//! [`Decoder`] reads a response stream chunk by chunk into a Core turn,
//! starting an item for each thinking block, text block and tool call,
//! and returns what Core has no place for: usage and the opaque thinking
//! that later requests of the turn send back unchanged. When the model may
//! search the web, that is every block of the reply.

use axio_core::{ItemId, Stop, Stream};
use axio_wire::sse;
use serde_json::Value;

mod events;
mod fields;
mod request;
mod search;

pub use request::{Image, Input, MIN_BUDGET, Options, REQUEST_LIMIT, Reasoning, Tool, encode};

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// The request cannot be encoded as given.
    Input,
    /// The request, the body, a frame or the output passed its limit.
    Limit,
    /// The stream broke the protocol: an event out of order or with the
    /// wrong index, an unsupported block or delta, a malformed frame.
    Protocol,
    /// The model refused to answer.
    Refusal,
    /// The stream reported an error.
    Failed,
    /// The stream reported a rate limit or an overload before any block
    /// began, so nothing reached Core and the request can be sent again.
    Busy(Busy),
    /// The reply stopped before it was complete, for example at the
    /// output limit.
    Incomplete,
    /// The body ended before the terminal event.
    EarlyEof,
    /// The stream reported an overload or a server error, which the
    /// provider documents as transient, once the reply may have begun.
    /// What reached Core is incomplete; once it is discarded, the request
    /// can be sent again.
    Broken(Busy),
    /// The turn stopped.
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

impl From<axio_wire::Error> for Error {
    fn from(error: axio_wire::Error) -> Self {
        match error {
            axio_wire::Error::Limit => Self::Limit,
            axio_wire::Error::Protocol => Self::Protocol,
        }
    }
}

impl From<Error> for Stop {
    fn from(error: Error) -> Self {
        match error {
            Error::Stopped(stop) => stop,
            _ => Stop::Provider,
        }
    }
}

/// Token counts of one reply. Cached and written tokens are subsets of
/// the input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Usage {
    /// Every input token: uncached, written to the cache and read from it.
    pub input: u64,
    pub output: u64,
    pub total: u64,
    /// Input tokens read from the cache, when the reply reported them.
    pub cached: Option<u64>,
    /// Input tokens written to the cache, when the reply reported them.
    pub cache_write: Option<u64>,
    /// Web searches the provider bills, when the reply reported them.
    pub searches: Option<u64>,
}

/// One thinking block of a reply, kept opaque so it can be sent back
/// unchanged to the same model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Thinking {
    /// Thinking whose text Core received, with the signature that lets the
    /// model check it. The text may be empty when the model omits it.
    Signed { text: String, signature: String },
    /// Encrypted thinking. Core receives it as reasoning without text.
    Redacted { data: String },
}

impl Thinking {
    /// Whether `text` is this block's text as Core received it.
    pub fn matches(&self, text: &str) -> bool {
        match self {
            Thinking::Signed { text: own, .. } => own == text,
            Thinking::Redacted { .. } => text.is_empty(),
        }
    }
}

/// What a completed reply reports besides its items.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Reply {
    pub usage: Option<Usage>,
    /// Each thinking block, in the order its Core item started.
    pub thinking: Vec<Thinking>,
    /// Present when the reply could search the web.
    pub searched: Option<Searched>,
}

/// What it takes to go on after a reply that could search the web.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Searched {
    /// Every block as it came. What the search returned is encrypted and
    /// must go back unchanged, in the same place.
    pub blocks: Vec<Value>,
    /// How many Core items the reply started.
    pub items: usize,
    /// How many searches the model asked for.
    pub searches: u32,
    /// Searches without a result yet, which the next reply starts with.
    pub waiting: Vec<Waiting>,
    /// The provider paused the reply. Sending its blocks back as they are
    /// lets the model go on with it.
    pub paused: bool,
}

/// A search that has no result yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waiting {
    id: String,
    query: String,
    /// The search's open item, while the same step goes on.
    core: Option<ItemId>,
}

impl Waiting {
    /// The id of the block that asked for the search.
    pub fn id(&self) -> &str {
        &self.id
    }
}

/// The most consumed body bytes of one response.
const BODY_LIMIT: usize = 4 * 1024 * 1024;
/// The same for a reply that could search the web.
const SEARCH_BODY_LIMIT: usize = 8 * 1024 * 1024;

/// Reads one response stream into a turn. Feed it the body's chunks as
/// they arrive, and stop reading once it returns the reply.
pub struct Decoder {
    frame: sse::Frame,
    state: events::State,
    remaining: usize,
}

impl Default for Decoder {
    fn default() -> Self {
        Self {
            frame: sse::Frame::default(),
            state: events::State::default(),
            remaining: BODY_LIMIT,
        }
    }
}

impl Decoder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Reads a reply that may search the web. `waiting` are the searches
    /// the reply before it left without a result. Consecutive text blocks
    /// become one message, with links to the pages each of them cites.
    pub fn searching(waiting: Vec<Waiting>) -> Self {
        Self {
            frame: sse::Frame::new(sse::SEARCH_FRAME_LIMIT),
            state: events::State::searching(waiting),
            remaining: SEARCH_BODY_LIMIT,
        }
    }

    /// Whether the model asked for a search in this reply or got what one
    /// returned. The provider may bill that even if the reply breaks off.
    pub fn searched(&self) -> bool {
        self.state.searched()
    }

    /// Decodes one chunk, returning the reply at the terminal event. It
    /// checks for a stop during long chunks and before each event. Items
    /// still open after an error are Core's to complete. Discard usage if
    /// Core rejects the turn.
    pub fn push(&mut self, chunk: &[u8], stream: &mut Stream<'_>) -> Result<Option<Reply>, Error> {
        // Even a large comment-only chunk must yield to a pending stop.
        for block in chunk.chunks(8192) {
            stream.check().map_err(Error::Stopped)?;
            for &byte in block {
                if self.remaining == 0 {
                    return Err(Error::Limit);
                }
                self.remaining -= 1;
                if let Some((name, data)) = self.frame.push(byte)? {
                    stream.check().map_err(Error::Stopped)?;
                    if let std::ops::ControlFlow::Break(reply) =
                        self.state.accept(name, data, stream)?
                    {
                        return Ok(Some(reply));
                    }
                }
            }
        }
        Ok(None)
    }
}

/// Replay available chunks synchronously, returning at the terminal event.
/// The iterator must not block. Discard usage if Core rejects the turn.
pub fn decode<'a>(
    chunks: impl IntoIterator<Item = &'a [u8]>,
    stream: &mut Stream<'_>,
) -> Result<Reply, Error> {
    let mut decoder = Decoder::new();
    let mut chunks = chunks.into_iter();
    loop {
        stream.check().map_err(Error::Stopped)?;
        let chunk = chunks.next().ok_or(Error::EarlyEof)?;
        if let Some(reply) = decoder.push(chunk, stream)? {
            return Ok(reply);
        }
    }
}

/// Message and call identifiers: nonempty, at most 256 visible ASCII bytes.
fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 256 && id.bytes().all(|byte| byte.is_ascii_graphic())
}

/// The API's rule for tool names.
fn valid_name(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

#[cfg(test)]
mod tests;
