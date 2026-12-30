//! What the session says about tool calls: the words every host uses, how
//! long a call has run, and paths and diffs cut to fit.

use std::time::Duration;

pub(super) use crate::turn::wording::{
    Call, Shade, action, details, diff_rows, done, failed, numbered_diff, proposal, ran, running,
    searched, tail, withdrawn,
};
use axio_engine::turn::wording::counted;

#[cfg(test)]
mod tests;

/// A running row and, once a second has passed, how long it has run:
/// `Running cargo test · 3 s`, `Running cargo test · 1 min 15 s`.
pub(crate) fn running_for(row: &str, elapsed: Duration) -> String {
    let secs = elapsed.as_secs();
    let (minutes, secs) = (secs / 60, secs % 60);
    match (minutes, secs) {
        (0, 0) => row.to_owned(),
        (0, secs) => format!("{row} · {secs} s"),
        (minutes, 0) => format!("{row} · {minutes} min"),
        (minutes, secs) => format!("{row} · {minutes} min {secs} s"),
    }
}

/// Rows of an applied diff shown whole; a longer one folds.
const APPLIED_ROWS: usize = 20;

/// An applied diff as transcript text. One over [`APPLIED_ROWS`] rows
/// shows its first hunk, at most that many rows of it, and says that
/// Ctrl+O shows the rest.
pub(crate) fn applied(diff: &str) -> String {
    let rows = diff_rows(diff);
    if rows.len() <= APPLIED_ROWS {
        let rows: Vec<&str> = rows.iter().map(|(row, _)| row.as_str()).collect();
        return rows.join("\n");
    }
    // The second hunk header ends the first hunk.
    let first: String = diff
        .split_inclusive('\n')
        .scan(0, |hunks, line| {
            *hunks += usize::from(line.starts_with("@@ "));
            (*hunks <= 1).then_some(line)
        })
        .collect();
    let shown = diff_rows(&first).len().min(APPLIED_ROWS);
    let mut text: Vec<&str> = rows[..shown].iter().map(|(row, _)| row.as_str()).collect();
    let more = rows.len() - shown;
    let note = format!(
        "… {} · Ctrl+O shows the whole diff",
        counted(more, "more line", "more lines")
    );
    text.push(&note);
    text.join("\n")
}

/// A row that fits `cols`, keeping its end: `in …/project/work`.
pub(crate) fn shorten(row: &str, cols: usize) -> String {
    if axio_term::width(row) <= cols {
        return row.to_owned();
    }
    let (head, path) = row.split_once(' ').unwrap_or(("", row));
    let room = cols.saturating_sub(axio_term::width(head) + 2);
    let mut kept = 0;
    let mut start = path.len();
    for (index, c) in path.char_indices().rev() {
        let width = axio_term::cluster_width(c.encode_utf8(&mut [0; 4]));
        if kept + width > room {
            break;
        }
        kept += width;
        start = index;
    }
    format!("{head} …{}", &path[start..])
}
