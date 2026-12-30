// Read a long patch one page at a time and keep the reader's place when the
// comparison is refreshed. A file whose pages can all be read in full can be
// staged and committed. A draft takes only a patch that fits on one page.
use super::navigation::{Numbers, Row, resumed};
use super::{Change, PREVIEW_LINES, PREVIEW_WIDTH, Reference, Scope, Snapshot};
use crate::Project;
use std::sync::Arc;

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
    digest: String,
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
            digest: crate::drafts::fingerprint(patch.as_bytes()),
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

// A refresh can move a file in the list or change its patch, so a place
// names the exact text being read instead of a row.
#[derive(Clone, PartialEq, Eq)]
pub struct Place {
    scope: Scope,
    reference: Option<Arc<Reference>>,
    path: String,
    digest: String,
    page: usize,
}

impl Place {
    fn shows(&self, file: &Change) -> bool {
        self.page < file.pages.count() && self.path == file.path && self.digest == file.pages.digest
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct PageTarget {
    owner: usize,
    place: Place,
}

#[cfg(test)]
impl PageTarget {
    pub fn sample() -> Self {
        Self {
            owner: 1,
            place: Place {
                scope: Scope::All,
                reference: None,
                path: "wave.txt".into(),
                digest: String::new(),
                page: 1,
            },
        }
    }
}

impl Project {
    fn place_at(&self, page: usize) -> Option<Place> {
        let file = self.open_patch()?;
        (page < file.pages.count()).then(|| Place {
            scope: self.change_scope,
            reference: self.reference.clone(),
            path: file.path.clone(),
            digest: file.pages.digest.clone(),
            page,
        })
    }

    fn accepts_place(&self, at: &Place) -> bool {
        at.scope == self.change_scope && at.reference == self.reference
    }

    pub fn toggle_patch(&mut self, file: usize) {
        let Some(Ok(snapshot)) = &self.snapshot else {
            return;
        };
        // A late click must not open a file in the comparison being read.
        if self.comparing || file >= snapshot.files.len() {
            return;
        }
        self.settling = None;
        self.patch = (self.patch != Some(file)).then_some(file);
        self.place = self.place_at(0);
    }

    pub fn patch_page(&self) -> usize {
        match (self.open_patch(), &self.place) {
            (Some(file), Some(at)) if self.accepts_place(at) && at.shows(file) => at.page,
            _ => 0,
        }
    }

    pub fn page_target(&self, owner: usize, page: usize) -> Option<PageTarget> {
        let place = self.place_at(page)?;
        (page != self.patch_page()).then_some(PageTarget { owner, place })
    }

    pub fn turn_page(&mut self, owner: usize, target: &PageTarget) -> bool {
        let place = &target.place;
        if target.owner != owner || self.place_at(place.page).as_ref() != Some(place) {
            return false;
        }
        self.place = Some(place.clone());
        true
    }

    /// Shows a finished comparison. The open file stays open only if it still
    /// has the same patch. Any other patch waits to be opened.
    pub fn finish_comparison(&mut self, result: Result<Snapshot, &'static str>) {
        self.comparing = false;
        self.patch = match (&result, &self.place) {
            (Ok(snapshot), Some(at)) if self.accepts_place(at) => {
                snapshot.files.iter().position(|file| at.shows(file))
            }
            _ => None,
        };
        if self.patch.is_none() {
            self.place = None;
        }
        self.snapshot = Some(result);
    }

    /// Puts a newer comparison in place of the one on screen, which keeps the
    /// rows a person sees where they are. A patch that is being read stays as
    /// it is if the file changed again or the comparison failed, and says so.
    pub fn refresh_comparison(&mut self, result: Result<Snapshot, &'static str>) {
        let reading = self.place.as_ref().filter(|_| self.patch.is_some());
        let keep = match (&self.snapshot, &result) {
            (_, Ok(next)) => {
                reading.is_some_and(|at| !next.files.iter().any(|file| at.shows(file)))
            }
            (shown, Err(_)) => matches!(shown, Some(Ok(_))),
        };
        let seen = self.rows_on_screen();
        let held = if keep {
            self.stale = true;
            seen.first().map(|&row| (row, row))
        } else {
            let held = match (&self.snapshot, &result) {
                (Some(Ok(shown)), Ok(next)) => seen.iter().find_map(|&row| {
                    let name = |file: &Change| (file.path.clone(), file.kind.word());
                    let file = name(shown.files.get(row)?);
                    Some((row, next.files.iter().position(|f| name(f) == file)?))
                }),
                _ => None,
            };
            self.finish_comparison(result);
            held
        };
        if let Some((from, to)) = held {
            self.hold_row(from, to);
        }
    }
}

#[cfg(test)]
pub(crate) fn long_snapshot(held: bool) -> Snapshot {
    let text: String = (1..=900).map(|n| format!("line {n}\n")).collect();
    let (added, removed, patch) = super::diff("", &text);
    let mut pages = Pages::new(&patch);
    if held {
        pages.hold();
    }
    Snapshot {
        files: vec![Change {
            kind: super::Kind::Changed,
            stamp: Some("fixture".into()),
            path: "long.txt".into(),
            added,
            removed,
            pages,
            patch,
        }],
        ..Snapshot::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::changes::tests::{Repo, find};
    use crate::changes::{
        Change, CommentTarget, Kind, Reference, Scope, Snapshot, branches, diff, inspect_scope,
        inspect_since, numbered,
    };
    use crate::project::{Dock, Project};
    use std::sync::Arc;

    fn lines(count: usize) -> String {
        (1..=count).map(|n| format!("line {n}\n")).collect()
    }
    fn added(count: usize) -> String {
        diff("", &lines(count)).2
    }
    fn change(path: &str, patch: String) -> Change {
        Change {
            kind: Kind::Changed,
            stamp: None,
            path: path.into(),
            added: 1,
            removed: 0,
            pages: Pages::new(&patch),
            patch,
        }
    }
    fn snapshot(files: Vec<Change>) -> Snapshot {
        Snapshot {
            files,
            ..Snapshot::default()
        }
    }
    fn reviewing(files: Vec<Change>) -> Project {
        let mut p = Project::open(&crate::project::fixture()).unwrap();
        p.dock = Some(Dock::Changes);
        p.change_scope = Scope::Unstaged;
        p.snapshot = Some(Ok(snapshot(files)));
        p
    }
    fn turn(p: &mut Project, page: usize) {
        let target = p.page_target(1, page).unwrap();
        assert!(p.turn_page(1, &target));
        assert_eq!(p.patch_page(), page);
    }
    fn comments(p: &Project) -> Vec<CommentTarget> {
        let file = &p.snapshot.as_ref().unwrap().as_ref().unwrap().files[p.patch.unwrap()];
        numbered(&file.patch)
            .enumerate()
            .filter_map(|(n, row)| p.comment_target(1, n, &row))
            .collect()
    }
    fn branch(name: &str) -> Arc<Reference> {
        Arc::new(Reference::Branch(branches::Branch {
            name: name.into(),
            head: "a".repeat(40),
        }))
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
        use crate::changes::{history, lines::tests as made};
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

    #[test]
    fn reading_on_moves_line_comments_and_keeps_whole_file_actions() {
        let mut p = reviewing(vec![change("long.txt", added(900))]);
        p.toggle_patch(0);
        let first = comments(&p);
        assert_eq!(first.len(), PREVIEW_LINES - 1);
        for page in [1, 2] {
            turn(&mut p, page);
            let shown = comments(&p);
            let start = page * PREVIEW_LINES;
            assert_eq!(shown.len(), (901 - start).min(PREVIEW_LINES));
            assert_eq!(
                shown[0].label(),
                format!("Comment on added line {start} of long.txt")
            );
            assert!(
                p.comment_context(1, &shown[0])
                    .unwrap()
                    .contains(&format!("\nline {start}\n"))
            );
            assert!(p.comment_context(1, &first[0]).is_err());
            assert!(p.patch_target(1).is_none() && p.index_target(1).is_some());
            p.change_scope = Scope::Staged;
            assert!(p.index_target(1).is_some() && p.commit_target(1).is_some());
            p.change_scope = Scope::Unstaged;
        }
        turn(&mut p, 0);
        assert!(p.comment_context(1, &first[0]).is_ok());
    }

    #[test]
    fn a_page_choice_applies_only_to_the_patch_it_was_offered_for() {
        let mut p = reviewing(vec![
            change("long.txt", added(900)),
            change("next.txt", added(900)),
        ]);
        p.toggle_patch(0);
        for unreachable in [0, 3, usize::MAX] {
            assert!(p.page_target(1, unreachable).is_none());
        }
        let target = p.page_target(1, 1).unwrap();
        let refused = |p: &mut Project| {
            assert!(!p.turn_page(1, &target));
            assert_eq!(p.patch_page(), 0);
        };
        assert!(!p.turn_page(2, &target));
        p.comparing = true;
        refused(&mut p);
        p.comparing = false;
        p.dock = None;
        refused(&mut p);
        p.dock = Some(Dock::Changes);
        p.change_scope = Scope::Staged;
        refused(&mut p);
        p.change_scope = Scope::Unstaged;
        p.reference = Some(branch("other"));
        refused(&mut p);
        p.reference = None;
        p.toggle_patch(1);
        refused(&mut p);
        p.toggle_patch(1);
        refused(&mut p);
        p.toggle_patch(0);
        let current = p
            .snapshot
            .replace(Ok(snapshot(vec![change("long.txt", added(901))])));
        refused(&mut p);
        p.snapshot = current;
        // An outdated patch can still be read, but not quoted.
        p.stale = true;
        assert!(p.turn_page(1, &target));
        assert_eq!(p.patch_page(), 1);
        assert!(comments(&p).is_empty());
    }

    #[test]
    fn opening_a_patch_starts_at_its_first_page_and_ignores_a_late_click() {
        let files = || {
            vec![
                change("long.txt", added(900)),
                change("next.txt", added(900)),
            ]
        };
        let mut p = reviewing(files());
        p.toggle_patch(0);
        turn(&mut p, 2);
        p.toggle_patch(1);
        assert_eq!((p.patch, p.patch_page()), (Some(1), 0));
        turn(&mut p, 1);
        p.toggle_patch(1);
        assert_eq!((p.patch, p.patch_page()), (None, 0));
        p.toggle_patch(1);
        assert_eq!((p.patch, p.patch_page()), (Some(1), 0));
        p.toggle_patch(2);
        assert_eq!(p.patch, Some(1));
        p.patch = None;
        p.comparing = true;
        p.toggle_patch(0);
        assert_eq!(p.patch, None);
    }

    fn refresh(p: &mut Project, result: Result<Snapshot, &'static str>) {
        p.comparing = true;
        p.patch = None;
        p.stale = false;
        p.finish_comparison(result);
        assert!(!p.comparing);
    }

    #[test]
    fn refreshing_keeps_the_same_patch_and_page_when_the_file_moves() {
        let mut p = reviewing(vec![change("long.txt", added(900))]);
        p.toggle_patch(0);
        turn(&mut p, 2);
        let comment = comments(&p).pop().unwrap();
        for before in [1, 3, 0] {
            let mut files: Vec<_> = (0..before)
                .map(|n| change(&format!("earlier-{n}.txt"), added(900)))
                .collect();
            files.push(change("long.txt", added(900)));
            refresh(&mut p, Ok(snapshot(files)));
            assert_eq!((p.patch, p.patch_page()), (Some(before), 2));
            assert!(p.comment_context(1, &comment).is_ok());
        }
    }

    #[test]
    fn a_refresh_by_itself_never_takes_away_the_patch_being_read() {
        let list = |files: &[(&str, usize)]| {
            let files = files.iter().map(|(name, n)| change(name, added(*n)));
            Ok(snapshot(files.collect()))
        };
        let shown = |p: &Project| {
            let files = &p.snapshot.as_ref().unwrap().as_ref().unwrap().files;
            files.iter().map(|f| f.path.clone()).collect::<Vec<_>>()
        };
        let mut p = reviewing(vec![change("long.txt", added(900))]);
        p.toggle_patch(0);
        turn(&mut p, 2);
        p.refresh_comparison(list(&[("early.txt", 1), ("long.txt", 900)]));
        assert_eq!((p.patch, p.patch_page(), p.stale), (Some(1), 2, false));
        assert!(!comments(&p).is_empty());
        for result in [
            list(&[("long.txt", 901), ("next.txt", 1)]),
            list(&[("next.txt", 1)]),
            Err("Git took too long to respond."),
        ] {
            p.stale = false;
            p.refresh_comparison(result);
            assert_eq!(shown(&p), ["early.txt", "long.txt"]);
            assert_eq!((p.patch, p.patch_page()), (Some(1), 2));
            // It can still be read, but not used.
            assert!(p.stale && comments(&p).is_empty());
        }
        p.toggle_patch(1);
        p.stale = false;
        p.refresh_comparison(list(&[("long.txt", 901), ("next.txt", 1)]));
        assert_eq!(shown(&p), ["long.txt", "next.txt"]);
        assert_eq!((p.patch, p.stale), (None, false));
        p.refresh_comparison(Err("Git took too long to respond."));
        assert!(p.stale && shown(&p).len() == 2);
    }

    #[test]
    fn refreshing_closes_a_patch_that_changed_or_left_the_comparison() {
        let held = || {
            let mut file = change("long.txt", added(900));
            file.pages.hold();
            file
        };
        type Arrange = fn(&mut Project);
        let cases: [(Result<Snapshot, &'static str>, Arrange); 7] = [
            (Ok(snapshot(vec![change("long.txt", added(901))])), |_| {}),
            (Ok(snapshot(vec![change("moved.txt", added(900))])), |_| {}),
            (Ok(snapshot(vec![held()])), |_| {}),
            (Ok(snapshot(Vec::new())), |_| {}),
            (Err("Git is not available."), |_| {}),
            (
                Ok(snapshot(vec![change("long.txt", added(900))])),
                |p: &mut Project| p.change_scope = Scope::Staged,
            ),
            (
                Ok(snapshot(vec![change("long.txt", added(900))])),
                |p: &mut Project| p.reference = Some(branch("other")),
            ),
        ];
        for (result, arrange) in cases {
            let mut p = reviewing(vec![change("long.txt", added(900))]);
            p.toggle_patch(0);
            turn(&mut p, 2);
            arrange(&mut p);
            refresh(&mut p, result);
            assert_eq!((p.patch, p.patch_page()), (None, 0));
            // Nothing returns to the old page later without being opened.
            p.change_scope = Scope::Unstaged;
            p.reference = None;
            refresh(&mut p, Ok(snapshot(vec![change("long.txt", added(900))])));
            assert_eq!((p.patch, p.patch_page()), (None, 0));
        }
    }
}
