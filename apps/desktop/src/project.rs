mod diagnostic;
pub(crate) use diagnostic::diagnostic_at;
pub mod lines;
mod manage;
mod merge;
mod navigation;
pub mod position;
mod tree;
pub use manage::Target;
pub use merge::combine_at;
pub use navigation::Selection;
pub(crate) use tree::Tree as Files;

pub use crate::chats::{Added, Chat, Earlier, FollowUp, MAX_FOLLOW_UPS, Queued};
pub(crate) use axio_files::names::{relative_name, visible};
use axio_files::text::{LIMIT, problem};
pub(crate) use axio_files::text::{read_text, regular};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
#[cfg(all(unix, test))]
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

const CONFLICT: &str =
    "The file changed outside Axio. Your draft is safe. Save a copy to keep both versions.";

// Parse the location separately from resolving the path. Only files already
// admitted by the project browser or link resolver can be opened.
pub fn position_suffix(s: &str) -> Option<(&str, usize, usize)> {
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|c| c.is_ascii_digit());
    let number = |part: &str| part.parse::<usize>().ok().filter(|n| *n > 0);
    let (head, last) = s.rsplit_once(':')?;
    if !digits(last) {
        return None;
    }
    if let Some((path, line)) = head.rsplit_once(':')
        && digits(line)
    {
        return Some((path, number(line)?, number(last)?));
    }
    Some((head, number(last)?, 1))
}

#[derive(Default)]
pub struct Project {
    pub drafts: Option<crate::drafts::Recovery>,
    // Recovery slot to chat index. New chats initially use their own index.
    pub prompt_order: Vec<usize>,
    pub recoverable: bool,
    // What the next launch restores, once the user has chosen to return to
    // their place. A slot can also wait for a folder that has not opened.
    pub keep: Option<crate::drafts::Keep>,
    pub absent: Option<crate::drafts::Row>,
    // The chat that was selected while its saved session loads.
    pub returning: Option<(usize, String)>,
    // The chat on screen that the one being loaded takes the place of. A
    // prompt sent from it would leave the earlier conversation out.
    pub awaiting: Option<usize>,
    pub organization: Option<crate::drafts::Organization>,
    pub organization_unavailable: bool,
    pub organized: Vec<crate::saved::Saved>,
    // Chats the last window had open, until they are opened here.
    pub left: Vec<crate::drafts::Left>,
    pub queues: Option<crate::drafts::Queues>,
    pub queues_found: bool,
    pub positions: BTreeMap<String, usize>,
    pub panes: Option<crate::drafts::Panes>,
    pub work: crate::work::Work,
    pub root: PathBuf,
    /// Git kept its records at the top of this folder when it was opened.
    pub git: bool,
    /// Whose linked worktree this folder is, from Git's own records.
    pub linked: Option<crate::group::Linked>,
    pub linking: crate::group::Reads,
    pub files: tree::Tree,
    pub file_scan: Option<gpui::Task<()>>,
    pub editor_scan: Option<gpui::Task<()>>,
    pub active: Option<String>,
    pub buffers: BTreeMap<String, Buffer>,
    pub tabs: Vec<String>,
    pub closed: Vec<navigation::ClosedTab>,
    pub recent: Vec<String>,
    pub navigation: navigation::History,
    pub search: crate::search::Latest,
    pub selected: usize,
    pub collapsed: bool,
    pub dock: Option<Dock>,
    pub review: bool,
    pub history: crate::chats::History,
    pub changes: crate::changes::Comparison,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Dock {
    Files,
    Editor,
    Changes,
}

#[derive(Clone, PartialEq)]
pub enum Conflict {
    Changed(String),
    Unavailable,
}

#[derive(Clone, PartialEq)]
pub struct Buffer {
    pub keep_history: bool,
    pub recovered_base: Option<String>,
    pub conflict: Option<Conflict>,
    pub original: String,
    pub text: String,
}
impl Buffer {
    pub fn observe_disk(&mut self, data: io::Result<String>) -> bool {
        // Another editor can save exactly our draft. Adopt the matching
        // bytes without replacing the file or resetting the view's history.
        let was_dirty = self.dirty();
        let next = match data {
            Ok(text) if was_dirty && self.recovered_base.is_none() && text == self.text => {
                self.original = text;
                None
            }
            Ok(text)
                if self
                    .recovered_base
                    .as_ref()
                    .is_some_and(|base| *base == crate::drafts::fingerprint(text.as_bytes())) =>
            {
                self.original = text;
                self.recovered_base = None;
                None
            }
            Ok(text) if self.recovered_base.is_none() && text == self.original => None,
            Ok(text) => Some(Conflict::Changed(text)),
            Err(_) => Some(Conflict::Unavailable),
        };
        if next.is_none() {
            self.keep_history = false;
        }
        if next == self.conflict {
            return was_dirty != self.dirty();
        }
        self.conflict = next;
        true
    }
    pub fn baseline(&self) -> &str {
        match &self.conflict {
            Some(Conflict::Changed(text)) => text,
            _ => &self.original,
        }
    }
    pub fn dirty(&self) -> bool {
        self.recovered_base.is_some() || self.text != self.original
    }
    // Undo can return to the old text with a pending conflict. Replacing
    // that text on focus or tab switch would destroy the redo steps.
    pub(super) fn keep_edits(&self) -> bool {
        self.dirty() || self.keep_history
    }
}

fn check_stamp(text: &str, stamp: Option<&str>) -> io::Result<()> {
    if stamp.is_some_and(|s| s != crate::drafts::fingerprint(text.as_bytes())) {
        return Err(problem("The file changed since the search."));
    }
    Ok(())
}

pub fn read_copy(path: &Path) -> io::Result<String> {
    let supported = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("txt"));
    if !supported
        || !path
            .file_name()
            .is_some_and(|name| visible(Path::new(name)))
        || !path.symlink_metadata()?.is_file()
    {
        return Err(problem("Choose a regular .txt or .md draft copy."));
    }
    let text = read_text(path)?;
    if text.is_empty() {
        return Err(problem("That draft copy is empty."));
    }
    Ok(text)
}

