//! Lists paths and objects and reads stored blobs. Axio compares raw bytes on
//! disk itself, without project filters, diff drivers, monitors or hooks.
pub mod branches;
pub mod commit;
pub mod history;
pub mod link;
mod pages;
pub mod pull_request;
#[cfg(test)]
mod repo;
mod rows;
#[cfg(test)]
mod samples;
pub mod stage;
pub mod storage;
pub mod write;
use crate::lines::diff;
use crate::run::{TIME, git, git_command, line, records};
pub use pages::Pages;
pub use rows::{Location, PREVIEW_LINES, PREVIEW_WIDTH, Row, numbered};
use std::collections::BTreeMap;
#[cfg(unix)]
use std::fs;
use std::io::Read;
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Instant;
#[cfg(test)]
use tests::{inspect_scope, inspect_since};

pub const LIMIT: usize = 1024 * 1024;
pub const BUDGET: usize = 32 * 1024 * 1024;
pub const PATCHES: usize = 8 * 1024 * 1024;
pub const LISTING: usize = 16 * 1024 * 1024;
pub const FILES: usize = 500;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Scope {
    /// Tracked and new files together: all that differs from the last commit.
    #[default]
    All,
    Tracked,
    Staged,
    Unstaged,
    Untracked,
}

#[derive(Clone, PartialEq, Eq)]
pub enum Reference {
    Branch(branches::Branch),
    Commit(history::Commit),
}

#[derive(Default)]
pub struct Snapshot {
    pub branch: String,
    pub base: String,
    pub files: Vec<Change>,
    pub truncated: bool,
    // Changes left out of the list, counted but never named.
    pub withheld: usize,
    pub unsupported: usize,
    pub hidden: usize,
    // Hidden files past the size limit, so they may not have changed.
    pub unchecked: usize,
    // Files past the limits of a partial list, where that is known.
    pub beyond: usize,
}

impl Snapshot {
    // A changed file that the list has no place for.
    fn leave_out(&mut self, path: &str) {
        if axio_files::names::visible(Path::new(path)) {
            self.truncated = true;
            self.beyond += 1;
        } else {
            self.hidden += 1;
        }
    }

    // A file that was not compared. Hidden ones leave the list complete.
    fn pass_over(&mut self, path: &str) {
        if axio_files::names::visible(Path::new(path)) {
            self.leave_out(path);
        } else {
            self.unchecked += 1;
        }
    }

    /// Whether nothing differs, also among what the list leaves out.
    pub fn nothing(&self) -> bool {
        self.files.is_empty() && !self.truncated && self.omitted_summary().is_none()
    }

    /// Says that the list stops short, and by how much if that is known.
    pub fn partial(&self) -> String {
        match self.beyond {
            0 => "Partial result · comparison limit reached".into(),
            1 => "Partial result · comparison limit reached, 1 more file left out".into(),
            n => format!("Partial result · comparison limit reached, {n} more files left out"),
        }
    }

    pub fn omitted(&self) -> Option<String> {
        self.omitted_summary()
            .map(|s| format!("{s} Run git status to list them."))
    }

    pub fn omitted_summary(&self) -> Option<String> {
        let mut parts = Vec::new();
        if self.withheld > 0 {
            parts.push(format!("{} that may contain secrets", self.withheld));
        }
        if self.hidden > 0 {
            parts.push(format!("{} in hidden paths", self.hidden));
        }
        if self.unchecked > 0 {
            parts.push(format!(
                "{} in hidden paths and not compared",
                self.unchecked
            ));
        }
        if self.unsupported > 0 {
            parts.push(format!(
                "{} linked, binary, over 1 MiB or a separate repository",
                self.unsupported
            ));
        }
        (!parts.is_empty()).then(|| format!("Not shown: {}.", parts.join(", ")))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Changed,
    Added,
    Deleted,
    // Not in the index, so the whole file can be staged from any list.
    Untracked,
}

impl Kind {
    fn of(before: &Side, after: &Side) -> Self {
        match (before, after) {
            (_, Side::Missing) => Self::Deleted,
            (Side::Missing, _) => Self::Added,
            _ => Self::Changed,
        }
    }
    pub fn word(self) -> &'static str {
        match self {
            Self::Changed => "Changed",
            Self::Added | Self::Untracked => "New",
            Self::Deleted => "Deleted",
        }
    }
}

pub struct Change {
    pub kind: Kind,
    pub stamp: Option<String>,
    pub path: String,
    pub added: usize,
    pub removed: usize,
    pub patch: String,
    pub pages: Pages,
}

impl Change {
    fn note(path: String, kind: Kind, note: &str) -> Self {
        Self {
            kind,
            stamp: None,
            path,
            added: 0,
            removed: 0,
            pages: Pages::new(note),
            patch: note.into(),
        }
    }
}

#[derive(Clone, PartialEq)]
pub struct Entry {
    pub mode: String,
    pub oid: String,
    pub size: Option<usize>,
    // ctime, mtime, inode and size as the index last saw the file.
    pub stat: Option<[i64; 6]>,
}

pub enum Side {
    Blob(String, Option<usize>),
    Missing,
    Bytes(Vec<u8>),
    Large(usize),
    Other,
}

// The canonical project folder and Git's path to its index.
pub fn working_tree(root: &Path, deadline: Instant) -> Result<(PathBuf, String), &'static str> {
    let root = root
        .canonicalize()
        .ok()
        .filter(|r| r.is_dir())
        .ok_or("The project folder is not available.")?;
    if link::lost(&root) {
        return Err(link::LOST);
    }
    let inside = git(
        &root,
        &["rev-parse", "--is-inside-work-tree", "--git-path", "index"],
        None,
        8192,
        deadline,
    )?;
    let listing = String::from_utf8_lossy(&inside.out);
    let mut lines = listing.lines();
    let (Some("true"), Some(index_path)) = (lines.next(), lines.next()) else {
        return Err("This project is not a Git working tree.");
    };
    Ok((root, index_path.to_owned()))
}

