//! The Anthropic Messages provider for [`axio_core::Turn::run_steps`].
//!
//! [`Messages::step`] encodes the turn's transcript and tool declarations,
//! sends them with [`Runtime::fetch`] and decodes the streamed reply into
//! Core items as the body arrives, like the Responses provider, and sends a
//! request again as it does. The key travels only in the `x-api-key`
//! header of this provider's own requests.

use std::ops::Range;

use axio_anthropic::{
    Busy, Decoder, Error as Wire, Image, Input, MIN_BUDGET, Options, Reasoning, Reply, Thinking,
    Tool, Waiting, encode,
};
use axio_core::{Entry, Item, Status, Stop, Stream};
use serde_json::Value;

use super::{
    Class, Failure, Key, Outcome, Policy, Retry, Searches, checked_endpoint, images, latest, open,
    post, retry, settle, settled,
};
use crate::models;
use crate::reasoning::Level;
use crate::{Bytes, Runtime};

pub use axio_anthropic::Usage;

/// The environment variable that holds the API key. Only this provider
/// reads it, and child processes never inherit it.
pub const KEY_VARIABLE: &str = "ANTHROPIC_API_KEY";

/// The official endpoint, used unless another is configured.
pub const ENDPOINT: &str = "https://api.anthropic.com/v1/messages";

/// The API version the codec speaks, sent with every request.
pub const VERSION: &str = "2023-06-01";

/// The default limit on output tokens per reply, thinking included.
pub const MAX_TOKENS: u32 = 32_768;

/// How often one step goes on with a reply the provider paused. It pauses
/// one only after many searches, so more than this is a fault.
const PAUSES: usize = 3;

/// A provider for the steps of one turn at a time. It keeps the opaque
/// thinking of the current turn to send back with later steps, and the
/// usage each reply reported.
#[derive(Debug)]
pub struct Messages {
    endpoint: String,
    /// Whether every connection must reach a loopback address.
    loopback: bool,
    key: Key,
    model: String,
    max_tokens: u32,
    /// The reasoning level of later requests and how the model thinks.
    level: Option<(Level, models::Thinking)>,
    /// Thinking decoded in this turn, in transcript order.
    replay: Vec<Thinking>,
    searches: Searches,
    /// The turn's replies that could search the web, in order.
    kept: Vec<Kept>,
    usage: Vec<Option<Usage>>,
    failure: Option<Failure>,
    retry: Policy,
    /// The attempts the latest step made.
    attempts: u32,
}

/// A reply that could search the web, kept whole for the rest of its
/// turn: what a search returned is encrypted and goes back unchanged.
#[derive(Debug, Default)]
struct Kept {
    blocks: Vec<Value>,
    /// How many items of the turn the blocks stand for.
    items: usize,
    /// Searches whose result the next reply brings.
    waiting: Vec<Waiting>,
}

impl Kept {
    /// Leaves out the searches that wait for a result, and the thinking
    /// after them, whose signature covers them.
    fn abandon(&mut self) {
        let waiting = std::mem::take(&mut self.waiting);
        let mut lost = false;
        self.blocks.retain(|block| {
            let waits = waiting.iter().any(|waiting| block["id"] == waiting.id());
            lost |= waits;
            !waits && !(lost && thinks(block))
        });
    }
}

fn thinks(block: &Value) -> bool {
    matches!(
        block["type"].as_str(),
        Some("thinking" | "redacted_thinking")
    )
}

impl Messages {
    /// A provider for `model` at the official endpoint. The caller approves
    /// the model.
    pub fn new(model: impl Into<String>, key: Key) -> Messages {
        Messages {
            endpoint: ENDPOINT.into(),
            loopback: false,
            key,
            model: model.into(),
            max_tokens: MAX_TOKENS,
            level: None,
            replay: Vec::new(),
            searches: Searches::NONE,
            kept: Vec::new(),
            usage: Vec::new(),
            failure: None,
            retry: Policy::DEFAULT,
            attempts: 0,
        }
    }

    /// Sends requests to a compatible server instead.
    pub fn endpoint(mut self, url: &str) -> Result<Messages, Failure> {
        (self.endpoint, self.loopback) = checked_endpoint(url)?;
        Ok(self)
    }

    pub fn max_tokens(mut self, tokens: u32) -> Messages {
        self.max_tokens = tokens;
        self
    }

    /// How a failed request is sent again; [`Policy::DEFAULT`] unless set.
    pub fn retries(mut self, policy: Policy) -> Messages {
        self.retry = policy;
        self
    }

    /// The attempts the latest step made: 1 unless it was sent again.
    pub fn attempts(&self) -> u32 {
        self.attempts
    }