/// Whether this folder or one above it is in Git, so that its files have an
/// earlier version to go back to.
pub fn in_git(root: &Path) -> bool {
    root.ancestors()
        .any(|folder| folder.join(".git").symlink_metadata().is_ok())
}

impl Project {
    pub fn review_draft(&mut self, path: &str) -> bool {
        if !self.buffers.get(path).is_some_and(Buffer::dirty) {
            return false;
        }
        self.active = Some(path.into());
        self.check_disk();
        self.dock = Some(Dock::Editor);
        self.review = true;
        self.work.expanded = false;
        true
    }
    pub fn editing(&self) -> bool {
        self.dock == Some(Dock::Editor) && self.active.is_some()
    }
    // Unsaved edits stay the target of Save when Changes, Files or the chat
    // cover the editor. Without any, Save there offers to keep the prompt.
    pub fn saves_file(&self) -> bool {
        self.editing() || self.current().is_some_and(Buffer::dirty)
    }
    // Opening buffers during layout recovery isn't a visit. Only remember
    // files actually shown in the editor, independently of tab order.
    pub fn record_visit(&mut self) {
        if self.editing() && self.active.as_ref() != self.recent.first() {
            let name = self.active.as_ref().unwrap();
            self.recent.retain(|p| p != name);
            self.recent.insert(0, name.clone());
            self.recent.truncate(32);
        }
    }

    pub fn quick_rank(&self, path: &str) -> usize {
        if self.active.as_deref() == Some(path) {
            return self.recent.len();
        }
        self.recent
            .iter()
            .position(|p| p == path)
            .unwrap_or(usize::MAX)
    }

