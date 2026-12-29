//! A reply whose model may search the web: its blocks as they came, the
//! searches that wait for a result and the pages the text cites.

use axio_core::{Found, Item, ItemId, Source, Stream};
use serde_json::{Map, Value};

use super::{Error, Searched, Waiting, valid_id};

/// The most pages kept from one search, and linked after one claim.
const PAGES: usize = 20;
const LINKS: usize = 3;
/// The longest shown search, in characters.
const QUERY: usize = 400;

#[derive(Default)]
pub(super) struct Search {
    reply: Searched,
    /// The block that is streaming, as it stands.
    block: Value,
    /// A search block's input so far.
    input: String,
    /// The message that consecutive text blocks share.
    message: Option<ItemId>,
    /// The pages the open text block cites.
    cited: Vec<Source>,
    /// Whether a search was asked for or returned something.
    began: bool,
}

impl Search {
    pub(super) fn new(waiting: Vec<Waiting>) -> Search {
        Search {
            reply: Searched {
                waiting,
                ..Searched::default()
            },
            ..Search::default()
        }
    }

    pub(super) fn began(&self) -> bool {
        self.began
    }

    /// Keeps the block a `content_block_start` event holds.
    pub(super) fn block(&mut self, data: &str) -> Result<(), Error> {
        let mut event: Value = serde_json::from_str(data).map_err(|_| Error::Protocol)?;
        self.block = event["content_block"].take();
        self.began |= matches!(
            self.block["type"].as_str(),
            Some("server_tool_use" | "web_search_tool_result")
        );
        self.input.clear();
        self.cited.clear();
        if self.block["type"] == "text" && !self.block["citations"].is_array() {
            self.block["citations"] = Value::Array(Vec::new());
        }
        Ok(())
    }

    /// Adds a `content_block_delta` event to the kept block.
    pub(super) fn delta(&mut self, data: &str) -> Result<(), Error> {
        let mut event: Value = serde_json::from_str(data).map_err(|_| Error::Protocol)?;
        let mut delta = event["delta"].take();
        let field = match delta["type"].as_str() {
            Some("text_delta") => "text",
            Some("thinking_delta") => "thinking",
            Some("signature_delta") => "signature",
            Some("input_json_delta") => {
                self.input
                    .push_str(delta["partial_json"].as_str().unwrap_or_default());
                return Ok(());
            }
            Some("citations_delta") => {
                let citation = delta["citation"].take();
                let text = |key: &str| citation[key].as_str().unwrap_or_default();
                if let Some(page) = Source::new(text("url"), text("title")) {
                    add(&mut self.cited, page, LINKS);
                }
                let Value::Array(citations) = &mut self.block["citations"] else {
                    return Err(Error::Protocol);
                };
                citations.push(citation);
                return Ok(());
            }
            _ => return Err(Error::Protocol),
        };
        let piece = delta[field].as_str().unwrap_or_default();
        match &mut self.block[field] {
            Value::String(text) => text.push_str(piece),
            other => *other = piece.into(),
        }
        Ok(())
    }

    /// Starts an item, which ends the message before it.
    pub(super) fn start(&mut self, item: Item, stream: &mut Stream<'_>) -> Result<ItemId, Error> {
        self.end_message(stream)?;
        self.reply.items += 1;
        stream.start(item).map_err(Error::Stopped)
    }

    /// The message a text block goes on with, or a new one.
    pub(super) fn message(&mut self, stream: &mut Stream<'_>) -> Result<ItemId, Error> {
        if let Some(core) = self.message {
            return Ok(core);
        }
        let core = self.start(Item::message(), stream)?;
        self.message = Some(core);
        Ok(core)
    }

    /// Notes that the search `core` shows waits for its result, and gives
    /// what it looks for.
    pub(super) fn asked(&mut self, core: ItemId, input: &str) -> Result<String, Error> {
        let id = self.block["id"].as_str().unwrap_or_default().to_owned();
        if self.reply.waiting.iter().any(|waiting| waiting.id == id) {
            return Err(Error::Protocol);
        }
        let input: Value = serde_json::from_str(input).unwrap_or_default();
        let query = line(input["query"].as_str().unwrap_or_default());
        self.reply.searches += 1;
        self.reply.waiting.push(Waiting {
            id,
            query: query.clone(),
            core: Some(core),
        });
        Ok(query)
    }

