use super::{Match, Scope, Search, base, matches, run, valid};
use crate::drafts::fingerprint;
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::AtomicBool;

const LIST_BYTES: usize = 4 * 1024 * 1024;

pub(super) const TITLE_CHARS: usize = 80;
const STATES: [&str; 4] = ["ready", "in_use", "damaged", "newer_format"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saved {
    pub id: String,
    /// The fingerprint of `id`, which is what Axio's own files name it by.
    pub key: String,
    pub title: String,
    pub turns: u64,
    pub state: &'static str,
    /// When it was last written, only to put lists of several folders in order.
    pub modified: String,
    /// The other agent that answers in it. Axio does if there is none.
    pub agent: Option<crate::agents::Other>,
}

impl Saved {
    /// What its file says about it, for a row with nothing more important to say.
    pub fn stands(&self) -> String {
        match self.state {
            "ready" if self.turns == 1 => "1 turn".into(),
            "ready" => format!("{} turns", self.turns),
            "in_use" => "In use".into(),
            "damaged" => "Damaged".into(),
            _ => "Newer format".into(),
        }
    }
}

const PAGE: usize = 50;

#[derive(Clone, Copy, Debug)]
pub enum Direction {
    Newer,
    Older,
}

#[derive(Debug, PartialEq)]
pub struct Page {
    pub rows: Vec<Saved>,
    pub offset: usize,
    // By session ID. Empty unless the search covered replies.
    pub matches: BTreeMap<String, Match>,
    next: Option<String>,
}

impl Page {
    pub fn offset_for(&self, direction: Direction) -> Option<usize> {
        match direction {
            Direction::Newer => self.offset.checked_sub(PAGE),
            Direction::Older => self
                .next
                .as_ref()
                .and_then(|_| self.offset.checked_add(PAGE)),
        }
    }

    pub fn paged(&self) -> bool {
        self.offset > 0 || self.next.is_some()
    }

    // The CLI sorts by last write. A new or resumed session between
    // requests can move the boundary in either direction.
    pub fn adjacent(&self, other: &Self) -> bool {
        let (first, second) = if self.offset < other.offset {
            (self, other)
        } else {
            (other, self)
        };
        first.offset_for(Direction::Older) == Some(second.offset)
            && second
                .rows
                .first()
                .is_some_and(|s| Some(&s.id) == first.next.as_ref())
            && !first
                .rows
                .iter()
                .any(|a| second.rows.iter().any(|b| a.id == b.id))
    }
}

pub fn list(
    exe: &Path,
    root: &Path,
    search: Option<&Search>,
    offset: usize,
) -> Result<Page, &'static str> {
    listing(&|| base(exe, root), search, offset)
}

pub fn selected(exe: &Path, root: &Path, keys: &[String]) -> Result<Vec<Saved>, &'static str> {
    selection(&|| base(exe, root), keys, None)
}

pub(crate) fn selection(
    make: &dyn Fn() -> Command,
    keys: &[String],
    cancel: Option<&AtomicBool>,
) -> Result<Vec<Saved>, &'static str> {
    let mut rows = Vec::new();
    // The engine takes up to 128 keys at a time.
    for keys in keys.chunks(128) {
        let out = run(
            make(),
            &["sessions", "--json", "--select-stdin", "--limit", "128"],
            LIST_BYTES,
            Some(&keys.join("\n")),
            cancel,
        )
        .map_err(|e| e.unwrap_or("Could not read organized chats. Try again."))?;
        rows.extend(selected_rows(&out, keys)?);
    }
    Ok(rows)
}

pub(super) fn selected_rows(out: &str, keys: &[String]) -> Result<Vec<Saved>, &'static str> {
    let rows = parse_rows(out, keys.len())?;
    if rows.iter().any(|row| !keys.contains(&row.key)) {
        return Err("Unexpected session in the saved chat list.");
    }
    Ok(rows)
}

pub(super) fn listing(
    make: &dyn Fn() -> Command,
    search: Option<&Search>,
    offset: usize,
) -> Result<Page, &'static str> {
    listing_until(make, search, offset, None)
}

