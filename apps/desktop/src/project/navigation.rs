use super::{Dock, Project, position};
use crate::drafts::fingerprint;
use std::ops::Range;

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
        Self::from_bytes(after, start..start + range.len(), backward)
    }

    pub(crate) fn from_bytes(text: &str, range: Range<usize>, backward: bool) -> Option<Self> {
        let offset = |i| {
            let prefix = text.get(..i)?;
            let mut cursor = unicode_segmentation::GraphemeCursor::new(i, text.len(), true);
            if !cursor.is_boundary(text, 0).ok()? {
                return None;
            }
            Some(if cfg!(axio_appkit) {
                prefix.encode_utf16().count()
            } else {
                i
            })
        };
        let (a, b) = (offset(range.start)?, offset(range.end)?);
        let (anchor, caret) = if backward { (b, a) } else { (a, b) };
        Some(Self { anchor, caret })
    }
}

#[derive(PartialEq, Eq)]
pub struct Place {
    path: String,
    stamp: String,
    selection: Selection,
    lines: Option<LineContext>,
}

// Require the entire destination line(s) and all text on at least one
// side to survive. History retains lengths and hashes, never source text.
#[derive(PartialEq, Eq)]
struct LineContext {
    range: Range<usize>,
    start: usize,
    prefix: (usize, String),
    suffix: (usize, String),
}

impl LineContext {
    fn capture(text: &str, at: Selection) -> Option<Self> {
        let byte = |offset| {
            if cfg!(axio_appkit) {
                position::utf8(text, offset)
            } else {
                offset
            }
        };
        let range = byte(at.anchor.min(at.caret))..byte(at.anchor.max(at.caret));
        let start = position::line_start(text.get(..range.start)?);
        let tail = text.get(range.end..)?;
        let end = range.end + tail.find(position::newline).unwrap_or(tail.len());
        if start == end {
            return None;
        }
        Some(Self {
            range,
            start,
            prefix: (end, fingerprint(&text.as_bytes()[..end])),
            suffix: (text.len() - start, fingerprint(&text.as_bytes()[start..])),
        })
    }

    fn locate(&self, text: &str) -> Option<Range<usize>> {
        let prefix = text.get(self.prefix.0..).is_some_and(|rest| {
            (rest.is_empty() || rest.starts_with(position::newline))
                && fingerprint(&text.as_bytes()[..self.prefix.0]) == self.prefix.1
        });
        let suffix = text.len().checked_sub(self.suffix.0).filter(|&i| {
            text.get(..i)
                .is_some_and(|head| head.is_empty() || head.ends_with(position::newline))
                && fingerprint(&text.as_bytes()[i..]) == self.suffix.1
        });
        let start = match (prefix, suffix) {
            // Duplicating the file can give two different valid locations.
            (true, Some(i)) if i != self.start => return None,
            (true, _) => self.range.start,
            (false, Some(i)) if position::unique_line(text, i) => {
                i + (self.range.start - self.start)
            }
            (false, _) => return None,
        };
        Some(start..start + self.range.len())
    }
}

impl Place {
    fn line_span(&self) -> Option<Range<usize>> {
        self.lines.as_ref().map(|lines| lines.start..lines.prefix.0)
    }

    fn resolve(&self, text: &str) -> Option<Selection> {
        if self.stamp == fingerprint(text.as_bytes()) {
            return Some(self.selection);
        }
        let range = self.lines.as_ref()?.locate(text)?;
        Selection::from_bytes(text, range, self.selection.anchor > self.selection.caret)
    }
}

pub struct ClosedTab {
    pub path: String,
    slot: usize,
    stamp: Option<String>,
    cursor: Option<usize>,
    selection: Option<Selection>,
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
    pub(super) fn remember_closed(&mut self, path: String, slot: usize) {
        let cursor = self.positions.remove(&path);
        let selection = self
            .navigation
            .current
            .as_ref()
            .filter(|(name, _)| *name == path)
            .map(|(_, at)| *at);
        self.navigation.forget(&path);
        // Never retain closed file contents or reuse offsets from discarded edits.
        let stamp = self
            .buffers
            .remove(&path)
            .filter(|b| !b.dirty() && (cursor.is_some() || selection.is_some()))
            .map(|b| fingerprint(b.text.as_bytes()));
        if self.closed.len() == 32 {
            self.closed.remove(0);
        }
        self.closed.push(ClosedTab {
            path,
            slot,
            stamp,
            cursor,
            selection,
        });
    }

    pub(super) fn restore_closed_position(&mut self, index: usize) -> Option<Selection> {
        let tab = self.closed.remove(index);
        if tab.stamp? != fingerprint(self.buffers.get(&tab.path)?.text.as_bytes()) {
            return None;
        }
        if let Some(cursor) = tab.cursor {
            self.positions.insert(tab.path, cursor);
        }
        tab.selection
    }

