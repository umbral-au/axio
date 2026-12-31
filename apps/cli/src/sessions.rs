//! `axio sessions`: lists and searches this folder's sessions,
//! `axio sessions export` writes one as Markdown or JSON, and
//! `axio sessions delete` removes one. The first two only read session
//! logs. None opens a connection.

mod delete;
mod messages;
mod pages;

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::io::{self, IsTerminal, Read, Write};
use std::time::{SystemTime, UNIX_EPOCH};

use axio_core::{Item, Picture, Source, Status};
use axio_runtime::session::{Body, Delivery, Log, Record, Store, Summary, deliveries};
use serde_json::json;

use crate::redact::Redactor;
use crate::session::text::{one_line, tag, turns};
use crate::session::{self, Choice, Found};
use crate::{flags::unknown, report};

fn output_redactor() -> Result<Redactor, String> {
    let places = axio_runtime::places::Places::from_env().map_err(|error| error.to_string())?;
    let loaded = crate::models::load(&places)?;
    let settings = loaded.settings();
    let mut values: Vec<_> = settings
        .key_variables()
        .into_iter()
        .filter_map(|name| std::env::var(name).ok())
        .collect();
    for provider in axio_providers::credentials::PROVIDERS {
        if let Some(value) = crate::saved::get(provider)? {
            values.push(value);
        }
    }
    Ok(Redactor::from_environment(values))
}

/// The most sessions a listing shows unless `--limit` says otherwise.
const LIMIT: usize = 50;
/// The most characters of a call's main argument an export shows.
const ARGUMENT_CHARS: usize = 100;

const UNSUPPORTED: &str =
    "Unsupported arguments for axio sessions. Run axio sessions --help for its options.";
const EXPORT_UNSUPPORTED: &str = "Unsupported arguments for axio sessions export. Run axio \
                                  sessions export --help for its options.";