    pub fn open(root: &Path) -> io::Result<Self> {
        let root = root.canonicalize()?;
        let files = Self::list(&root)?;
        Ok(Self::with_files(root, files))
    }
    // Separate from the project so a slow folder can be read on a worker.
    pub fn list(root: &Path) -> io::Result<Files> {
        Files::default().scan(root).read()
    }
    pub fn with_files(root: PathBuf, files: Files) -> Self {
        let mut project = Self {
            root,
            files,
            ..Self::default()
        };
        project.git = project.root.join(".git").symlink_metadata().is_ok();
        #[cfg(all(feature = "voice-local", not(axio_apple_voice)))]
        crate::local::exclude_project(&project.root);
        project
    }
    pub fn create_file(&mut self, name: &str) -> io::Result<()> {
        let path = self.new_path(name)?;
        // Exclusive creation is the only write. Never truncate a file that appeared while typing.
        drop(crate::disk::create(&path)?);
        self.changes.stale = true;
        self.select(name)?;
        self.review = false;
        self.work.expanded = false;
        self.dock = Some(Dock::Editor);
        let _ = self.browse(Path::new(name).parent().unwrap_or(Path::new("")));
        Ok(())
    }
    pub fn select(&mut self, name: &str) -> io::Result<()> {
        self.select_checked(name, None)
    }
    // A result must still name the text we searched. Validate before changing
    // the active file, even if we have an older copy of the file in a tab.
    pub fn select_checked(&mut self, name: &str, stamp: Option<&str>) -> io::Result<()> {
        if let Err(error) = self.select_verified(name, |text| check_stamp(text, stamp)) {
            // An ordinary tab switch can show the last good buffer after
            // deletion. A specific search or history location cannot.
            if stamp.is_some() {
                return Err(error);
            }
            let Some(buffer) = self.buffers.get_mut(name) else {
                return Err(error);
            };
            buffer.conflict = Some(Conflict::Unavailable);
            self.activate_file(name);
        }
        Ok(())
    }
    fn select_verified<T>(
        &mut self,
        name: &str,
        verify: impl FnOnce(&str) -> io::Result<T>,
    ) -> io::Result<T> {
        if self.root.as_os_str().is_empty() {
            return Err(problem("Open a project first."));
        }
        if let Some(buffer) = self.buffers.get(name).filter(|b| b.keep_edits()) {
            let target = verify(&buffer.text)?;
            self.active = Some(name.into());
            self.check_disk();
            return Ok(target);
        }
        let target = self.load(name, verify)?;
        self.activate_file(name);
        Ok(target)
    }
    pub(super) fn activate_file(&mut self, name: &str) {
        self.editor_scan = None;
        if !self.tabs.iter().any(|tab| tab == name) {
            self.tabs.push(name.into());
            if let Some(i) = self.closed.iter().position(|tab| tab.path == name) {
                self.restore_closed_position(i);
            }
        }
        self.active = Some(name.into());
    }
    pub fn adjacent(&self, forward: bool) -> Option<&str> {
        let active = self.active.as_ref()?;
        let i = self.tabs.iter().position(|tab| tab == active)?;
        let len = self.tabs.len();
        Some(&self.tabs[(i + if forward { 1 } else { len - 1 }) % len])
    }
    pub fn close_file(&mut self) -> io::Result<()> {
        self.check_disk();
        if self
            .current()
            .is_some_and(|b| b.conflict == Some(Conflict::Unavailable))
        {
            return Err(problem(
                "Recreate the file, save a copy or confirm discarding it.",
            ));
        }
        if self.current().is_some_and(Buffer::dirty) {
            return Err(problem(
                "Save or reload this file before closing it. Hide the pane to keep your edits.",
            ));
        }
        self.close_active()
    }
    pub fn close_edited(&mut self, name: &str, expected: &Buffer, save: bool) -> io::Result<()> {
        self.check_disk();
        if self.active.as_deref() != Some(name)
            || self.current() != Some(expected)
            || !expected.dirty()
            || expected.conflict == Some(Conflict::Unavailable)
        {
            return Err(problem("The file changed. Review it again before closing."));
        }
        if save {
            self.save()?;
            self.changes.stale = true;
            return self.close_file();
        }
        self.close_active()
    }
    pub fn discard_unavailable(&mut self) -> io::Result<()> {
        self.check_disk();
        if !self
            .current()
            .is_some_and(|b| b.conflict == Some(Conflict::Unavailable))
        {
            return Err(problem("File changed. Review it again before closing."));
        }
        self.close_active()
    }
    pub fn recreate_file(&mut self) -> io::Result<()> {
        let name = self
            .active
            .as_ref()
            .ok_or_else(|| problem("No open file."))?;
        let buf = self
            .buffers
            .get_mut(name)
            .ok_or_else(|| problem("No open file."))?;
        let path = self.root.join(name);
        let parent = path.parent().ok_or_else(|| problem("Missing folder."))?;
        if buf.conflict != Some(Conflict::Unavailable)
            || self.root.as_os_str().is_empty()
            || !visible(Path::new(name))
            || relative_name(Path::new(name)) != *name
            || parent.canonicalize()? != parent
        {
            return Err(problem("Choose a missing file inside the project."));
        }
        // Use create_new even after confirmation. A returning file, directory
        // or link at the destination must never be replaced.
        save_copy(&path, &buf.text)?;
        buf.original.clone_from(&buf.text);
        buf.recovered_base = None;
        buf.keep_history = false;
        buf.conflict = None;
        self.changes.stale = true;
        self.editor_scan = None;
        Ok(())
    }
    fn close_active(&mut self) -> io::Result<()> {
        let active = self
            .active
            .as_ref()
            .ok_or_else(|| problem("No open file."))?;
        let i = self.tabs.iter().position(|tab| tab == active).unwrap();
        self.retire_tab(i);
        self.active = self.tabs.get(i).or_else(|| self.tabs.last()).cloned();
        self.check_disk();
        self.review = false;
        self.dock = Some(if self.active.is_some() {
            Dock::Editor
        } else {
            Dock::Files
        });
        Ok(())
    }
    fn forget_replacement(&mut self, name: &str) {
        if self
            .search
            .undo_replace
            .as_ref()
            .is_some_and(|batch| batch.contains(name))
        {
            self.search.undo_replace = None;
        }
    }
    fn retire_tab(&mut self, i: usize) {
        let name = self.tabs.remove(i);
        self.forget_replacement(&name);
        self.recent.retain(|tab| tab != &name);
        self.remember_closed(name, i);
    }
    pub fn close_other_saved(&mut self) -> Vec<String> {
        let mut closed = Vec::new();
        for i in (0..self.tabs.len()).rev() {
            let name = &self.tabs[i];
            if self.active.as_ref() == Some(name) {
                continue;
            }
            let Some(buf) = self.buffers.get_mut(name) else {
                continue;
            };
            if buf.dirty() {
                continue;
            }
            buf.observe_disk(regular(&self.root, name).and_then(|p| read_text(&p)));
            if buf.conflict.is_none() {
                closed.push(name.clone());
                self.retire_tab(i);
            }
        }
        closed
    }
    fn load<T>(&mut self, name: &str, verify: impl FnOnce(&str) -> io::Result<T>) -> io::Result<T> {
        let text = read_text(&regular(&self.root, name)?)?;
        let target = verify(&text)?;
        if let Some(cursor) = self.positions.get_mut(name)
            && let Some(buffer) = self.buffers.get(name)
            && !buffer.keep_edits()
            && buffer.text != text
        {
            *cursor = position::relocate(&buffer.text, &text, *cursor);
        }
        self.install_text(name, text);
        Ok(target)
    }
    pub(super) fn install_text(&mut self, name: &str, text: String) {
        self.editor_scan = None;
        self.buffers.insert(
            name.into(),
            Buffer {
                keep_history: false,
                recovered_base: None,
                conflict: None,
                original: text.clone(),
                text,
            },
        );
    }
    pub fn reload(&mut self) -> io::Result<()> {
        let name = self
            .active
            .clone()
            .ok_or_else(|| problem("Select a file first."))?;
        self.load(&name, |_| Ok(()))?;
        self.forget_replacement(&name);
        Ok(())
    }
    pub fn current(&self) -> Option<&Buffer> {
        self.buffers.get(self.active.as_ref()?)
    }
    pub fn edit(&mut self, text: String) {
        match &self.active {
            Some(name) => self.buffers.get_mut(name).unwrap().text = text,
            None => self.chat_mut().note = text,
        }
    }
    pub fn dirty(&self) -> bool {
        self.work.chats.iter().any(|c| {
            c.has_draft() || !c.follow_ups.is_empty() || c.agent.pending_prompt().is_some()
        }) || self.buffers.values().any(Buffer::dirty)
    }
    // Unsaved work that closing the window would lose.
    pub fn unkept(&self) -> bool {
        self.dirty()
            && (self.keep.is_none()
                || self.drafts.is_none()
                || self.loses_follow_ups()
                || self.loses_pictures()
                || self.expires_soon())
    }
    pub fn loses_pictures(&self) -> bool {
        self.work.chats.iter().any(|c| !c.pictures.is_empty())
    }
    // Also check background tabs on exit. A clean tab can be the only copy
    // after an external deletion. Avoid reading every file's contents here.
    pub fn unavailable_files(&self) -> impl Iterator<Item = PathBuf> + '_ {
        self.buffers.iter().filter_map(|(name, b)| {
            if self.root.as_os_str().is_empty() {
                return None;
            }
            let path = regular(&self.root, name);
            let unavailable = if b.conflict == Some(Conflict::Unavailable) {
                path.and_then(|p| read_text(&p)).is_err()
            } else {
                path.and_then(|p| crate::disk::read(&p)).is_err()
            };
            unavailable.then(|| self.root.join(name))
        })
    }
    #[cfg(test)]
    fn has_unavailable_files(&self) -> bool {
        self.unavailable_files().next().is_some()
    }

    // Saves and explicit reviews must see conflicts even for clean files.
    pub fn check_disk(&mut self) -> bool {
        self.editor_scan = None;
        let Some(name) = self.active.as_ref() else {
            return false;
        };
        let Some(buffer) = self.buffers.get_mut(name) else {
            return false;
        };
        buffer.observe_disk(regular(&self.root, name).and_then(|path| read_text(&path)))
    }
    pub fn save(&mut self) -> io::Result<()> {
        let name = self
            .active
            .clone()
            .ok_or_else(|| problem("Select a file first."))?;
        self.save_named(&name, false)
    }
    pub fn save_all(&mut self) -> io::Result<usize> {
        let files: Vec<_> = self
            .buffers
            .iter()
            .filter(|(_, b)| b.dirty())
            .map(|(n, _)| n.clone())
            .collect();
        // Catch known conflicts before writing anything. Each rename still
        // checks its own destination in case another editor raced us.
        for preflight in [true, false] {
            for (i, name) in files.iter().enumerate() {
                if let Err(e) = self.save_named(name, preflight) {
                    let saved = if preflight { 0 } else { i };
                    return Err(problem(&format!(
                        "Saved {saved} of {} files. {name}: {e}",
                        files.len()
                    )));
                }
            }
        }
        Ok(files.len())
    }
    fn save_named(&mut self, name: &str, preflight: bool) -> io::Result<()> {
        self.editor_scan = None;
        let buf = self.buffers.get_mut(name).unwrap();
        buf.observe_disk(regular(&self.root, name).and_then(|path| read_text(&path)));
        if buf.conflict.is_some() {
            return Err(problem(CONFLICT));
        }
        if !buf.dirty() {
            return Ok(());
        }
        let path = regular(&self.root, name)?;
        if buf.text.len() as u64 > LIMIT || buf.text.contains('\0') {
            return Err(problem("Only UTF-8 text up to 1 MiB can be saved."));
        }
        let meta = path.symlink_metadata()?;
        if !crate::disk::single(&path, &meta) || meta.permissions().readonly() {
            return Err(problem("Read-only or linked file. Use Save copy instead."));
        }
        if preflight {
            return Ok(());
        }
        // Stage next to the destination so a failed write cannot truncate it.
        let temp = path.with_file_name(format!(
            ".axio-{}-{}.tmp",
            std::process::id(),
            crate::drafts::fingerprint(name.as_bytes())
        ));
        let mut out = crate::disk::create(&temp)?;
        let result = (|| {
            out.write_all(buf.text.as_bytes())?;
            out.set_permissions(meta.permissions())?;
            out.sync_all()?;
            if regular(&self.root, name)? != path || read_text(&path)? != buf.original {
                return Err(problem(CONFLICT));
            }
            fs::rename(&temp, &path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result?;
        buf.original.clone_from(&buf.text);
        self.forget_replacement(name);
        Ok(())
    }
}
pub fn save_copy(path: &Path, text: &str) -> io::Result<()> {
    if text.contains('\0') || text.len() as u64 > LIMIT {
        return Err(problem("Only UTF-8 text up to 1 MiB can be saved."));
    }
    let mut out = crate::disk::create(path)?;
    if let Err(e) = out.write_all(text.as_bytes()).and_then(|_| out.sync_all()) {
        let _ = fs::remove_file(path);
        return Err(e);
    }
    Ok(())
}

// The view's text is the selectable content. Neither Find nor Copy sees
// a change marker, even when the source itself starts with "+ " or "- ".
pub struct Review {
    pub text: String,
    // One ASCII tag per logical line. Bit 7 denotes a missing line ending.
    pub marks: Vec<u8>,
}

pub const NO_EOL: u8 = 0x80;

#[cfg(test)]
fn combine(base: &str, draft: &str, disk: &str) -> Option<String> {
    merge::combine_at(
        base,
        draft,
        disk,
        Selection {
            anchor: 0,
            caret: 0,
        },
    )
    .map(|(text, _)| text)
}

fn review_lines(s: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut start = 0;
    for (i, c) in s.match_indices(['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}']) {
        if c == "\r" && s[i + 1..].starts_with('\n') {
            continue;
        }
        let end = i + c.len();
        lines.push(&s[start..end]);
        start = end;
    }
    if start < s.len() {
        lines.push(&s[start..]);
    }
    lines
}

pub fn diff(original: &str, working: &str) -> Review {
    let rows = crate::changes::line_edits(&review_lines(original), &review_lines(working));
    let mut text = String::new();
    let mut marks = Vec::with_capacity(rows.len());
    for (tag, line) in rows {
        if marks.last().is_some_and(|mark| mark & NO_EOL != 0) {
            text.push('\n');
        }
        text.push_str(line);
        let ended = line.ends_with(['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}']);
        marks.push(if ended { tag } else { tag | NO_EOL });
    }
    Review { text, marks }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn file_tabs_keep_open_order_wrap_and_cannot_discard_edits() {
        let root = fixture();
        let mut p = Project::open(&root).unwrap();
        assert!(p.adjacent(true).is_none());
        p.select("src/clock.rs").unwrap();
        p.edit("new 🐚".into());
        p.select("README.md").unwrap();
        assert!(p.select("missing").is_err());
        p.select("src/clock.rs").unwrap();
        assert_eq!(p.tabs, ["src/clock.rs", "README.md"]);
        assert_eq!(p.adjacent(false), Some("README.md"));
        assert!(p.close_file().is_err());
        assert_eq!(p.current().unwrap().text, "new 🐚");
        p.select("README.md").unwrap();
        assert_eq!(p.adjacent(true), Some("src/clock.rs"));
        p.close_file().unwrap();
        assert_eq!(p.active.as_deref(), Some("src/clock.rs"));
        assert_eq!(p.current().unwrap().text, "new 🐚");
        assert_eq!(p.closed.last().unwrap().path, "README.md");
        p.select("README.md").unwrap();
        assert!(p.closed.is_empty());
        p.close_file().unwrap();
        p.reload().unwrap();
        p.close_file().unwrap();
        assert!(p.tabs.is_empty() && p.active.is_none() && !p.editing());
        assert_eq!(
            fs::read_to_string(root.join("src/clock.rs")).unwrap(),
            "before"
        );
    }

    #[test]
    fn draft_recovery_only_opens_explicit_regular_text_copies() {
        let root = fixture();
        let path = root.join("saved.md");
        save_copy(&path, "Working draft 🌿\n").unwrap();
        assert_eq!(read_copy(&path).unwrap(), "Working draft 🌿\n");
        for name in [
            ".hidden.md",
            "keys.pem",
            "empty.txt",
            "binary.txt",
            "invalid.txt",
            "too-big.md",
            #[cfg(unix)]
            "alias.md",
            "src",
        ] {
            let file = root.join(name);
            match name {
                "src" => {}
                #[cfg(unix)]
                "alias.md" => std::os::unix::fs::symlink(&path, &file).unwrap(),
                "binary.txt" => fs::write(&file, [1, 0, 2]).unwrap(),
                "invalid.txt" => fs::write(&file, [255]).unwrap(),
                "empty.txt" => fs::write(&file, []).unwrap(),
                "too-big.md" => fs::File::create(&file).unwrap().set_len(LIMIT + 1).unwrap(),
                _ => fs::write(&file, "test").unwrap(),
            }
            assert!(read_copy(&file).is_err(), "{name}");
        }
    }

    #[test]
    fn combine_accepts_an_identical_external_save_without_writing() {
        let root = fixture();
        let path = root.join("README.md");
        let mut p = Project::open(&root).unwrap();
        p.select("README.md").unwrap();
        p.edit("same draft".into());
        fs::write(&path, "different").unwrap();
        assert!(p.check_disk());
        fs::write(&path, "same draft").unwrap();
        let file = fs::File::open(&path).unwrap();
        assert!(p.check_disk());
        assert!(p.current().unwrap().conflict.is_none());
        assert!(!p.current().unwrap().dirty());
        assert_eq!(p.save_all().unwrap(), 0);
        p.save().unwrap();
        #[cfg(unix)]
        assert_eq!(
            file.metadata().unwrap().ino(),
            path.metadata().unwrap().ino()
        );
        drop(file);
        p.edit("next draft".into());
        fs::write(&path, "newer").unwrap();
        assert!(p.save().is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "newer");
    }

    #[test]
    fn external_edits_are_visible_before_save_and_never_replace_a_draft() {
        let root = fixture();
        let path = root.join("README.md");
        let mut p = Project::open(&root).unwrap();
        p.select("README.md").unwrap();
        fs::write(&path, "new disk").unwrap();
        p.check_disk();
        assert!(p.current().unwrap().conflict.is_some());
        assert!(
            p.save().is_err(),
            "a stale clean tab cannot report a successful save"
        );
        p.edit("mine".into());
        p.select("src/clock.rs").unwrap();
        fs::write(&path, "later disk").unwrap();
        p.select("README.md").unwrap();
        assert_eq!(p.current().unwrap().baseline(), "later disk");
        assert_eq!(p.current().unwrap().text, "mine");
        assert!(p.save().is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "later disk");
        fs::remove_file(&path).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("src/clock.rs"), &path).unwrap();
        p.check_disk();
        assert!(matches!(
            p.current().unwrap().conflict,
            Some(Conflict::Unavailable)
        ));
        assert_eq!(p.current().unwrap().baseline(), "read me");
        #[cfg(unix)]
        fs::remove_file(&path).unwrap();
        fs::write(&path, "read me").unwrap();
        p.check_disk();
        assert!(p.current().unwrap().conflict.is_none());
        p.save().unwrap();
        assert_eq!(fs::read_to_string(path).unwrap(), "mine");
    }

    #[test]
    fn disappeared_clean_tab_stays_reachable_for_copy_or_close() {
        let root = fixture();
        let mut p = Project::open(&root).unwrap();
        p.select("README.md").unwrap();
        p.select("src/clock.rs").unwrap();
        assert!(!p.has_unavailable_files());
        fs::remove_file(root.join("README.md")).unwrap();
        assert!(p.has_unavailable_files());
        p.select("README.md").unwrap();
        assert!(matches!(
            p.current().unwrap().conflict,
            Some(Conflict::Unavailable)
        ));
        assert_eq!(p.current().unwrap().text, "read me");
        assert!(p.close_file().is_err());
        assert_eq!(p.current().unwrap().text, "read me");
        p.discard_unavailable().unwrap();
        assert!(!p.has_unavailable_files());
        assert_eq!(p.active.as_deref(), Some("src/clock.rs"));
        assert!(p.select("README.md").is_err());
    }

    #[test]
    fn opens_files_and_preserves_edits_across_switches() {
        let root = fixture();
        let mut project = Project::open(&root).unwrap();
        project.select("src/clock.rs").unwrap();
        project.edit("local draft 🌗".into());
        project.select("README.md").unwrap();
        project.select("src/clock.rs").unwrap();
        assert_eq!(project.current().unwrap().text, "local draft 🌗");
        assert!(project.dirty());
        assert_eq!(
            fs::read_to_string(root.join("src/clock.rs")).unwrap(),
            "before"
        );
        project.save().unwrap();
        assert!(!project.dirty());
        assert_eq!(
            fs::read_to_string(root.join("src/clock.rs")).unwrap(),
            "local draft 🌗"
        );
    }

    #[test]
    fn newer_disk_version_blocks_save_and_preserves_both() {
        let root = fixture();
        let mut project = Project::open(&root).unwrap();
        project.select("README.md").unwrap();
        project.edit("draft".into());
        fs::write(root.join("README.md"), "external").unwrap();
        assert!(project.save().is_err());
        assert_eq!(project.current().unwrap().text, "draft");
        assert_eq!(
            fs::read_to_string(root.join("README.md")).unwrap(),
            "external"
        );
    }

    #[test]
    fn save_reaches_unsaved_edits_behind_another_pane() {
        let root = fixture();
        let mut p = Project::open(&root).unwrap();
        assert!(!p.saves_file());
        p.select("README.md").unwrap();
        p.dock = Some(Dock::Editor);
        assert!(p.saves_file());
        for dock in [Some(Dock::Changes), Some(Dock::Files), None] {
            p.dock = dock;
            assert!(!p.saves_file(), "nothing to save in the file");
            p.edit("draft".into());
            assert!(p.saves_file());
            p.save().unwrap();
            assert_eq!(fs::read_to_string(root.join("README.md")).unwrap(), "draft");
            assert!(!p.saves_file());
            p.edit("later".into());
            p.save().unwrap();
        }
    }

    #[test]
    fn restricts_selection_to_listed_text_files() {
        let root = fixture();
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("README.md"), root.join("alias")).unwrap();
        fs::write(root.join("binary"), [0, 255]).unwrap();
        fs::write(root.join(".env"), "fixture").unwrap();
        let mut project = Project::open(&root).unwrap();
        for name in ["../clock", "alias", "binary", ".env"] {
            assert!(project.select(name).is_err());
        }
    }
}

