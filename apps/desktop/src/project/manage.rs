// Folders are created one at a time. Regular files move or are deleted one
// at a time. Nothing here replaces a file or removes a folder.
use super::*;
#[cfg(unix)]
use std::os::unix::fs::MetadataExt as _;
use std::time::SystemTime;

const TAKEN: &str = "That name already exists. Choose a new name.";
const CHANGED: &str = "The file changed or is no longer there. Refresh Files and choose it again.";

// The file as it was when the user chose it. A confirmation only applies to
// this version. A replaced, edited or linked file needs a new choice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub path: String,
    version: Version,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Version {
    device: u64,
    inode: u64,
    size: u64,
    modified: SystemTime,
}

#[cfg(test)]
impl Target {
    pub fn sample() -> Self {
        Self {
            path: "wave.txt".into(),
            version: Version {
                device: 0,
                inode: 0,
                size: 0,
                modified: SystemTime::UNIX_EPOCH,
            },
        }
    }
}

impl Version {
    fn read(path: &Path) -> io::Result<Self> {
        // The opened handle also refuses a second hard link to the file.
        let file = crate::disk::read(path)?;
        let meta = file.metadata()?;
        if !meta.is_file() {
            return Err(problem("Choose a regular file inside the project."));
        }
        #[cfg(unix)]
        let (device, inode) = (meta.dev(), meta.ino());
        #[cfg(windows)]
        let (device, inode, _) = crate::disk::info(&file)?;
        Ok(Self {
            device,
            inode,
            size: meta.len(),
            modified: meta.modified()?,
        })
    }
}

fn taken(error: io::Error) -> io::Error {
    if error.kind() == io::ErrorKind::AlreadyExists {
        problem(TAKEN)
    } else {
        error
    }
}

impl Target {
    pub fn read(root: &Path, name: &str) -> io::Result<Self> {
        Ok(Self {
            path: name.into(),
            version: Version::read(&regular(root, name)?)?,
        })
    }
}

impl Project {
    // A visible path in a folder that exists and is not reached by a link.
    pub(super) fn new_path(&self, name: &str) -> io::Result<PathBuf> {
        let path = Path::new(name);
        if self.root.as_os_str().is_empty()
            || name.len() > 4096
            || name.trim() != name
            || !visible(path)
            || relative_name(path) != name
            || !name.split('/').all(crate::disk::windows_name)
        {
            return Err(problem("Use a visible project path such as src/notes.txt."));
        }
        let folder = path.parent().ok_or_else(|| problem("Enter a name."))?;
        let parent = self.root.join(folder);
        if !parent.is_dir() || parent.canonicalize()? != parent {
            return Err(problem("Choose an existing folder inside this project."));
        }
        if self.buffers.contains_key(name) {
            return Err(problem("That file already has an open tab."));
        }
        Ok(self.root.join(path))
    }

    pub fn create_folder(&mut self, name: &str) -> io::Result<()> {
        let path = self.new_path(name)?;
        fs::create_dir(path).map_err(taken)?;
        let _ = self.browse(Path::new(name));
        Ok(())
    }

    pub fn target(&self, name: &str) -> io::Result<Target> {
        Target::read(&self.root, name)
    }

    fn verify(&self, target: &Target) -> io::Result<PathBuf> {
        if self.target(&target.path).is_ok_and(|now| now == *target) {
            Ok(self.root.join(&target.path))
        } else {
            Err(problem(CHANGED))
        }
    }

    // On a case-insensitive disk, the new name can already lead to this file.
    // It has only one link, so both names are then the same directory entry.
    fn renames_itself(target: &Target, path: &Path) -> bool {
        Version::read(path).is_ok_and(|version| version == target.version)
    }

    pub fn check_move(&self, target: &Target, to: &str) -> io::Result<()> {
        self.verify(target)?;
        if to == target.path {
            return Err(problem("Enter a different name or folder."));
        }
        let path = self.new_path(to)?;
        if path.symlink_metadata().is_ok() && !Self::renames_itself(target, &path) {
            return Err(problem(TAKEN));
        }
        Ok(())
    }

