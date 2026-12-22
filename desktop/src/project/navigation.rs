use super::{Dock, Project};
use crate::drafts::fingerprint;

const LIMIT: usize = 64;

// These offsets only round-trip through the editor that produced them.
// AppKit uses UTF-16 and the portable editor uses UTF-8. Neither goes to disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub anchor: usize,
    pub caret: usize,
}

impl Selection {
    // The selection API returns byte ranges on both editors. Only restore a
    // selection inside an unchanged prefix or suffix, never by searching for
    // the same words elsewhere in the file.
    pub fn surviving(
        before: &str,
        after: &str,
        range: std::ops::Range<usize>,
        backward: bool,
    ) -> Option<Self> {
        let start = if after.starts_with(before.get(..range.end)?) {
            range.start
        } else {
            let tail = before.get(range.start..)?;
            if !after.ends_with(tail) {
                return None;
            }
            after.len() - tail.len()
        };
        let offset = |i| {
            let prefix = after.get(..i)?;
            let mut cursor = unicode_segmentation::GraphemeCursor::new(i, after.len(), true);
            if !cursor.is_boundary(after, 0).ok()? {
                return None;
            }
            Some(if cfg!(axio_appkit) {
                prefix.encode_utf16().count()
            } else {
                i
            })
        };
        let (a, b) = (offset(start)?, offset(start + range.len())?);
        let (anchor, caret) = if backward { (b, a) } else { (a, b) };
        Some(Self { anchor, caret })
    }
}

#[derive(PartialEq, Eq)]
pub struct Place {
    path: String,
    stamp: String,
    selection: Selection,
}

#[derive(Default)]
pub struct History {
    back: Vec<Place>,
    forward: Vec<Place>,
    // The editor can be hidden behind Files or Changes when a jump starts.
    current: Option<(String, Selection)>,
}

fn push(stack: &mut Vec<Place>, place: Place) {
    if stack.last() == Some(&place) {
        return;
    }
    if stack.len() == LIMIT {
        stack.remove(0);
    }
    stack.push(place);
}

impl History {
    pub fn can_go(&self, forward: bool) -> bool {
        if forward {
            !self.forward.is_empty()
        } else {
            !self.back.is_empty()
        }
    }

    pub(super) fn forget(&mut self, path: &str) {
        self.back.retain(|p| p.path != path);
        self.forward.retain(|p| p.path != path);
        if self.current.as_ref().is_some_and(|(p, _)| p == path) {
            self.current = None;
        }
    }

    pub(super) fn rename(&mut self, from: &str, to: &str) {
        let places = self.back.iter_mut().chain(&mut self.forward);
        let current = self.current.iter_mut().map(|(path, _)| path);
        for path in places.map(|place| &mut place.path).chain(current) {
            if *path == from {
                *path = to.into();
            }
        }
    }
}

impl Project {
    pub fn remember_selection(&mut self, selection: Option<Selection>) {
        self.navigation.current = self.active.clone().zip(selection);
    }

    // Hash only on explicit jumps. Ordinary typing and caret movement do
    // not create history or hash a file.
    pub fn place(&self) -> Option<Place> {
        let (path, selection) = self.navigation.current.as_ref()?;
        if self.active.as_ref() != Some(path) {
            return None;
        }
        Some(Place {
            path: path.clone(),
            stamp: fingerprint(self.current()?.text.as_bytes()),
            selection: *selection,
        })
    }

    pub fn jumped(&mut self, from: Place, to: Selection) {
        if self.active.as_ref() != Some(&from.path) || from.selection != to {
            push(&mut self.navigation.back, from);
            self.navigation.forward.clear();
        }
        self.remember_selection(Some(to));
    }

