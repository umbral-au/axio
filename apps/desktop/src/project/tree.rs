// Store rows in display order. Only expanded folders have children in
// memory. A refresh lists those same directories and no other subtrees.
use super::*;
use std::collections::BTreeSet;

const PER_FOLDER: usize = 500;
const MAX_ROWS: usize = 2_000;
const MAX_OPEN: usize = 32;
const SCAN_LIMIT: usize = 20_000;

#[derive(Default)]
pub(crate) struct Tree {
    pub entries: Vec<(String, bool)>,
    pub folder: PathBuf,
    open: BTreeSet<String>,
    partial: BTreeSet<String>,
}

pub(crate) struct Scan {
    root: PathBuf,
    open: BTreeSet<String>,
    folder: PathBuf,
}

fn directory(root: &Path, folder: &Path) -> io::Result<(Vec<(String, bool)>, bool)> {
    let dir = root.join(folder);
    if root.as_os_str().is_empty()
        || (!folder.as_os_str().is_empty() && !visible(folder))
        || dir.canonicalize()? != dir
        || !crate::disk::plain(&dir.symlink_metadata()?)
    {
        return Err(problem("Choose a directory inside the project."));
    }
    let mut entries = Vec::new();
    let mut partial = false;
    for (i, item) in fs::read_dir(dir)?.enumerate() {
        if i >= SCAN_LIMIT {
            partial = true;
            break;
        }
        let entry = item?;
        let path = folder.join(entry.file_name());
        if !visible(&path) {
            continue;
        }
        let ty = entry.file_type()?;
        if !ty.is_dir() && !ty.is_file() {
            continue;
        }
        #[cfg(windows)]
        if !crate::disk::plain(&entry.metadata()?) {
            continue;
        }
        if entries.len() == PER_FOLDER {
            partial = true;
            break;
        }
        entries.push((relative_name(&path), ty.is_dir()));
    }
    entries.sort_by_cached_key(|(path, dir)| (!dir, path.to_lowercase()));
    Ok((entries, partial))
}

impl Scan {
    pub fn reveal(&mut self, folder: &Path) {
        if folder.as_os_str().is_empty() || visible(folder) {
            self.folder = folder.to_owned();
            self.open.extend(
                folder
                    .ancestors()
                    .take_while(|p| !p.as_os_str().is_empty())
                    .take(MAX_OPEN)
                    .map(relative_name),
            );
        }
    }

    pub fn read(self) -> io::Result<Tree> {
        let mut tree = Tree::default();
        tree.expand(&self.root, "")?;
        // Parents sort before descendants. A deleted or replaced parent
        // cannot bring a stale subtree back on the next refresh.
        for path in self.open {
            if tree.entries.iter().any(|(name, dir)| *dir && *name == path)
                && tree.expand(&self.root, &path).is_err()
            {
                tree.partial.insert(path);
            }
        }
        let mut folder = self.folder;
        while !folder.as_os_str().is_empty() && !tree.expanded(&relative_name(&folder)) {
            folder.pop();
        }
        tree.folder = folder;
        Ok(tree)
    }
}

impl Tree {
    pub fn scan(&self, root: &Path) -> Scan {
        Scan {
            root: root.to_owned(),
            open: self.open.clone(),
            folder: self.folder.clone(),
        }
    }

    pub fn expanded(&self, path: &str) -> bool {
        self.open.contains(path)
    }

    pub fn partial(&self, path: &str) -> bool {
        self.partial.contains(path)
    }

    pub fn first_child(&self, i: usize) -> Option<&(String, bool)> {
        let (path, _) = self.entries.get(i)?;
        let next = self.entries.get(i + 1)?;
        (Path::new(&next.0).parent() == Some(Path::new(path))).then_some(next)
    }