    pub fn move_file(&mut self, target: &Target, to: &str) -> io::Result<()> {
        self.check_move(target, to)?;
        let (from, path) = (self.root.join(&target.path), self.root.join(to));
        // Even a case-only rename must refuse a different file that
        // appeared between confirmation and the filesystem operation.
        crate::disk::move_new(&from, &path).map_err(taken)?;
        self.follow_move(&target.path, to);
        if let Some(buffer) = self.open.buffers.get_mut(to) {
            buffer.observe_disk(regular(&self.open.root, to).and_then(|path| read_text(&path)));
        }
        self.changes.stale = true;
        let _ = self.browse(Path::new(to).parent().unwrap_or(Path::new("")));
        Ok(())
    }

    // Edits and locations belong to the file, so they take its new path.
    // Anything left over from an earlier file at that path is out of date.
    fn follow_move(&mut self, from: &str, to: &str) {
        self.editor_scan = None;
        self.forget_path(to);
        if let Some(buffer) = self.buffers.remove(from) {
            self.buffers.insert(to.into(), buffer);
        }
        if let Some(cursor) = self.positions.remove(from) {
            self.positions.insert(to.into(), cursor);
        }
        let names = self.open.tabs.iter_mut();
        let names = names
            .chain(self.open.closed.iter_mut().map(|tab| &mut tab.path))
            .chain(&mut self.open.recent);
        for name in names.chain(&mut self.open.active) {
            if *name == from {
                *name = to.into();
            }
        }
        self.navigation.rename(from, to);
        self.forget_replacement(from);
        if let Some(results) = &mut self.search.results {
            results.rename(from, to);
        }
    }

    fn forget_path(&mut self, name: &str) {
        self.forget_replacement(name);
        self.positions.remove(name);
        self.closed.retain(|tab| tab.path != name);
        self.recent.retain(|path| path != name);
        self.navigation.forget(name);
    }

    pub fn check_delete(&mut self, target: &Target) -> io::Result<()> {
        let path = self.verify(target)?;
        if let Some(buffer) = self.buffers.get_mut(&target.path) {
            buffer.observe_disk(read_text(&path));
            if buffer.dirty() || buffer.conflict.is_some() {
                return Err(problem(
                    "Save or reload this file before deleting it. Its tab has different text.",
                ));
            }
        }
        Ok(())
    }