pub(crate) fn main(mut args: impl Iterator<Item = OsString>) -> u8 {
    let mut args = std::iter::from_fn(|| args.next().map(OsString::into_string));
    let mut first = args.next();
    let command = match &first {
        Some(Ok(arg)) if arg == "export" => Kind::Export,
        Some(Ok(arg)) if arg == "delete" => Kind::Delete,
        _ => Kind::List,
    };
    if command != Kind::List {
        first = args.next();
    }
    let name = match command {
        Kind::List => "sessions",
        Kind::Export => "sessions export",
        Kind::Delete => "sessions delete",
    };
    let parsed = Flags::parse(first.into_iter().chain(args), name);
    let flags = match parsed {
        Ok(flags) => flags,
        Err(message) if message == UNSUPPORTED => {
            return report(
                2,
                &crate::launcher::hint(match command {
                    Kind::List => UNSUPPORTED,
                    Kind::Export => EXPORT_UNSUPPORTED,
                    Kind::Delete => delete::UNSUPPORTED,
                }),
            );
        }
        Err(message) => return report(2, &message),
    };
    let store = match crate::chats() {
        Ok(store) => store,
        Err(error) if error.kind() == io::ErrorKind::InvalidInput => {
            return report(2, &format!("{error}."));
        }
        Err(error) => {
            return report(1, &format!("Could not use a folder for sessions: {error}."));
        }
    };
    let workspace = match std::env::current_dir().and_then(std::fs::canonicalize) {
        Ok(workspace) => workspace.to_string_lossy().into_owned(),
        Err(error) => {
            return report(
                1,
                &format!("Could not read the working directory: {error}."),
            );
        }
    };
    // What is left of a deletion that was cut off. The next command tries
    // again if this fails.
    let _ = store.finish_deletions();
    match command {
        Kind::List => list(&store, &workspace, flags),
        Kind::Export => export(&store, &workspace, flags),
        Kind::Delete => delete::main(&store, &workspace, flags),
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Kind {
    List,
    Export,
    Delete,
}

/// What a search looks in.
#[derive(Clone, Copy, Default, Eq, PartialEq)]
enum Scope {
    /// Prompts alone: a listing's on every branch, a page's on the active
    /// one.
    #[default]
    Prompts,
    /// The questions and replies of the active branch.
    Messages,
}

/// The options given. Which apply depends on the command.
#[derive(Default)]
struct Flags {
    search: Option<String>,
    search_in: Option<Scope>,
    search_stdin: bool,
    select_stdin: bool,
    page: Option<String>,
    snapshot: Option<String>,
    with_recall: bool,
    limit: Option<usize>,
    offset: Option<usize>,
    json: bool,
    id: Option<String>,
    latest: bool,
    full: bool,
    output: Option<String>,
}

impl Flags {
    fn parse(
        mut args: impl Iterator<Item = Result<String, OsString>>,
        command: &str,
    ) -> Result<Flags, String> {
        let mut flags = Flags::default();
        while let Some(arg) = args.next() {
            let arg = arg.map_err(|_| "Expected UTF-8 arguments.")?;
            let (name, inline) = match arg.split_once('=') {
                Some((name, value)) if name.starts_with("--") => (name, Some(value.to_owned())),
                _ => (arg.as_str(), None),
            };
            let mut value = |what: &str| match inline.clone() {
                Some(value) => Ok(value),
                None => match args.next() {
                    Some(Ok(value)) => Ok(value),
                    Some(Err(_)) => Err("Expected UTF-8 arguments.".to_string()),
                    None => Err(format!("{name} needs {what}.")),
                },
            };
            let once = |taken: bool| {
                if taken {
                    Err(format!("Give {name} once."))
                } else {
                    Ok(())
                }
            };
            match name {
                "--search" => {
                    once(flags.search.is_some() || flags.search_stdin)?;
                    let phrase = value("a phrase")?;
                    if phrase.trim().is_empty() {
                        return Err("--search needs a phrase.".into());
                    }
                    flags.search = Some(phrase);
                }
                "--search-in" => {
                    once(flags.search_in.is_some())?;
                    flags.search_in = Some(match value("prompts or messages")?.as_str() {
                        "prompts" => Scope::Prompts,
                        "messages" => Scope::Messages,
                        _ => return Err("--search-in needs prompts or messages.".into()),
                    });
                }
                "--search-stdin" if inline.is_none() => {
                    once(flags.search.is_some() || flags.search_stdin)?;
                    flags.search_stdin = true;
                }
                "--select-stdin" if inline.is_none() => {
                    once(flags.select_stdin)?;
                    flags.select_stdin = true;
                }
                "--page" => {
                    once(flags.page.is_some())?;
                    flags.page = Some(value("a page number, latest or all")?);
                }
                "--with-recall" if inline.is_none() => {
                    once(flags.with_recall)?;
                    flags.with_recall = true;
                }
                "--snapshot" => {
                    once(flags.snapshot.is_some())?;
                    flags.snapshot = Some(value("a snapshot token")?);
                }
                "--offset" => {
                    once(flags.offset.is_some())?;
                    flags.offset = Some(
                        value("a number")?
                            .parse()
                            .map_err(|_| "--offset needs a non-negative whole number.")?,
                    );
                }
                "--limit" => {
                    once(flags.limit.is_some())?;
                    let limit = value("a number")?;
                    flags.limit = Some(
                        limit
                            .parse()
                            .ok()
                            .filter(|&limit| limit > 0)
                            .ok_or("--limit needs a whole number of sessions, at least 1.")?,
                    );
                }
                "--output" | "-o" => {
                    once(flags.output.is_some())?;
                    flags.output = Some(value("a file")?);
                }
                "--json" | "--latest" | "--full" if inline.is_some() => {
                    return Err(unknown(command, &arg).unwrap_or(UNSUPPORTED.into()));
                }
                "--json" => {
                    once(flags.json)?;
                    flags.json = true;
                }
                "--latest" => {
                    once(flags.latest)?;
                    flags.latest = true;
                }
                "--full" => {
                    once(flags.full)?;
                    flags.full = true;
                }
                _ if !arg.starts_with('-') && flags.id.is_none() => flags.id = Some(arg),
                _ => return Err(unknown(command, &arg).unwrap_or(UNSUPPORTED.into())),
            }
        }
        if flags.select_stdin && (flags.search.is_some() || flags.search_stdin) {
            return Err(UNSUPPORTED.into());
        }
        Ok(flags)
    }
}

fn selection() -> Option<HashSet<String>> {
    const MAX: usize = 128;
    let mut input = String::new();
    if io::stdin().is_terminal() {
        return None;
    }
    io::stdin()
        .take((MAX * 66 + 1) as u64)
        .read_to_string(&mut input)
        .ok()?;
    let mut keys = HashSet::new();
    for line in input.lines() {
        if keys.len() >= MAX
            || line.len() != 64
            || !line
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
            || !keys.insert(line.to_owned())
        {
            return None;
        }
    }
    (!keys.is_empty()).then_some(keys)
}

fn read_phrase() -> Result<String, &'static str> {
    let mut phrase = String::new();
    if io::stdin().is_terminal() || io::stdin().take(4099).read_to_string(&mut phrase).is_err() {
        return Err("--search-stdin needs a piped UTF-8 phrase.");
    }
    if phrase.ends_with('\n') {
        phrase.pop();
        if phrase.ends_with('\r') {
            phrase.pop();
        }
    }
    if !one_line_phrase(&phrase) {
        return Err("--search-stdin needs one line of up to 4096 bytes.");
    }
    Ok(phrase)
}

fn one_line_phrase(phrase: &str) -> bool {
    phrase.len() <= 4096 && !phrase.trim().is_empty() && !phrase.chars().any(char::is_control)
}

const UNSEARCHABLE: &str =
    "--search-in messages needs a visible phrase on one line of up to 4096 bytes.";

fn list(store: &Store, workspace: &str, mut flags: Flags) -> u8 {
    if flags.id.is_some()
        || flags.latest
        || flags.full
        || flags.output.is_some()
        || flags.page.is_some()
        || flags.with_recall
        || flags.snapshot.is_some()
    {
        return report(2, &crate::launcher::hint(UNSUPPORTED));
    }
    if flags.search_in.is_some() && flags.search.is_none() && !flags.search_stdin {
        return report(2, "--search-in needs --search or --search-stdin.");
    }
    if flags.search_stdin {
        flags.search = match read_phrase() {
            Ok(phrase) => Some(phrase),
            Err(message) => return report(2, message),
        };
    }
    let scope = flags.search_in.unwrap_or_default();
    if scope == Scope::Messages
        && let Some(phrase) = &flags.search
        && !messages::searchable(phrase)
    {
        return report(2, UNSEARCHABLE);
    }
    let limit = flags.limit.unwrap_or(LIMIT);
    let offset = flags.offset.unwrap_or(0);
    let keys = if flags.select_stdin {
        let Some(keys) = selection() else {
            return report(
                2,
                "--select-stdin needs 1 to 128 unique lowercase SHA-256 session ID hashes, one per line.",
            );
        };
        Some(keys)
    } else {
        None
    };
    let redactor = match output_redactor() {
        Ok(redactor) => redactor,
        Err(message) => return report(1, &message),
    };
    // A redacted ID cannot identify a row safely. Filter before paging
    // so a hidden row never displaces a visible one or breaks an offset.
    let (skip, take) = if flags.search.is_some() {
        (0, usize::MAX)
    } else {
        (offset, limit)
    };
    let mut listing = match store.session_page_matching(workspace, skip, take, |id| {
        keys.as_ref().is_none_or(|keys| {
            keys.contains(&axio_runtime::files::digest(id.as_bytes()).to_string())
        }) && redactor.redact(id) == id
    }) {
        Ok(listing) => listing,
        Err(error) => return report(1, &format!("Could not list the sessions: {error}.")),
    };
    let mut matches = HashMap::new();
    if let Some(phrase) = &flags.search {
        match scope {
            Scope::Prompts => {
                let phrase = phrase.to_lowercase();
                listing
                    .sessions
                    .retain(|summary| prompts_contain(store, &summary.id, &phrase));
            }
            // A log that cannot be read has no match, as for prompts.
            Scope::Messages => listing.sessions.retain(|summary| {
                let found = store
                    .read(&summary.id)
                    .ok()
                    .and_then(|log| messages::find(&log, phrase, &redactor));
                found.is_some_and(|found| {
                    matches.insert(summary.id.clone(), found.json(phrase, &redactor));
                    true
                })
            }),
        }
        listing.sessions.drain(..offset.min(listing.sessions.len()));
        listing.more = listing.sessions.len().saturating_sub(limit);
        listing.sessions.truncate(limit);
    }
    for row in &mut listing.sessions {
        if let Some(first) = &mut row.first {
            *first = redactor.redact(first);
        }
    }
    let rows = &listing.sessions;
    let mut out = String::new();
    if flags.json {
        for row in rows {
            let state = if row.newer() {
                "newer_format"
            } else if row.locked {
                "in_use"
            } else if row.damaged {
                "damaged"
            } else {
                "ready"
            };
            let mut object = json!({
                "first": row.first,
                "id": row.id,
                "modified": timestamp(row.modified, 'T', "Z", true),
                "partial": row.cut,
                "state": state,
                "turns": row.turns,
            });
            if let Some(agent) = &row.agent {
                object["agent"] =
                    json!({"id": agent.id, "kind": agent.kind, "name": one_line(&agent.name)});
            }
            if let Some(found) = matches.remove(&row.id) {
                object["match"] = found;
            }
            out.push_str(&object.to_string());
            out.push('\n');
        }
    } else {
        out = table(rows);
    }
    if write_stdout(&out) != 0 {
        return 1;
    }
    if rows.is_empty() && !flags.json {
        let none = match flags.search {
            _ if offset > 0 => "No more sessions on this page.",
            Some(_) => "No session in this folder matches.",
            None => "No sessions in this folder.",
        };
        crate::stdio::diagnostic(none);
    } else if listing.more > 0 && !flags.json {
        let plural = if listing.more == 1 { "" } else { "s" };
        crate::stdio::diagnostic(&format!(
            "{} older session{plural} not listed. Use --limit to list more.",
            listing.more
        ));
    }
    0
}

/// Whether any prompt the log of `id` holds, on any branch, contains
/// `phrase`, compared in lower case.
fn prompts_contain(store: &Store, id: &str, phrase: &str) -> bool {
    store.read(id).is_ok_and(|log| {
        log.records.iter().any(|record| match &record.body {
            Body::Prompt { text, .. } => text.to_lowercase().contains(phrase),
            _ => false,
        })
    })
}

/// One row per session: its id, when it was last written, its size in
/// turns, any state that keeps it from being continued, and its first
/// prompt on one line.
fn table(rows: &[Summary]) -> String {
    let sizes: Vec<String> = rows.iter().map(|row| turns(row.turns, row.cut)).collect();
    let id_width = rows.iter().map(|row| row.id.len()).max().unwrap_or(0);
    let size_width = sizes.iter().map(|size| size.len()).max().unwrap_or(0);
    let mut out = String::new();
    for (row, size) in rows.iter().zip(&sizes) {
        let when = timestamp(row.modified, ' ', " UTC", false);
        out.push_str(&format!(
            "{:<id_width$}  {when}  {size:<size_width$}  ",
            row.id
        ));
        if let Some(tag) = tag(row) {
            out.push_str(&tag);
            out.push_str(" · ");
        }
        match &row.first {
            Some(first) => out.push_str(&one_line(first)),
            None if row.cut => out.push_str("(first prompt not read)"),
            None => out.push_str("(no prompt yet)"),
        }
        out.push('\n');
    }
    out
}

fn export(store: &Store, workspace: &str, flags: Flags) -> u8 {
    if let Some(at) = flags.page.as_deref() {
        if !flags.json
            || flags.latest
            || flags.full
            || flags.output.is_some()
            || flags.search.is_some()
            || flags.select_stdin
            || flags.limit.is_some()
            || flags.offset.is_some()
            || (flags.search_stdin && at != "latest")
            || (flags.search_in.is_some() && !flags.search_stdin)
            || (at == "all" && (flags.with_recall || flags.snapshot.is_none()))
            || flags.id.is_none()
        {
            return report(2, &crate::launcher::hint(EXPORT_UNSUPPORTED));
        }
        let query = if flags.search_stdin {
            match read_phrase() {
                Ok(s) => Some(s),
                Err(message) => return report(2, message),
            }
        } else {
            None
        };
        let scope = flags.search_in.unwrap_or_default();
        if scope == Scope::Messages && query.as_deref().is_some_and(|q| !messages::searchable(q)) {
            return report(2, UNSEARCHABLE);
        }
        return pages::export(
            store,
            workspace,
            flags.id.as_deref().unwrap(),
            at,
            flags.snapshot.as_deref(),
            query.as_deref().map(|phrase| (phrase, scope)),
            flags.with_recall,
        );
    }
    if flags.search.is_some()
        || flags.search_in.is_some()
        || flags.search_stdin
        || flags.with_recall
        || flags.snapshot.is_some()
        || flags.select_stdin
        || flags.limit.is_some()
        || flags.offset.is_some()
        || (flags.json && (flags.full || flags.output.is_some()))
    {
        return report(2, &crate::launcher::hint(EXPORT_UNSUPPORTED));
    }
    let choice = match (flags.id, flags.latest) {
        (Some(_), true) => {
            return report(2, "Name a session by its id or give --latest, not both.");
        }
        (Some(id), false) => Choice::Open(id),
        (None, true) => Choice::Latest,
        (None, false) => {
            return report(2, "Name the session to export by its id, or give --latest.");
        }
    };
    let (store, id) = match session::find(store, choice, workspace) {
        Ok(Found::Existing { store, id }) => (store, id),
        Ok(_) => return report(2, "No session in this folder to export."),
        Err(message) => return report(2, &message),
    };
    let log = match store.read(&id) {
        Ok(log) => log,
        Err(error) => return report(1, &format!("Could not read the session: {error}.")),
    };
    let redactor = match output_redactor() {
        Ok(redactor) => redactor,
        Err(message) => return report(1, &message),
    };
    let (parts, _) = export_parts(&log, flags.full, &redactor);
    let id = redactor.redact(&axio_term::sanitize(&log.header.id));
    if flags.json {
        if log.header.workspace != workspace {
            return report(2, "That session belongs to a different folder.");
        }
        let parts: Vec<_> = parts
            .into_iter()
            .map(|part| match part {
                Part::Question(text, _) => json!({"kind":"question","text":text}),
                Part::Reply(text) => json!({"kind":"reply","text":text.trim_matches('\n')}),
                Part::Interrupted => json!({"kind":"interrupted"}),
            })
            .collect();
        let data = json!({"version":1, "id":id, "damaged":log.damage.is_some(), "parts":parts});
        return write_stdout(&format!("{data}\n"));
    }
    let markdown = markdown(&log, &id, parts);
    match flags.output {
        None => write_stdout(&markdown),
        Some(path) => save(&path, &markdown),
    }
}

pub(crate) fn write_stdout(text: &str) -> u8 {
    let mut stdout = io::stdout().lock();
    match stdout
        .write_all(text.as_bytes())
        .and_then(|()| stdout.flush())
    {
        Ok(()) => 0,
        Err(_) => 1,
    }
}

/// Writes a new file, private to its owner, and never replaces one.
fn save(path: &str, text: &str) -> u8 {
    let shown = one_line(path);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = match options.open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            return report(2, &format!("{shown} already exists. Choose a new file."));
        }
        Err(error) => return report(1, &format!("Could not write {shown}: {error}.")),
    };
    if let Err(error) = file
        .write_all(text.as_bytes())
        .and_then(|()| file.sync_all())
    {
        drop(file);
        let _ = std::fs::remove_file(path);
        return report(1, &format!("Could not write {shown}: {error}."));
    }
    crate::stdio::diagnostic(&format!("Wrote {shown}"));
    0
}

