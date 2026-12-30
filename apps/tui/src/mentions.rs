//! The `@` file picker. It lists indexed workspace paths beside the draft
//! while the cursor is in an `@` token. Up and down move, Tab inserts the
//! highlighted path and Enter inserts it too, unless the draft already
//! names that path, in which case Enter sends. Esc hides the list. Nothing
//! here reads a file: a path is attached only once the draft that is sent
//! names it exactly.

use std::thread;

use axio_runtime::files::mention::{self, Index, Token};
use axio_term::{KeyCode, Notice, Style, Work};

use super::backend::Backend;
use super::{CHOSEN, DIM, Message, Session};

#[cfg(test)]
mod tests;

/// Shown while the highlighted path is not yet the one typed.
pub(super) const INSERT_HINT: &str = "↑ ↓ choose · Tab completes · Enter inserts · Esc hides";
/// Shown when the typed path is the highlighted file, so Enter sends it.
pub(super) const SEND_HINT: &str = "↑ ↓ choose · Enter sends this file · Esc hides";

/// What a key does to the draft.
#[derive(Debug, Eq, PartialEq)]
pub(super) enum Action {
    Stay,
    /// Replace the active token's bytes, `span`, with `text` and put the
    /// cursor after it. Text outside the token, pastes included, stays.
    Insert {
        span: std::ops::Range<usize>,
        text: String,
    },
    /// The typed path is the highlighted file. Send the draft as it is.
    Send,
    Hide,
}

/// The highlight and whether Esc has hidden the list.
#[derive(Debug, Default)]
pub(super) struct List {
    pub(super) picked: usize,
    query: Option<String>,
    pub(super) hidden: bool,
    /// Enter just inserted a path. The next refresh must not show the list
    /// again only because the token changed to that path.
    inserted: bool,
}

impl List {
    /// Follows the path being typed. A new query starts the highlight over
    /// and shows the list, except just after Enter inserted a path.
    /// Returns true when the list opens, including on a bare `@`.
    pub(super) fn sync(&mut self, query: Option<&str>) -> bool {
        if query == self.query.as_deref() {
            return false;
        }
        let was_open = self.query.is_some() && !self.hidden;
        let inserted = self.inserted;
        self.inserted = false;
        self.query = query.map(str::to_owned);
        self.picked = 0;
        if !inserted || query.is_none() {
            self.hidden = false;
        }
        !was_open && query.is_some() && !self.hidden
    }

    /// `hits` are the index's matches for `token`, best first.
    pub(super) fn key(
        &mut self,
        code: KeyCode,
        token: &Token<'_>,
        hits: &[&str],
        draft: &str,
    ) -> Action {
        let picked = self.picked.min(hits.len().saturating_sub(1));
        if let Some(next) = super::palette::navigate(picked, hits.len(), code) {
            self.picked = next;
            return Action::Stay;
        }
        match code {
            KeyCode::Escape => {
                self.hidden = true;
                Action::Hide
            }
            KeyCode::Tab | KeyCode::Enter => {
                let Some(path) = hits.get(picked) else {
                    return Action::Stay;
                };
                if code == KeyCode::Enter && sends(token, path) {
                    return Action::Send;
                }
                let text = place_text(token, path);
                if draft.get(token.span.clone()) == Some(&text) {
                    return Action::Stay;
                }
                if code == KeyCode::Enter {
                    self.inserted = true;
                    self.hidden = true;
                }
                Action::Insert {
                    span: token.span.clone(),
                    text,
                }
            }
            _ => Action::Stay,
        }
    }
}

/// The rows above the editor: the matches that fit in `space`, then the hint.
pub(super) fn rows(
    picked: usize,
    hits: &[&str],
    space: usize,
    cols: usize,
    indexing: bool,
    exact: bool,
    partial: bool,
) -> Vec<Vec<(String, Style)>> {
    let mut lines = Vec::new();
    if hits.is_empty() {
        let note = if indexing {
            "Indexing files…"
        } else {
            "No matching files"
        };
        lines.push(vec![(note.to_owned(), DIM)]);
    } else {
        let room = space.saturating_sub(1).max(1);
        let picked = picked.min(hits.len() - 1);
        let first = picked.saturating_sub(room - 1);
        for (place, path) in hits.iter().enumerate().skip(first).take(room) {
            let style = if place == picked {
                CHOSEN
            } else {
                Style::PLAIN
            };
            lines.push(vec![(format!("  {path}"), style)]);
        }
    }
    if space < 2 {
        return lines;
    }
    let mut hint = match (exact, cols < 54) {
        (true, true) => "Enter sends · Esc hides",
        (false, true) => "Enter inserts · Esc hides",
        (true, false) => SEND_HINT,
        (false, false) => INSERT_HINT,
    }
    .to_owned();
    if partial {
        hint.push_str(" · index stopped early");
    }
    lines.push(vec![(hint, DIM)]);
    lines
}

/// The draft with the active token replaced by `@path` and any line range
/// the user had already typed, and the cursor just after it.
/// Enter sends when the highlighted path is the one typed, and a line
/// range, if one was started, is complete.
pub(super) fn sends(token: &Token<'_>, path: &str) -> bool {
    if names_whole(token, path) {
        return true;
    }
    path == token.query && (token.suffix.is_empty() || complete_range(token.suffix))
}

