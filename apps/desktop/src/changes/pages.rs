// Read a long patch one page at a time. A file whose pages can all be read in
// full can be staged and committed. A draft takes only a patch that fits on
// one page.
use super::rows::{Numbers, Row, resumed};
use super::{Change, PREVIEW_LINES, PREVIEW_WIDTH};

// Where a page begins in the patch, with the line numbers it continues from.
#[derive(Clone, Copy, Default)]
struct Start {
    at: usize,
    numbers: Numbers,
}

// Built once with the comparison, away from the window. Drawing a page can
// then begin at its first line without reading the patch above it.
pub struct Pages {
    rows: usize,
    later: Vec<Start>,
    held: bool,
    wide: bool,
    pub(super) digest: String,
}

impl Pages {
    pub fn new(patch: &str) -> Self {
        let mut next = Start::default();
        let (mut rows, mut later, mut wide) = (0, Vec::new(), false);
        for line in patch.split_inclusive('\n') {
            if rows > 0 && rows % PREVIEW_LINES == 0 {
                later.push(next);
            }
            next.numbers.row(line);
            wide |= line.lines().any(|text| text.len() > PREVIEW_WIDTH);
            next.at += line.len();
            rows += 1;
        }
        Self {
            rows,
            later,
            held: false,
            wide,
            digest: axio_files::digest::fingerprint(patch.as_bytes()),
        }
    }

    /// Leaves only the first page, for a file that may contain credentials.
    pub fn hold(&mut self) {
        self.later.clear();
        self.held = true;
    }

    pub fn held(&self) -> bool {
        self.held
    }

    /// Whether a line is too long to be drawn whole.
    pub fn wide(&self) -> bool {
        self.wide
    }

    /// Names the exact patch these pages were built from.
    pub fn digest(&self) -> &str {
        &self.digest
    }

    pub fn count(&self) -> usize {
        self.later.len() + 1
    }

    /// The rows of one page, each with its position in the whole patch.
    pub fn view<'a>(&self, patch: &'a str, page: usize) -> impl Iterator<Item = (usize, Row<'a>)> {
        let start = match page.checked_sub(1) {
            None => Some(Start::default()),
            Some(later) => self.later.get(later).copied(),
        };
        let (text, numbers) = start
            .and_then(|s| Some((patch.get(s.at..)?, s.numbers)))
            .unwrap_or_default();
        let first = page.saturating_mul(PREVIEW_LINES);
        resumed(text, numbers)
            .take(PREVIEW_LINES)
            .enumerate()
            .map(move |(n, row)| (first + n, row))
    }

    pub fn summary(&self, page: usize) -> Option<String> {
        if self.held {
            return Some(format!(
                "Showing the first {PREVIEW_LINES} of {} patch lines. This file may contain credentials, so Axio keeps the rest hidden.",
                self.rows
            ));
        }
        let first = page * PREVIEW_LINES;
        (self.count() > 1).then(|| {
            format!(
                "Patch lines {}–{} of {} · page {} of {}",
                first + 1,
                (first + PREVIEW_LINES).min(self.rows),
                self.rows,
                page + 1,
                self.count()
            )
        })
    }
}

impl Change {
    /// Every row a reader can page to. Held rows stay out of searches too.
    pub fn readable(&self) -> impl Iterator<Item = Row<'_>> {
        (0..self.pages.count())
            .flat_map(|page| self.pages.view(&self.patch, page))
            .map(|(_, row)| row)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::changes::tests::{Repo, find};
    use crate::changes::{Scope, Snapshot, branches, diff, inspect_scope, inspect_since, numbered};

    fn lines(count: usize) -> String {
        (1..=count).map(|n| format!("line {n}\n")).collect()
    }
    fn added(count: usize) -> String {
        diff("", &lines(count)).2
    }

    #[test]
    fn later_pages_reach_every_row_with_its_own_line_numbers() {
        let old = lines(1500);
        let sparse: String = (1..=1500)
            .map(|n| match n % 10 {
                0 => format!("edited {n} 🪸\r\n"),
                _ => format!("line {n}\n"),
            })
            .collect();
        for (patch, count) in [
            (diff(&old, &sparse).2, 4),
            (diff(&lines(700), "").2, 2),
            (diff("", format!("{}\n\n終", lines(900)).as_str()).2, 3),
        ] {
            let all: Vec<_> = numbered(&patch).map(|r| (r.old, r.new, r.text)).collect();
            let pages = Pages::new(&patch);
            assert_eq!(pages.count(), count);
            let mut read = Vec::new();
            for page in 0..pages.count() {
                let shown: Vec<_> = pages.view(&patch, page).collect();
                assert!(shown.len() <= PREVIEW_LINES);
                assert!(shown.len() == PREVIEW_LINES || page + 1 == pages.count());
                for (n, row) in shown {
                    assert_eq!(n, read.len());
                    read.push((row.old, row.new, row.text));
                }
            }
            assert_eq!(read, all);
            assert_eq!(pages.view(&patch, count).count(), 0);
        }
    }