/// `data` is where Axio keeps its own files, which no list of new files shows.
pub fn compare(
    root: &Path,
    scope: Scope,
    since: Option<&branches::Branch>,
    data: Option<&Path>,
) -> Result<Snapshot, &'static str> {
    let deadline = Instant::now() + TIME;
    let (root, index_path) = working_tree(root, deadline)?;
    #[cfg(windows)]
    let saved = {
        let _ = index_path;
        None
    };
    #[cfg(unix)]
    let saved = fs::metadata(root.join(index_path))
        .map(|m| (m.mtime(), m.mtime_nsec()))
        .ok();
    let branch = git(
        &root,
        &["symbolic-ref", "-q", "--short", "HEAD"],
        None,
        4096,
        deadline,
    )?;
    let branch = if branch.ok {
        line(&branch.out)
    } else {
        String::new()
    };
    let start = match since {
        Some(branch) => branches::split(&root, branch, deadline)?,
        None => "HEAD".into(),
    };
    let commit = format!("{start}^{{commit}}");
    let base = git(
        &root,
        &["rev-parse", "-q", "--verify", "--short", &commit],
        None,
        256,
        deadline,
    )?;
    let base = if base.ok {
        line(&base.out)
    } else if since.is_some() {
        // Without a base every tracked file would look new.
        return Err("Git could not read the commit shared with this branch.");
    } else {
        String::new()
    };
    let mut snapshot = Snapshot {
        branch,
        base,
        ..Snapshot::default()
    };
    if scope == Scope::Untracked {
        return untracked(&root, snapshot, data, deadline);
    }

    let mut head = BTreeMap::new();
    if !snapshot.base.is_empty() && scope != Scope::Unstaged {
        let tree = git(
            &root,
            &["ls-tree", "-r", "-l", "-z", &start, "--", "."],
            None,
            LISTING,
            deadline,
        )?;
        if !tree.ok {
            return Err("Git could not list the saved files.");
        }
        snapshot.truncated |= tree.capped;
        for record in records(&tree.out, tree.capped) {
            // <mode> SP <type> SP <oid> SP+ <size> TAB <path>
            let Some((meta, path)) = record.split_once('\t') else {
                continue;
            };
            let mut parts = meta.split_whitespace();
            let (Some(mode), Some(_), Some(oid), Some(size)) =
                (parts.next(), parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            let size = size.parse().ok();
            let entry = Entry {
                mode: mode.into(),
                oid: oid.into(),
                size,
                stat: None,
            };
            head.insert(path.to_owned(), entry);
        }
    }
    let staged = git(
        &root,
        &["ls-files", "-s", "-z", "--debug", "--", "."],
        None,
        LISTING,
        deadline,
    )?;
    if !staged.ok {
        return Err("Git could not read the index.");
    }
    snapshot.truncated |= staged.capped;
    let mut index = BTreeMap::new();
    let mut last: Option<String> = None;
    for record in records(&staged.out, staged.capped) {
        // Each entry is "<mode> <oid> <stage>\t<path>", and the next record
        // opens with its stat lines up to "flags: N\n".
        let mut record = record;
        if record.starts_with("  ctime:") {
            let Some(end) = record
                .find("flags:")
                .and_then(|f| record[f..].find('\n').map(|n| f + n + 1))
            else {
                break;
            };
            if let Some(entry) = last.take().and_then(|p| index.get_mut(&p)) {
                let entry: &mut Entry = entry;
                entry.stat = stat(&record[..end]);
            }
            record = &record[end..];
        }
        let Some((meta, path)) = record.split_once('\t') else {
            continue;
        };
        let mut parts = meta.split_whitespace();
        let (Some(mode), Some(oid)) = (parts.next(), parts.next()) else {
            continue;
        };
        if !matches!(scope, Scope::Tracked | Scope::All) && parts.next() != Some("0") {
            return Err("Resolve the merge conflicts before comparing the index.");
        }
        if !index.contains_key(path) {
            // Conflicts repeat a path; the first stage is kept.
            let entry = Entry {
                mode: mode.into(),
                oid: oid.into(),
                size: None,
                stat: None,
            };
            index.insert(path.to_owned(), entry);
            last = Some(path.to_owned());
        }
    }

    let mut paths: Vec<&String> = head.keys().chain(index.keys()).collect();
    paths.sort();
    paths.dedup();
    // Hidden files are only counted. They come last, so that they never use
    // up a limit that a file in the list needs.
    let shown = |p: &str| axio_files::names::visible(Path::new(p));
    paths.sort_by_cached_key(|p| !shown(p));

    // Use object IDs from this listing throughout, even if the index changes.
    let mut spent = 0;
    let mut pending = Vec::new();
    for path in paths {
        let new = index.get(path);
        let old = if scope == Scope::Unstaged {
            new
        } else {
            head.get(path)
        };
        if scope == Scope::Staged {
            if !old.is_some_and(|a| new.is_some_and(|b| a.mode == b.mode && a.oid == b.oid)) {
                pending.push((path.clone(), object(old), object(new)));
            }
            continue;
        }
        if old.is_some_and(|o| new.is_some_and(|n| o.mode == n.mode && o.oid == n.oid))
            && !matches!(old, Some(e) if regular(&e.mode))
        {
            continue;
        }
        let disk = match new {
            None => Side::Missing,
            Some(e) if !regular(&e.mode) => Side::Other,
            Some(e) if old.is_some_and(|o| o.oid == e.oid) && clean(&root, path, e, saved) => {
                continue;
            }
            Some(_) => {
                if spent > BUDGET {
                    snapshot.pass_over(path);
                    continue;
                }
                let side = read(&root, path);
                if let Side::Bytes(b) = &side {
                    spent += b.len();
                }
                side
            }
        };
        if let (Some(o), Side::Large(n)) = (old, &disk)
            && o.size == Some(*n)
            && new.is_some_and(|e| e.oid == o.oid)
        {
            // Same size and staged blob: assume unchanged rather than hash it.
            continue;
        }
        if let (Some(o), Side::Other) = (old, &disk)
            && new.is_some_and(|n| !regular(&n.mode) && n.mode == o.mode && n.oid == o.oid)
        {
            continue;
        }
        pending.push((path.clone(), object(old), disk));
    }

    let snapshot = patches(&root, Some(scope), pending, spent, snapshot, deadline)?;
    if scope != Scope::All {
        return Ok(snapshot);
    }
    let mut snapshot = untracked(&root, snapshot, data, deadline)?;
    snapshot.files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(snapshot)
}