    /// The reasoning level of later requests and how the model thinks, or
    /// `None` for the model's own. Only a level the model accepts: off
    /// turns thinking off, and any other level is an effort for adaptive
    /// thinking or a [token budget](budget).
    pub fn set_level(&mut self, level: Option<(Level, models::Thinking)>) {
        self.level = level;
    }

    /// Whether the model may search the web with the provider's own
    /// search, at most [`SEARCHES`](super::SEARCHES) times for one message
    /// from the user. Off unless set.
    pub fn set_web_search(&mut self, on: bool) {
        self.searches.on = on;
    }

    /// Whether the latest request offered that search.
    pub fn offers_web_search(&self) -> bool {
        self.searches.offered().is_some()
    }

    pub fn set_max_tokens(&mut self, tokens: u32) {
        self.max_tokens = tokens;
    }

    /// The most output tokens later requests ask for, thinking included.
    pub fn output_limit(&self) -> u32 {
        self.max_tokens
    }

    /// Usage reported by each reply of the latest turn, in order. `None`
    /// for a reply that reported none.
    pub fn usage(&self) -> &[Option<Usage>] {
        &self.usage
    }

    /// Why the latest step failed, if it failed.
    pub fn failure(&self) -> Option<Failure> {
        self.failure
    }

    /// Sends the next requests as a compaction's summary request with
    /// `true`, which never searches, and as the turn's again with `false`.
    /// The turn's thinking and what its searches returned are forgotten: a
    /// compaction replaces part of the conversation before them, and a
    /// signature covers everything earlier.
    pub fn summarising(&mut self, on: bool) {
        self.replay.clear();
        self.kept.clear();
        self.searches.summarising(on);
    }

    /// Runs one step of [`axio_core::Turn::run_steps`]: sends the request
    /// and streams the reply into Core. Step 1 starts a new turn. A failure
    /// ends the turn with [`Stop::Provider`] and is kept for
    /// [`Messages::failure`].
    pub fn step(
        &mut self,
        runtime: &Runtime,
        request: &axio_core::Request<'_>,
        stream: &mut Stream<'_>,
    ) -> Result<(), Stop> {
        self.step_with(runtime, request, stream, &mut |_| {})
    }

    /// [`Messages::step`], telling `notice` before each wait to send the
    /// request again.
    pub fn step_with(
        &mut self,
        runtime: &Runtime,
        request: &axio_core::Request<'_>,
        stream: &mut Stream<'_>,
        notice: &mut dyn FnMut(&Retry),
    ) -> Result<(), Stop> {
        if request.step == 1 {
            self.replay.clear();
            self.kept.clear();
            self.usage.clear();
            self.searches.turn();
        }
        if matches!(request.items.last(), Some(Item::Steer { .. })) {
            // The provider counts searches from the user's latest message,
            // and takes no other text before a result it still owes.
            self.searches.used = 0;
            if let Some(kept) = self.kept.last_mut() {
                kept.abandon();
            }
        }
        let outcome = self.body(request, &[]).map_err(Outcome::Failed);
        let (policy, mut made) = (self.retry, 0);
        let outcome = outcome.and_then(|body| {
            retry::retried(&policy, &mut made, stream, notice, |stream| {
                if self.searches.offered().is_some() {
                    return self.search(runtime, request, &body, stream);
                }
                let reply = self.exchange(runtime, &body, Decoder::new(), stream)?;
                self.usage.push(reply.usage);
                self.replay.extend(reply.thinking);
                Ok(())
            })
        });
        self.attempts = made;
        settle(outcome, &mut self.failure)
    }

    /// Sends a request whose reply may search the web, and goes on with
    /// the reply each time the provider pauses it.
    fn search(
        &mut self,
        runtime: &Runtime,
        request: &axio_core::Request<'_>,
        body: &Bytes,
        stream: &mut Stream<'_>,
    ) -> Result<(), Outcome> {
        let mut kept = Kept {
            waiting: (self.kept.last()).map_or_else(Vec::new, |kept| kept.waiting.clone()),
            ..Kept::default()
        };
        let mut body = body.clone();
        let mut usage = None;
        for pauses in 0..=PAUSES {
            let decoder = Decoder::searching(std::mem::take(&mut kept.waiting));
            let reply = self.exchange(runtime, &body, decoder, stream);
            let reply = reply.map_err(|outcome| match pauses {
                0 => outcome,
                _ => outcome.searched(),
            })?;
            usage = match (usage, reply.usage) {
                (Some(before), Some(after)) => Some(sum(before, after)),
                (before, after) => after.or(before),
            };
            let searched = reply.searched.unwrap_or_default();
            self.searches.used = self.searches.used.saturating_add(searched.searches);
            kept.items += searched.items;
            kept.blocks.extend(searched.blocks);
            kept.waiting = searched.waiting;
            if !searched.paused {
                self.usage.push(usage);
                if kept.items > 0 {
                    self.kept.push(kept);
                }
                return Ok(());
            }
            let next = self.body(request, &kept.blocks);
            body = next.map_err(Outcome::Searched)?;
        }
        Err(settled(stream, Failure::Incomplete).searched())
    }

