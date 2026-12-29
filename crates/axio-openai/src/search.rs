//! What a reply says about the web searches the provider ran for it.

use axio_core::{Source, words};
use serde_json::Value;

use super::Error;

/// The most pages kept from one search or one message.
const PAGES: usize = 20;

/// The item of an event, as it came.
pub(super) fn item(data: &str) -> Result<Value, Error> {
    let mut event: Value = serde_json::from_str(data).map_err(|_| Error::Protocol)?;
    Ok(event["item"].take())
}

/// The words a search looked for and the pages it found. A page the model
/// opened has no words, unless it looked for some there or its address is no
/// plain one, which then shows as text.
pub(super) fn shown(item: &Value) -> (String, Vec<Source>) {
    let action = &item["action"];
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    if action["type"] != "search" {
        let (url, pattern) = (text(&action["url"]), words(&text(&action["pattern"])));
        return match Source::new(&url, "") {
            Some(page) => (pattern, vec![page]),
            None if pattern.is_empty() => (words(&url), Vec::new()),
            None => (words(&format!("{pattern}, {url}")), Vec::new()),
        };
    }
    let queries: Vec<String> = match &action["queries"] {
        Value::Array(queries) if !queries.is_empty() => queries.iter().map(text).collect(),
        _ => vec![text(&action["query"])],
    };
    let mut pages = Vec::new();
    for source in action["sources"].as_array().into_iter().flatten() {
        add(&mut pages, &text(&source["url"]), "");
    }
    let queries: Vec<&str> = queries
        .iter()
        .map(|query| query.trim())
        .filter(|query| !query.is_empty())
        .collect();
    (words(&queries.join(", ")), pages)
}

/// Links to the pages a finished message cites and its text doesn't link
/// to itself, or nothing.
pub(super) fn sources(message: &Value) -> String {
    let part = &message["content"][0];
    let said = part["text"].as_str().unwrap_or_default();
    let mut pages = Vec::new();
    for note in part["annotations"].as_array().into_iter().flatten() {
        let text = |key: &str| note[key].as_str().unwrap_or_default();
        if note["type"] == "url_citation" && !said.contains(text("url")) {
            add(&mut pages, text("url"), text("title"));
        }
    }
    if pages.is_empty() {
        return String::new();
    }
    let links: Vec<String> = pages.iter().map(Source::link).collect();
    format!("\n\nSources: {}", links.join(", "))
}

/// Whether the provider charges for the search. Opening a page is free.
pub(super) fn billed(item: &Value) -> bool {
    item["action"]["type"] == "search" && item["status"] == "completed"
}

fn add(pages: &mut Vec<Source>, url: &str, title: &str) {
    if let Some(page) = Source::new(url, title)
        && pages.len() < PAGES
        && !pages.iter().any(|known| known.url() == page.url())
    {
        pages.push(page);
    }
}