// A commit comparison has no live working-copy side. It shares the size
// limits and text diff, but cannot authorize a jump into a different file.
fn patches(
    root: &Path,
    scope: Option<Scope>,
    mut pending: Vec<(String, Side, Side)>,
    mut spent: usize,
    mut snapshot: Snapshot,
    deadline: Instant,
) -> Result<Snapshot, &'static str> {
    let mut wanted = Vec::new();
    let sizes = index_sizes(root, &pending, deadline)?;
    let mut planned = 0;
    'plan: for (_, left, right) in &mut pending {
        for side in [left, right] {
            if let Side::Blob(oid, size) = side {
                let size = size
                    .or_else(|| sizes.get(oid).copied())
                    .ok_or("Git could not read a staged file.")?;
                if size > LIMIT {
                    *side = Side::Large(size);
                } else if spent + size > BUDGET {
                    break 'plan;
                } else {
                    spent += size;
                    wanted.push((oid.clone(), size));
                }
            }
        }
        planned += 1;
    }
    for (path, ..) in &pending[planned..] {
        snapshot.pass_over(path);
    }
    let blobs = blobs(root, &wanted, deadline)?;
    let resolve = |side: Side| -> Result<Side, &'static str> {
        match side {
            Side::Blob(id, _) => blobs
                .get(&id)
                .cloned()
                .map(Side::Bytes)
                .ok_or("Git could not read a saved file."),
            value => Ok(value),
        }
    };
    let endings = converted(
        root,
        pending.iter().take(planned).filter_map(|(path, _, side)| {
            (scope == Some(Scope::Unstaged) && text(side).is_some_and(|s| s.contains("\r\n")))
                .then_some(path.as_str())
        }),
        deadline,
    )?;
    let mut files = Vec::new();
    let (mut written, mut full) = (0, false);
    for (path, left, right) in pending.into_iter().take(planned) {
        let before = resolve(left)?;
        let disk = resolve(right)?;
        if scope.is_none()
            && [text(&before), text(&disk)]
                .into_iter()
                .flatten()
                .any(|content| axio_files::secrets::sensitive(&format!("f:{path}"), content))
        {
            snapshot.withheld += 1;
            continue;
        }
        let kind = Kind::of(&before, &disk);
        if !axio_files::names::visible(Path::new(&path)) || full {
            let same = match (&before, &disk) {
                (Side::Bytes(a), Side::Bytes(b)) if a == b => true,
                _ => {
                    endings.contains(&path)
                        && text(&disk).map(|b| b.replace("\r\n", "\n")).as_deref() == text(&before)
                }
            };
            if !same {
                snapshot.leave_out(&path);
            }
            continue;
        }
        let change = match (text(&before), text(&disk)) {
            // diff-tree lists a regular file with identical bytes only
            // when its executable bit changed.
            (Some(a), Some(b)) if scope.is_none() && a == b => Change::note(
                path,
                kind,
                match (&before, &disk) {
                    (Side::Missing, _) => "Added an empty file.",
                    (_, Side::Missing) => "Deleted an empty file.",
                    _ => "Changed the executable bit.",
                },
            ),
            _ if matches!((&before, &disk), (Side::Bytes(a), Side::Bytes(b)) if a == b) => continue,
            (Some(a), Some(b)) => {
                if endings.contains(&path) && b.replace("\r\n", "\n") == a {
                    continue;
                }
                let (added, removed, patch) = diff(a, b);
                let mut pages = Pages::new(&patch);
                // Screen both whole files, since a page can start partway
                // through a key. Commits already leave these files out.
                if pages.count() > 1
                    && scope.is_some()
                    && [a, b]
                        .into_iter()
                        .any(|text| axio_files::secrets::sensitive(&format!("f:{path}"), text))
                {
                    pages.hold();
                }
                Change {
                    kind,
                    stamp: (scope.is_some() && matches!(disk, Side::Bytes(_)))
                        .then(|| axio_files::digest::fingerprint(b.as_bytes())),
                    path,
                    added,
                    removed,
                    pages,
                    patch,
                }
            }
            _ => Change::note(path, kind, note(&before, &disk)),
        };
        if written + change.patch.len() > PATCHES {
            full = true;
            snapshot.leave_out(&change.path);
            continue;
        }
        written += change.patch.len();
        files.push(change);
        full = files.len() == FILES;
    }
    snapshot.files = files;
    Ok(snapshot)
}

fn object(entry: Option<&Entry>) -> Side {
    match entry {
        None => Side::Missing,
        Some(e) if regular(&e.mode) => Side::Blob(e.oid.clone(), e.size),
        Some(_) => Side::Other,
    }
}

// ls-files has no reliable staged size. Ask for sizes before reading any bytes.
pub fn index_sizes(
    root: &Path,
    pending: &[(String, Side, Side)],
    deadline: Instant,
) -> Result<BTreeMap<String, usize>, &'static str> {
    let mut input = String::new();
    for (_, a, b) in pending {
        for side in [a, b] {
            if let Side::Blob(oid, None) = side {
                input.push_str(oid);
                input.push('\n');
            }
        }
    }
    let mut sizes = BTreeMap::new();
    if input.is_empty() {
        return Ok(sizes);
    }
    let check = git(
        root,
        &["cat-file", "--batch-check"],
        Some(input.into_bytes()),
        LISTING,
        deadline,
    )?;
    if !check.ok || check.capped {
        return Err("Git could not size the staged files.");
    }
    for line in String::from_utf8_lossy(&check.out).lines() {
        if let Some((id, len)) = line.split_once(" blob ")
            && let Ok(size) = len.parse()
        {
            sizes.insert(id.to_owned(), size);
        }
    }
    Ok(sizes)
}

