//! Existing worktrees of the open repository. Listing reads only the
//! repository's own records, after it has ended a removal that was cut short.
//! Axio opens a listed folder only in `verify`, once it has been chosen. Only
//! creating and removing one write to Git.
mod aside;
pub mod lost;
pub mod made;
pub mod remove;
pub mod setup;
pub mod task;
pub mod trash;
use super::{Run, TIME, git};
use std::io::{ErrorKind, Read};
use std::path::{Component, MAIN_SEPARATOR, Path, PathBuf};
use std::time::Instant;

const SHOWN: usize = 128;
const OUTPUT: usize = 1024 * 1024;
pub(crate) const PATH: usize = 4096;
pub(crate) const BRANCH: usize = 1024;

const TOP: &str = "Open the top folder of a Git working tree to see its worktrees.";
const NETWORK: &str = "Worktrees on a network share are not supported.";
const FAILED: &str = "Git could not list the worktrees.";
const CHANGED: &str = "This worktree changed. Refresh the list and choose it again.";
const FOREIGN: &str = "This folder is no longer a worktree of the project.";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Worktree {
    pub path: PathBuf,
    /// Short name, or empty when detached.
    pub branch: String,
    /// Full commit ID, or empty before the first commit.
    pub head: String,
    pub locked: bool,
    pub incomplete: bool,
    /// Nothing is at `path`, so only Git's own record of it is left.
    pub gone: bool,
}
pub struct Listing {
    pub rows: Vec<Worktree>,
    /// The folder that the others were added to. Git lists it first.
    pub main: Option<PathBuf>,
    /// Records left out, including any past the display limit.
    pub skipped: usize,
}

pub fn list(root: &Path) -> Result<Listing, &'static str> {
    let deadline = Instant::now() + TIME;
    let project = repository(root, deadline)?;
    aside::settle(&project.common);
    let mut found = scan(&project, deadline)?;
    found.skipped += found.rows.len().saturating_sub(SHOWN);
    found.rows.truncate(SHOWN);
    Ok(found)
}

/// Checks a chosen worktree again and returns its canonical folder.
pub fn verify(root: &Path, selected: &Worktree) -> Result<PathBuf, &'static str> {
    if selected.incomplete {
        return Err(
            "This worktree has not finished checking out. Check it in Git before opening it.",
        );
    }
    registered(root, selected)
}

fn registered(root: &Path, selected: &Worktree) -> Result<PathBuf, &'static str> {
    let deadline = Instant::now() + TIME;
    let project = repository(root, deadline)?;
    if !scan(&project, deadline)?.rows.contains(selected) {
        return Err(CHANGED);
    }
    let path = &selected.path;
    let real = path
        .symlink_metadata()
        .ok()
        .filter(|m| m.is_dir() && crate::disk::plain(m))
        .and_then(|_| path.canonicalize().ok())
        .filter(|real| same(real, path))
        .ok_or("This worktree folder is missing or linked to another place.")?;
    let place = Place::find(&real, deadline)?.ok_or(FOREIGN)?;
    if !same(&place.top, &real)
        || place.common != project.common
        || !place.owner().is_some_and(|owner| same(&owner, &real))
    {
        return Err(FOREIGN);
    }
    Ok(real)
}

/// Where Git keeps its record of a listed worktree whose folder is gone.
fn record(common: &Path, selected: &Worktree) -> Result<PathBuf, &'static str> {
    let store = Place {
        top: common.to_owned(),
        common: common.to_owned(),
        admin: common.to_owned(),
    };
    let rows = scan(&store, Instant::now() + TIME)?.rows;
    if !selected.gone || !rows.contains(selected) {
        return Err(CHANGED);
    }
    let records = std::fs::read_dir(common.join("worktrees")).map_err(|_| FAILED)?;
    let mut own = records
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.path())
        .filter(|admin| made_for(admin).is_some_and(|folder| same(&folder, &selected.path)));
    match (own.next(), own.next()) {
        (Some(admin), None) => Ok(admin),
        _ => Err(CHANGED),
    }
}

/// The folder of a record as it is written there, whether it exists or not.
fn made_for(admin: &Path) -> Option<PathBuf> {
    let link = String::from_utf8(backlink(admin).ok()?).ok()?;
    // It can be relative to the record.
    let link = admin.join(link.trim_end_matches(['\r', '\n']));
    if link.file_name()? != ".git" {
        return None;
    }
    Some(plain(link.parent()?))
}