enum Part {
    /// What the user sent, and how many of its bytes they typed. The rest
    /// says which pictures came with it, and if it did not reach the agent.
    Question(String, usize),
    Reply(String),
    Interrupted,
}

fn answer(parts: &mut Vec<Part>) -> &mut String {
    if !matches!(parts.last(), Some(Part::Reply(_))) {
        parts.push(Part::Reply(String::new()));
    }
    let Some(Part::Reply(reply)) = parts.last_mut() else {
        unreachable!()
    };
    reply
}

/// Says after a question which pictures came with it. Desktop says the same
/// while the turn runs.
fn shown(pictures: &[Picture]) -> String {
    if pictures.is_empty() {
        return String::new();
    }
    let sizes: Vec<String> = pictures
        .iter()
        .map(|p| format!("{} × {}", p.width, p.height))
        .collect();
    let noun = if sizes.len() == 1 {
        "picture"
    } else {
        "pictures"
    };
    format!("\n\n(With {} {noun}: {})", sizes.len(), sizes.join(", "))
}

/// A message as an export shows it.
fn clean(text: &str, redactor: &Redactor) -> String {
    let text = redactor.redact(&axio_term::sanitize(text));
    text.trim_end().to_owned()
}

/// The active branch of a log: each prompt and the replies
/// and tool calls that answered it, in order. Reasoning, the session's
/// environment, instruction files, usage and compaction summaries are
/// left out. `full` adds each call's arguments and output. All text is
/// made terminal-safe and passes through `redactor`. Also gives where each
/// message starts, in order: its part and the byte offset in that part.
fn export_parts(log: &Log, full: bool, redactor: &Redactor) -> (Vec<Part>, Vec<(usize, usize)>) {
    let safe = |text: &str| redactor.redact(&axio_term::sanitize(text));
    let chain = chain(log);
    let results: HashMap<&str, (&Status, &str)> = chain
        .iter()
        .filter_map(|record| match &record.body {
            Body::Item(
                Item::ToolResult {
                    call_id,
                    status,
                    output,
                },
                _,
            ) => Some((call_id.as_str(), (status, output.as_str()))),
            _ => None,
        })
        .collect();
    let states = deliveries(&log.records);
    let mut parts = Vec::new();
    let mut messages = Vec::new();
    for record in &chain {
        let arrival = match states.get(&record.seq) {
            Some(Delivery::NotArrived) => "\n\n(This message did not arrive.)",
            Some(Delivery::Sending) => "\n\n(Nobody knows whether this message arrived.)",
            Some(Delivery::Arrived) | None => "",
        };
        match &record.body {
            Body::Prompt { text, pictures, .. } => {
                messages.push((parts.len(), 0));
                let text = clean(text, redactor);
                let typed = text.len();
                parts.push(Part::Question(text + &shown(pictures) + arrival, typed));
            }
            Body::Item(Item::Steer { text }, _) => {
                messages.push((parts.len(), 0));
                let text = clean(text, redactor);
                let typed = text.len();
                parts.push(Part::Question(text + arrival, typed));
            }
            Body::Item(Item::Message { text }, _) => {
                let out = answer(&mut parts);
                let start = out.len() + 1;
                out.push_str(&format!("\n{}\n", clean(text, redactor)));
                messages.push((parts.len() - 1, start));
            }
            Body::Item(
                Item::Search {
                    query,
                    found,
                    sources,
                },
                _,
            ) => {
                let Some(row) = search(query, *found, sources, &safe) else {
                    continue;
                };
                let out = answer(&mut parts);
                out.push_str(&format!("\n- {row}\n"));
                if full && !query.is_empty() {
                    for source in sources {
                        out.push_str(&format!("  - {}\n", code(&safe(source.url()))));
                    }
                }
            }
            Body::Item(
                Item::ToolCall {
                    call_id,
                    name,
                    arguments,
                },
                _,
            ) => {
                let out = answer(&mut parts);
                let result = results.get(call_id.as_str());
                let outcome = result.map_or("no result", |(status, _)| outcome(status));
                out.push_str(&format!("\n- {}", code(&safe(name))));
                if let Some(argument) = main_argument(arguments) {
                    out.push(' ');
                    out.push_str(&code(&shorten(&safe(&argument))));
                }
                out.push_str(&format!(" · {outcome}\n"));
                if full {
                    out.push_str(&fenced(&safe(arguments), "json"));
                    if let Some((_, output)) = result {
                        out.push_str(&fenced(&safe(output), ""));
                    }
                }
            }
            Body::Interrupted(_) => parts.push(Part::Interrupted),
            _ => {}
        }
    }
    (parts, messages)
}