// Adds new files to a comparison, which then holds the limits together.
fn untracked(
    root: &Path,
    mut snapshot: Snapshot,
    data_root: Option<&Path>,
    deadline: Instant,
) -> Result<Snapshot, &'static str> {
    let run = git(
        root,
        &[
            "ls-files",
            "--others",
            "--exclude-standard",
            "-z",
            "--",
            ".",
        ],
        None,
        LISTING,
        deadline,
    )?;
    if !run.ok {
        return Err("Git could not list new files.");
    }
    snapshot.truncated |= run.capped;
    let mut bytes = 0;
    let mut written: usize = snapshot.files.iter().map(|f| f.patch.len()).sum();
    for name in records(&run.out, run.capped) {
        if data_root.is_some_and(|data| root.join(name).starts_with(data)) {
            continue;
        }
        if !axio_files::names::visible(Path::new(name)) {
            snapshot.hidden += 1;
            continue;
        }
        if axio_files::secrets::sensitive_path(name) {
            snapshot.withheld += 1;
            continue;
        }
        if snapshot.files.len() == FILES
            || bytes >= BUDGET
            || written >= PATCHES
            || Instant::now() >= deadline
        {
            snapshot.leave_out(name);
            continue;
        }
        let data = match read(root, name) {
            Side::Bytes(data) => data,
            // Git lists a repository inside this one as a folder.
            Side::Missing if !name.ends_with('/') => continue,
            _ => {
                snapshot.unsupported += 1;
                continue;
            }
        };
        bytes += data.len();
        if bytes > BUDGET {
            snapshot.leave_out(name);
            continue;
        }
        let Some(content) = std::str::from_utf8(&data)
            .ok()
            .filter(|s| !s.contains('\0'))
        else {
            snapshot.unsupported += 1;
            continue;
        };
        if axio_files::secrets::sensitive(&format!("f:{name}"), content) {
            snapshot.withheld += 1;
            continue;
        }
        let (added, removed, patch) = diff("", content);
        written += patch.len();
        if written > PATCHES {
            snapshot.leave_out(name);
            continue;
        }
        snapshot.files.push(Change {
            kind: Kind::Untracked,
            stamp: Some(axio_files::digest::fingerprint(content.as_bytes())),
            path: name.into(),
            added,
            removed,
            pages: Pages::new(&patch),
            patch,
        });
    }
    Ok(snapshot)
}

// Ignore a difference consisting only of Git's CRLF conversion. Never
// invoke a clean filter to compare files. Batch the attribute query and
// preserve the actual disk bytes for navigation and real changes.
pub fn converted<'a>(
    root: &Path,
    paths: impl IntoIterator<Item = &'a str>,
    deadline: Instant,
) -> Result<std::collections::BTreeSet<String>, &'static str> {
    let mut converted = std::collections::BTreeSet::new();
    let mut input = Vec::new();
    for path in paths {
        input.extend(path.as_bytes());
        input.push(0);
    }
    if input.is_empty() {
        return Ok(converted);
    }
    let auto = git(
        root,
        &["config", "--get", "core.autocrlf"],
        None,
        64,
        deadline,
    )?;
    let auto = auto.ok
        && matches!(
            line(&auto.out).to_ascii_lowercase().as_str(),
            "true" | "input" | "on" | "1" | "yes"
        );
    let run = git(
        root,
        &[
            "check-attr",
            "--stdin",
            "-z",
            "text",
            "eol",
            "filter",
            "working-tree-encoding",
        ],
        Some(input),
        LISTING,
        deadline,
    )?;
    if run.ok && !run.capped {
        let fields: Vec<_> = records(&run.out, false).collect();
        for &[path, _, text, _, _, eol, _, _, filter, _, _, encoding] in fields.as_chunks::<12>().0
        {
            if filter != "unspecified" || encoding != "unspecified" {
                continue;
            }
            if matches!(text, "set" | "auto")
                || (text == "unspecified" && (auto || matches!(eol, "crlf" | "lf")))
            {
                converted.insert(path.to_owned());
            }
        }
    }
    Ok(converted)
}

pub fn regular(mode: &str) -> bool {
    mode == "100644" || mode == "100755"
}

pub fn stat(lines: &str) -> Option<[i64; 6]> {
    let mut found = [None; 6];
    for (key, value) in lines
        .split(['\n', '\t'])
        .filter_map(|f| f.trim().split_once(": "))
    {
        let slot = match key {
            "ctime" => 0,
            "mtime" => 2,
            "ino" => 4,
            "size" => 5,
            _ => continue,
        };
        let mut numbers = value.split(':');
        found[slot] = Some(numbers.next()?.parse().ok()?);
        if slot < 4 {
            found[slot + 1] = Some(numbers.next()?.parse().ok()?);
        }
    }
    let mut out = [0; 6];
    for (slot, value) in out.iter_mut().zip(found) {
        *slot = value?;
    }
    Some(out)
}

// Git's own rule: a file whose stat matches the index, written before the
// index was saved, still holds the staged blob.
#[cfg(windows)]
pub fn clean(_root: &Path, _path: &str, _entry: &Entry, _saved: Option<(i64, i64)>) -> bool {
    // Windows file IDs and timestamps cannot be compared to POSIX index stats.
    false
}

#[cfg(unix)]
pub fn clean(root: &Path, path: &str, entry: &Entry, saved: Option<(i64, i64)>) -> bool {
    let (Some(s), Some(saved), Ok(m)) = (entry.stat, saved, root.join(path).symlink_metadata())
    else {
        return false;
    };
    // The index keeps 32 bits of times, inode and size.
    let low = |v: i64| v & 0xffff_ffff;
    m.is_file()
        && [
            low(m.ctime()),
            m.ctime_nsec(),
            low(m.mtime()),
            m.mtime_nsec(),
        ] == s[..4]
        && low(m.ino() as i64) == low(s[4])
        && low(m.size() as i64) == low(s[5])
        && (s[2], s[3]) < saved
}

pub fn text(side: &Side) -> Option<&str> {
    match side {
        Side::Missing => Some(""),
        Side::Bytes(b) if !b.contains(&0) => std::str::from_utf8(b).ok(),
        _ => None,
    }
}