/// Whether an unquoted token such as `@a.txt:3` is exactly `path`, a file
/// whose name ends in what reads as a range. The exact file wins on send.
fn names_whole(token: &Token<'_>, path: &str) -> bool {
    !token.quoted
        && !token.suffix.is_empty()
        && path.strip_suffix(token.suffix) == Some(&*token.query)
}

fn complete_range(suffix: &str) -> bool {
    let Some(rest) = suffix.strip_prefix(':') else {
        return false;
    };
    let (start, end) = match rest.split_once('-') {
        Some((start, end)) if !end.is_empty() => (start, end),
        Some(_) => return false,
        None => (rest, rest),
    };
    let (Ok(start), Ok(end)) = (start.parse::<u32>(), end.parse::<u32>()) else {
        return false;
    };
    start >= 1 && end >= start
}

/// `@path`, quoted when the path needs it, then any range already typed.
fn place_text(token: &Token<'_>, path: &str) -> String {
    let mut replacement = format!("@{}", mention::written(path));
    if !names_whole(token, path) {
        replacement.push_str(token.suffix);
    }
    replacement
}

pub(super) fn refresh_due(stale: bool, indexing: bool, closing: bool) -> bool {
    stale && !indexing && !closing
}

impl Session {
    /// The `@` token the cursor is in, when no picker or question is open.
    pub(super) fn mention_token(&self) -> Option<mention::Token<'_>> {
        if self.picker.is_some() || self.approval.is_some() {
            return None;
        }
        let editor = self.control.editor();
        mention::token_at(editor.text(), editor.cursor())
    }

    /// Moves through the file picker, inserts the highlighted path, or
    /// sends the draft when it already names that path.
    pub(super) fn mention_key(&mut self, code: KeyCode) {
        let draft = self.control.editor().text().to_owned();
        let cursor = self.control.editor().cursor();
        let Some(token) = mention::token_at(&draft, cursor) else {
            return;
        };
        let hits: Vec<String> = self
            .index
            .query(&token.query, mention::HITS)
            .into_iter()
            .map(str::to_owned)
            .collect();
        let hits: Vec<&str> = hits.iter().map(String::as_str).collect();
        let action = self.mentions.key(code, &token, &hits, &draft);
        match action {
            Action::Stay | Action::Hide => {}
            Action::Insert { span, text } => {
                // Only the token changes, so a large paste elsewhere in the
                // draft keeps its placeholder and its content.
                self.control.editor_mut().replace_range(span, &text);
            }
            Action::Send => {
                let text = self.control.editor_mut().take();
                if self.control.work() == Work::Idle {
                    self.submit(text);
                } else {
                    self.busy(text, false);
                }
            }
        }
    }

    /// The mentions a prompt will attach, or why it cannot be sent yet.
    pub(super) fn mention_reads(&self, text: &str) -> Result<Vec<mention::Spec>, String> {
        if !mention::has_token(text) {
            return Ok(Vec::new());
        }
        if self.indexing && self.index.is_empty() {
            return Err("Still indexing this folder's files. Send again in a moment.".into());
        }
        Ok(mention::specs(text, &self.index))
    }

    /// The approval rules the index should withhold paths for.
    fn index_rules(&self) -> axio_core::permission::Rules {
        match &self.backend {
            Backend::Ready(model) | Backend::Closing { next: model, .. } => model.rules.clone(),
            _ => axio_core::permission::Rules::new(self.settings.rules()),
        }
    }

    /// Walks the workspace again. An earlier walk is cancelled.
    pub(super) fn reindex(&mut self) {
        if let Some(cancel) = &self.index_cancel {
            cancel.cancel();
        }
        self.index_generation = self.index_generation.saturating_add(1);
        let generation = self.index_generation;
        self.indexing = true;
        let cancel = axio_runtime::Cancel::new();
        self.index_cancel = Some(cancel.clone());
        let root = self.start.workspace.clone();
        let rules = self.index_rules();
        let sender = self.sender.clone();
        let spawned = thread::Builder::new()
            .name("axio-index".into())
            .spawn(move || {
                let result = mention::Index::build(&root, &rules, &cancel)
                    .map_err(|error| error.to_string());
                let _ = sender.send(Message::Index { generation, result });
            });
        if spawned.is_err() {
            self.indexing = false;
            self.transcript.notice(
                Notice::Failure,
                "Could not index this folder's files, so @ will not list them.",
            );
        }
    }

    /// Walks again after files may have changed, once the turn is over or
    /// while the picker is shown, so a busy turn does not restart the walk
    /// for every call and typing never waits for it.
    pub(super) fn refresh_index(&mut self) {
        if !refresh_due(self.index_stale, self.indexing, self.closing) {
            return;
        }
        let shown =
            self.menu().is_none() && !self.mentions.hidden && self.mention_token().is_some();
        if self.control.work() == Work::Idle || shown {
            self.index_stale = false;
            self.reindex();
        }
    }

    /// Keeps a finished index when it is the one still wanted.
    pub(super) fn indexed(&mut self, generation: u64, result: Result<Index, String>) {
        if generation != self.index_generation {
            return;
        }
        self.indexing = false;
        match result {
            Ok(index) => self.index = index,
            Err(error) => {
                self.transcript
                    .notice(Notice::Failure, &format!("Could not index files: {error}"));
            }
        }
    }
}
