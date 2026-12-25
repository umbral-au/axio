//! A question from an agent, short enough to show whole above its buttons.
use crate::agent::Review;
use std::time::{Duration, Instant};

const COMMAND_ROWS: usize = 6;
const CHANGE_ROWS: usize = 12;
const PATH_ROWS: usize = 2;
const TAB: usize = 4;

/// How long the whole request must be on screen before a click approves it.
/// A second click meant for the button before it comes sooner.
pub const READ: Duration = Duration::from_millis(700);

#[derive(Debug, PartialEq)]
pub struct Card {
    pub title: &'static str,
    pub note: String,
    pub path: Vec<String>,
    pub rows: Vec<String>,
}

impl Card {
    /// The request in full, or nothing when `columns` characters a row cannot
    /// show it that way. What is not plain ASCII can look like something else
    /// or take another width, so it needs the full view.
    pub fn new(review: &Review, folder: &str, columns: usize) -> Option<Self> {
        if columns == 0 {
            return None;
        }
        if review.shell() {
            return Some(Self {
                title: "Run this command?",
                note: format!(
                    "Runs in {folder} with your permissions, also outside that folder. Its output can go to the provider."
                ),
                path: Vec::new(),
                rows: split(&review.preview, columns, COMMAND_ROWS)?,
            });
        }
        let path = &review.path;
        let change = review
            .preview
            .strip_prefix(&format!("--- a/{path}\n+++ b/{path}\n"))
            .unwrap_or(&review.preview);
        let mut rows = Vec::new();
        for line in change.lines() {
            // A line that wraps could pass for two.
            rows.extend(split(&spaced(line), columns, 1)?);
            if rows.len() > CHANGE_ROWS {
                return None;
            }
        }
        Some(Self {
            title: "Change this file?",
            note: format!("Writes it to disk in {folder}, once."),
            path: split(path, columns, PATH_ROWS)?,
            rows,
        })
    }
}

fn split(text: &str, columns: usize, most: usize) -> Option<Vec<String>> {
    let plain = text.bytes().all(|b| matches!(b, b' '..=b'~'));
    if !plain || text.len() > columns * most {
        return None;
    }
    let rows = text.as_bytes().chunks(columns);
    Some(
        rows.map(|row| row.iter().copied().map(char::from).collect())
            .collect(),
    )
}