fn note(before: &Side, after: &Side) -> &'static str {
    match (before, after) {
        (Side::Large(_), _) | (_, Side::Large(_)) => "Not shown: the file is larger than 1 MiB.",
        (Side::Other, _) | (_, Side::Other) => {
            "Not shown: this is not a regular file in the project."
        }
        _ => "Not shown: binary or non-UTF-8 file.",
    }
}

pub fn read(root: &Path, name: &str) -> Side {
    let file = root.join(name);
    let Ok(meta) = file.symlink_metadata() else {
        return Side::Missing;
    };
    // A linked folder on the way could lead outside the project.
    if meta.is_dir()
        && axio_files::disk::plain(&meta)
        && file.canonicalize().ok().as_deref() == Some(&file)
    {
        return Side::Missing;
    }
    if !meta.is_file()
        || !axio_files::disk::plain(&meta)
        || file.canonicalize().ok().as_deref() != Some(&file)
    {
        return Side::Other;
    }
    if meta.len() > LIMIT as u64 {
        return Side::Large(meta.len() as usize);
    }
    let mut data = Vec::new();
    match axio_files::disk::read(&file)
        .and_then(|f| f.take(LIMIT as u64 + 1).read_to_end(&mut data))
    {
        Ok(n) if n > LIMIT => Side::Large(n),
        Ok(_) => Side::Bytes(data),
        Err(_) => Side::Other,
    }
}