    fn expand(&mut self, root: &Path, path: &str) -> io::Result<()> {
        let at = if path.is_empty() {
            0
        } else {
            if self.open.len() >= MAX_OPEN {
                return Err(problem("Close a folder first. Up to 32 can be expanded."));
            }
            self.entries
                .iter()
                .position(|(name, dir)| *dir && name == path)
                .ok_or_else(|| problem("Folder unavailable. Refresh Files."))?
                + 1
        };
        let (rows, partial) = directory(root, Path::new(path))?;
        if self.entries.len() + rows.len() > MAX_ROWS {
            return Err(problem(
                "Collapse a folder first. Files shows up to 2,000 items.",
            ));
        }
        self.entries.splice(at..at, rows);
        if !path.is_empty() {
            self.open.insert(path.into());
        }
        if partial {
            self.partial.insert(path.into());
        } else {
            self.partial.remove(path);
        }
        Ok(())
    }

    pub fn toggle(&mut self, root: &Path, path: &str) -> io::Result<()> {
        if path.is_empty() {
            return Err(problem("Choose a project folder."));
        }
        if self.expanded(path) {
            let folder = Path::new(path);
            self.entries
                .retain(|(name, _)| name == path || !Path::new(name).starts_with(folder));
            self.open.retain(|p| !Path::new(p).starts_with(folder));
            self.partial.retain(|p| !Path::new(p).starts_with(folder));
            self.folder = folder.parent().unwrap_or(Path::new("")).to_owned();
        } else {
            self.expand(root, path)?;
            self.folder = path.into();
        }
        Ok(())
    }
}

impl Project {
    // Reference the same buffer above the tree when its normal row is
    // collapsed, temporarily unavailable, or replaced by a directory.
    pub fn detached_files(&self) -> impl Iterator<Item = (&String, &Buffer)> {
        self.buffers.iter().filter(|(name, b)| {
            (b.dirty() || self.active.as_ref() == Some(name))
                && !self.files.entries.iter().any(|(f, dir)| !dir && f == *name)
        })
    }

    // The path shown at a row in Files, and whether it is a folder.
    pub fn row(&self, i: usize) -> Option<(&str, bool)> {
        let pinned = self.detached_files().map(|(file, _)| (file, false));
        let tree = self.files.entries.iter().map(|(file, dir)| (file, *dir));
        let (path, folder) = pinned.chain(tree).nth(i)?;
        Some((path, folder))
    }

    pub fn new_file_folder(&self, row: Option<usize>) -> &Path {
        if self.editing()
            && let Some(file) = &self.active
        {
            return Path::new(file).parent().unwrap_or(Path::new(""));
        }
        if let Some((name, dir)) = row.and_then(|i| self.row(i)) {
            let path = Path::new(name);
            return if dir {
                path
            } else {
                path.parent().unwrap_or(Path::new(""))
            };
        }
        &self.files.folder
    }