    pub fn navigate(&mut self, forward: bool) -> Result<Option<Selection>, &'static str> {
        let current = self.place();
        let stack = if forward {
            &mut self.navigation.forward
        } else {
            &mut self.navigation.back
        };
        // The user may have moved the caret back to the previous point by hand.
        while stack.last().is_some_and(|p| Some(p) == current.as_ref()) {
            stack.pop();
        }
        let Some(target) = stack.pop() else {
            return Ok(None);
        };
        if self
            .select_checked(&target.path, Some(&target.stamp))
            .is_err()
        {
            // A changed file may also have newer, still usable locations.
            for stack in [&mut self.navigation.back, &mut self.navigation.forward] {
                stack.retain(|p| p.path != target.path || p.stamp != target.stamp);
            }
            return Err("The file changed or is unavailable. Skipped its old locations.");
        }
        if let Some(from) = current {
            let other = if forward {
                &mut self.navigation.back
            } else {
                &mut self.navigation.forward
            };
            push(other, from);
        }
        self.dock = Some(Dock::Editor);
        self.work.expanded = false;
        self.review = false;
        self.remember_selection(Some(target.selection));
        Ok(Some(target.selection))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::fixture;
    use std::fs;

    fn at(n: usize) -> Selection {
        Selection {
            anchor: n,
            caret: n,
        }
    }

    #[test]
    fn external_edits_restore_only_an_intact_selection_on_character_boundaries() {
        let before = "a 🪸 coast";
        let area = 2..6;
        let shifted = Selection::surviving(before, "bay 🪸 coast", area.clone(), false).unwrap();
        assert_eq!(shifted.anchor, 4);
        assert_eq!(shifted.caret, if cfg!(axio_appkit) { 6 } else { 8 });
        let backward = Selection::surviving(before, "a 🪸 reef", area.clone(), true).unwrap();
        assert_eq!(backward.caret, 2);
        assert!(backward.anchor > backward.caret);
        assert!(Selection::surviving(before, "a reef", area, false).is_none());
        assert!(Selection::surviving("cat", "cat\u{301}", 0..3, false).is_none());
        assert!(Selection::surviving("x🦀", "x🦀🦀", 0..2, false).is_none());
    }

    fn jump(p: &mut Project, path: &str, to: Selection) {
        let from = p.place().unwrap();
        p.select(path).unwrap();
        p.jumped(from, to);
    }

    #[test]
    fn bounded_history_does_not_count_a_repeat_or_reopen_closed_tabs() {
        let root = fixture();
        let mut p = Project::open(&root).unwrap();
        let file = "README.md";
        fs::write(root.join(file), "x".repeat(100)).unwrap();
        p.select(file).unwrap();
        p.remember_selection(Some(at(0)));
        for n in 1..=90 {
            jump(&mut p, file, at(n));
            jump(&mut p, file, at(n));
        }
        for n in (26..90).rev() {
            assert_eq!(p.navigate(false), Ok(Some(at(n))));
        }
        assert_eq!(p.navigate(false), Ok(None));
        assert_eq!(p.navigate(true), Ok(Some(at(27))));
        jump(&mut p, file, at(27));
        assert_eq!(p.navigate(true), Ok(Some(at(28))));
        jump(&mut p, "src/clock.rs", at(2));
        assert!(!p.navigation.can_go(true));
        assert_eq!(p.navigate(false), Ok(Some(at(28))));
        p.close_file().unwrap();
        assert_eq!(p.active.as_deref(), Some("src/clock.rs"));
        assert!(!p.navigation.can_go(false));
        assert!(p.navigation.forward.iter().all(|place| place.path != file));
    }

    #[test]
    fn changed_or_missing_targets_keep_the_active_draft_and_skip_obsolete_positions() {
        let root = fixture();
        let mut p = Project::open(&root).unwrap();
        p.select("README.md").unwrap();
        p.remember_selection(Some(at(1)));
        jump(&mut p, "README.md", at(3));
        jump(&mut p, "src/clock.rs", at(2));
        p.edit("draft".into());
        fs::write(root.join("README.md"), "updated").unwrap();
        assert!(p.navigate(false).is_err());
        assert!(!p.navigation.can_go(false));
        assert_eq!(p.current().unwrap().text, "draft");
        jump(&mut p, "README.md", at(2));
        assert_eq!(p.navigate(false), Ok(Some(at(2))));
        fs::remove_file(root.join("README.md")).unwrap();
        assert!(p.navigate(true).is_err());
        assert_eq!(p.active.as_deref(), Some("src/clock.rs"));
        assert_eq!(p.current().unwrap().text, "draft");
        assert_eq!(
            fs::read_to_string(root.join("src/clock.rs")).unwrap(),
            "before"
        );
    }
}