/// The path without `..`, for one that may lead nowhere.
fn plain(path: &Path) -> PathBuf {
    let mut plain = PathBuf::new();
    for part in path.components() {
        if part == Component::ParentDir {
            plain.pop();
        } else {
            plain.push(part);
        }
    }
    plain
}

/// The folder that worktrees were added to, or a bare repository.
fn main_of(common: &Path) -> &Path {
    match common.file_name() {
        Some(name) if name == ".git" => common.parent().unwrap_or(common),
        _ => common,
    }
}

/// A path as one word for the user's terminal.
fn quoted(path: &Path) -> String {
    match path.display().to_string() {
        path if cfg!(windows) => format!("\"{path}\""),
        path => format!("'{}'", path.replace('\'', r"'\''")),
    }
}

/// Whether nothing is there. What cannot be ruled out counts as present.
fn absent(path: &Path) -> bool {
    path.symlink_metadata()
        .is_err_and(|e| matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory))
}

/// Whether two paths name the same place as written. On Windows a verbatim
/// prefix, slash direction and ASCII case make no difference.
pub fn same(a: &Path, b: &Path) -> bool {
    #[cfg(windows)]
    if let (Some(a), Some(b)) = (a.to_str().and_then(drive), b.to_str().and_then(drive)) {
        return a.eq_ignore_ascii_case(&b);
    }
    a == b
}

/// Whether `path` is `folder` or inside it, as `same` compares them.
pub fn within(path: &Path, folder: &Path) -> bool {
    key(path).starts_with(key(folder))
}

pub(crate) struct Place {
    pub(crate) top: PathBuf,
    pub(crate) common: PathBuf,
    pub(crate) admin: PathBuf,
}
impl Place {
    fn find(folder: &Path, deadline: Instant) -> Result<Option<Place>, &'static str> {
        let args = [
            "rev-parse",
            "--show-toplevel",
            "--git-common-dir",
            "--absolute-git-dir",
        ];
        let run = git(folder, &args, None, 4 * PATH, deadline)?;
        let text = match std::str::from_utf8(&run.out) {
            Ok(text) if run.ok && !run.capped => text,
            _ => return Ok(None),
        };
        let mut paths = text
            .lines()
            .map(|path| folder.join(path).canonicalize().ok());
        let (Some(Some(top)), Some(Some(common)), Some(Some(admin)), None) =
            (paths.next(), paths.next(), paths.next(), paths.next())
        else {
            return Ok(None);
        };
        Ok(Some(Place { top, common, admin }))
    }
    // A copied or edited .git file can point at another worktree's records.
    // Follow those records back to the folder they were made for.
    pub(crate) fn owner(&self) -> Option<PathBuf> {
        let link = if self.admin == self.common {
            self.common.clone()
        } else if self.admin.parent()? == self.common.join("worktrees") {
            let link = String::from_utf8(backlink(&self.admin).ok()?).ok()?;
            if network(&link) {
                return None;
            }
            self.admin.join(link.trim_end_matches(['\r', '\n']))
        } else {
            return None;
        };
        if link.file_name()? != ".git" {
            return None;
        }
        link.parent()?.canonicalize().ok()
    }
}

pub(super) fn owned_storage(
    root: &Path,
    top_only: bool,
    deadline: Instant,
) -> Result<(PathBuf, PathBuf), &'static str> {
    if root.to_str().is_some_and(network) {
        return Err(NETWORK);
    }
    let place = Place::find(root, deadline)?.ok_or(FOREIGN)?;
    if top_only && !same(root, &place.top) {
        return Err("Open the top folder of the working tree to commit.");
    }
    if !place.owner().is_some_and(|owner| same(&owner, &place.top)) {
        return Err(FOREIGN);
    }
    Ok((place.admin, place.common))
}

fn repository(root: &Path, deadline: Instant) -> Result<Place, &'static str> {
    let root = root
        .canonicalize()
        .ok()
        .filter(|r| r.is_dir())
        .ok_or("The project folder is not available.")?;
    if root.to_str().is_some_and(network) {
        return Err(NETWORK);
    }
    Place::find(&root, deadline)?
        .filter(|place| same(&place.top, &root))
        .ok_or(TOP)
}