    pub fn browse(&mut self, folder: &Path) -> io::Result<()> {
        let mut scan = self.files.scan(&self.root);
        if !folder.as_os_str().is_empty() {
            if !visible(folder) {
                return Err(problem("Choose a directory inside the project."));
            }
            scan.reveal(folder);
        }
        self.file_scan = None;
        self.files = scan.read()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collapse_is_component_aware_and_never_drops_a_hidden_edit() {
        let root = fixture();
        fs::create_dir_all(root.join("src/夜")).unwrap();
        fs::create_dir(root.join("src2")).unwrap();
        fs::write(root.join("src2/light"), "test").unwrap();
        let mut p = Project::open(&root).unwrap();
        p.select("src/clock.rs").unwrap();
        p.edit("keep".into());
        p.browse(Path::new("src/夜")).unwrap();
        p.open.files.toggle(&p.open.root, "src2").unwrap();
        p.open.files.toggle(&p.open.root, "src").unwrap();
        assert_eq!(
            p.files
                .entries
                .iter()
                .map(|row| row.0.as_str())
                .collect::<Vec<_>>(),
            ["src", "src2", "src2/light", "README.md"]
        );
        assert!(p.files.expanded("src2"));
        assert!(!p.files.expanded("src/夜"));
        assert_eq!(p.current().unwrap().text, "keep");
        assert!(p.open.files.toggle(&p.open.root, "src/夜").is_err());
        assert!(p.open.files.toggle(&p.open.root, "../outside").is_err());
        p.open.files.toggle(&p.open.root, "src").unwrap();
        assert!(!p.files.expanded("src/夜"));
    }

    #[test]
    fn bounded_listing_shows_partial_and_forgets_a_removed_folder() {
        let root = fixture();
        for i in 0..=PER_FOLDER {
            fs::write(root.join(format!("src/f{i}.txt")), "").unwrap();
        }
        let mut p = Project::open(&root).unwrap();
        p.open.files.toggle(&p.open.root, "src").unwrap();
        assert!(p.files.partial("src"));
        assert!(!p.files.partial(""));
        assert_eq!(p.files.entries.len(), PER_FOLDER + 2);
        fs::remove_dir_all(root.join("src")).unwrap();
        p.browse(Path::new("")).unwrap();
        assert_eq!(p.files.entries, [("README.md".into(), false)]);
        assert!(!p.files.partial("src"));
        assert!(!p.files.expanded("src"));
        assert_eq!(p.files.folder, Path::new(""));
    }

    #[cfg(unix)]
    #[test]
    fn replacing_a_folder_with_a_link_does_not_reveal_its_target() {
        let root = fixture();
        let outside = fixture();
        fs::write(outside.join("unrelated"), "other").unwrap();
        fs::write(root.join("src/.hidden"), "").unwrap();
        let mut p = Project::open(&root).unwrap();
        p.open.files.toggle(&p.open.root, "src").unwrap();
        assert_eq!(p.files.entries.len(), 3);
        fs::remove_dir_all(root.join("src")).unwrap();
        std::os::unix::fs::symlink(&*outside, root.join("src")).unwrap();
        p.open.files.toggle(&p.open.root, "src").unwrap();
        assert!(p.open.files.toggle(&p.open.root, "src").is_err());
        p.browse(Path::new("")).unwrap();
        assert_eq!(p.files.entries, [("README.md".into(), false)]);
    }

    #[test]
    fn a_new_folder_with_the_same_name_never_hides_the_edited_buffer() {
        let root = fixture();
        let mut p = Project::open(&root).unwrap();
        p.browse(Path::new("src")).unwrap();
        p.select("src/clock.rs").unwrap();
        p.edit("recover this".into());
        fs::remove_file(root.join("src/clock.rs")).unwrap();
        fs::create_dir(root.join("src/clock.rs")).unwrap();
        p.browse(Path::new("")).unwrap();
        let detached: Vec<_> = p.detached_files().map(|(key, _)| key.as_str()).collect();
        assert_eq!(detached, ["src/clock.rs"]);
        assert_eq!(p.new_file_folder(Some(0)), Path::new("src"));
        assert_eq!(p.new_file_folder(Some(2)), Path::new("src/clock.rs"));
        p.select("src/clock.rs").unwrap();
        assert!(p.save().is_err());
        assert!(root.join("src/clock.rs").is_dir());
        assert_eq!(p.current().unwrap().text, "recover this");
    }

    #[test]
    fn opening_another_branch_at_capacity_keeps_every_visible_sibling() {
        let root = fixture();
        for i in 0..=MAX_OPEN {
            fs::create_dir(root.join(format!("dir{i}"))).unwrap();
        }
        let mut p = Project::open(&root).unwrap();
        for i in 0..MAX_OPEN {
            p.open
                .files
                .toggle(&p.open.root, &format!("dir{i}"))
                .unwrap();
        }
        let original = p.files.entries.clone();
        assert!(p.open.files.toggle(&p.open.root, "src").is_err());
        assert_eq!(p.files.entries, original);
        assert!(!p.files.expanded("src"));
        p.open.files.toggle(&p.open.root, "dir0").unwrap();
        p.open.files.toggle(&p.open.root, "src").unwrap();
        assert!(
            p.files
                .entries
                .iter()
                .any(|(path, _)| path == "src/clock.rs")
        );
    }
}
