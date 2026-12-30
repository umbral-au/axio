//! A question from an agent, short enough to show whole above its buttons.
use crate::agent::{Asks, Review};
use gpui::{Bounds, Pixels};
use std::time::{Duration, Instant};

mod press;
pub use press::*;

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
    /// What stands before each row, so that a line that wraps is not taken
    /// for two. Empty if every row is a line.
    pub numbers: Vec<String>,
    // The same lines as they are, however they wrap.
    text: String,
    /// Another agent's own words for why it asks.
    pub reason: Option<String>,
    /// The places outside the folder that it names.
    pub warning: Option<String>,
    /// What Axio itself adds to another agent's request.
    pub adds: Option<String>,
}

impl Card {
    /// The request in full, or nothing when `columns` characters a row cannot
    /// show it that way, the engine sent only a part or it needs a closer
    /// look.
    pub fn new(review: &Review, folder: &str, columns: usize) -> Option<Self> {
        if columns == 0 || review.missing().is_some() || odd(review).is_some() {
            return None;
        }
        if let Some(asks) = &review.other {
            return Self::of_other(review, asks, folder, columns);
        }
        if review.shell() {
            return Some(Self {
                title: "Run this command?",
                note: format!(
                    "Runs in {folder} with your permissions, also outside that folder. Its output can go to the provider."
                ),
                path: Vec::new(),
                rows: split(&review.preview, columns, COMMAND_ROWS)?,
                numbers: Vec::new(),
                text: review.preview.clone(),
                reason: None,
                warning: None,
                adds: None,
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
            numbers: Vec::new(),
            text: change.trim_end().to_owned(),
            reason: None,
            warning: None,
            adds: None,
        })
    }

    /// All of it in words, for somebody who hears it. Rows are for the eye.
    pub fn heard(&self) -> String {
        let more = [&self.warning, &self.reason, &self.adds];
        let mut said = vec![self.title, &self.note];
        said.extend(more.into_iter().filter_map(Option::as_deref));
        let path = self.path.concat();
        said.extend([&*path, &self.text].into_iter().filter(|it| !it.is_empty()));
        said.join(" ")
    }

    // Another agent's action is one text, of which every line can wrap.
    fn of_other(review: &Review, asks: &Asks, folder: &str, columns: usize) -> Option<Self> {
        let title = review.question();
        let most = if review.changes() {
            CHANGE_ROWS
        } else {
            COMMAND_ROWS
        };
        let lines: Vec<_> = review.preview.lines().collect();
        let marks = lines.len().to_string().len();
        let edge = if lines.len() > 1 { marks + 2 } else { 0 };
        let room = columns.checked_sub(edge).filter(|room| *room > 0)?;
        let (mut rows, mut numbers) = (Vec::new(), Vec::new());
        for (at, line) in lines.iter().enumerate() {
            let left = most.checked_sub(rows.len()).filter(|left| *left > 0)?;
            for (part, text) in split(&spaced(line), room, left)?.into_iter().enumerate() {
                rows.push(text);
                if edge > 0 && part == 0 {
                    numbers.push(format!("{:>marks$}  ", at + 1));
                } else if edge > 0 {
                    numbers.push(" ".repeat(edge));
                }
            }
        }
        // Two rows of the interface font take more letters than this.
        let reason = (2 * columns).saturating_sub(16);
        Some(Self {
            title,
            note: format!("{} {}", asks.intro(title), asks.effect(folder)),
            path: Vec::new(),
            rows,
            numbers,
            text: numbered(&review.preview)
                .into_iter()
                .map(|(number, line)| number + line)
                .collect(),
            reason: asks.reason(reason),
            warning: asks.warning(),
            adds: asks.adds(),
        })
    }
}

/// The lines of a text with their numbers, for the full view.
pub fn numbered(text: &str) -> Vec<(String, &str)> {
    let lines: Vec<_> = text.split_inclusive('\n').collect();
    let marks = lines.len().to_string().len();
    let number = |at: usize| match lines.len() {
        1 => String::new(),
        _ => format!("{:>marks$}  ", at + 1),
    };
    let lines = lines.iter().enumerate();
    lines.map(|(at, line)| (number(at), *line)).collect()
}

// What a request holds that somebody can miss at a glance. A sign counts in
// quotes too, since shells differ in what they do with those.
fn odd(review: &Review) -> Option<&'static str> {
    let text = &review.preview;
    let runs = |sign: &str| text.contains(sign);
    // What is not plain ASCII can look like something else or take another
    // width.
    if !(review.path.is_ascii() && text.is_ascii()) {
        Some("contains letters outside plain ASCII")
    } else if !review.shell() {
        None
    } else if [";", "&", "|", "`", "$(", "<(", ">("].into_iter().any(runs) {
        Some("may run more than one command")
    } else if runs("  ") {
        Some("has several spaces in a row")
    } else {
        None
    }
}