fn scan(project: &Place, deadline: Instant) -> Result<Listing, &'static str> {
    // Git checks whether each recorded folder still exists. Refuse a record
    // that names a server first, so that listing does not contact it.
    match std::fs::read_dir(project.common.join("worktrees")) {
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(_) => return Err(FAILED),
        Ok(entries) => {
            for entry in entries {
                if Instant::now() >= deadline {
                    return Err(FAILED);
                }
                match backlink(&entry.map_err(|_| FAILED)?.path()) {
                    Ok(link) if network(&String::from_utf8_lossy(&link)) => return Err(NETWORK),
                    Err(e)
                        if !matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) =>
                    {
                        return Err(FAILED);
                    }
                    _ => {}
                }
            }
        }
    }
    let args = ["worktree", "list", "--porcelain", "-z"];
    let Run {
        ok, out, capped, ..
    } = git(&project.top, &args, None, OUTPUT, deadline)?;
    if !ok {
        return Err(
            "Could not list worktrees. Check that Git supports worktree list --porcelain -z.",
        );
    }
    if capped {
        return Err("This repository has too many worktrees to list.");
    }
    Ok(parse(&out, &project.common))
}

fn backlink(admin: &Path) -> std::io::Result<Vec<u8>> {
    let mut link = Vec::new();
    crate::disk::read(&admin.join("gitdir"))?
        .take(PATH as u64 + 16)
        .read_to_end(&mut link)?;
    Ok(link)
}

fn parse(out: &[u8], common: &Path) -> Listing {
    // Every field ends in NUL and an empty field ends each record.
    let mut records = vec![Vec::new()];
    for field in out.split(|b| *b == 0) {
        match records.last_mut() {
            Some(record) if !field.is_empty() => record.push(field),
            Some(record) if !record.is_empty() => records.push(Vec::new()),
            _ => {}
        }
    }
    records.retain(|r| !r.is_empty());
    let cut = !out.is_empty() && !out.ends_with(b"\0\0");
    let whole = records.len().saturating_sub(usize::from(cut));
    let place = |r: &Vec<&[u8]>| r[0].strip_prefix(b"worktree ").and_then(folder);
    let main = records.first().and_then(place);
    let mut paths: Vec<_> = records.iter().filter_map(place).map(|p| key(&p)).collect();
    paths.sort();
    let rows: Vec<_> = records[..whole]
        .iter()
        .filter_map(|r| worktree(r))
        .filter(|row| {
            let key = key(&row.path);
            let from = paths.partition_point(|p| *p < key);
            // Without a .git folder Git names its own storage as the worktree.
            paths.get(from + 1) != Some(&key) && !same(&row.path, common)
        })
        .collect();
    let skipped = records.len() - rows.len();
    Listing {
        rows,
        main,
        skipped,
    }
}

fn worktree(record: &[&[u8]]) -> Option<Worktree> {
    let (mut path, mut head, mut branch) = (None, None, None);
    let (mut detached, mut locked, mut prunable) = (None, None, None);
    for field in record {
        let end = field.iter().position(|b| *b == b' ').unwrap_or(field.len());
        let (name, value) = (&field[..end], field.get(end + 1..).unwrap_or_default());
        let slot = match name {
            b"worktree" => &mut path,
            b"HEAD" => &mut head,
            b"branch" => &mut branch,
            b"detached" => &mut detached,
            b"locked" => &mut locked,
            b"prunable" => &mut prunable,
            b"bare" => return None,
            _ => continue,
        };
        if slot.replace(value).is_some() {
            return None;
        }
    }
    let head = std::str::from_utf8(head?).ok()?;
    if !matches!(head.len(), 40 | 64) || !head.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let unborn = head.bytes().all(|b| b == b'0');
    let branch = match (branch, detached) {
        (Some(name), None) => std::str::from_utf8(name)
            .ok()?
            .strip_prefix("refs/heads/")
            .filter(|b| b.len() <= BRANCH && visible(b))?,
        (None, Some(_)) if !unborn => "",
        _ => return None,
    };
    let path = folder(path?)?;
    let gone = absent(&path);
    // Something is there that Git does not take for the worktree.
    if prunable.is_some() && !gone {
        return None;
    }
    Some(Worktree {
        path,
        branch: branch.to_owned(),
        head: if unborn { "" } else { head }.to_owned(),
        locked: locked.is_some(),
        incomplete: locked == Some(task::PREPARING.as_bytes()),
        gone,
    })
}