/// The row of a web search, or `None` for one that runs only in a later
/// reply, which has its own row. A search without words opened one page.
fn search(
    query: &str,
    found: axio_core::Found,
    sources: &[Source],
    safe: &impl Fn(&str) -> String,
) -> Option<String> {
    use axio_core::Found;
    let outcome = match (found, sources.len()) {
        (Found::Later, _) => return None,
        (Found::Running, _) => "running".to_owned(),
        (Found::Failed, _) => "failed".to_owned(),
        _ if query.is_empty() => "done".to_owned(),
        (_, 1) => "1 page".to_owned(),
        (_, pages) => format!("{pages} pages"),
    };
    let (name, about) = match (query.is_empty(), sources) {
        (true, [page, ..]) => ("web page", page.url()),
        _ => ("web search", query),
    };
    // All of it left this machine, so none of it is left out.
    let about = safe(about).split_whitespace().collect::<Vec<_>>().join(" ");
    Some(format!("{} {} · {outcome}", code(name), code(&about)))
}

fn markdown(log: &Log, id: &str, parts: Vec<Part>) -> String {
    let started = UNIX_EPOCH + std::time::Duration::from_millis(log.header.created);
    let mut out = format!(
        "# Session {id}\n\nStarted {}.\n",
        timestamp(started, ' ', " UTC", false)
    );
    let agent = match &log.header.agent {
        Some(agent) => one_line(&agent.name),
        None => "Axio".to_owned(),
    };
    let mut answered = true;
    for part in parts {
        match part {
            Part::Question(text, _) => {
                out.push_str(&format!("\n## You\n\n{text}\n"));
                answered = false;
            }
            Part::Reply(text) => {
                if !answered {
                    out.push_str(&format!("\n## {agent}\n"));
                    answered = true;
                }
                out.push_str(&text);
            }
            Part::Interrupted => out.push_str("\n_The turn stopped before it finished._\n"),
        }
    }
    if log.damage.is_some() {
        out.push_str("\n_The log is damaged after this point, so the rest is not shown._\n");
    }
    out
}

