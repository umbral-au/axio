// Bound the wire format and the desktop's rendering work independently of
// the total log size. Redact complete messages before taking any slices.
use super::{
    Body, Item, Log, Part, Redactor, Scope, Store, chain, export_parts, json, messages,
    output_redactor, report, write_stdout,
};
use axio_runtime::files::digest;
use std::collections::HashMap;

const MAX_PARTS: usize = 200;
const MAX_TEXT: usize = 128 * 1024;
const CHANGED: &str = "The saved chat changed. Reopen it to read the current history.";

struct Piece<'a> {
    kind: &'static str,
    text: &'a str,
    continued: bool,
    continues: bool,
}

impl Piece<'_> {
    fn json(&self) -> serde_json::Value {
        let mut part = json!({"kind":self.kind});
        if self.kind != "interrupted" {
            part["text"] = self.text.into();
        }
        if self.continued || self.continues {
            part["continued"] = self.continued.into();
            part["continues"] = self.continues.into();
        }
        part
    }
}

fn pieces(parts: &[Part]) -> Vec<Piece<'_>> {
    let mut pieces = Vec::new();
    for part in parts {
        let (kind, mut text) = match part {
            Part::Reply(text) => ("reply", text.trim_matches('\n')),
            Part::Question(text, _) => ("question", text.as_str()),
            Part::Interrupted => ("interrupted", ""),
        };
        let mut continued = false;
        while text.len() > MAX_TEXT {
            let cut = text.floor_char_boundary(MAX_TEXT);
            let split = text[..cut]
                .rfind('\n')
                .map(|n| n + 1)
                .filter(|&n| n >= MAX_TEXT * 3 / 4)
                .unwrap_or(cut);
            pieces.push(Piece {
                kind,
                text: &text[..split],
                continued,
                continues: true,
            });
            text = &text[split..];
            continued = true;
        }
        pieces.push(Piece {
            kind,
            text,
            continued,
            continues: false,
        });
    }
    pieces
}

/// The piece that holds the byte at `offset` of part number `part`, and where
/// that byte is in the piece.
fn piece_at(
    parts: &[Part],
    pieces: &[Piece<'_>],
    part: usize,
    offset: usize,
) -> Option<(usize, usize)> {
    // The pieces of a reply leave out its leading line feeds.
    let trimmed = match &parts[part] {
        Part::Reply(text) => text.len() - text.trim_start_matches('\n').len(),
        _ => 0,
    };
    let mut offset = offset.saturating_sub(trimmed);
    let starts = pieces.iter().enumerate().filter(|(_, p)| !p.continued);
    let mut index = starts.map(|(i, _)| i).nth(part)?;
    while pieces[index].continues && offset >= pieces[index].text.len() {
        offset -= pieces[index].text.len();
        index += 1;
    }
    Some((index, offset))
}

/// The turn that each piece is from, by the name of the folder it ran in, or
/// `None` if no prompt of the chat names one, as in all chats from before they
/// did. `starts` is where each message starts, as `export_parts` gives it.
///
/// A host leaves out a turn that it shows from its folder, so a name has to
/// belong to exactly one prompt. One that doesn't is left out, never guessed,
/// and so are both names if a turn of another agent ended under a second one.
fn turns<'a>(
    log: &'a Log,
    starts: &[(usize, usize)],
    pieces: &[Piece<'_>],
    redactor: &Redactor,
) -> Option<Vec<Option<&'a str>>> {
    // Those of branches that were left count too.
    let mut named: HashMap<&str, usize> = HashMap::new();
    let mut count = |name| *named.entry(name).or_default() += 1;
    // The name of the question that each record follows, by its number. A
    // branch that was left can stand between a turn and its end.
    let mut asked: Vec<Option<&str>> = vec![None];
    for record in &log.records {
        let above = record.parent.and_then(|seq| *asked.get(seq as usize)?);
        asked.push(match &record.body {
            Body::Prompt { run, .. } => run.as_deref().inspect(|run| count(run)),
            Body::TurnEnded(end) => above.inspect(|run| {
                if *run != end.run {
                    count(run);
                    count(&end.run);
                }
            }),
            _ => above,
        });
    }
    if named.is_empty() {
        return None;
    }
    let messages = chain(log).into_iter().filter(|record| {
        matches!(
            record.body,
            Body::Prompt { .. } | Body::Item(Item::Steer { .. } | Item::Message { .. }, _)
        )
    });
    let mut prompts = messages
        .zip(starts)
        .filter_map(|(record, (part, _))| match &record.body {
            Body::Prompt { run, .. } => {
                let run = run.as_deref().filter(|run| {
                    !run.is_empty() && named[run] == 1 && redactor.redact(run) == **run
                });
                Some((*part, run))
            }
            _ => None,
        })
        .peekable();
    let (mut part, mut turn) = (0, None);
    let turns = pieces.iter().map(|piece| {
        if !piece.continued {
            if let Some((_, run)) = prompts.next_if(|(at, _)| *at == part) {
                turn = run;
            }
            part += 1;
        }
        turn
    });
    Some(turns.collect())
}