pub fn listing_until(
    make: &dyn Fn() -> Command,
    search: Option<&Search>,
    offset: usize,
    cancel: Option<&AtomicBool>,
) -> Result<Page, &'static str> {
    let query = search.map(|s| s.query.as_str());
    if query.is_some_and(|text| {
        text.trim().is_empty() || text.len() > 4096 || text.chars().any(char::is_control)
    }) {
        return Err("Search for a single line of up to 4 KiB.");
    }
    let limit = (PAGE + 1).to_string();
    let start = offset.to_string();
    let mut args = vec!["sessions", "--json", "--limit", &limit, "--offset", &start];
    if let Some(search) = search {
        args.extend(search.arguments());
    }
    let out = run(make(), &args, LIST_BYTES, query, cancel).map_err(|e| {
        e.unwrap_or(match search.map(|s| s.scope) {
            Some(Scope::Messages) => "Axio could not search saved questions and replies.",
            Some(Scope::Questions) => "Axio could not search saved prompts.",
            None => "Axio could not list saved chats.",
        })
    })?;
    page(&out, offset, search)
}

pub(crate) fn page(
    out: &str,
    offset: usize,
    search: Option<&Search>,
) -> Result<Page, &'static str> {
    let mut page = parse(out, offset)?;
    if search.is_some_and(|s| s.scope == Scope::Messages) {
        page.matches = matches::read(out, &page.rows)?;
    }
    Ok(page)
}

fn parse_rows(out: &str, limit: usize) -> Result<Vec<Saved>, &'static str> {
    const BAD: &str = "Axio's saved chat list was not understood.";
    let mut saved = Vec::new();
    for line in out.lines().filter(|l| !l.trim().is_empty()) {
        let row: serde_json::Value = serde_json::from_str(line).map_err(|_| BAD)?;
        let id = row["id"].as_str().filter(|id| valid(id)).ok_or(BAD)?;
        let state = row["state"].as_str().ok_or(BAD)?;
        let state = *STATES.iter().find(|s| **s == state).ok_or(BAD)?;
        // An unreadable agent must never let this chat continue as Axio’s.
        let agent = crate::agents::Other::read(&row["agent"]);
        let state = if agent.is_none() && !row["agent"].is_null() {
            "newer_format"
        } else {
            state
        };
        let turns = row["turns"].as_u64().ok_or(BAD)?;
        let first = match &row["first"] {
            serde_json::Value::Null => "",
            value => value.as_str().ok_or(BAD)?,
        };
        if saved.len() >= limit || saved.iter().any(|s: &Saved| s.id == id) {
            return Err(BAD);
        }
        saved.push(Saved {
            id: id.to_owned(),
            key: fingerprint(id.as_bytes()),
            title: title(first),
            turns,
            state,
            modified: row["modified"].as_str().unwrap_or_default().to_owned(),
            agent,
        });
    }
    Ok(saved)
}

pub(super) fn parse(out: &str, offset: usize) -> Result<Page, &'static str> {
    let mut saved = parse_rows(out, PAGE + 1)?;
    let next = (saved.len() > PAGE).then(|| saved.pop().unwrap().id);
    Ok(Page {
        rows: saved,
        offset,
        matches: BTreeMap::new(),
        next,
    })
}

pub(super) fn title(first: &str) -> String {
    let flat = first
        .split(|c: char| c.is_control() || c.is_whitespace())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    match flat.char_indices().nth(TITLE_CHARS) {
        _ if flat.is_empty() => "Untitled chat".into(),
        Some((end, _)) => format!("{}…", flat[..end].trim_end()),
        None => flat,
    }
}

#[test]
fn a_chat_of_an_agent_that_cannot_be_read_is_not_opened_as_axios_own() {
    let row = |agent: &str| {
        let line = format!(r#"{{"id":"a-1","state":"ready","turns":2,"agent":{agent}}}"#);
        parse_rows(&line, 1).unwrap().remove(0)
    };
    let reef = row(r#"{"id":"reef","kind":"acp","name":"Reef"}"#);
    assert_eq!(reef.state, "ready");
    assert_eq!(reef.agent.unwrap().id, "reef");
    let own = row("null");
    assert_eq!((own.state, own.agent), ("ready", None));
    for agent in [r#""reef""#, r#"{"id":"../reef","name":"Reef"}"#, "{}"] {
        assert_eq!(row(agent).state, "newer_format", "{agent}");
    }
}