    pub fn reopen_file(&mut self) -> Result<(Option<Selection>, usize), &'static str> {
        if self.closed.is_empty() {
            return Err("No recently closed files.");
        }
        // Files can temporarily disappear on a branch switch. Keep the
        // unavailable entries without blocking older files or creating any.
        for (skipped, i) in (0..self.closed.len()).rev().enumerate() {
            let path = self.closed[i].path.clone();
            if self.buffers.contains_key(&path) || self.load(&path, |_| Ok(())).is_err() {
                continue;
            }
            let slot = self.closed[i].slot.min(self.tabs.len());
            let selection = self.restore_closed_position(i);
            self.tabs.insert(slot, path.clone());
            self.active = Some(path);
            self.dock = Some(Dock::Editor);
            self.work.expanded = false;
            self.review = false;
            self.remember_selection(selection);
            return Ok((selection, skipped));
        }
        Err("Recently closed files are unavailable. Try again when they return.")
    }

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
        let text = &self.current()?.text;
        Some(Place {
            path: path.clone(),
            stamp: fingerprint(text.as_bytes()),
            selection: *selection,
            lines: LineContext::capture(text, *selection),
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
        let Ok(at) = self.select_verified(&target.path, |text| {
            target
                .resolve(text)
                .ok_or_else(|| super::problem("The editor location changed."))
        }) else {
            // Other lines in the same version may still be reachable.
            for stack in [
                &mut self.open.navigation.back,
                &mut self.open.navigation.forward,
            ] {
                stack.retain(|p| {
                    p.path != target.path
                        || p.stamp != target.stamp
                        || p.line_span() != target.line_span()
                });
            }
            return Err("The file changed or is unavailable. Skipped this location.");
        };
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
        self.remember_selection(Some(at));
        Ok(Some(at))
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
    fn closed_tabs_release_positions_and_reopening_retries_unavailable_paths() {
        let root = fixture();
        let mut p = Project::open(&root).unwrap();
        for path in ["README.md", "src/clock.rs"] {
            p.select(path).unwrap();
            p.remember_selection(Some(at(3)));
            p.positions.insert(path.into(), 3);
            p.close_file().unwrap();
        }
        assert!(p.positions.is_empty());
        fs::remove_file(root.join("src/clock.rs")).unwrap();
        let (selection, skipped) = p.reopen_file().unwrap();
        assert_eq!((selection, skipped), (Some(at(3)), 1));
        assert_eq!(p.active.as_deref(), Some("README.md"));
        assert_eq!(p.positions["README.md"], 3);
        p.edit("unsaved".into());
        fs::write(root.join("src/clock.rs"), [0xff, 0x80]).unwrap();
        assert!(p.reopen_file().is_err());
        assert_eq!(p.current().unwrap().text, "unsaved");
        assert_eq!(p.closed.len(), 1);
        fs::write(root.join("src/clock.rs"), "a different file").unwrap();
        assert_eq!(p.reopen_file().unwrap(), (None, 0));
        assert_eq!(p.current().unwrap().text, "a different file");
        assert!(!p.positions.contains_key("src/clock.rs"));
        assert!(p.closed.is_empty());
        assert_eq!(p.buffers["README.md"].text, "unsaved");
    }

    #[test]
    fn closing_many_tabs_forgets_the_oldest_cursor_even_on_manual_reopen() {
        let root = fixture();
        let mut p = Project::open(&root).unwrap();
        for i in 0..35 {
            let name = format!("file-{i}");
            fs::write(root.join(&name), "abcdef").unwrap();
            p.select(&name).unwrap();
            p.positions.insert(name, 4);
            p.close_file().unwrap();
        }
        assert_eq!(p.closed.len(), 32);
        p.select("file-0").unwrap();
        assert!(!p.positions.contains_key("file-0"));
        p.select("file-34").unwrap();
        assert_eq!(p.positions["file-34"], 4);
    }

    #[test]
    fn returning_to_a_tab_relocates_its_utf16_cursor_across_external_edits() {
        let root = fixture();
        let path = root.join("README.md");
        let mut p = Project::open(&root).unwrap();
        let text = "first\r\n🦀 abc\r\nend";
        fs::write(&path, text).unwrap();
        p.select("README.md").unwrap();
        let cursor = "first\r\n🦀 ".encode_utf16().count();
        p.positions.insert("README.md".into(), cursor);
        p.select("src/clock.rs").unwrap();
        let header = "🌊\n";
        fs::write(&path, format!("{header}{text}")).unwrap();
        p.select("README.md").unwrap();
        assert_eq!(
            p.positions["README.md"],
            cursor + header.encode_utf16().count()
        );
        // When the cursor's own line changed, keep its grapheme column.
        fs::write(&path, "x\ny\ne\u{301} 123\nz").unwrap();
        p.select("README.md").unwrap();
        assert_eq!(
            p.positions["README.md"],
            "x\ny\ne\u{301} ".encode_utf16().count()
        );
        fs::write(&path, "🦀").unwrap();
        p.select("README.md").unwrap();
        assert_eq!(p.positions["README.md"], 2);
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
    fn jump_history_tracks_intact_lines_across_saved_unsaved_and_external_edits() {
        let original = "intro\r\nselect 🪸 here\r\nold";
        let coral = |text: &str| {
            let unit = |byte| {
                if cfg!(axio_appkit) {
                    text[..byte].encode_utf16().count()
                } else {
                    byte
                }
            };
            let pos = text.find('🪸').unwrap();
            let (a, b) = (unit(pos), unit(pos + 4));
            if cfg!(axio_appkit) {
                Selection {
                    anchor: a,
                    caret: b,
                }
            } else {
                Selection {
                    anchor: b,
                    caret: a,
                }
            }
        };
        for (mode, updated) in [
            ("dirty", "intro\r\nselect 🪸 here\r\nnew"),
            ("saved", "🍃\nintro\r\nselect 🪸 here\r\nold"),
            ("external", "updated 🦀\r\nselect 🪸 here\r\nold"),
        ] {
            let root = fixture();
            let file = "README.md";
            fs::write(root.join(file), original).unwrap();
            let mut p = Project::open(&root).unwrap();
            p.select(file).unwrap();
            p.remember_selection(Some(coral(original)));
            let end = |text: &str| {
                at(if cfg!(axio_appkit) {
                    text.encode_utf16().count()
                } else {
                    text.len()
                })
            };
            jump(&mut p, file, end(original));
            if mode == "external" {
                fs::write(root.join(file), updated).unwrap();
            } else {
                p.edit(updated.into());
                p.remember_selection(Some(end(updated)));
                if mode == "saved" {
                    p.save().unwrap();
                }
            }
            // A stale search result must still use the exact full-file stamp.
            assert!(
                p.select_checked(file, Some(&fingerprint(original.as_bytes())))
                    .is_err()
            );
            assert_eq!(p.navigate(false), Ok(Some(coral(updated))), "{mode}");
            assert_eq!(p.current().unwrap().text, updated);
            assert_eq!(p.current().unwrap().dirty(), mode == "dirty");
            assert_eq!(p.navigate(true), Ok(Some(end(updated))), "{mode}");
        }
    }

    #[test]
    fn rejecting_a_changed_line_preserves_earlier_jumps_in_the_same_version() {
        let root = fixture();
        let path = root.join("README.md");
        fs::write(&path, "first\nsecond").unwrap();
        let mut p = Project::open(&root).unwrap();
        p.select("README.md").unwrap();
        p.remember_selection(Some(at(1)));
        jump(&mut p, "README.md", at(7));
        jump(&mut p, "src/clock.rs", at(1));
        fs::write(path, "first\nrewritten").unwrap();
        assert!(p.navigate(false).is_err());
        assert_eq!(p.active.as_deref(), Some("src/clock.rs"));
        assert_eq!(p.navigate(false), Ok(Some(at(1))));
        assert_eq!(p.active.as_deref(), Some("README.md"));
    }

    #[test]
    fn a_line_ending_is_not_evidence_that_the_cursor_moved() {
        assert_eq!(position::relocate("a\nb", "a\nx\nb", 1), 1);
        assert_eq!(position::relocate("a\nend\n", "b\nend\nmore\n", 5), 5);
        assert_eq!(position::relocate("a\r\nb", "a\r\nx\r\nb", 1), 1);
        assert_eq!(position::relocate("a\nend\n", "b\nnot-end\n", 5), 5);
        assert_eq!(position::relocate("a\nend\n", "a\n🪸\nend\n", 5), 8);
    }

    #[test]
    fn a_common_closing_brace_cannot_identify_a_different_function() {
        let root = fixture();
        let path = root.join("README.md");
        let before = "fn a() {\n1\n}\n";
        let after = "fn a() {\n2\n}\nfn b() {\n}\n";
        let brace = before.find('}').unwrap();
        fs::write(&path, before).unwrap();
        let mut p = Project::open(&root).unwrap();
        p.select("README.md").unwrap();
        p.remember_selection(Some(at(brace)));
        jump(&mut p, "src/clock.rs", at(1));
        fs::write(path, after).unwrap();
        assert!(p.navigate(false).is_err());
        assert_eq!(p.active.as_deref(), Some("src/clock.rs"));
        assert_eq!(position::relocate(before, after, brace), brace);
    }

    #[test]
    fn a_rewritten_or_ambiguous_line_never_moves_the_reader() {
        for replacement in ["a\nxyZ\nb", "a\nxyz\nb\na\nxyz\nb", "new\nxyz\nnew"] {
            let root = fixture();
            fs::write(root.join("README.md"), "a\nxyz\nb").unwrap();
            let mut p = Project::open(&root).unwrap();
            p.select("README.md").unwrap();
            p.remember_selection(Some(at(3)));
            jump(&mut p, "src/clock.rs", at(1));
            p.edit("keep".into());
            fs::write(root.join("README.md"), replacement).unwrap();
            assert!(p.navigate(false).is_err());
            assert_eq!(p.current().unwrap().text, "keep");
        }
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