// Pack from the end so the first screen gets the most recent full page.
fn ranges(parts: &[Piece<'_>]) -> Vec<std::ops::Range<usize>> {
    let mut pages = Vec::new();
    let mut end = parts.len();
    let mut bytes = 0;
    for (i, part) in parts.iter().enumerate().rev() {
        if end - i > MAX_PARTS || bytes + part.text.len() > MAX_TEXT {
            pages.push(i + 1..end);
            bytes = 0;
            end = i + 1;
        }
        bytes += part.text.len();
    }
    pages.push(0..end);
    pages.reverse();
    pages
}

fn snapshot(id: &str, created: u64, through: usize, pieces: &[Piece<'_>]) -> String {
    // Fixed-width content digests keep the token independent of any
    // reasoning, provider details or credentials removed by the exporter.
    let mut content = Vec::new();
    content.extend(digest(id.as_bytes()).0);
    content.extend(created.to_le_bytes());
    for piece in pieces {
        content.extend([piece.kind.as_bytes()[0], u8::from(piece.continued)]);
        content.extend(digest(piece.text.as_bytes()).0);
    }
    format!("{through}-{}", digest(&content))
}

fn recall(parts: &[Part]) -> Vec<&str> {
    let mut remaining = 64 * 1024;
    let mut recent = Vec::new();
    for part in parts.iter().rev() {
        let Part::Question(text, typed) = part else {
            continue;
        };
        let text = &text[..*typed];
        if text.trim().is_empty() || recent.last() == Some(&text) {
            continue;
        }
        if recent.len() == 64 || text.len() > remaining {
            break;
        }
        remaining -= text.len();
        recent.push(text);
    }
    recent.reverse();
    recent
}

pub(super) fn export(
    store: &Store,
    workspace: &str,
    id: &str,
    at: &str,
    expected: Option<&str>,
    query: Option<(&str, Scope)>,
    with_recall: bool,
) -> u8 {
    let Ok(listing) = store.session_page_matching(workspace, 0, 1, |s| s == id) else {
        return report(1, "Could not list saved chats.");
    };
    let Some(row) = listing.sessions.first() else {
        return report(2, "Use the exact session ID for this folder.");
    };
    if row.locked || row.damaged || row.newer() {
        return report(1, "That saved chat is unavailable.");
    }
    let Ok(mut log) = store.read(id) else {
        return report(1, CHANGED);
    };
    if log.damage.is_some()
        || log.header.workspace != workspace
        || log.header.id != id
        || log.torn != 0
    {
        return report(1, CHANGED);
    }
    if let Some(token) = expected {
        let Some(through) = token
            .split_once('-')
            .and_then(|(n, _)| n.parse::<usize>().ok())
        else {
            return report(2, "Use the snapshot token from a previous page.");
        };
        // A resumed turn may append to the log. Keep the original endpoint
        // only while it still lies on the same active branch.
        if through != log.records.len()
            && (through == 0 || !chain(&log).iter().any(|r| r.seq == through as u64))
        {
            return report(1, CHANGED);
        }
        log.records.truncate(through);
    }
    let redactor = match output_redactor() {
        Ok(r) => r,
        Err(e) => return report(1, &e),
    };
    if redactor.redact(id) != id {
        return report(
            1,
            "A session ID requiring redaction cannot be used for paged export.",
        );
    }
    let (parts, starts) = export_parts(&log, false, &redactor);
    let pieces = pieces(&parts);
    let revision = snapshot(id, log.header.created, log.records.len(), &pieces);
    if expected.is_some_and(|s| s != revision) {
        return report(1, CHANGED);
    }
    let turns = turns(&log, &starts, &pieces, &redactor);
    let pages = ranges(&pieces);
    let frame = |page: usize| {
        let entries: Vec<_> = pages[page]
            .clone()
            .map(|at| {
                let mut part = pieces[at].json();
                if let Some(turns) = &turns {
                    part["turn"] = turns[at].into();
                }
                part
            })
            .collect();
        json!({"version":1,"id":id,"damaged":false,"parts":entries,"snapshot":revision,
               "page":page+1,"pages":pages.len()})
    };
    if at == "all" {
        // One validated snapshot, one bounded frame at a time. A reader
        // must see every page in order and a successful exit before use.
        for index in 0..pages.len() {
            if write_stdout(&format!("{}\n", frame(index))) != 0 {
                return 1;
            }
        }
        return 0;
    }
    let mut hit = None;
    let page = if at == "latest" {
        query
            .and_then(|(q, scope)| match scope {
                Scope::Prompts => {
                    let lower = q.to_lowercase();
                    pages.iter().position(|range| {
                        pieces[range.clone()]
                            .iter()
                            .any(|p| p.kind == "question" && p.text.to_lowercase().contains(&lower))
                    })
                }
                // Search whole messages, since a page can end inside a
                // match, and open the page where the match starts.
                Scope::Messages => {
                    let found = messages::find(&log, q, &redactor)?;
                    let (part, start) = starts[found.index];
                    let (piece, start) =
                        piece_at(&parts, &pieces, part, start + found.range.start)?;
                    let page = pages.iter().position(|range| range.contains(&piece))?;
                    // Only the exporter can tell a reply from the calls
                    // shown beside it, so say which text matched.
                    let (end, length) = (start + found.range.len(), pieces[piece].text.len());
                    hit = Some(json!({
                        "part": piece - pages[page].start,
                        "start": start,
                        "end": end.min(length),
                        "continues": end > length,
                    }));
                    Some(page)
                }
            })
            .unwrap_or(pages.len() - 1)
    } else {
        let Some(index) = at
            .parse::<usize>()
            .ok()
            .and_then(|n| n.checked_sub(1))
            .filter(|&n| n < pages.len())
        else {
            return report(
                2,
                "Choose an existing page number starting at 1, or latest.",
            );
        };
        index
    };
    let mut data = frame(page);
    if with_recall {
        data["recall"] = json!(recall(&parts));
    }
    if let Some(hit) = hit {
        data["match"] = hit;
    }
    write_stdout(&format!("{data}\n"))
}