// Tabs reach their stop as they do in the file, behind the change's own mark.
fn spaced(line: &str) -> String {
    let mut out = String::new();
    for c in line.chars() {
        if c == '\t' {
            out.push(' ');
            while !(out.len() - 1).is_multiple_of(TAB) {
                out.push(' ');
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// The request whose full text the window shows, and since when.
pub struct Shown {
    turn: u64,
    request: u64,
    full_view: bool,
    since: Instant,
    /// The button that approves it stays dim until then.
    pub ready: bool,
}

impl Shown {
    /// Keeps the time while the same text stays on screen.
    pub fn note(slot: &mut Option<Self>, now: Option<(u64, u64, bool)>, at: Instant) {
        let same = slot.as_ref().map(|s| (s.turn, s.request, s.full_view));
        if same != now {
            *slot = now.map(|(turn, request, full_view)| Self {
                turn,
                request,
                full_view,
                since: at,
                ready: false,
            });
        }
    }

    /// Whether the button has to be drawn again, now that it counts.
    pub fn ripens(&mut self, at: Instant) -> bool {
        let before = self.ready;
        self.ready = at - self.since >= READ;
        self.ready && !before
    }

    /// Whether this request has been on screen long enough to approve.
    pub fn read(&self, turn: u64, request: u64, at: Instant) -> bool {
        (self.turn, self.request) == (turn, request) && at - self.since >= READ
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(review: &Review, columns: usize) -> Option<Card> {
        Card::new(review, "shore", columns)
    }

    fn command(line: &str) -> Review {
        Review::sample("", line)
    }

    #[test]
    fn a_short_command_is_shown_whole_and_a_longer_one_is_not() {
        let card = shown(&command("cargo test --locked"), 40).unwrap();
        assert_eq!(card.rows, ["cargo test --locked"]);
        assert!(card.path.is_empty() && card.title == "Run this command?");
        for part in ["shore", "permissions", "provider"] {
            assert!(card.note.contains(part), "{part}");
        }

        let long = format!("echo {}", "a b ".repeat(60));
        let long = &long[..40 * COMMAND_ROWS];
        let card = shown(&command(long), 40).unwrap();
        assert!(card.rows.iter().all(|row| row.len() <= 40));
        assert_eq!(card.rows.concat(), long, "a part is missing");
        assert_eq!(shown(&command(&format!("{long}x")), 40), None);
    }

    #[test]
    fn what_could_look_like_something_else_needs_the_full_view() {
        for line in ["rm b\u{430}ck.txt", "ls caf\u{e9}", "echo \u{1f30a}"] {
            assert_eq!(shown(&command(line), 80), None, "{line}");
        }
        let text = "--- a/a.txt\n+++ b/a.txt\n@@ -1 +1 @@\n-a\n+\u{430}\n";
        assert_eq!(shown(&Review::sample("a.txt", text), 80), None);
        let text = text.replace('\u{430}', "b");
        assert!(shown(&Review::sample("a.txt", &text), 80).is_some());
        assert_eq!(shown(&Review::sample("\u{430}.txt", &text), 80), None);
    }

    #[test]
    fn a_short_change_shows_its_file_and_every_line() {
        let text = "--- a/src/tide.rs\n+++ b/src/tide.rs\n@@ -1,2 +1,2 @@\n fn tide() {\n-\t1\n+\t2\n\\ CRLF\n";
        let card = shown(&Review::sample("src/tide.rs", text), 40).unwrap();
        assert_eq!(card.title, "Change this file?");
        assert_eq!(card.path, ["src/tide.rs"]);
        assert_eq!(
            card.rows,
            [
                "@@ -1,2 +1,2 @@",
                " fn tide() {",
                "-    1",
                "+    2",
                "\\ CRLF"
            ]
        );
        assert!(card.note.contains("shore") && !card.note.contains("provider"));

        let new = "--- a/a.txt\n+++ b/a.txt\n@@ -0,0 +1 @@\n+--- a\n";
        let card = shown(&Review::sample("a.txt", new), 40).unwrap();
        assert_eq!(card.rows, ["@@ -0,0 +1 @@", "+--- a"]);
        for whole in ["Create empty file", "No content change"] {
            let card = shown(&Review::sample("a.txt", whole), 40).unwrap();
            assert_eq!(card.rows, [whole]);
        }
    }

    #[test]
    fn a_change_that_is_long_or_wide_needs_the_full_view() {
        let hunk = |lines: usize, width: usize| {
            let line = format!("+{}\n", "a".repeat(width - 1));
            format!(
                "--- a/a.txt\n+++ b/a.txt\n@@ -0,0 +1 @@\n{}",
                line.repeat(lines)
            )
        };
        let change = |path: &str, text: &str| shown(&Review::sample(path, text), 40);
        assert!(change("a.txt", &hunk(CHANGE_ROWS - 1, 40)).is_some());
        assert_eq!(change("a.txt", &hunk(CHANGE_ROWS, 40)), None);
        // A line that wraps could pass for two.
        assert_eq!(change("a.txt", &hunk(1, 41)), None);

        let path = format!("{}/a.txt", "deep".repeat(18));
        let two = change(&path, &hunk(1, 4)).unwrap();
        assert_eq!((two.path.len(), two.path.concat()), (2, path));
        assert_eq!(change(&"deep".repeat(21), &hunk(1, 4)), None);
    }

    #[test]
    fn a_click_counts_only_once_the_text_has_been_on_screen() {
        let start = Instant::now();
        let mut shown = None;
        Shown::note(&mut shown, Some((3, 1, false)), start);
        let read = |shown: &Option<Shown>, turn, request, after: Duration| {
            shown
                .as_ref()
                .is_some_and(|s| s.read(turn, request, start + after))
        };
        assert!(!read(&shown, 3, 1, READ / 2), "a double click approved it");
        Shown::note(&mut shown, Some((3, 1, false)), start + READ / 2);
        assert!(read(&shown, 3, 1, READ));
        assert!(!read(&shown, 3, 2, READ) && !read(&shown, 4, 1, READ));
        let drawn = shown.as_mut().unwrap();
        assert!(!drawn.ripens(start + READ / 2) && !drawn.ready);
        assert!(drawn.ripens(start + READ) && drawn.ready);
        assert!(!drawn.ripens(start + READ), "it was drawn already");

        // The next question, and the same one in the full view, start again.
        for next in [(3, 2, false), (3, 2, true), (4, 2, true)] {
            Shown::note(&mut shown, Some(next), start + READ);
            assert!(!read(&shown, next.0, next.1, READ + READ / 2), "{next:?}");
        }
        // What left the screen has to be read again.
        Shown::note(&mut shown, None, start + READ);
        assert!(shown.is_none());
    }
}