/// The records of the active branch, oldest first.
fn chain(log: &Log) -> Vec<&Record> {
    let mut chain = Vec::new();
    let mut next = Some(log.records.len() as u64);
    // Parents always name earlier records, so this ends.
    while let Some(seq) = next.filter(|&seq| seq > 0) {
        let Some(record) = log.records.get(seq as usize - 1) else {
            break;
        };
        chain.push(record);
        next = record.parent;
    }
    chain.reverse();
    chain
}

fn outcome(status: &Status) -> &'static str {
    match status {
        Status::Done => "done",
        Status::Failed => "failed",
        Status::Running => "running",
        Status::Interrupted => "interrupted, may have partly run",
        Status::NotRun(_) => "not run",
        _ => "unknown",
    }
}

/// The argument that says most about a call: its command, path, pattern
/// or query, or else its first text argument.
fn main_argument(arguments: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(arguments).ok()?;
    let object = value.as_object()?;
    ["command", "path", "pattern", "query"]
        .iter()
        .find_map(|key| object.get(*key))
        .into_iter()
        .chain(object.values())
        .find_map(|value| value.as_str().map(str::to_owned))
}

/// The first line of `text`, at most [`ARGUMENT_CHARS`] characters, with
/// `…` when there is more.
fn shorten(text: &str) -> String {
    let first = text.trim().lines().next().unwrap_or("");
    let mut out: String = first.chars().take(ARGUMENT_CHARS).collect();
    if out.len() < text.trim().len() {
        out.push_str(" …");
    }
    out
}