pub fn blobs(
    root: &Path,
    wanted: &[(String, usize)],
    deadline: Instant,
) -> Result<BTreeMap<String, Vec<u8>>, &'static str> {
    let mut found = BTreeMap::new();
    if wanted.is_empty() {
        return Ok(found);
    }
    let input: String = wanted.iter().map(|(oid, _)| format!("{oid}\n")).collect();
    let cap = wanted.iter().map(|(_, n)| n + 128).sum();
    let run = git(
        root,
        &["cat-file", "--batch"],
        Some(input.into_bytes()),
        cap,
        deadline,
    )?;
    let mut rest = &run.out[..];
    while let Some(end) = rest.iter().position(|b| *b == b'\n') {
        let header = String::from_utf8_lossy(&rest[..end]).into_owned();
        rest = &rest[end + 1..];
        let mut parts = header.split(' ');
        let (Some(oid), Some("blob"), Some(size)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let Some(size) = size.parse::<usize>().ok().filter(|n| *n < rest.len()) else {
            break;
        };
        found.insert(oid.to_owned(), rest[..size].to_vec());
        rest = &rest[size + 1..];
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    pub(super) use super::repo::{Repo, find, paths};
    use super::*;
    use crate::lines::made::{Dice, edited, source};
    use std::fs;
    use std::process::Command;
    #[cfg(unix)]
    use std::time::Duration;

    // A folder as a person's own variables name it. A canonical path on Windows
    // takes no slash, which is what Git puts behind HOME.
    pub(super) fn plain(folder: &Path) -> std::ffi::OsString {
        let name = folder.to_str().unwrap();
        name.trim_start_matches(r"\\?\").into()
    }

    // Most tests need no folder of Axio's own.
    pub(super) fn inspect_scope(root: &Path, scope: Scope) -> Result<Snapshot, &'static str> {
        compare(root, scope, None, None)
    }
    pub(super) fn inspect_since(
        root: &Path,
        branch: &branches::Branch,
    ) -> Result<Snapshot, &'static str> {
        compare(root, Scope::Tracked, Some(branch), None)
    }
    fn inspect(root: &Path) -> Result<Snapshot, &'static str> {
        inspect_scope(root, Scope::Tracked)
    }

    #[test]
    fn staged_handles_unborn_branch_and_large_blobs_without_opening_worktree_files() {
        let repo = Repo::new();
        repo.write("first", "ready\n");
        repo.write("huge", &"x".repeat(LIMIT + 1));
        repo.git(&["add", "first", "huge"]);
        fs::remove_file(repo.0.join("first")).unwrap();
        let staged = inspect_scope(&repo.0, Scope::Staged).unwrap();
        assert_eq!(paths(&staged), ["first", "huge"]);
        assert!(find(&staged, "first").patch.contains("+ready"));
        assert!(find(&staged, "huge").patch.contains("1 MiB"));
        let local = inspect_scope(&repo.0, Scope::Unstaged).unwrap();
        assert!(find(&local, "first").patch.contains("-ready"));
    }

    #[test]
    fn untracked_is_explicit_scoped_and_skips_ignored_hidden_linked_and_sensitive_text() {
        let repo = Repo::new();
        repo.write(".gitignore", "*.tmp\n");
        repo.write("folder/old", "kept");
        repo.commit();
        for name in [
            "folder/new file",
            "folder/ignored.tmp",
            "folder/.secret",
            "folder/id_rsa",
            "outside",
        ] {
            repo.write(name, "text\n");
        }
        repo.write("folder/password.txt", "example");
        repo.write("folder/Token.json", "example");
        repo.write("folder/Private_Key", "example");
        repo.write("folder/token.rs", "pub struct Token;");
        repo.write("folder/private", "password=example");
        repo.write("folder/binary", "a\0b");
        repo.write("folder/huge", &"x ".repeat(LIMIT));
        repo.write(
            "folder/worker.rs",
            "fn a_late_worker_cannot_restore_text_after_the_final_save() {}",
        );
        repo.write("folder/login.rs", "let password = \"example\";");
        fs::hard_link(repo.0.join("outside"), repo.0.join("folder/link")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("../outside", repo.0.join("folder/symlink")).unwrap();
        let root = repo.0.join("folder");
        assert!(inspect(&root).unwrap().files.is_empty());
        let extra = inspect_scope(&root, Scope::Untracked).unwrap();
        assert_eq!(paths(&extra), ["new file", "token.rs", "worker.rs"]);
        assert_eq!(find(&extra, "new file").added, 1);
        let unsupported = if cfg!(unix) { 4 } else { 3 };
        assert_eq!((extra.withheld, extra.hidden), (6, 1));
        assert_eq!(extra.unsupported, unsupported);
        assert_eq!(
            extra.omitted().unwrap(),
            format!(
                "Not shown: 6 that may contain secrets, 1 in hidden paths, {unsupported} linked, \
                 binary, over 1 MiB or a separate repository. Run git status to list them."
            )
        );
        repo.write("folder/tidy/one", "text\n");
        let tidy = inspect_scope(&root.join("tidy"), Scope::Untracked).unwrap();
        assert_eq!(paths(&tidy), ["one"]);
        assert!(tidy.omitted().is_none());
    }

    #[test]
    fn all_changes_lists_new_files_beside_tracked_ones_and_names_each() {
        let repo = Repo::new();
        for name in ["changed.txt", "gone.txt", "same.txt", "unlisted.txt"] {
            repo.write(name, "one\n");
        }
        repo.commit();
        repo.write("changed.txt", "two\n");
        fs::remove_file(repo.0.join("gone.txt")).unwrap();
        repo.write("added.txt", "staged\n");
        repo.git(&["add", "added.txt"]);
        repo.git(&["rm", "-q", "--cached", "unlisted.txt"]);
        repo.write("deep/new.txt", "new\n");
        let snap = inspect_scope(&repo.0, Scope::default()).unwrap();
        let rows: Vec<_> = snap
            .files
            .iter()
            .map(|f| (f.path.as_str(), f.kind.word(), f.added, f.removed))
            .collect();
        // Git also has two entries for a file that only left the index.
        assert_eq!(
            rows,
            [
                ("added.txt", "New", 1, 0),
                ("changed.txt", "Changed", 1, 1),
                ("deep/new.txt", "New", 1, 0),
                ("gone.txt", "Deleted", 0, 1),
                ("unlisted.txt", "Deleted", 0, 1),
                ("unlisted.txt", "New", 1, 0),
            ]
        );
        assert_eq!(snap.base, repo.git(&["rev-parse", "--short", "HEAD"]));
        assert!(snap.omitted().is_none());
    }

    #[test]
    fn only_an_unchanged_project_has_nothing_to_show() {
        let check = |repo: &Repo, scope, left: Option<&str>| {
            let snap = inspect_scope(&repo.0, scope).unwrap();
            assert!(snap.files.is_empty());
            assert_eq!(snap.nothing(), left.is_none(), "{left:?}");
            assert_eq!(snap.omitted_summary().as_deref(), left);
        };
        let repo = Repo::new();
        repo.write(".github/test.yml", "on: push\n");
        repo.write("story.txt", "one\n");
        repo.commit();
        check(&repo, Scope::All, None);
        // Written again with the same text.
        repo.write(".github/test.yml", "on: push\n");
        check(&repo, Scope::All, None);
        let hidden = Some("Not shown: 1 in hidden paths.");
        repo.write(".github/test.yml", "on: pull\n");
        for scope in [Scope::All, Scope::Tracked, Scope::Unstaged] {
            check(&repo, scope, hidden);
        }
        check(&repo, Scope::Staged, None);
        repo.git(&["add", ".github/test.yml"]);
        for scope in [Scope::All, Scope::Tracked, Scope::Staged] {
            check(&repo, scope, hidden);
        }
        check(&repo, Scope::Unstaged, None);
        repo.commit();
        for (name, text, left) in [
            (".env", "plain\n", "1 in hidden paths"),
            ("id_rsa", "plain\n", "1 that may contain secrets"),
            (
                "picture",
                "a\0b",
                "1 linked, binary, over 1 MiB or a separate repository",
            ),
        ] {
            repo.write(name, text);
            for scope in [Scope::All, Scope::Untracked] {
                check(&repo, scope, Some(&format!("Not shown: {left}.")));
            }
            check(&repo, Scope::Tracked, None);
            fs::remove_file(repo.0.join(name)).unwrap();
        }
        let inner = repo.0.join("inner");
        fs::create_dir(&inner).unwrap();
        fs::rename(Repo::new().0.join(".git"), inner.join(".git")).unwrap();
        repo.write("inner/file.txt", "text\n");
        let left = "Not shown: 1 linked, binary, over 1 MiB or a separate repository.";
        check(&repo, Scope::All, Some(left));
    }

    #[test]
    fn a_new_file_in_all_changes_is_screened_and_limited_as_in_untracked() {
        let repo = Repo::new();
        repo.write("story.txt", "one\n");
        repo.commit();
        repo.write("story.txt", "two\n");
        repo.write("notes.txt", "plain\n");
        repo.write("long.txt", &"line\n".repeat(900));
        repo.write("login.txt", "password=synthetic\n");
        repo.write(
            "late.txt",
            &format!("{}password=synthetic\n", "a\n".repeat(900)),
        );
        repo.write("huge.txt", &"x".repeat(LIMIT + 1));
        repo.write(".hidden", "text\n");
        let all = inspect_scope(&repo.0, Scope::All).unwrap();
        let new = inspect_scope(&repo.0, Scope::Untracked).unwrap();
        assert_eq!(paths(&new), ["long.txt", "notes.txt"]);
        assert_eq!(paths(&all), ["long.txt", "notes.txt", "story.txt"]);
        assert_eq!(all.omitted(), new.omitted());
        assert_eq!((all.withheld, all.unsupported), (2, 1));
        for file in &new.files {
            let same = find(&all, &file.path);
            assert_eq!((&same.patch, &same.stamp), (&file.patch, &file.stamp));
            assert_eq!(same.pages.count(), file.pages.count());
        }
    }

    #[test]
    fn a_full_list_says_how_many_files_it_leaves_out() {
        let repo = Repo::new();
        for n in 0..2 {
            repo.write(&format!("old-{n}.txt"), "one\n");
        }
        repo.commit();
        for n in 0..2 {
            repo.write(&format!("old-{n}.txt"), "two\n");
        }
        for n in 0..FILES + 3 {
            repo.write(&format!("new-{n}.txt"), "new\n");
        }
        for (scope, left) in [(Scope::All, 5), (Scope::Untracked, 3)] {
            let snap = inspect_scope(&repo.0, scope).unwrap();
            assert_eq!((snap.files.len(), snap.beyond), (FILES, left));
            assert!(snap.truncated);
        }
        repo.git(&["add", "-A"]);
        for scope in [Scope::All, Scope::Tracked, Scope::Staged] {
            let snap = inspect_scope(&repo.0, scope).unwrap();
            assert_eq!((snap.files.len(), snap.beyond), (FILES, 5));
        }
    }

    #[test]
    fn repeated_content_still_has_a_patch_for_each_path() {
        let repo = Repo::new();
        for name in ["left.txt", "right.txt"] {
            repo.write(name, "same\n");
        }
        repo.commit();
        for name in ["left.txt", "right.txt"] {
            repo.write(name, "changed\n");
        }
        let snap = inspect(&repo.0).unwrap();
        assert_eq!(snap.files.len(), 2);
        for f in snap.files {
            assert_eq!((f.added, f.removed), (1, 1));
        }
    }

    #[test]
    fn reports_staged_unstaged_added_and_deleted_files_against_head() {
        let repo = Repo::new();
        repo.write("a.txt", "one\ntwo\nthree\n");
        repo.write("gone.txt", "bye\n");
        repo.write("same.txt", "same\n");
        repo.write("staged.txt", "s1\n");
        repo.commit();
        repo.write("a.txt", "one\n2\n2b\nthree\n");
        fs::remove_file(repo.0.join("gone.txt")).unwrap();
        repo.write("new.txt", "fresh\n");
        repo.write("untracked.txt", "ignored\n");
        repo.write("staged.txt", "s2\n");
        repo.git(&["add", "new.txt", "staged.txt"]);
        // Touched but identical content is not a change.
        repo.write("same.txt", "same\n");

        let snap = inspect(&repo.0).unwrap();
        assert_eq!(snap.branch, "main");
        assert_eq!(snap.base, repo.git(&["rev-parse", "--short", "HEAD"]));
        assert!(!snap.truncated);
        assert_eq!(paths(&snap), ["a.txt", "gone.txt", "new.txt", "staged.txt"]);
        let a = find(&snap, "a.txt");
        assert_eq!((a.added, a.removed), (2, 1));
        assert_eq!(a.patch, "@@ -1,3 +1,4 @@\n one\n-two\n+2\n+2b\n three\n");
        let gone = find(&snap, "gone.txt");
        assert_eq!((gone.added, gone.removed), (0, 1));
        assert_eq!(gone.patch, "@@ -1,1 +0,0 @@\n-bye\n");
        let new = find(&snap, "new.txt");
        assert_eq!((new.added, new.removed), (1, 0));
        // A staged deletion wins even when the file is back on disk.
        repo.git(&["rm", "-q", "--cached", "staged.txt"]);
        let snap = inspect(&repo.0).unwrap();
        let staged = find(&snap, "staged.txt");
        assert_eq!((staged.added, staged.removed), (0, 1));
    }

    #[test]
    fn explains_missing_git_repositories_and_handles_unborn_branches() {
        let repo = Repo::new();
        assert!(inspect(&repo.0.join("missing")).is_err());
        let plain = repo.0.join("plain");
        fs::create_dir(&plain).unwrap();
        fs::remove_dir_all(repo.0.join(".git")).unwrap();
        assert!(inspect(&plain).is_err());

        let repo = Repo::new();
        repo.write("first.txt", "hello\n");
        let empty = inspect(&repo.0).unwrap();
        assert!(empty.files.is_empty());
        repo.git(&["add", "first.txt"]);
        let snap = inspect(&repo.0).unwrap();
        assert_eq!((snap.branch.as_str(), snap.base.as_str()), ("main", ""));
        assert_eq!(paths(&snap), ["first.txt"]);
        assert_eq!(find(&snap, "first.txt").patch, "@@ -0,0 +1,1 @@\n+hello\n");
    }

    #[test]
    #[cfg(unix)]
    fn never_runs_repository_programs_or_writes_the_index() {
        let repo = Repo::new();
        let marker = repo.0.join("ran");
        let hook = repo.0.join("hook.sh");
        fs::write(
            &hook,
            format!("#!/bin/sh\ntouch '{}'\ncat\n", marker.display()),
        )
        .unwrap();
        repo.git(&["update-index", "--chmod=+x", "--add", "hook.sh"]);
        Command::new("chmod").arg("+x").arg(&hook).status().unwrap();
        repo.write(".gitattributes", "*.txt filter=probe diff=probe\n");
        repo.write("a.txt", "one\n");
        repo.commit();
        let h = hook.display();
        for (key, value) in [
            ("core.fsmonitor", h.to_string()),
            ("filter.probe.clean", h.to_string()),
            ("filter.probe.smudge", h.to_string()),
            ("filter.probe.process", h.to_string()),
            ("diff.probe.textconv", h.to_string()),
            ("diff.external", h.to_string()),
            ("core.pager", h.to_string()),
        ] {
            repo.git(&["config", key, &value]);
        }
        repo.write("a.txt", "two\n");
        repo.write(".gitattributes", "*.txt diff=probe\n");
        let index = repo.0.join(".git/index");
        let before = (
            fs::read(&index).unwrap(),
            index.metadata().unwrap().modified().unwrap(),
        );

        let snap = inspect(&repo.0).unwrap();
        for scope in [Scope::Untracked, Scope::Staged, Scope::Unstaged] {
            inspect_scope(&repo.0, scope).unwrap();
        }
        let main = &branches::list(&repo.0).unwrap()[0];
        assert_eq!(paths(&inspect_since(&repo.0, main).unwrap()), ["a.txt"]);
        assert!(!marker.exists());
        assert_eq!(
            (
                fs::read(&index).unwrap(),
                index.metadata().unwrap().modified().unwrap()
            ),
            before
        );
        assert!(!repo.0.join(".git/index.lock").exists());
        // Hidden paths stay out of the list.
        assert_eq!(paths(&snap), ["a.txt"]);
        assert_eq!(find(&snap, "a.txt").patch, "@@ -1,1 +1,1 @@\n-one\n+two\n");
    }

    #[test]
    fn notes_binary_large_and_linked_files_without_reading_outside() {
        let repo = Repo::new();
        repo.write("bin.dat", "a\0b");
        repo.write("big.txt", &"x".repeat(LIMIT + 10));
        repo.write("link.txt", "inside\n");
        repo.write("keep.txt", "keep\n");
        repo.commit();
        repo.write("bin.dat", "a\0c");
        repo.write("big.txt", &"y".repeat(LIMIT + 11));
        let outside = Repo::new();
        outside.write("secret.txt", "secret\n");
        fs::remove_file(repo.0.join("link.txt")).unwrap();
        #[cfg(windows)]
        {
            // A plain folder replacing a tracked file is a deletion. A junction
            // exercises the reparse-point guard without symlink privileges.
            let target = Path::new("..").join(outside.0.file_name().unwrap());
            let result = Command::new("cmd.exe")
                .current_dir(&repo.0)
                .args(["/d", "/c", "mklink", "/J", "link.txt"])
                .arg(target)
                .output()
                .unwrap();
            assert!(result.status.success(), "{result:?}");
            assert_eq!(repo.0.join("link.txt").canonicalize().unwrap(), outside.0);
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.0.join("secret.txt"), repo.0.join("link.txt")).unwrap();

        let snap = inspect(&repo.0).unwrap();
        assert_eq!(paths(&snap), ["big.txt", "bin.dat", "link.txt"]);
        for change in &snap.files {
            assert_eq!((change.added, change.removed), (0, 0), "{}", change.path);
            assert!(!change.patch.contains("secret"));
            assert!(!change.patch.starts_with("@@"), "{}", change.patch);
        }
    }

    #[test]
    #[cfg(unix)]
    fn trusts_index_stat_only_for_untouched_files() {
        let repo = Repo::new();
        repo.write("a.txt", "one\n");
        // The index has to be newer, and both can fall in one clock tick.
        let file = fs::File::options()
            .write(true)
            .open(repo.0.join("a.txt"))
            .unwrap();
        let earlier = std::time::SystemTime::now() - Duration::from_secs(5);
        file.set_modified(earlier).unwrap();
        repo.commit();
        let debug = repo.git(&["ls-files", "-s", "--debug"]);
        let entry = Entry {
            mode: "100644".into(),
            oid: String::new(),
            size: None,
            stat: stat(&debug),
        };
        assert!(entry.stat.is_some());
        let index = fs::metadata(repo.0.join(".git/index")).unwrap();
        let saved = Some((index.mtime(), index.mtime_nsec()));
        assert!(clean(&repo.0, "a.txt", &entry, saved));
        // A file as new as the index may have changed since.
        let same = entry.stat.map(|s| (s[2], s[3]));
        assert!(!clean(&repo.0, "a.txt", &entry, same));
        repo.write("a.txt", "two\n");
        assert!(!clean(&repo.0, "a.txt", &entry, saved));
    }

    #[test]
    fn limits_paths_to_the_selected_folder() {
        let repo = Repo::new();
        repo.write("app/main.txt", "a\n");
        repo.write("other.txt", "b\n");
        repo.commit();
        repo.write("app/main.txt", "a2\n");
        repo.write("other.txt", "b2\n");
        let snap = inspect(&repo.0.join("app")).unwrap();
        assert_eq!(paths(&snap), ["main.txt"]);
    }

    #[test]
    fn a_long_file_counts_about_as_many_changed_lines_as_git() {
        let repo = Repo::new();
        let mut dice = Dice(0x7265_6566);
        for (lines, places) in [(2648, 40), (3000, 150), (20_000, 60), (20_000, 900)] {
            let old = source(&mut dice, lines);
            let new = edited(&mut dice, &old, places).concat();
            let old = old.concat();
            repo.write("old.txt", &old);
            repo.write("new.txt", &new);
            let args = ["hash-object", "-w", "old.txt", "new.txt"];
            let ids = repo.git(&args);
            let ids: Vec<&str> = ids.lines().collect();
            let count = repo.git(&["diff", "--numstat", ids[0], ids[1]]);
            let mut count = count.split('\t').map(|n| n.parse::<usize>());
            let git = (
                count.next().unwrap().unwrap(),
                count.next().unwrap().unwrap(),
            );
            let (added, removed, _) = diff(&old, &new);
            eprintln!("{lines} lines, {places} places: +{added} -{removed}, Git {git:?}");
            assert!(added + removed <= (git.0 + git.1) * 21 / 20);
        }
    }

    #[test]
    fn a_file_of_exactly_the_limit_is_shown_and_one_byte_more_is_not() {
        let repo = Repo::new();
        let edge = "y\n".repeat(LIMIT / 2);
        repo.write("edge.txt", &edge);
        repo.write("over.txt", &format!("{edge}y"));
        let snapshot = inspect_scope(&repo.0, Scope::Untracked).unwrap();
        assert_eq!(paths(&snapshot), ["edge.txt"]);
        assert_eq!(find(&snapshot, "edge.txt").added, LIMIT / 2);
        assert_eq!(snapshot.unsupported, 1);
    }

    #[test]
    fn a_folder_that_is_handed_in_is_in_no_list_of_new_files() {
        let repo = Repo::new();
        repo.write("notes.txt", "show");
        repo.write("state/history.txt", "private");
        let state = repo.0.join("state");
        for scope in [Scope::All, Scope::Untracked] {
            let snapshot = compare(&repo.0, scope, None, Some(&state)).unwrap();
            assert_eq!(paths(&snapshot), ["notes.txt"]);
            assert!(snapshot.omitted().is_none());
            let snapshot = compare(&repo.0, scope, None, None).unwrap();
            assert_eq!(paths(&snapshot), ["notes.txt", "state/history.txt"]);
        }
    }

    #[test]
    fn a_folder_that_git_no_longer_knows_is_refused_with_the_reason() {
        let repo = Repo::new();
        repo.write("reef.txt", "one\n");
        repo.commit();
        repo.git(&["worktree", "add", "-q", "tree"]);
        let tree = repo.0.join("tree");
        assert!(!link::lost(&tree) && !link::lost(&repo.0));
        assert!(inspect(&tree).unwrap().nothing());
        fs::remove_dir_all(repo.0.join(".git/worktrees/tree")).unwrap();
        assert!(link::lost(&tree) && !link::lost(&repo.0));
        assert_eq!(inspect(&tree).err(), Some(link::LOST));
    }
}