    /// Sends one request and decodes its reply.
    fn exchange(
        &self,
        runtime: &Runtime,
        body: &Bytes,
        mut decoder: Decoder,
        stream: &mut Stream<'_>,
    ) -> Result<Reply, Outcome> {
        let http = post(&self.endpoint, self.loopback)?
            .header("anthropic-version", VERSION)
            .map_err(|_| Outcome::Failed(Failure::Endpoint))?
            .header("x-api-key", &self.key.0)
            .map_err(|_| Outcome::Failed(Failure::Key))?
            .body(body.clone());

        let (bridge, mut response) = open(runtime, http, stream, false)?;
        let outcome = loop {
            let chunk = match bridge.chunk(&mut response, stream) {
                Ok(chunk) => chunk,
                Err(outcome) => break outcome,
            };
            match decoder.push(&chunk, stream) {
                Ok(None) => {}
                // Returning drops the response, which closes the connection
                // without reading to its end.
                Ok(Some(reply)) => return Ok(reply),
                Err(error) => break decoded(stream, error),
            }
        };
        Err(match decoder.searched() {
            true => outcome.searched(),
            false => outcome,
        })
    }

    /// Encodes the request: the instructions as the system prompt, then the
    /// conversation before the turn, the prompt and the turn's items.
    /// Prompts and summaries go as user text, a prompt after its pictures;
    /// one that follows tool results joins their user message, after them.
    /// The turn's latest reasoning items are the thinking blocks this
    /// provider decoded in it, in order, and each is sent back only while its
    /// text is unchanged. Thinking from before a compaction or of earlier
    /// turns is left out, as its signature no longer holds or is not kept. Blank
    /// messages are left out, since the API refuses blank text.
    ///
    /// A reply of the turn that could search the web goes back as the blocks
    /// it came as. Replies from before a compaction or of earlier turns go
    /// as their text, which holds the links, and without their searches.
    /// `paused` are the blocks of a reply to go on with.
    fn body(&self, request: &axio_core::Request<'_>, paused: &[Value]) -> Result<Bytes, Failure> {
        let tools: Vec<Tool<'_>> = request
            .tools
            .iter()
            .map(|tool| Tool {
                name: tool.name(),
                description: tool.description(),
                input_schema: tool.parameters(),
            })
            .collect();
        let mut input = Vec::with_capacity(request.history.len() + request.items.len() + 1);
        let images = images(request.history, |media_type, data| Image {
            media_type,
            data,
        });
        let mut images = images.iter();
        let mut shown: &[Image] = &[];
        for entry in request.history {
            match entry {
                Entry::Pictures(_) => shown = images.next().map_or(&[], Vec::as_slice),
                Entry::Prompt(text) | Entry::Summary(text) => input.push(user(&mut shown, text)),
                Entry::Item(item) => push(&mut input, item, None),
                _ => {}
            }
        }
        input.push(user(&mut shown, request.prompt));
        let mut replay = latest(&self.replay, request.items, |item| {
            matches!(item, Item::Reasoning { .. })
        });
        let mut next = 0;
        for (range, kept) in self.replies(request.items) {
            for item in &request.items[next..range.start] {
                push(&mut input, item, Some(&mut replay));
            }
            input.extend(blocks(&kept.blocks));
            next = range.end;
        }
        for item in &request.items[next..] {
            push(&mut input, item, Some(&mut replay));
        }
        input.extend(blocks(paused));
        let options = Options {
            model: &self.model,
            system: Some(request.instructions).filter(|text| !text.trim().is_empty()),
            max_tokens: self.max_tokens,
            reasoning: self.level.map(|(level, thinking)| match (level, thinking) {
                (Level::Off, _) => Reasoning::Off,
                (level, models::Thinking::Adaptive) => Reasoning::Adaptive {
                    effort: level.name(),
                },
                (level, models::Thinking::Budget) => Reasoning::Budget {
                    tokens: budget(level).min(self.max_tokens.saturating_sub(1)),
                },
            }),
            searches: self.searches.offered(),
        };
        let body = encode(&options, &tools, &input).map_err(|_| Failure::Request)?;
        Ok(Bytes::from(body))
    }