    #[test]
    fn every_view_of_a_long_changed_file_agrees() {
        use crate::changes::{history, made};
        let repo = Repo::new();
        let mut dice = made::Dice(0x7368_6f72);
        let old = made::source(&mut dice, 3000);
        let new = made::edited(&mut dice, &old, 45);
        repo.write("tide.rs", &old.concat());
        repo.commit();
        repo.git(&["branch", "start"]);
        repo.write("tide.rs", &new.concat());
        let counts = repo.git(&["diff", "--numstat"]);
        let check = |snap: Snapshot| {
            let file = find(&snap, "tide.rs");
            let shown = format!("{}\t{}\ttide.rs", file.added, file.removed);
            assert_eq!(shown, counts.trim_end());
            assert!(file.pages.count() > 1);
            // Jump to line, search and comments all read these rows.
            let (mut added, mut removed) = (0, 0);
            for row in file.readable() {
                let text = row.text.get(1..).unwrap_or_default();
                if let Some(line) = row.new {
                    assert_eq!(new[line - 1].trim_end_matches('\n'), text);
                }
                if let Some(line) = row.old {
                    assert_eq!(old[line - 1].trim_end_matches('\n'), text);
                }
                added += usize::from(row.new.is_some() && row.old.is_none());
                removed += usize::from(row.old.is_some() && row.new.is_none());
            }
            assert_eq!((added, removed), (file.added, file.removed));
        };
        for scope in [Scope::All, Scope::Tracked, Scope::Unstaged] {
            check(inspect_scope(&repo.0, scope).unwrap());
        }
        repo.git(&["add", "-A"]);
        check(inspect_scope(&repo.0, Scope::Staged).unwrap());
        repo.commit();
        let start = branches::list(&repo.0).unwrap();
        let start = start.iter().find(|b| b.name == "start").unwrap();
        check(inspect_since(&repo.0, start).unwrap());
        let commits = history::list(&repo.0).unwrap();
        check(history::inspect(&repo.0, &commits[0]).unwrap());
    }

    #[test]
    fn a_full_page_has_no_empty_continuation() {
        for (patch, count, last) in [
            (String::new(), 1, 0),
            ("Not shown: binary or non-UTF-8 file.".into(), 1, 1),
            (added(PREVIEW_LINES - 1), 1, PREVIEW_LINES),
            (added(PREVIEW_LINES), 2, 1),
        ] {
            let pages = Pages::new(&patch);
            assert_eq!(pages.count(), count);
            assert_eq!(pages.view(&patch, count - 1).count(), last);
            assert_eq!(pages.summary(0).is_some(), count > 1);
        }
    }

    #[test]
    fn a_partial_preview_says_where_it_is_and_what_is_missing() {
        let mut pages = Pages::new(&added(900));
        assert_eq!(
            pages.summary(0).unwrap(),
            "Patch lines 1–400 of 901 · page 1 of 3"
        );
        assert_eq!(
            pages.summary(2).unwrap(),
            "Patch lines 801–901 of 901 · page 3 of 3"
        );
        pages.hold();
        assert_eq!(
            pages.summary(0).unwrap(),
            "Showing the first 400 of 901 patch lines. This file may contain credentials, so Axio keeps the rest hidden."
        );
    }

    #[test]
    fn later_lines_stay_hidden_when_either_version_may_hold_credentials() {
        let repo = Repo::new();
        let names = ["added.txt", "far.txt", "plain.txt", "removed.txt"];
        let secret = "password=synthetic\n";
        let context = "same\n".repeat(20);
        for (name, text) in [
            ("added.txt", lines(900)),
            ("far.txt", format!("{secret}{context}{}", lines(900))),
            ("plain.txt", lines(900)),
            ("removed.txt", format!("{}{secret}", lines(900))),
        ] {
            repo.write(name, &text);
        }
        repo.commit();
        repo.git(&["branch", "start"]);
        let next = lines(900).replace("line", "edited");
        for (name, text) in [
            ("added.txt", format!("{next}{secret}")),
            ("far.txt", format!("{secret}{context}{next}")),
            ("plain.txt", next.clone()),
            ("removed.txt", next.clone()),
        ] {
            repo.write(name, &text);
        }
        let check = |snap: Snapshot| {
            assert_eq!(crate::changes::tests::paths(&snap), names);
            for name in names {
                let file = find(&snap, name);
                assert!(file.added >= 900 && numbered(&file.patch).count() > 1800);
                assert_eq!(file.pages.view(&file.patch, 0).count(), PREVIEW_LINES);
                if name == "plain.txt" {
                    assert_eq!(file.pages.count(), 5);
                    continue;
                }
                assert_eq!(file.pages.count(), 1, "{name}");
                assert_eq!(file.pages.view(&file.patch, 1).count(), 0, "{name}");
                assert!(file.pages.summary(0).unwrap().contains("credentials"));
            }
            assert!(!find(&snap, "far.txt").patch.contains("password"));
        };
        check(inspect_scope(&repo.0, Scope::Tracked).unwrap());
        check(inspect_scope(&repo.0, Scope::Unstaged).unwrap());
        repo.git(&["add", "-A"]);
        check(inspect_scope(&repo.0, Scope::Staged).unwrap());
        repo.commit();
        let start = branches::list(&repo.0).unwrap();
        let start = start.iter().find(|b| b.name == "start").unwrap();
        check(inspect_since(&repo.0, start).unwrap());
    }
}
