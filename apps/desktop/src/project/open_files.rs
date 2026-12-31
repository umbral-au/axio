//! The files a project has open: showing, closing, reading again and saving them.
use super::*;

const CONFLICT: &str =
    "The file changed outside Axio. Your draft is safe. Save a copy to keep both versions.";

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

    /// Without room for both, the pane makes way if the keyboard is in the chat.
    /// With room again it comes back. Says whether it just did.
    pub fn share(&mut self, fits: bool, makes_way: bool) -> bool {
        if makes_way {
            self.aside = self.dock.take();
        } else if self.dock.is_some() {
            self.aside = None;
        } else if fits {
            // Somebody can delete the last file while its pane is away.
            let file = self.active.is_some();
            self.dock = self.aside.take().filter(|it| file || *it != Dock::Editor);
            return self.dock.is_some();
        }
        false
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
            let name = self.open.active.as_ref().unwrap();
            self.open.recent.retain(|p| p != name);
            self.open.recent.insert(0, name.clone());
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

    pub(super) fn select_verified<T>(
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

    pub(crate) fn activate_file(&mut self, name: &str) {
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
            .open
            .active
            .as_ref()
            .ok_or_else(|| problem("No open file."))?;
        let buf = self
            .open
            .buffers
            .get_mut(name)
            .ok_or_else(|| problem("No open file."))?;
        let path = self.open.root.join(name);
        let parent = path.parent().ok_or_else(|| problem("Missing folder."))?;
        if buf.conflict != Some(Conflict::Unavailable)
            || self.open.root.as_os_str().is_empty()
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

    pub(super) fn forget_replacement(&mut self, name: &str) {
        if self
            .search
            .undo_replace
            .as_ref()
            .is_some_and(|batch| batch.contains(name))
        {
            self.search.undo_replace = None;
        }
    }

    pub(super) fn retire_tab(&mut self, i: usize) {
        let name = self.tabs.remove(i);
        self.forget_replacement(&name);
        self.recent.retain(|tab| tab != &name);
        self.remember_closed(name, i);
    }

    pub fn close_other_saved(&mut self) -> Vec<String> {
        let mut closed = Vec::new();
        for i in (0..self.tabs.len()).rev() {
            let name = &self.open.tabs[i];
            if self.active.as_ref() == Some(name) {
                continue;
            }
            let Some(buf) = self.open.buffers.get_mut(name) else {
                continue;
            };
            if buf.dirty() {
                continue;
            }
            buf.observe_disk(regular(&self.open.root, name).and_then(|p| read_text(&p)));
            if buf.conflict.is_none() {
                closed.push(name.clone());
                self.retire_tab(i);
            }
        }
        closed
    }

    pub(super) fn load<T>(
        &mut self,
        name: &str,
        verify: impl FnOnce(&str) -> io::Result<T>,
    ) -> io::Result<T> {
        let text = read_text(&regular(&self.root, name)?)?;
        let target = verify(&text)?;
        if let Some(cursor) = self.positions.get_mut(name)
            && let Some(buffer) = self.open.buffers.get(name)
            && !buffer.keep_edits()
            && buffer.text != text
        {
            *cursor = position::relocate(&buffer.text, &text, *cursor);
        }
        self.install_text(name, text);
        Ok(target)
    }

    pub(crate) fn install_text(&mut self, name: &str, text: String) {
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
        match &self.open.active {
            Some(name) => self.open.buffers.get_mut(name).unwrap().text = text,
            None => self.chat_mut().note = text,
        }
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
        let Some(name) = self.open.active.as_ref() else {
            return false;
        };
        let Some(buffer) = self.open.buffers.get_mut(name) else {
            return false;
        };
        buffer.observe_disk(regular(&self.open.root, name).and_then(|path| read_text(&path)))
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
        let buf = self.open.buffers.get_mut(name).unwrap();
        buf.observe_disk(regular(&self.open.root, name).and_then(|path| read_text(&path)));
        if buf.conflict.is_some() {
            return Err(problem(CONFLICT));
        }
        if !buf.dirty() {
            return Ok(());
        }
        let path = regular(&self.open.root, name)?;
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
            if regular(&self.open.root, name)? != path || read_text(&path)? != buf.original {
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

fn check_stamp(text: &str, stamp: Option<&str>) -> io::Result<()> {
    if stamp.is_some_and(|s| s != crate::drafts::fingerprint(text.as_bytes())) {
        return Err(problem("The file changed since the search."));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn a_pane_makes_way_once_and_comes_back_once() {
        let mut p = Project {
            dock: Some(Dock::Editor),
            ..Default::default()
        };
        p.active = Some("tide.txt".into());
        let (narrow, wide) = (false, true);
        assert!(!p.share(wide, false));
        assert!(p.dock == Some(Dock::Editor));
        assert!(!p.share(narrow, true));
        // The window's new size and the next frame both look.
        for _ in 0..3 {
            assert!(!p.share(narrow, false));
            assert!(p.dock.is_none() && p.aside == Some(Dock::Editor));
        }
        assert!(p.share(wide, false), "the pane is not back");
        for _ in 0..3 {
            assert!(!p.share(wide, false), "it came back again");
            assert!(p.dock == Some(Dock::Editor) && p.aside.is_none());
        }
        // Without the keyboard in the chat it covers that, as before.
        assert!(!p.share(narrow, false));
        assert!(p.dock == Some(Dock::Editor) && p.aside.is_none());
    }

    #[test]
    fn a_pane_that_made_way_is_forgotten_when_another_opens() {
        let mut p = Project {
            dock: Some(Dock::Editor),
            ..Default::default()
        };
        p.share(false, true);
        p.dock = Some(Dock::Files);
        assert!(!p.share(false, false));
        p.dock = None;
        assert!(!p.share(true, false));
        assert!(p.dock.is_none());
    }

    #[test]
    fn a_file_deleted_while_its_pane_made_way_brings_no_empty_editor_back() {
        let root = fixture();
        let mut p = Project::open(&root).unwrap();
        for (path, left) in [("README.md", true), ("src/clock.rs", false)] {
            p.select("src/clock.rs").unwrap();
            p.select(path).unwrap();
            p.dock = Some(Dock::Editor);
            p.share(false, true);
            let target = p.target(path).unwrap();
            p.delete_file(&target).unwrap();
            assert_eq!(p.active.is_some(), left);
            assert_eq!(p.share(true, false), left);
            assert_eq!(p.editing(), left);
            assert_eq!(p.dock.is_some(), left, "an editor without a file");
        }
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
        assert!(
            p.editing() && p.current().unwrap().text.is_empty() && !p.current().unwrap().dirty()
        );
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
}