    pub fn delete_file(&mut self, target: &Target) -> io::Result<()> {
        self.check_delete(target)?;
        fs::remove_file(self.root.join(&target.path))?;
        let name = &target.path;
        if let Some(i) = self.tabs.iter().position(|tab| tab == name) {
            self.retire_tab(i);
            if self.active.as_ref() == Some(name) {
                self.active = self.tabs.get(i).or_else(|| self.tabs.last()).cloned();
                self.check_disk();
                self.review = false;
                if self.active.is_none() && self.dock == Some(Dock::Editor) {
                    self.dock = Some(Dock::Files);
                }
            }
        }
        // Reopening a closed tab cannot bring a deleted file back.
        self.forget_path(name);
        self.changes.stale = true;
        let _ = self.browse(Path::new(""));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(root: &Path, name: &str) -> String {
        fs::read_to_string(root.join(name)).unwrap()
    }

    fn listed(p: &Project, name: &str) -> bool {
        p.files.entries.iter().any(|(path, _)| path == name)
    }

    fn at(n: usize) -> Selection {
        Selection {
            anchor: n,
            caret: n,
        }
    }

    #[test]
    fn a_new_folder_appears_in_files_and_leaves_tabs_and_edits_alone() {
        let root = fixture();
        let mut p = Project::open(&root).unwrap();
        p.select("README.md").unwrap();
        p.edit("draft".into());
        p.create_folder("src/夜 notes").unwrap();
        assert!(root.join("src/夜 notes").is_dir());
        assert!(listed(&p, "src/夜 notes"));
        assert_eq!(p.new_file_folder(None), Path::new("src/夜 notes"));
        assert_eq!(p.tabs, ["README.md"]);
        assert_eq!(p.current().unwrap().text, "draft");
        assert_eq!(read(&root, "README.md"), "read me");
    }

    #[test]
    fn a_new_folder_needs_one_free_visible_name_in_an_existing_folder() {
        let root = fixture();
        let outside = fixture();
        let mut p = Project::open(&root).unwrap();
        for name in [
            "",
            " ",
            "src",
            "src/",
            "README.md",
            "README.md/child",
            "missing/child",
            "src//double",
            "src/../escape",
            "../escape",
            "/abs",
            ".hidden",
            "src/.hidden",
            "bad\nname",
            "C:/outside",
            "aux",
            "trailing ",
        ] {
            assert!(p.create_folder(name).is_err(), "{name:?}");
        }
        p.select("src/clock.rs").unwrap();
        p.edit("keep".into());
        fs::remove_file(root.join("src/clock.rs")).unwrap();
        assert!(p.create_folder("src/clock.rs").is_err());
        assert!(!root.join("src/clock.rs").exists());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&*outside, root.join("alias")).unwrap();
            std::os::unix::fs::symlink("gone", root.join("dangling")).unwrap();
            assert!(p.create_folder("alias/child").is_err());
            assert!(p.create_folder("dangling").is_err());
        }
        assert!(!outside.join("child").exists());
        assert!(!root.join("missing").exists());
        assert!(Project::default().create_folder("nowhere").is_err());
    }

    #[test]
    fn a_move_carries_the_tab_edits_and_editor_locations_to_the_new_path() {
        let root = fixture();
        let mut p = Project::open(&root).unwrap();
        fs::write(root.join("other.txt"), "other").unwrap();
        p.select("src/clock.rs").unwrap();
        p.remember_selection(Some(at(2)));
        let from = p.place().unwrap();
        p.select("README.md").unwrap();
        p.jumped(from, at(1));
        p.select("other.txt").unwrap();
        p.edit("other draft".into());
        p.select("src/clock.rs").unwrap();
        p.dock = Some(Dock::Editor);
        p.record_visit();
        p.positions.insert("src/clock.rs".into(), 4);
        p.positions.insert("moved.rs".into(), 99);

        let target = p.target("src/clock.rs").unwrap();
        p.check_move(&target, "moved.rs").unwrap();
        p.move_file(&target, "moved.rs").unwrap();
        assert_eq!(p.tabs, ["moved.rs", "README.md", "other.txt"]);
        assert_eq!(p.active.as_deref(), Some("moved.rs"));
        assert_eq!(p.recent, ["moved.rs"]);
        assert_eq!(p.positions.get("moved.rs"), Some(&4));
        assert!(!p.positions.contains_key("src/clock.rs"));
        assert!(!p.buffers.contains_key("src/clock.rs"));
        assert!(p.changes.stale && listed(&p, "moved.rs"));
        assert_eq!(p.buffers["other.txt"].text, "other draft");
        assert!(!root.join("src/clock.rs").exists());
        assert_eq!(read(&root, "moved.rs"), "before");

        p.select("README.md").unwrap();
        p.remember_selection(Some(at(1)));
        assert_eq!(p.navigate(false), Ok(Some(at(2))));
        assert_eq!(p.active.as_deref(), Some("moved.rs"));
    }

    #[test]
    fn unsaved_edits_move_unwritten_and_save_to_the_new_path_only() {
        let root = fixture();
        let mut p = Project::open(&root).unwrap();
        p.select("README.md").unwrap();
        p.edit("draft 🌊".into());
        let target = p.target("README.md").unwrap();
        p.move_file(&target, "src/guide.md").unwrap();
        assert_eq!(read(&root, "src/guide.md"), "read me");
        assert!(p.current().unwrap().dirty() && p.current().unwrap().conflict.is_none());
        p.save().unwrap();
        assert_eq!(read(&root, "src/guide.md"), "draft 🌊");
        assert!(!root.join("README.md").exists());
    }

    #[test]
    fn a_move_keeps_a_recovered_or_conflicting_edit_unresolved() {
        let root = fixture();
        let mut p = Project::open(&root).unwrap();
        p.select("README.md").unwrap();
        p.edit("mine".into());
        fs::write(root.join("README.md"), "theirs").unwrap();
        p.select("src/clock.rs").unwrap();
        p.edit("recovered".into());
        p.buffers.get_mut("src/clock.rs").unwrap().recovered_base = Some("f".repeat(64));
        for (from, to) in [("README.md", "a.md"), ("src/clock.rs", "b.rs")] {
            let target = p.target(from).unwrap();
            p.move_file(&target, to).unwrap();
            p.select(to).unwrap();
            assert!(p.current().unwrap().dirty());
            assert!(p.current().unwrap().conflict.is_some());
            assert!(p.save().is_err());
        }
        assert_eq!(p.buffers["a.md"].text, "mine");
        assert_eq!(p.buffers["b.rs"].text, "recovered");
        assert_eq!(p.buffers["b.rs"].recovered_base, Some("f".repeat(64)));
        assert_eq!(read(&root, "a.md"), "theirs");
    }

    #[test]
    fn a_move_never_replaces_a_file_folder_link_or_open_tab() {
        let root = fixture();
        let outside = fixture();
        let mut p = Project::open(&root).unwrap();
        fs::write(root.join("gone.txt"), "x").unwrap();
        p.select("gone.txt").unwrap();
        p.edit("only copy".into());
        fs::remove_file(root.join("gone.txt")).unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("nowhere", root.join("dangling")).unwrap();
            std::os::unix::fs::symlink(&*outside, root.join("alias")).unwrap();
        }
        let target = p.target("README.md").unwrap();
        for to in [
            "",
            "README.md",
            "src/clock.rs",
            "src",
            "src/",
            "gone.txt",
            "missing/README.md",
            "../README.md",
            ".hidden",
            "src/con.txt",
            #[cfg(unix)]
            "dangling",
            #[cfg(unix)]
            "alias/README.md",
        ] {
            assert!(p.check_move(&target, to).is_err(), "{to:?}");
            assert!(p.move_file(&target, to).is_err(), "{to:?}");
        }
        assert_eq!(read(&root, "README.md"), "read me");
        assert_eq!(read(&root, "src/clock.rs"), "before");
        assert_eq!(read(&outside, "README.md"), "read me");
        assert_eq!(p.buffers["gone.txt"].text, "only copy");
        // The filesystem refuses too, if a file appears after the check.
        let (from, to) = (p.root.join("README.md"), p.root.join("src/clock.rs"));
        let refused = crate::disk::move_new(&from, &to).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(read(&root, "src/clock.rs"), "before");
    }

    #[test]
    fn a_rename_can_change_only_the_case_of_a_name() {
        let root = fixture();
        let mut p = Project::open(&root).unwrap();
        let target = p.target("README.md").unwrap();
        p.check_move(&target, "Readme.md").unwrap();
        p.move_file(&target, "Readme.md").unwrap();
        assert!(listed(&p, "Readme.md") && !listed(&p, "README.md"));
        assert_eq!(read(&root, "Readme.md"), "read me");
    }

    #[test]
    fn only_a_visible_unlinked_file_can_be_chosen() {
        let root = fixture();
        let p = Project::open(&root).unwrap();
        fs::write(root.join(".env"), "x").unwrap();
        fs::write(root.join("shared"), "x").unwrap();
        fs::hard_link(root.join("shared"), root.join("twin")).unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("README.md", root.join("alias.md")).unwrap();
            std::os::unix::fs::symlink("src", root.join("linked")).unwrap();
        }
        for name in [
            "",
            "src",
            "missing",
            ".env",
            "shared",
            "../README.md",
            #[cfg(unix)]
            "alias.md",
            #[cfg(unix)]
            "linked/clock.rs",
        ] {
            assert!(p.target(name).is_err(), "{name:?}");
        }
        fs::write(root.join("image.bin"), [0, 255]).unwrap();
        assert!(p.target("image.bin").is_ok());
        assert!(Project::default().target("README.md").is_err());
    }

    #[test]
    fn a_confirmation_expires_when_the_file_changes_disappears_or_is_replaced() {
        let root = fixture();
        let mut p = Project::open(&root).unwrap();
        let path = root.join("README.md");
        let refused = |p: &mut Project, target: &Target| {
            assert!(p.check_move(target, "new.md").is_err());
            assert!(p.move_file(target, "new.md").is_err());
            assert!(p.check_delete(target).is_err());
            assert!(p.delete_file(target).is_err());
            assert!(!root.join("new.md").exists());
        };
        let target = p.target("README.md").unwrap();
        fs::write(&path, "edited since").unwrap();
        refused(&mut p, &target);
        assert_eq!(read(&root, "README.md"), "edited since");

        let target = p.target("README.md").unwrap();
        fs::write(root.join("staged"), "edited since").unwrap();
        fs::rename(root.join("staged"), &path).unwrap();
        refused(&mut p, &target);
        assert_eq!(read(&root, "README.md"), "edited since");

        let target = p.target("README.md").unwrap();
        fs::remove_file(&path).unwrap();
        refused(&mut p, &target);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("src/clock.rs", &path).unwrap();
            refused(&mut p, &target);
            assert!(path.symlink_metadata().unwrap().is_symlink());
        }
        assert_eq!(read(&root, "src/clock.rs"), "before");
    }

    #[test]
    fn deleting_one_file_closes_only_its_tab_and_forgets_its_locations() {
        let root = fixture();
        let mut p = Project::open(&root).unwrap();
        fs::write(root.join("other.txt"), "other").unwrap();
        p.select("other.txt").unwrap();
        p.edit("other draft".into());
        p.select("README.md").unwrap();
        p.remember_selection(Some(at(1)));
        let from = p.place().unwrap();
        p.select("src/clock.rs").unwrap();
        p.jumped(from, at(0));
        p.select("README.md").unwrap();
        p.dock = Some(Dock::Editor);
        let target = p.target("README.md").unwrap();
        p.check_delete(&target).unwrap();
        assert!(root.join("README.md").exists());
        p.delete_file(&target).unwrap();
        assert!(!root.join("README.md").exists());
        assert_eq!(p.tabs, ["other.txt", "src/clock.rs"]);
        assert_eq!(p.active.as_deref(), Some("src/clock.rs"));
        assert!(p.editing() && p.closed.is_empty() && p.changes.stale);
        assert!(!p.navigation.can_go(false) && !listed(&p, "README.md"));
        assert_eq!(p.buffers["other.txt"].text, "other draft");

        // An unopened file leaves the editor where it was.
        fs::write(root.join("src/data.bin"), [0, 255]).unwrap();
        let target = p.target("src/data.bin").unwrap();
        p.delete_file(&target).unwrap();
        assert_eq!(p.active.as_deref(), Some("src/clock.rs"));
        assert!(root.join("src").is_dir());
        let target = p.target("src/clock.rs").unwrap();
        p.delete_file(&target).unwrap();
        assert_eq!(p.active.as_deref(), Some("other.txt"));
        assert!(root.join("src").is_dir());
    }

    #[test]
    fn a_file_with_unsaved_or_outdated_text_is_never_deleted() {
        let root = fixture();
        let mut p = Project::open(&root).unwrap();
        p.select("README.md").unwrap();
        p.edit("draft".into());
        let target = p.target("README.md").unwrap();
        assert!(p.check_delete(&target).is_err());
        assert!(p.delete_file(&target).is_err());
        assert_eq!(p.current().unwrap().text, "draft");
        p.select("src/clock.rs").unwrap();
        fs::write(root.join("src/clock.rs"), "newer on disk").unwrap();
        let target = p.target("src/clock.rs").unwrap();
        assert!(p.delete_file(&target).is_err());
        assert_eq!(read(&root, "src/clock.rs"), "newer on disk");
        assert_eq!(read(&root, "README.md"), "read me");
        assert_eq!(p.tabs, ["README.md", "src/clock.rs"]);
    }
}