    /// Ends the search whose result the kept block is.
    pub(super) fn found(&mut self, stream: &mut Stream<'_>) -> Result<ItemId, Error> {
        let id = self.block["tool_use_id"].as_str().unwrap_or_default();
        let at = (self.reply.waiting.iter())
            .position(|waiting| valid_id(id) && waiting.id == id)
            .ok_or(Error::Protocol)?;
        let mut pages = Vec::new();
        let outcome = match &self.block["content"] {
            Value::Array(results) => {
                for result in results {
                    let text = |key: &str| result[key].as_str().unwrap_or_default();
                    if result["type"] == "web_search_result"
                        && let Some(page) = Source::new(text("url"), text("title"))
                    {
                        add(&mut pages, page, PAGES);
                    }
                }
                Found::Done
            }
            // An error, whose code Axio does not repeat.
            Value::Object(_) => Found::Failed,
            _ => return Err(Error::Protocol),
        };
        let waiting = self.reply.waiting.remove(at);
        let core = match waiting.core {
            Some(core) => {
                self.end_message(stream)?;
                core
            }
            None => {
                let core = self.start(Item::search(), stream)?;
                if !waiting.query.is_empty() {
                    let shown = stream.delta(core, &waiting.query);
                    shown.map_err(Error::Stopped)?;
                }
                core
            }
        };
        let ended = stream.found(core, outcome, pages);
        ended.map_err(Error::Stopped)?;
        Ok(core)
    }

    /// Links to the pages the text block cites, to put after its text.
    pub(super) fn links(&mut self) -> String {
        if self.cited.is_empty() {
            return String::new();
        }
        let links: Vec<String> = self.cited.iter().map(Source::link).collect();
        format!(" ({})", links.join(", "))
    }

    /// Keeps the finished block. Returns whether its item stays open.
    pub(super) fn finish(&mut self, core: ItemId) -> bool {
        let mut block = self.block.take();
        if block.get("input").is_some() {
            // An unusable input is sent back empty, as the search or call
            // with it failed.
            let input = serde_json::from_str::<Value>(&self.input).ok();
            block["input"] = input
                .filter(Value::is_object)
                .unwrap_or_else(|| Value::Object(Map::new()));
        }
        if block["citations"].as_array().is_some_and(Vec::is_empty)
            && let Value::Object(fields) = &mut block
        {
            fields.remove("citations");
        }
        self.reply.blocks.push(block);
        self.message == Some(core)
            || (self.reply.waiting.iter()).any(|waiting| waiting.core == Some(core))
    }

    /// Settles what is still open when the reply stops for `reason`.
    pub(super) fn end(
        &mut self,
        reason: Option<&str>,
        stream: &mut Stream<'_>,
    ) -> Result<(), Error> {
        self.end_message(stream)?;
        self.reply.paused = reason == Some("pause_turn");
        if self.reply.paused {
            return Ok(());
        }
        let outcome = match reason {
            Some("tool_use") => Found::Later,
            _ => Found::Failed,
        };
        for waiting in &mut self.reply.waiting {
            if let Some(core) = waiting.core.take() {
                let ended = stream.found(core, outcome, Vec::new());
                ended.map_err(Error::Stopped)?;
                stream.complete(core).map_err(Error::Stopped)?;
            }
        }
        if outcome == Found::Failed {
            self.reply.waiting.clear();
        }
        Ok(())
    }

    pub(super) fn done(self) -> Searched {
        self.reply
    }

    fn end_message(&mut self, stream: &mut Stream<'_>) -> Result<(), Error> {
        match self.message.take() {
            Some(core) => stream.complete(core).map_err(Error::Stopped),
            None => Ok(()),
        }
    }
}

/// Adds a page unless it is there already or `limit` pages are.
fn add(pages: &mut Vec<Source>, page: Source, limit: usize) {
    if pages.len() < limit && !pages.iter().any(|known| known.url() == page.url()) {
        pages.push(page);
    }
}

/// `text` on one line and shortened.
fn line(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.join(" ").chars().take(QUERY).collect()
}