fn folder(path: &[u8]) -> Option<PathBuf> {
    let path = std::str::from_utf8(path).ok()?;
    if path.len() > PATH || !visible(path) {
        return None;
    }
    #[cfg(windows)]
    let path = &drive(path)?;
    let plain = |name: &str| {
        #[cfg(windows)]
        if !crate::disk::windows_name(name) {
            return false;
        }
        !matches!(name, "" | "." | "..")
    };
    (Path::new(path).is_absolute() && path.split(MAIN_SEPARATOR).skip(1).all(plain))
        .then(|| path.into())
}

fn key(path: &Path) -> PathBuf {
    #[cfg(windows)]
    if let Some(path) = path.to_str().and_then(drive) {
        return path.to_ascii_lowercase().into();
    }
    path.to_owned()
}

// The plain form of a Windows drive path, with or without a verbatim prefix.
fn drive(path: &str) -> Option<String> {
    let path = path.replace('/', r"\");
    let path = path.strip_prefix(r"\\?\").unwrap_or(&path);
    matches!(path.as_bytes(), [letter, b':', b'\\', ..] if letter.is_ascii_alphabetic())
        .then(|| path.to_owned())
}
pub(crate) fn network(path: &str) -> bool {
    let slashed = path.replace('\\', "/");
    // Windows opens a share by its device name as well.
    (slashed.starts_with("//") || slashed.starts_with("/??/")) && drive(path).is_none()
}

fn visible(text: &str) -> bool {
    crate::agent::review_text::visible(text, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const OID: &str = "1234567890abcdef1234567890abcdef12345678";
    #[cfg(unix)]
    const BASE: &str = "/work";
    #[cfg(windows)]
    const BASE: &str = "C:/work";

    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    impl Fixture {
        fn empty() -> Fixture {
            static ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "axio-worktrees-{}-{}",
                std::process::id(),
                ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            let fixture = Fixture(path.canonicalize().unwrap());
            fs::create_dir(fixture.main()).unwrap();
            fixture.git("main", &["init", "-q", "-b", "main"]);
            fixture
        }
        fn new() -> Fixture {
            let fixture = Fixture::empty();
            fixture.commit("main");
            fixture
        }
        fn main(&self) -> PathBuf {
            self.0.join("main")
        }
        fn git(&self, folder: &str, args: &[&str]) {
            let out = crate::changes::git_command()
                .current_dir(self.0.join(folder))
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .args(["-c", "user.name=Test", "-c", "commit.gpgsign=false"])
                .args(["-c", "user.email=test@example.invalid"])
                .args(args)
                .output()
                .unwrap();
            assert!(out.status.success(), "{args:?}: {out:?}");
        }
        fn commit(&self, folder: &str) {
            self.git(folder, &["commit", "-q", "--allow-empty", "-m", "fixture"]);
        }
        fn add(&self, name: &str) {
            let path = format!("../{name}");
            let branch = name.replace(' ', "-");
            self.git("main", &["worktree", "add", "-q", "-b", &branch, &path]);
        }
        fn row(&self, name: &str) -> Worktree {
            let path = self.0.join(name);
            let rows = list(&self.main()).unwrap().rows;
            rows.into_iter().find(|r| same(&r.path, &path)).unwrap()
        }
    }
    fn files(folder: &Path, found: &mut Vec<(PathBuf, std::time::SystemTime, Vec<u8>)>) {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let meta = path.symlink_metadata().unwrap();
            if meta.is_dir() {
                found.push((path.clone(), meta.modified().unwrap(), Vec::new()));
                files(&path, found);
            } else {
                let data = fs::read(&path).unwrap();
                found.push((path, meta.modified().unwrap(), data));
            }
        }
        found.sort();
    }
    fn record(name: &str, rest: &str) -> String {
        format!("worktree {BASE}/{name}\0HEAD {OID}\0{rest}\0\0")
    }
    fn parsed(text: &str) -> (Vec<String>, usize) {
        let found = parse(text.as_bytes(), Path::new("/elsewhere/.git"));
        let name = |r: &Worktree| r.path.file_name().unwrap().to_str().unwrap().to_owned();
        (found.rows.iter().map(name).collect(), found.skipped)
    }

    #[test]
    fn a_network_place_is_known_in_every_spelling() {
        for path in [
            r"\\server\share\.git",
            "//server/share/.git",
            r"\/server\share",
            r"\\?\UNC\server\share\.git",
            "//?/UNC/server/share",
            r"\\.\UNC\server\share",
            r"\??\UNC\server\share",
            r"/??/UNC/server/share",
        ] {
            assert!(network(path), "{path}");
        }
        for path in [
            r"C:\work\.git",
            "C:/work/.git",
            r"\\?\C:\work\.git",
            "/work/.git",
            "../../work",
            "/",
            "",
        ] {
            assert!(!network(path), "{path}");
        }
    }

    #[test]
    fn lists_main_linked_detached_and_locked_worktrees() {
        let f = Fixture::new();
        f.add("second tree");
        f.git("main", &["worktree", "add", "-q", "--detach", "../loose"]);
        f.git(
            "main",
            &["worktree", "lock", "--reason", "a b\nc", "../loose"],
        );
        let found = list(&f.main()).unwrap();
        assert_eq!((found.rows.len(), found.skipped), (3, 0));
        let main = f.row("main");
        assert_eq!((main.branch.as_str(), main.locked), ("main", false));
        assert_eq!(main.head.len(), 40);
        assert_eq!(f.row("second tree").branch, "second-tree");
        let loose = f.row("loose");
        assert_eq!((loose.branch.as_str(), loose.locked), ("", true));
        assert_eq!(loose.head, main.head);
        assert_eq!(list(&f.0.join("loose")).unwrap().rows, found.rows);
        for row in &found.rows {
            let real = verify(&f.main(), row).unwrap();
            assert_eq!(real, row.path.canonicalize().unwrap());
        }
    }

    #[test]
    fn lists_an_unborn_branch_without_a_commit() {
        let f = Fixture::empty();
        let row = f.row("main");
        assert_eq!((row.branch.as_str(), row.head.as_str()), ("main", ""));
        assert!(verify(&f.main(), &row).is_ok());
        f.commit("main");
        assert!(verify(&f.main(), &row).is_err());
    }

    #[test]
    fn a_missing_folder_is_listed_and_cannot_be_opened() {
        let f = Fixture::new();
        f.add("gone");
        f.add("held");
        f.add("torn");
        f.git("main", &["worktree", "lock", "../held"]);
        let gone = f.row("gone");
        assert!(!gone.gone);
        for name in ["gone", "held"] {
            fs::remove_dir_all(f.0.join(name)).unwrap();
        }
        // This folder is there, but Git does not take it for the worktree.
        fs::remove_file(f.0.join("torn/.git")).unwrap();
        let found = list(&f.main()).unwrap();
        assert_eq!((found.rows.len(), found.skipped), (3, 1));
        for (name, locked) in [("gone", false), ("held", true)] {
            let row = f.row(name);
            assert_eq!((row.gone, row.locked), (true, locked), "{name}");
            assert!(verify(&f.main(), &row).is_err(), "{name}");
        }
        assert!(verify(&f.main(), &gone).is_err());
    }

    #[test]
    fn leaves_out_bare_worktrees() {
        let f = Fixture::new();
        f.git("main", &["branch", "gone"]);
        f.git("", &["clone", "-q", "--bare", "main", "store.git"]);
        f.git("store.git", &["worktree", "add", "-q", "../linked", "gone"]);
        let found = list(&f.0.join("linked")).unwrap();
        assert_eq!((found.rows.len(), found.skipped), (1, 1));
        assert!(verify(&f.0.join("linked"), &found.rows[0]).is_ok());
        assert!(list(&f.0.join("store.git")).is_err());
    }

    #[test]
    fn requires_the_top_folder_of_a_working_tree() {
        let f = Fixture::new();
        let row = f.row("main");
        let inner = f.main().join("inner");
        fs::create_dir(&inner).unwrap();
        for folder in [&inner, &f.0, &f.main().join(".git"), &f.0.join("none")] {
            assert!(list(folder).is_err(), "{folder:?}");
            assert!(verify(folder, &row).is_err(), "{folder:?}");
        }
    }

    #[test]
    fn verify_refuses_a_worktree_that_changed_after_it_was_listed() {
        let f = Fixture::new();
        f.add("one");
        let row = f.row("one");
        assert!(verify(&f.main(), &row).is_ok());
        f.commit("one");
        assert!(verify(&f.main(), &row).is_err());
        let row = f.row("one");
        f.git("one", &["switch", "-q", "-c", "other"]);
        assert!(verify(&f.main(), &row).is_err());
        let row = f.row("one");
        f.git("main", &["worktree", "lock", "../one"]);
        assert!(verify(&f.main(), &row).is_err());
        let mut row = f.row("one");
        assert!(verify(&f.main(), &row).is_ok());
        row.path = f.0.join("elsewhere");
        assert!(verify(&f.main(), &row).is_err());
    }

    #[test]
    fn verify_refuses_a_folder_that_belongs_to_something_else() {
        let f = Fixture::new();
        f.git("main", &["worktree", "add", "-q", "--detach", "../one"]);
        f.git("main", &["worktree", "add", "-q", "--detach", "../two"]);
        let (one, two) = (f.row("one"), f.row("two"));
        let link = f.0.join("one").join(".git");
        let own = fs::read(&link).unwrap();
        // Same repository and commit, but another worktree's index and HEAD.
        fs::write(&link, fs::read(f.0.join("two").join(".git")).unwrap()).unwrap();
        assert_eq!(f.row("one"), one);
        assert!(verify(&f.main(), &one).is_err());
        assert!(verify(&f.main(), &two).is_ok());
        fs::write(&link, format!("gitdir: {}", "../main/.git")).unwrap();
        assert!(verify(&f.main(), &one).is_err());
        fs::remove_file(&link).unwrap();
        f.git("one", &["init", "-q"]);
        assert!(verify(&f.main(), &f.row("one")).is_err());
        fs::remove_dir_all(&link).unwrap();
        fs::write(&link, own).unwrap();
        assert!(verify(&f.main(), &one).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn verify_refuses_a_linked_folder_or_parent() {
        let f = Fixture::new();
        fs::create_dir(f.0.join("group")).unwrap();
        f.add("one");
        f.git(
            "main",
            &["worktree", "add", "-q", "--detach", "../group/two"],
        );
        let (one, two) = (f.row("one"), f.row("group/two"));
        for name in ["one", "group"] {
            let moved = f.0.join(format!("moved-{name}"));
            fs::rename(f.0.join(name), &moved).unwrap();
            std::os::unix::fs::symlink(&moved, f.0.join(name)).unwrap();
        }
        assert_eq!(list(&f.main()).unwrap().rows.len(), 3);
        assert!(verify(&f.main(), &one).is_err());
        assert!(verify(&f.main(), &two).is_err());
    }

    #[test]
    fn listing_and_checking_leave_the_repository_unchanged() {
        let f = Fixture::new();
        f.add("one");
        f.add("gone");
        fs::remove_dir_all(f.0.join("gone")).unwrap();
        let row = f.row("one");
        let (mut before, mut after) = (Vec::new(), Vec::new());
        files(&f.0, &mut before);
        assert_eq!(list(&f.main()).unwrap().skipped, 0);
        verify(&f.main(), &row).unwrap();
        files(&f.0, &mut after);
        assert!(!before.is_empty() && before == after);
    }

    #[test]
    fn refuses_records_on_a_network_share_before_git_looks_for_them() {
        let f = Fixture::new();
        f.add("one");
        let row = f.row("one");
        let record = f.main().join(".git/worktrees/one/gitdir");
        fs::write(&record, "//server.invalid/share/one/.git\n").unwrap();
        assert!(list(&f.main()).err().unwrap().contains("network"));
        assert!(verify(&f.main(), &row).err().unwrap().contains("network"));
    }

    #[test]
    fn omits_ambiguous_or_incomplete_records() {
        let good = record("good", "branch refs/heads/topic/one");
        assert_eq!(parsed(&good), (vec!["good".into()], 0));
        assert_eq!(
            parsed(&record("new", "branch refs/heads/a\0later detail")),
            (vec!["new".into()], 0)
        );
        for bad in [
            record("a", "detached\0branch refs/heads/a"),
            record("a", "branch refs/heads/a\0branch refs/heads/b"),
            record("a", "branch refs/remotes/origin/a"),
            record("a", "branch refs/heads/"),
            record("a", "locked"),
            record("a", "detached\0bare"),
            record("a", &format!("detached\0HEAD {OID}")),
            record("a", "detached").replace(OID, &"0".repeat(40)),
            record("a", "detached").replace(OID, "1234"),
            record("a", "detached").replace(OID, &"z".repeat(40)),
            format!("HEAD {OID}\0detached\0\0"),
            format!("worktree {BASE}/a\0detached\0\0"),
            format!("worktree {BASE}/a\0HEAD {OID}\0detached\0"),
        ] {
            assert_eq!(parsed(&format!("{good}{bad}")).1, 1, "{bad:?}");
        }
        let twice = record("a", "detached") + &record("a", "detached\0prunable gone");
        assert_eq!(parsed(&(good + &twice)), (vec!["good".into()], 2));
        assert_eq!(parsed(""), (vec![], 0));
    }

    #[test]
    fn omits_the_git_folder_and_paths_that_cannot_be_shown() {
        let git = record("store", "detached");
        let common = PathBuf::from(format!("{BASE}/store"));
        assert_eq!(parse(git.as_bytes(), &common).skipped, 1);
        for c in [
            '\n',
            '\u{7f}',
            '\u{85}',
            '\u{ad}',
            '\u{34f}',
            '\u{61c}',
            '\u{115f}',
            '\u{180e}',
            '\u{200b}',
            '\u{200d}',
            '\u{202e}',
            '\u{2028}',
            '\u{2060}',
            '\u{2069}',
            '\u{3164}',
            '\u{fe0f}',
            '\u{feff}',
            '\u{ffa0}',
            '\u{fffa}',
            '\u{e0061}',
            '\u{e0100}',
        ] {
            assert_eq!(parsed(&record(&format!("a{c}b"), "detached")).1, 1, "{c:?}");
            let branch = format!("branch refs/heads/a{c}b");
            assert_eq!(parsed(&record("a", &branch)).1, 1, "{c:?}");
        }
        for name in [
            "",
            "../a",
            "a/../b",
            "a/./b",
            "a//b",
            "a/",
            &"a/".repeat(2100),
        ] {
            assert_eq!(parsed(&record(name, "detached")).1, 1, "{name:?}");
        }
        for path in ["", "a", "./a", "//server/share/a", r"\\server\share\a"] {
            let text = record("a", "detached").replace(&format!("{BASE}/a"), path);
            assert_eq!(parsed(&text).1, 1, "{path:?}");
        }
        let mut raw = record("a", "detached").into_bytes();
        raw[10] = 0xff;
        assert_eq!(parse(&raw, &common).skipped, 1);
        let name = "two words 山 cafe\u{301}";
        assert_eq!(parsed(&record(name, "detached")), (vec![name.into()], 0));
    }

    #[test]
    fn reads_windows_drive_and_network_paths() {
        for text in [r"\\?\C:\a b\c", "//?/C:/a b/c", "C:/a b/c", r"C:\a b\c"] {
            assert_eq!(drive(text).as_deref(), Some(r"C:\a b\c"), "{text}");
            assert!(!network(text), "{text}");
        }
        for text in [
            "//server/share/a",
            r"\\server\share\a",
            r"\\?\UNC\server\share\a",
            "//?/UNC/server/share/a",
            r"\\.\C:\a",
            r"\\?\Volume{0}\a",
        ] {
            assert!(network(text) && drive(text).is_none(), "{text}");
        }
        for text in ["C:a", "/a", "a", "", "CC:/a", "1:/a"] {
            assert!(!network(text) && drive(text).is_none(), "{text}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn compares_windows_paths_without_prefix_or_case() {
        let plain = Path::new("c:/Work/One");
        assert!(same(Path::new(r"\\?\C:\work\one"), plain));
        assert!(!same(Path::new(r"\\?\UNC\server\work\one"), plain));
    }

    #[test]
    fn counts_worktrees_past_the_shown_limit() {
        let f = Fixture::new();
        let admin = f.main().join(".git/worktrees");
        f.add("seed");
        for i in 0..SHOWN + 3 {
            let entry = admin.join(format!("extra{i}"));
            fs::create_dir(&entry).unwrap();
            fs::write(entry.join("HEAD"), "ref: refs/heads/main\n").unwrap();
            fs::write(entry.join("commondir"), "../..\n").unwrap();
            fs::write(entry.join("locked"), "").unwrap();
            let own = fs::read_to_string(admin.join("seed/gitdir")).unwrap();
            let own = own.replace("/seed/", &format!("/extra{i:03}/"));
            fs::write(entry.join("gitdir"), own).unwrap();
        }
        let found = list(&f.main()).unwrap();
        assert_eq!((found.rows.len(), found.skipped), (SHOWN, 5));
    }
}