/// Why a request opens in the full view.
pub fn why(review: &Review) -> String {
    let reason = odd(review).unwrap_or("did not fit above the buttons");
    format!("Shown in full because it {reason}.")
}

// Rows end at a space where they can, so that a cut word does not pass for two.
fn split(text: &str, columns: usize, most: usize) -> Option<Vec<String>> {
    if !text.bytes().all(|b| matches!(b, b' '..=b'~')) {
        return None;
    }
    let (mut rows, mut rest) = (Vec::new(), text);
    loop {
        let end = if rest.len() <= columns {
            rest.len()
        } else {
            rest[..columns].rfind(' ').map_or(columns, |at| at + 1)
        };
        rows.push(rest[..end].to_owned());
        rest = &rest[end..];
        if rest.is_empty() {
            return Some(rows);
        }
        if rows.len() == most {
            return None;
        }
    }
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

/// Whether a press that `began` then can answer what is on screen `since` then.
/// Whatever starts the time again also ends each press that is down.
pub fn counts(began: Instant, since: Instant) -> bool {
    began.saturating_duration_since(since) >= READ
}

/// Where the text of a question and its buttons are drawn, in whole pixels.
#[derive(Default)]
pub struct Place([Vec<[i32; 4]>; 2]);

#[derive(Clone, Copy)]
pub enum Part {
    Text,
    Buttons,
}

impl Place {
    /// Notes where a part is drawn now, and says whether that was elsewhere
    /// before. Buttons that move can come under a pointer that clicks already.
    pub fn moved(&mut self, part: Part, items: &[Bounds<Pixels>]) -> bool {
        let whole = |it: &Bounds<Pixels>| {
            let (at, size) = (it.origin, it.size);
            [at.x, at.y, size.width, size.height].map(|side| f32::from(side).round() as i32)
        };
        let place = &mut self.0[part as usize];
        let before = std::mem::replace(place, items.iter().map(whole).collect());
        !before.is_empty() && before != *place
    }
}

/// The request whose full text is on screen in the front window, and since when.
pub struct Shown {
    turn: u64,
    request: u64,
    text: String,
    place: Place,
    since: Instant,
    /// The button that approves it was drawn as one that takes a press.
    pub ready: bool,
    /// Whether a Tab moved nothing since the keyboard moved last.
    pub skipped: bool,
}

impl Shown {
    /// Keeps the time while the same text of the same request stays there.
    pub fn note(slot: &mut Option<Self>, now: Option<(u64, u64, String)>, at: Instant) {
        let same = slot
            .as_ref()
            .zip(now.as_ref())
            .is_some_and(|(s, now)| (s.turn, s.request, &s.text) == (now.0, now.1, &now.2));
        if !same {
            *slot = now.map(|(turn, request, text)| Self {
                turn,
                request,
                text,
                place: Place::default(),
                since: at,
                ready: false,
                skipped: false,
            });
        }
    }

    /// Starts the time again when a part of it is drawn in another place, and
    /// says whether the button has to be drawn again for that.
    pub fn placed(&mut self, part: Part, items: &[Bounds<Pixels>], at: Instant) -> bool {
        let moved = self.place.moved(part, items);
        if moved {
            self.since = at;
        }
        moved && std::mem::take(&mut self.ready)
    }

    /// Starts the time again, because the keyboard may not be where somebody who
    /// counts the presses of Tab expects it.
    pub fn count_again(&mut self, skipped: bool, at: Instant) {
        (self.since, self.ready, self.skipped) = (at, false, skipped);
    }

    /// Whether the button has to be drawn again, now that it counts.
    pub fn ripens(&mut self, at: Instant) -> bool {
        let before = self.ready;
        self.ready = at - self.since >= READ;
        self.ready && !before
    }

    /// Whether this request had been on screen long enough to approve.
    pub fn read(&self, turn: u64, request: u64, at: Instant) -> bool {
        (self.turn, self.request) == (turn, request) && counts(at, self.since)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, px, size};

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

        let words = "cargo test --locked --workspace --message-format short > result.txt";
        let rows = shown(&command(words), 24).unwrap().rows;
        assert_eq!(
            rows,
            [
                "cargo test --locked ",
                "--workspace ",
                "--message-format short ",
                "> result.txt"
            ]
        );
        let long = "a".repeat(40 * COMMAND_ROWS);
        let card = shown(&command(&long), 40).unwrap();
        assert!(card.rows.iter().all(|row| row.len() <= 40));
        assert_eq!(card.rows.concat(), long, "a part is missing");
        assert_eq!(shown(&command(&format!("{long}x")), 40), None);
    }

    #[test]
    fn a_line_that_wraps_is_heard_as_one() {
        let long = "cargo test --locked --workspace --message-format short";
        let card = shown(&command(long), 24).unwrap();
        assert!(card.rows.len() > 1);
        assert!(card.heard().ends_with(long), "{}", card.heard());
        let path = format!("{}/a.txt", "deep".repeat(8));
        let text = format!("--- a/{path}\n+++ b/{path}\n@@ -1 +1 @@\n-a\n+\tb\n");
        let card = shown(&Review::sample(&path, &text), 24).unwrap();
        let whole = format!("once. {path} @@ -1 +1 @@\n-a\n+\tb");
        assert!(card.heard().ends_with(&whole), "{}", card.heard());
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
    fn a_command_that_may_run_another_needs_the_full_view() {
        for line in [
            "cargo test && echo done > result.txt",
            "ls & rm a.txt",
            "ls;rm a.txt",
            "ls | sh",
            "echo `rm a.txt`",
            "echo $(rm a.txt)",
            "diff <(ls) a.txt",
            "ls >(sh)",
        ] {
            assert_eq!(shown(&command(line), 80), None, "{line}");
            let why = why(&command(line));
            assert!(why.contains("more than one command"), "{line}: {why}");
        }
        // Spaces can push the end of a command out of sight.
        assert_eq!(shown(&command("ls  a.txt"), 80), None);
        assert!(why(&command("ls  a.txt")).contains("spaces"));
        assert!(why(&command("ls caf\u{e9}")).contains("ASCII"));
        assert!(why(&command(&"a".repeat(4096))).contains("fit"));
        assert!(shown(&command("ls (a) $HOME < b > c"), 80).is_some());

        // A change is text, so these are nothing special in it.
        let text = "--- a/a.txt\n+++ b/a.txt\n@@ -0,0 +1 @@\n+ls  a && b\n";
        assert!(shown(&Review::sample("a.txt", text), 80).is_some());
        let text = text.replace("ls", "\u{430}");
        assert!(why(&Review::sample("a.txt", &text)).contains("ASCII"));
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

    // This checks the timer once it receives a stamp. It cannot tell if
    // the view left a field out when assembling that stamp in ui.rs.
    #[test]
    fn a_change_at_699_ms_needs_another_700_ms_to_read() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let first = "false\nshore\nwave.txt\n+low";
        for (turn, request, text) in [
            (2, 1, first),
            (1, 2, first),
            (1, 1, "true\nshore\nwave.txt\n+low"),
            (1, 1, "false\ninlet/shore\nwave.txt\n+low"),
            (1, 1, "false\nshore\ntide.txt\n+low"),
            (1, 1, "false\nshore\nwave.txt\n+high"),
        ] {
            let mut slot = None;
            Shown::note(&mut slot, Some((1, 1, first.into())), start);
            assert!(!slot.as_ref().unwrap().read(1, 1, at(699)));
            Shown::note(&mut slot, Some((turn, request, text.into())), at(699));
            let mut shown = slot.unwrap();
            for ms in [700, 1398] {
                assert!(!shown.ripens(at(ms)), "ready at {ms} ms for {text}");
                assert!(
                    !shown.read(turn, request, at(ms)),
                    "accepted at {ms} ms for {text}"
                );
            }
            assert!(shown.ripens(at(1399)));
            assert!(shown.read(turn, request, at(1399)));
        }
    }

    #[test]
    fn a_click_counts_only_once_the_text_has_been_on_screen() {
        let start = Instant::now();
        let mut shown = None;
        let text = |turn, request, text: &str| Some((turn, request, text.to_owned()));
        Shown::note(&mut shown, text(3, 1, "shore ls"), start);
        let read = |shown: &Option<Shown>, turn, request, after: Duration| {
            shown
                .as_ref()
                .is_some_and(|s| s.read(turn, request, start + after))
        };
        assert!(!read(&shown, 3, 1, READ / 2), "a double click approved it");
        Shown::note(&mut shown, text(3, 1, "shore ls"), start + READ / 2);
        assert!(read(&shown, 3, 1, READ));
        assert!(!read(&shown, 3, 2, READ) && !read(&shown, 4, 1, READ));
        let drawn = shown.as_mut().unwrap();
        assert!(!drawn.ripens(start + READ / 2) && !drawn.ready);
        assert!(drawn.ripens(start + READ) && drawn.ready);
        assert!(!drawn.ripens(start + READ), "it was drawn already");
        // A Tab that moved nothing, and the next one that moves.
        let mut from = start + READ * 2;
        for skipped in [true, false] {
            drawn.count_again(skipped, from);
            assert!(!drawn.ready && drawn.skipped == skipped);
            let soon = from + READ - Duration::from_millis(1);
            assert!(!drawn.ripens(soon), "approved too early");
            from += READ;
            assert!(drawn.ripens(from), "the time did not end");
        }

        // Another question, text, folder or turn starts again.
        for next in [
            (3, 2, "shore ls"),
            (3, 2, "shore ls -a"),
            (3, 2, "reef ls -a"),
            (4, 2, "reef ls -a"),
        ] {
            Shown::note(&mut shown, text(next.0, next.1, next.2), start + READ);
            assert!(!shown.as_ref().unwrap().ready);
            assert!(!read(&shown, next.0, next.1, READ + READ / 2), "{next:?}");
        }
        // What left the screen, or the front window, has to be read again.
        Shown::note(&mut shown, None, start + READ);
        assert!(shown.is_none());
        Shown::note(&mut shown, text(4, 2, "reef ls -a"), start + READ * 2);
        assert!(!read(&shown, 4, 2, READ * 2 + READ / 2));
    }

    #[test]
    fn a_question_that_moves_has_to_stand_still_again() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let button =
            |x: f32, width: f32| Bounds::new(point(px(x), px(600.)), size(px(width), px(32.)));
        let mut slot = None;
        Shown::note(&mut slot, Some((1, 1, "ls".into())), start);
        let mut shown = slot.unwrap();
        let text = [button(20., 400.)];
        assert!(
            !shown.placed(Part::Text, &text, at(5)),
            "it was nowhere before"
        );
        assert!(!shown.placed(Part::Buttons, &[button(300., 90.)], at(5)));
        assert!(shown.ripens(at(700)) && shown.read(1, 1, at(700)));

        // The same place, also a part of a pixel beside it, changes nothing.
        for x in [300., 300.4, 299.6] {
            assert!(!shown.placed(Part::Buttons, &[button(x, 90.)], at(800)));
            assert!(!shown.placed(Part::Text, &text, at(800)));
            assert!(shown.ready && shown.read(1, 1, at(800)), "at {x}");
        }
        // Another place, size or number does. A button that counted is drawn
        // again, and a press that is down already is none for this place.
        let changes = [
            vec![button(301., 90.)],
            vec![button(301., 120.)],
            vec![button(301., 120.), button(430., 90.)],
        ];
        for (n, buttons) in (1u64..).zip(changes) {
            let moved = n * 1000;
            assert!(
                shown.placed(Part::Buttons, &buttons, at(moved)),
                "change {n}"
            );
            assert!(!shown.ready && !shown.read(1, 1, at(moved)));
            assert!(!shown.ripens(at(moved + 699)) && !shown.read(1, 1, at(moved + 699)));
            assert!(shown.ripens(at(moved + 700)) && shown.read(1, 1, at(moved + 700)));
        }
        // So does a row in the text or above it, and one that comes within the
        // time never shortens it.
        assert!(shown.placed(Part::Text, &[button(20., 300.)], at(4000)));
        let again = shown.placed(Part::Text, &[button(20., 200.)], at(4500));
        assert!(!again, "it was drawn as not ready already");
        assert!(!shown.read(1, 1, at(4700)) && !shown.read(1, 1, at(5199)));
        assert!(shown.read(1, 1, at(5200)));
        // It says nothing about a Tab that moved nothing.
        shown.count_again(true, at(6000));
        shown.placed(Part::Text, &text, at(6500));
        assert!(shown.skipped && !shown.read(1, 1, at(7199)));
        assert!(shown.read(1, 1, at(7200)));
    }
}