    /// Where the kept replies stand among the turn's `items`. The latest
    /// reply is the latest run of the model's items, and so on backwards.
    /// None at all if one doesn't fit, as a signature covers every reply
    /// before it.
    fn replies(&self, items: &[Item]) -> Vec<(Range<usize>, &Kept)> {
        let mut runs: Vec<Range<usize>> = Vec::new();
        for (index, item) in items.iter().enumerate() {
            match (item, runs.last_mut()) {
                (Item::Steer { .. } | Item::ToolResult { .. }, _) => {}
                (_, Some(run)) if run.end == index => run.end += 1,
                _ => runs.push(index..index + 1),
            }
        }
        let Some(first) = runs.len().checked_sub(self.kept.len()) else {
            return Vec::new();
        };
        let replies: Vec<_> = runs.into_iter().skip(first).zip(&self.kept).collect();
        match replies.iter().all(|(run, kept)| run.len() == kept.items) {
            true => replies,
            false => Vec::new(),
        }
    }
}

/// Blocks to send back as they came, without the blank text the API
/// refuses.
fn blocks(blocks: &[Value]) -> impl Iterator<Item = Input<'_>> {
    let blank = |block: &Value| {
        let text = block["text"].as_str();
        block["type"] == "text" && text.is_none_or(|text| text.trim().is_empty())
    };
    (blocks.iter().filter(move |block| !blank(block))).map(Input::Block)
}

/// The usage of a reply that went on after a pause.
fn sum(before: Usage, after: Usage) -> Usage {
    let add = |before: Option<u64>, after: Option<u64>| match (before, after) {
        (Some(before), Some(after)) => Some(before.saturating_add(after)),
        (before, after) => after.or(before),
    };
    Usage {
        input: before.input.saturating_add(after.input),
        output: before.output.saturating_add(after.output),
        total: before.total.saturating_add(after.total),
        cached: add(before.cached, after.cached),
        cache_write: add(before.cache_write, after.cache_write),
        searches: add(before.searches, after.searches),
    }
}

/// The thinking budget for a level, below the output limit in use.
pub fn budget(level: Level) -> u32 {
    match level {
        Level::Off | Level::Minimal => MIN_BUDGET,
        Level::Low => 2_048,
        Level::Medium => 8_192,
        Level::High => 16_384,
        Level::Xhigh => 24_576,
        Level::Max => 32_000,
    }
}

/// A prompt with the pictures that came with it, if any still go along.
fn user<'a>(images: &mut &'a [Image], text: &'a str) -> Input<'a> {
    match std::mem::take(images) {
        [] => Input::User(text),
        images => Input::Shown { images, text },
    }
}

/// Adds one finished item to the input. Thinking is sent back only from
/// `replay`, the thinking decoded in this turn, in order.
fn push<'a>(
    input: &mut Vec<Input<'a>>,
    item: &'a Item,
    replay: Option<&mut dyn Iterator<Item = Option<&'a Thinking>>>,
) {
    match item {
        Item::Steer { text } => input.push(Input::User(text)),
        Item::Message { text } if !text.trim().is_empty() => input.push(Input::Assistant(text)),
        Item::Reasoning { text } => {
            if let Some(Some(thinking)) = replay.and_then(Iterator::next)
                && thinking.matches(text)
            {
                input.push(Input::Thinking(thinking));
            }
        }
        Item::ToolCall {
            call_id,
            name,
            arguments,
        } => input.push(Input::Call {
            call_id,
            name,
            arguments,
        }),
        Item::ToolResult {
            call_id,
            status,
            output,
        } => input.push(Input::Output {
            call_id,
            output,
            error: *status != Status::Done,
        }),
        _ => {}
    }
}

fn decoded(stream: &Stream<'_>, error: Wire) -> Outcome {
    let failure = match error {
        Wire::Stopped(stop) => return Outcome::Stopped(stop),
        Wire::Refusal => Failure::Refusal,
        Wire::Incomplete => Failure::Incomplete,
        Wire::Failed => Failure::Failed,
        Wire::Busy(Busy::RateLimit) => Failure::Busy {
            class: Class::RateLimit,
        },
        Wire::Busy(Busy::Overloaded) => Failure::Busy {
            class: Class::Overloaded,
        },
        Wire::Busy(Busy::Server) => Failure::Busy {
            class: Class::Server,
        },
        Wire::Broken(Busy::Overloaded) => Failure::Broken {
            class: Class::Overloaded,
        },
        Wire::Broken(Busy::RateLimit) => Failure::Broken {
            class: Class::RateLimit,
        },
        Wire::Broken(Busy::Server) => Failure::Broken {
            class: Class::Server,
        },
        Wire::Limit => Failure::Limit,
        Wire::EarlyEof => Failure::Truncated,
        Wire::Input | Wire::Protocol => Failure::Protocol,
    };
    settled(stream, failure)
}