#[cfg(test)]
pub(crate) struct Fixture(std::path::PathBuf);
#[cfg(test)]
impl std::ops::Deref for Fixture {
    type Target = std::path::Path;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
#[cfg(test)]
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
#[cfg(test)]
pub(crate) fn fixture() -> Fixture {
    static ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let path = std::env::temp_dir().join(format!(
        "axio-window-{}-{}",
        std::process::id(),
        ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir(&path).unwrap();
    let root = Fixture(path);
    std::fs::create_dir(root.join("src")).unwrap();
    std::fs::write(root.join("README.md"), "read me").unwrap();
    std::fs::write(root.join("src/clock.rs"), "before").unwrap();
    root
}

#[cfg(test)]
#[test]
fn independent_edits_keep_middle_lines_once() {
    let review = diff(
        "one\n+ literal\ntwo\n雪\nlast\n",
        "new\n+ literal\ntwo\n雪\nend\n",
    );
    assert_eq!(review.text, "one\nnew\n+ literal\ntwo\n雪\nlast\nend\n");
    assert_eq!(review.marks, b"-+   -+");
}

#[cfg(test)]
#[test]
fn diff_keeps_unchanged_suffix_and_reports_added_lines() {
    let review = diff("one\ntwo\nthree\n", "one\n2\n2b\nthree\n");
    assert_eq!(review.text, "one\ntwo\n2\n2b\nthree\n");
    assert_eq!(review.marks, b" -++ ");
}

#[cfg(test)]
#[test]
fn review_keeps_line_endings_and_marks_missing_newlines_outside_the_source() {
    let review = diff("a\r\nb\rc\u{2028}d\u{85}old", "a\r\nb\rc\u{2028}d\u{85}new");
    assert_eq!(review.text, "a\r\nb\rc\u{2028}d\u{85}old\nnew");
    assert_eq!(&review.marks[..4], b"    ");
    assert_eq!(&review.marks[4..], [b'-' | NO_EOL, b'+' | NO_EOL]);
    assert_eq!(diff("", "\n").marks, b"+");
    assert_eq!(diff("x", "").marks, [b'-' | NO_EOL]);
    assert!(diff("", "").marks.is_empty());
    let review = diff("x\n- item", "x\n- item");
    assert_eq!(review.text, "x\n- item");
    assert_eq!(review.marks, [b' ', b' ' | NO_EOL]);
}

#[cfg(test)]
#[test]
fn saving_drafts_never_clobbers_existing_files_or_writes_binary_text() {
    let root = fixture();
    let path = root.join("Notes.md");
    assert!(save_copy(&path, "hello\0tail").is_err());
    assert!(!path.exists());
    save_copy(&path, "first 🌙").unwrap();
    assert!(save_copy(&path, "second").is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "first 🌙");
    #[cfg(unix)]
    assert_eq!(path.metadata().unwrap().mode() & 0o777, 0o600);
}

#[cfg(test)]
#[test]
fn browsing_nested_folders_keeps_siblings_open_without_touching_drafts() {
    let root = fixture();
    fs::create_dir(root.join("docs")).unwrap();
    fs::write(root.join("docs/tide.md"), "low").unwrap();
    fs::create_dir(root.join("src/nested")).unwrap();
    fs::write(root.join("src/nested/day.rs"), "sky").unwrap();
    let mut p = Project::open(&root).unwrap();
    p.select("README.md").unwrap();
    p.edit("draft".into());
    p.browse(Path::new("docs")).unwrap();
    p.browse(Path::new("src/nested")).unwrap();
    let names = |p: &Project| {
        p.files
            .entries
            .iter()
            .map(|e| e.0.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(&p),
        [
            "docs",
            "docs/tide.md",
            "src",
            "src/nested",
            "src/nested/day.rs",
            "src/clock.rs",
            "README.md"
        ]
    );
    fs::remove_file(root.join("docs/tide.md")).unwrap();
    fs::write(root.join("docs/夜.md"), "night").unwrap();
    p.browse(Path::new("")).unwrap();
    assert_eq!(names(&p)[1], "docs/夜.md");
    assert_eq!(p.current().unwrap().text, "draft");
    assert_eq!(
        fs::read_to_string(root.join("README.md")).unwrap(),
        "read me"
    );
}

#[cfg(test)]
#[test]
fn detects_external_deletion_and_retains_unsaved_file_for_recovery() {
    let root = fixture();
    let mut project = Project::open(&root).unwrap();
    project.select("README.md").unwrap();
    project.edit("pending".into());
    fs::remove_file(root.join("README.md")).unwrap();
    project.browse(Path::new("")).unwrap();
    assert!(project.save().is_err());
    assert!(!root.join("README.md").exists());
    project.active = None;
    project.select("README.md").unwrap();
    assert_eq!(project.current().unwrap().text, "pending");
}

#[cfg(test)]
#[test]
fn missing_file_resolution_never_overwrites_a_returning_file_or_discards_other_tabs() {
    let root = fixture();
    let mut p = Project::open(&root).unwrap();
    p.select("README.md").unwrap();
    p.edit("also pending".into());
    p.select("src/clock.rs").unwrap();
    p.edit("editing".into());
    let path = root.join("src/clock.rs");
    fs::remove_file(&path).unwrap();
    assert!(p.save_all().is_err());
    p.check_disk();
    assert!(p.close_file().is_err());
    fs::write(&path, "returned").unwrap();
    assert!(p.recreate_file().is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "returned");
    assert_eq!(p.current().unwrap().text, "editing");
    fs::remove_file(&path).unwrap();
    p.check_disk();
    p.recreate_file().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "editing");
    assert!(!p.current().unwrap().dirty());
    p.edit("another edit".into());
    fs::remove_file(&path).unwrap();
    p.check_disk();
    p.discard_unavailable().unwrap();
    assert_eq!(p.current().unwrap().text, "also pending");
    assert!(p.discard_unavailable().is_err());
    assert_eq!(p.save_all().unwrap(), 1);
    assert!(!path.exists());
}

#[cfg(test)]
#[test]
fn reloading_after_conflict_is_explicit_and_local_to_one_file() {
    let root = fixture();
    let mut project = Project::open(&root).unwrap();
    project.select("src/clock.rs").unwrap();
    project.edit("keep".to_owned());
    project.select("README.md").unwrap();
    project.edit("old draft".to_owned());
    fs::write(root.join("README.md"), "replacement").unwrap();
    assert!(project.save().is_err());
    project.select("README.md").unwrap();
    assert_eq!(project.current().unwrap().text, "old draft");
    project.reload().unwrap();
    assert_eq!(project.current().unwrap().text, "replacement");
    assert!(!project.current().unwrap().dirty());
    project.edit("retain on read failure".to_owned());
    fs::remove_file(root.join("README.md")).unwrap();
    assert!(project.reload().is_err());
    assert_eq!(project.current().unwrap().text, "retain on read failure");
    project.select("src/clock.rs").unwrap();
    assert_eq!(project.current().unwrap().text, "keep");
}

#[test]
fn review_from_changes_is_scoped_to_a_dirty_buffer_and_preserves_disk() {
    let root = fixture();
    let mut p = Project::open(&root).unwrap();
    p.select("README.md").unwrap();
    p.edit("local".into());
    p.select("src/clock.rs").unwrap();
    assert!(!p.review_draft("src/clock.rs"));
    assert!(p.review_draft("README.md"));
    assert!(p.editing() && p.review);
    assert_eq!(p.current().unwrap().text, "local");
    assert_eq!(
        fs::read_to_string(root.join("README.md")).unwrap(),
        "read me"
    );
    assert!(!p.review_draft("../outside"));
}

#[test]
fn editor_refuses_an_outside_hard_link_on_open_and_reload() {
    let root = fixture();
    let outside = fixture();
    let mut project = Project::open(&root).unwrap();
    project.select("README.md").unwrap();
    fs::remove_file(root.join("README.md")).unwrap();
    fs::hard_link(outside.join("src/clock.rs"), root.join("README.md")).unwrap();
    assert!(project.reload().is_err());
    assert_eq!(project.current().unwrap().text, "read me");
    let mut fresh = Project::open(&root).unwrap();
    assert!(fresh.select("README.md").is_err());
    assert!(fresh.buffers.is_empty());
}
#[test]
fn project_io_rejects_ambiguous_windows_names_and_multiple_links() {
    for name in ["key:secret", "aux.txt", "COM1", "CoM3.sh", "abc.", "foo "] {
        assert!(!crate::disk::windows_name(name));
        #[cfg(windows)]
        assert!(!visible(&Path::new("src").join(name)));
    }
    assert!(crate::disk::windows_name("花.txt"));
    let dir = fixture();
    let file = dir.join("README.md");
    assert!(crate::disk::single(&file, &file.metadata().unwrap()));
    fs::hard_link(&file, dir.join("other")).unwrap();
    assert!(!crate::disk::single(&file, &file.metadata().unwrap()));
}

#[test]
fn new_file_opens_in_the_editor_without_writing_existing_drafts() {
    let root = fixture();
    let mut p = Project::open(&root).unwrap();
    p.select("README.md").unwrap();
    p.edit("unsaved".into());
    p.create_file("src/の Notes.rs").unwrap();
    assert_eq!(p.tabs, ["README.md", "src/の Notes.rs"]);
    assert!(p.editing() && p.current().unwrap().text.is_empty() && !p.current().unwrap().dirty());
    assert_eq!(p.buffers["README.md"].text, "unsaved");
    assert_eq!(
        fs::read_to_string(root.join("README.md")).unwrap(),
        "read me"
    );
    assert!(
        p.files
            .entries
            .iter()
            .any(|(name, _)| name == "src/の Notes.rs")
    );
    p.edit("first".into());
    p.save().unwrap();
    assert_eq!(
        fs::read_to_string(root.join("src/の Notes.rs")).unwrap(),
        "first"
    );
    fs::remove_file(root.join("src/の Notes.rs")).unwrap();
    assert!(p.create_file("src/の Notes.rs").is_err());
    assert!(!root.join("src/の Notes.rs").exists());
}

#[test]
fn new_file_rejects_existing_hidden_linked_missing_or_ambiguous_destinations() {
    let root = fixture();
    let outside = fixture();
    let mut p = Project::open(&root).unwrap();
    for name in [
        "",
        "   ",
        "README.md",
        "src//double",
        "nested/missing",
        "src/.hidden",
        "src/../escape",
        ".git/config",
        "/abs",
        "src/bad\nname",
        "C:/outside",
        "src/stream:target",
    ] {
        assert!(p.create_file(name).is_err(), "{name:?}");
        assert!(p.tabs.is_empty());
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&*outside, root.join("alias")).unwrap();
        assert!(p.create_file("alias/escaped").is_err());
    }
    assert!(!outside.join("escaped").exists());
    assert_eq!(
        fs::read_to_string(root.join("README.md")).unwrap(),
        "read me"
    );
    assert!(!root.join("nested").exists());
    assert!(Project::default().create_file("without-a-project").is_err());
}

#[cfg(test)]
#[test]
fn a_returning_background_file_stops_blocking_close_only_when_readable() {
    let root = fixture();
    let mut p = Project::open(&root).unwrap();
    p.select("README.md").unwrap();
    let path = root.join("README.md");
    fs::remove_file(&path).unwrap();
    p.check_disk();
    p.select("src/clock.rs").unwrap();
    assert!(p.has_unavailable_files());
    fs::write(&path, b"\xff").unwrap();
    assert!(p.has_unavailable_files());
    fs::write(&path, "read me").unwrap();
    assert!(!p.has_unavailable_files());
    assert_eq!(p.close_other_saved(), ["README.md"]);
}

#[cfg(test)]
#[test]
fn bulk_actions_check_every_draft_and_keep_the_active_tab() {
    let root = fixture();
    let mut p = Project::open(&root).unwrap();
    p.select("README.md").unwrap();
    p.edit("one".into());
    p.select("src/clock.rs").unwrap();
    p.edit("two".into());
    fs::write(root.join("src/clock.rs"), "external").unwrap();
    assert!(p.save_all().is_err());
    assert_eq!(
        fs::read_to_string(root.join("README.md")).unwrap(),
        "read me"
    );
    assert_eq!(p.current().unwrap().text, "two");
    assert!(p.current().unwrap().conflict.is_some());
    assert!(p.close_other_saved().is_empty());
    fs::write(root.join("src/clock.rs"), "before").unwrap();
    assert_eq!(p.save_all().unwrap(), 2);
    assert!(!p.dirty());
    assert_eq!(fs::read_to_string(root.join("README.md")).unwrap(), "one");
    assert_eq!(
        fs::read_to_string(root.join("src/clock.rs")).unwrap(),
        "two"
    );
    assert_eq!(p.close_other_saved(), ["README.md"]);
    assert_eq!(p.active.as_deref(), Some("src/clock.rs"));
    assert_eq!(p.tabs, ["src/clock.rs"]);
    assert!(!p.buffers.contains_key("README.md"));
    assert_eq!(p.closed.last().unwrap().path, "README.md");
}

#[cfg(test)]
#[test]
fn combine_preserves_line_endings_and_rejects_overlapping_or_ambiguous_changes() {
    let base = "a\r\n🪸\r\nz";
    assert_eq!(
        combine(base, "A\r\n🪸\r\nz", "a\r\n🪸\r\nZ"),
        Some("A\r\n🪸\r\nZ".into())
    );
    assert_eq!(
        combine(base, "a\r\n🪸\r\nz\nmore", "🪸\r\nz"),
        Some("🪸\r\nz\nmore".into())
    );
    assert_eq!(combine(base, "A\r\n🪸\r\nz", "B\r\n🪸\r\nz"), None);
    assert_eq!(combine("a\nb", "a\nL\nb", "a\nD\nb"), None);
    assert_eq!(combine("a\nb\nc", "A\nb\nC", "a\nB\nc"), None);
    assert_eq!(combine("a\nb", "a\nb", "b"), None);
}