/// Inline code that no backtick inside it can end.
fn code(text: &str) -> String {
    let ticks = "`".repeat(longest_run(text, '`') + 1);
    let pad = if text.starts_with('`') || text.ends_with('`') {
        " "
    } else {
        ""
    };
    format!("{ticks}{pad}{text}{pad}{ticks}")
}

/// A fenced block that no fence inside it can end.
fn fenced(text: &str, language: &str) -> String {
    let fence = "`".repeat(longest_run(text, '`').max(2) + 1);
    format!(
        "\n{fence}{language}\n{}\n{fence}\n",
        text.trim_end_matches('\n')
    )
}

fn longest_run(text: &str, of: char) -> usize {
    let mut longest = 0;
    let mut run = 0;
    for c in text.chars() {
        run = if c == of { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    longest
}

/// A time in UTC to the minute, or to the second with `seconds`, such as
/// `2026-12-15 10:04 UTC` or `2026-12-15T10:04:05Z`.
pub(crate) fn timestamp(time: SystemTime, separator: char, zone: &str, seconds: bool) -> String {
    let secs = time
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    let (days, rest) = (secs / 86_400, secs % 86_400);
    let (year, month, day) = civil(days as i64);
    let (hour, minute, second) = (rest / 3_600, rest % 3_600 / 60, rest % 60);
    let mut out = format!("{year:04}-{month:02}-{day:02}{separator}{hour:02}:{minute:02}");
    if seconds {
        out.push_str(&format!(":{second:02}"));
    }
    out.push_str(zone);
    out
}

/// The proleptic Gregorian date `days` after 1970-01-01.
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps_are_utc_dates() {
        let at = |secs| UNIX_EPOCH + std::time::Duration::from_secs(secs);
        assert_eq!(timestamp(at(0), ' ', " UTC", false), "1970-01-01 00:00 UTC");
        assert_eq!(
            timestamp(at(951_827_696), 'T', "Z", true),
            "2000-02-29T12:34:56Z"
        );
        assert_eq!(
            timestamp(at(1_797_292_799), ' ', " UTC", false),
            "2026-12-14 23:59 UTC"
        );
    }

    #[test]
    fn a_web_search_is_one_row_whatever_its_words_are() {
        use axio_core::Found;
        let safe = |text: &str| axio_term::sanitize(text);
        let page = Source::new("https://example.com/a", "A").unwrap();
        let row = |query, found, pages: &[Source]| search(query, found, pages, &safe);
        assert_eq!(
            row(
                "a`b\u{1b}[2J\n# c",
                Found::Done,
                &[page.clone(), page.clone()]
            )
            .unwrap(),
            "`web search` ``a`b # c`` · 2 pages"
        );
        // The words left this machine, so none are missing.
        let words = "tide table ".repeat(300);
        assert_eq!(
            row(&words, Found::Done, &[]).unwrap(),
            format!("`web search` `{}` · 0 pages", words.trim_end())
        );
        assert_eq!(
            row("", Found::Done, &[page]).unwrap(),
            "`web page` `https://example.com/a` · done"
        );
        assert_eq!(
            row("x", Found::Failed, &[]).unwrap(),
            "`web search` `x` · failed"
        );
        assert_eq!(row("x", Found::Later, &[]), None);
    }

    #[test]
    fn code_and_fences_outlast_the_backticks_inside() {
        assert_eq!(code("a`b"), "``a`b``");
        assert_eq!(code("`a"), "`` `a ``");
        assert_eq!(fenced("x", "json"), "\n```json\nx\n```\n");
        assert_eq!(fenced("````", ""), "\n`````\n````\n`````\n");
    }
}
