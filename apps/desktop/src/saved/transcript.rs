use super::command::read_output;
use super::decode::{BAD, CHANGED, decode_cursor, decode_page, decode_parts};
use super::pages::{listing, selection};
use super::{Hit, Saved, Scope, Search, base, run, selected, valid};
use crate::drafts::fingerprint;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub(super) const TRANSCRIPT_BYTES: usize = 2 * 1024 * 1024;

pub fn transcript(
    exe: &Path,
    root: &Path,
    id: &str,
    search: Option<&Search>,
    offset: usize,
) -> Result<Transcript, &'static str> {
    transcript_by(&|| base(exe, root), id, search, offset)
}

pub fn transcript_selected(
    exe: &Path,
    root: &Path,
    id: &str,
    search: Option<&Search>,
) -> Result<Transcript, &'static str> {
    let rows = selected(exe, root, &[fingerprint(id.as_bytes())])?;
    export(&|| base(exe, root), id, rows, search)
}

pub(super) fn transcript_by(
    make: &dyn Fn() -> Command,
    id: &str,
    search: Option<&Search>,
    offset: usize,
) -> Result<Transcript, &'static str> {
    if !valid(id) {
        return Err("That is not a saved chat id.");
    }
    // An exact id from this folder's listing; export alone also accepts
    // prefixes and paths. Listing a search of replies again would read every
    // saved chat, so ask for the one row.
    let rows = if search.is_some_and(|s| s.scope == Scope::Messages) {
        selection(make, &[fingerprint(id.as_bytes())], None)?
    } else {
        listing(make, search, offset)?.rows
    };
    export(make, id, rows, search)
}

fn export(
    make: &dyn Fn() -> Command,
    id: &str,
    rows: Vec<Saved>,
    search: Option<&Search>,
) -> Result<Transcript, &'static str> {
    match rows.into_iter().find(|s| s.id == id) {
        None => return Err("That saved chat is not in this project."),
        Some(s) if s.state != "ready" => {
            return Err("That saved chat is unavailable. Refresh the list.");
        }
        Some(_) => {}
    }
    read_page(make(), id, None, search, None)
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Cursor {
    pub page: usize,
    pub pages: usize,
    pub snapshot: String,
}

impl Cursor {
    pub fn link(&self, target: usize) -> String {
        format!("axio:history/{}/{target}/{}", self.page, self.snapshot)
    }
    pub fn target(&self, link: &str) -> Option<usize> {
        [
            self.page.checked_sub(1)?,
            self.page.checked_add(1)?,
            self.pages,
        ]
        .into_iter()
        .find(|&n| n > 0 && n <= self.pages && n != self.page && self.link(n) == link)
    }
}

#[derive(Debug, PartialEq)]
pub struct Transcript {
    pub parts: Vec<Part>,
    pub cursor: Cursor,
    pub recall: Vec<String>,
    // Only a search of replies that found its message has one.
    pub hit: Option<Hit>,
}

pub fn turn_page(
    exe: &Path,
    root: &Path,
    id: &str,
    target: &Cursor,
    search: Option<&Search>,
    cancel: Option<&AtomicBool>,
) -> Result<Transcript, &'static str> {
    read_page(base(exe, root), id, Some(target), search, cancel)
}

pub(super) fn read_page(
    cmd: Command,
    id: &str,
    target: Option<&Cursor>,
    search: Option<&Search>,
    cancel: Option<&AtomicBool>,
) -> Result<Transcript, &'static str> {
    if !valid(id) {
        return Err("That is not a saved chat id.");
    }
    let page = target
        .filter(|_| search.is_none())
        .map_or_else(|| "latest".into(), |c| c.page.to_string());
    let mut args = vec![
        "sessions",
        "export",
        id,
        "--json",
        "--page",
        &page,
        "--with-recall",
    ];
    if let Some(c) = target {
        args.extend(["--snapshot", &c.snapshot]);
    }
    if let Some(search) = search {
        args.extend(search.arguments());
    }
    let query = search.map(|s| s.query.as_str());
    let raw = run(cmd, &args, TRANSCRIPT_BYTES, query, cancel).map_err(|e| {
        e.unwrap_or(
            "Saved chat changed or unavailable. Check for another writer or reopen the chat.",
        )
    })?;
    decode_page(&raw, id, target, search)
}

#[derive(Debug, PartialEq)]
pub enum Part {
    Question(String),
    Reply(String),
    Fragment {
        question: bool,
        text: String,
        continued: bool,
        continues: bool,
    },
    Interrupted,
}

pub fn find_counts(
    exe: &Path,
    root: &Path,
    id: &str,
    cursor: &Cursor,
    query: &str,
    cancel: Arc<AtomicBool>,
) -> Result<Vec<usize>, &'static str> {
    scan(base(exe, root), id, cursor, query, cancel)
}

pub(super) fn scan(
    cmd: Command,
    id: &str,
    cursor: &Cursor,
    query: &str,
    cancel: Arc<AtomicBool>,
) -> Result<Vec<usize>, &'static str> {
    if !valid(id) || query.is_empty() || query.len() > 4096 || query.contains(['\n', '\r']) {
        return Err("Search for one line of up to 4 KiB.");
    }
    let args = [
        "sessions",
        "export",
        id,
        "--json",
        "--page",
        "all",
        "--snapshot",
        &cursor.snapshot,
    ];
    let (key, expected, text, flag) = (
        id.to_owned(),
        cursor.clone(),
        query.to_owned(),
        cancel.clone(),
    );
    read_output(
        cmd,
        &args,
        None,
        Some(&cancel),
        super::command::TIMEOUT,
        move |out| scan_pages(BufReader::new(out), &key, &expected, &text, &flag),
    )
    .map_err(|e| e.unwrap_or(CHANGED))
}

// Keep only match counts. A frame cannot cross the page budget and an
// incomplete or reordered stream must never present a partial result.
pub(super) fn scan_pages(
    mut input: impl BufRead,
    id: &str,
    cursor: &Cursor,
    query: &str,
    cancel: &AtomicBool,
) -> Result<Vec<usize>, &'static str> {
    let mut counts = Vec::new();
    let mut expected = cursor.clone();
    let mut line = String::new();
    for page in 1..=cursor.pages {
        if cancel.load(Ordering::Relaxed) {
            return Err(CHANGED);
        }
        line.clear();
        input
            .by_ref()
            .take(TRANSCRIPT_BYTES as u64 + 1)
            .read_line(&mut line)
            .map_err(|_| BAD)?;
        if line.len() > TRANSCRIPT_BYTES || !line.ends_with('\n') {
            return Err(BAD);
        }
        let data: serde_json::Value = serde_json::from_str(&line).map_err(|_| BAD)?;
        expected.page = page;
        decode_cursor(&data, Some(&expected), false)?;
        let parts = decode_parts(&data, id)?;
        counts.push(parts.iter().map(|part| part.hits(query)).sum());
    }
    if !input.fill_buf().map_err(|_| BAD)?.is_empty() {
        return Err(BAD);
    }
    Ok(counts)
}
