// Keep the reader's place in a long patch when the comparison is refreshed.
#[cfg(test)]
use super::Pages;
use super::{Change, Reference, Scope, Snapshot};
use crate::Project;
use std::sync::Arc;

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
            scope: self.changes.scope,
            reference: self.changes.reference.clone(),
            path: file.path.clone(),
            digest: file.pages.digest.clone(),
            page,
        })
    }

    fn accepts_place(&self, at: &Place) -> bool {
        at.scope == self.changes.scope && at.reference == self.changes.reference
    }

    pub fn toggle_patch(&mut self, file: usize) {
        let Some(Ok(snapshot)) = &self.changes.snapshot else {
            return;
        };
        // A late click must not open a file in the comparison being read.
        if self.changes.comparing || file >= snapshot.files.len() {
            return;
        }
        self.changes.settling = None;
        self.changes.patch = (self.changes.patch != Some(file)).then_some(file);
        self.changes.place = self.place_at(0);
    }

    pub fn patch_page(&self) -> usize {
        match (self.open_patch(), &self.changes.place) {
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
        self.changes.place = Some(place.clone());
        true
    }

    /// Shows a finished comparison. The open file stays open only if it still
    /// has the same patch. Any other patch waits to be opened.
    pub fn finish_comparison(&mut self, result: Result<Snapshot, &'static str>) {
        self.changes.comparing = false;
        self.changes.patch = match (&result, &self.changes.place) {
            (Ok(snapshot), Some(at)) if self.accepts_place(at) => {
                snapshot.files.iter().position(|file| at.shows(file))
            }
            _ => None,
        };
        if self.changes.patch.is_none() {
            self.changes.place = None;
        }
        self.changes.snapshot = Some(result);
    }

    /// Puts a newer comparison in place of the one on screen, which keeps the
    /// rows a person sees where they are. A patch that is being read stays as
    /// it is if the file changed again or the comparison failed, and says so.
    pub fn refresh_comparison(&mut self, result: Result<Snapshot, &'static str>) {
        let reading = self
            .changes
            .place
            .as_ref()
            .filter(|_| self.changes.patch.is_some());
        let keep = match (&self.changes.snapshot, &result) {
            (_, Ok(next)) => {
                reading.is_some_and(|at| !next.files.iter().any(|file| at.shows(file)))
            }
            (shown, Err(_)) => matches!(shown, Some(Ok(_))),
        };
        let seen = self.rows_on_screen();
        let held = if keep {
            self.changes.stale = true;
            seen.first().map(|&row| (row, row))
        } else {
            let held = match (&self.changes.snapshot, &result) {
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
    use crate::changes::{Change, CommentTarget, Kind, PREVIEW_LINES, branches, diff, numbered};
    use crate::project::Dock;

    fn added(count: usize) -> String {
        let lines: String = (1..=count).map(|n| format!("line {n}\n")).collect();
        diff("", &lines).2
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
        p.changes.scope = Scope::Unstaged;
        p.changes.snapshot = Some(Ok(snapshot(files)));
        p
    }

    fn turn(p: &mut Project, page: usize) {
        let target = p.page_target(1, page).unwrap();
        assert!(p.turn_page(1, &target));
        assert_eq!(p.patch_page(), page);
    }

    fn comments(p: &Project) -> Vec<CommentTarget> {
        let file =
            &p.changes.snapshot.as_ref().unwrap().as_ref().unwrap().files[p.changes.patch.unwrap()];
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
            p.changes.scope = Scope::Staged;
            assert!(p.index_target(1).is_some() && p.commit_target(1).is_some());
            p.changes.scope = Scope::Unstaged;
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
        p.changes.comparing = true;
        refused(&mut p);
        p.changes.comparing = false;
        p.dock = None;
        refused(&mut p);
        p.dock = Some(Dock::Changes);
        p.changes.scope = Scope::Staged;
        refused(&mut p);
        p.changes.scope = Scope::Unstaged;
        p.changes.reference = Some(branch("other"));
        refused(&mut p);
        p.changes.reference = None;
        p.toggle_patch(1);
        refused(&mut p);
        p.toggle_patch(1);
        refused(&mut p);
        p.toggle_patch(0);
        let current = p
            .changes
            .snapshot
            .replace(Ok(snapshot(vec![change("long.txt", added(901))])));
        refused(&mut p);
        p.changes.snapshot = current;
        // An outdated patch can still be read, but not quoted.
        p.changes.stale = true;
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
        assert_eq!((p.changes.patch, p.patch_page()), (Some(1), 0));
        turn(&mut p, 1);
        p.toggle_patch(1);
        assert_eq!((p.changes.patch, p.patch_page()), (None, 0));
        p.toggle_patch(1);
        assert_eq!((p.changes.patch, p.patch_page()), (Some(1), 0));
        p.toggle_patch(2);
        assert_eq!(p.changes.patch, Some(1));
        p.changes.patch = None;
        p.changes.comparing = true;
        p.toggle_patch(0);
        assert_eq!(p.changes.patch, None);
    }

    fn refresh(p: &mut Project, result: Result<Snapshot, &'static str>) {
        p.changes.comparing = true;
        p.changes.patch = None;
        p.changes.stale = false;
        p.finish_comparison(result);
        assert!(!p.changes.comparing);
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
            assert_eq!((p.changes.patch, p.patch_page()), (Some(before), 2));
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
            let files = &p.changes.snapshot.as_ref().unwrap().as_ref().unwrap().files;
            files.iter().map(|f| f.path.clone()).collect::<Vec<_>>()
        };
        let mut p = reviewing(vec![change("long.txt", added(900))]);
        p.toggle_patch(0);
        turn(&mut p, 2);
        p.refresh_comparison(list(&[("early.txt", 1), ("long.txt", 900)]));
        assert_eq!(
            (p.changes.patch, p.patch_page(), p.changes.stale),
            (Some(1), 2, false)
        );
        assert!(!comments(&p).is_empty());
        for result in [
            list(&[("long.txt", 901), ("next.txt", 1)]),
            list(&[("next.txt", 1)]),
            Err("Git took too long to respond."),
        ] {
            p.changes.stale = false;
            p.refresh_comparison(result);
            assert_eq!(shown(&p), ["early.txt", "long.txt"]);
            assert_eq!((p.changes.patch, p.patch_page()), (Some(1), 2));
            // It can still be read, but not used.
            assert!(p.changes.stale && comments(&p).is_empty());
        }
        p.toggle_patch(1);
        p.changes.stale = false;
        p.refresh_comparison(list(&[("long.txt", 901), ("next.txt", 1)]));
        assert_eq!(shown(&p), ["long.txt", "next.txt"]);
        assert_eq!((p.changes.patch, p.changes.stale), (None, false));
        p.refresh_comparison(Err("Git took too long to respond."));
        assert!(p.changes.stale && shown(&p).len() == 2);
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
                |p: &mut Project| p.changes.scope = Scope::Staged,
            ),
            (
                Ok(snapshot(vec![change("long.txt", added(900))])),
                |p: &mut Project| p.changes.reference = Some(branch("other")),
            ),
        ];
        for (result, arrange) in cases {
            let mut p = reviewing(vec![change("long.txt", added(900))]);
            p.toggle_patch(0);
            turn(&mut p, 2);
            arrange(&mut p);
            refresh(&mut p, result);
            assert_eq!((p.changes.patch, p.patch_page()), (None, 0));
            // Nothing returns to the old page later without being opened.
            p.changes.scope = Scope::Unstaged;
            p.changes.reference = None;
            refresh(&mut p, Ok(snapshot(vec![change("long.txt", added(900))])));
            assert_eq!((p.changes.patch, p.patch_page()), (None, 0));
        }
    }
}
