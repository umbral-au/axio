// The change inspector only lists paths and objects and reads stored blobs.
// Axio compares raw bytes on disk itself, without project filters, diff
// drivers, monitors or hooks. Worktree creation is a separate command.
pub mod branches;
pub mod commit;
pub mod history;
mod navigation;
mod pages;
pub mod review;
pub mod stage;
pub mod worktrees;
mod write;
#[cfg(test)]
use navigation::numbered;
pub use navigation::{CommentTarget, Location, PREVIEW_LINES, PREVIEW_WIDTH, PatchTarget};
#[cfg(test)]
pub(crate) use pages::long_snapshot;
pub use pages::{PageTarget, Pages, Place};
use std::collections::BTreeMap;
#[cfg(unix)]
use std::fs;
use std::io::{Read, Write};
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const LIMIT: usize = 1024 * 1024;
const BUDGET: usize = 32 * 1024 * 1024;
const PATCHES: usize = 8 * 1024 * 1024;
const LISTING: usize = 16 * 1024 * 1024;
const FILES: usize = 500;
const CELLS: usize = 2_000_000;
const CONTEXT: usize = 3;
const TIME: Duration = Duration::from_secs(10);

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
    withheld: usize,
    unsupported: usize,
    hidden: usize,
    // Hidden files past the size limit, so they may not have changed.
    unchecked: usize,
    // Files past the limits of a partial list, where that is known.
    beyond: usize,
}
impl Snapshot {
    // A changed file that the list has no place for.
    fn leave_out(&mut self, path: &str) {
        if crate::project::visible(Path::new(path)) {
            self.truncated = true;
            self.beyond += 1;
        } else {
            self.hidden += 1;
        }
    }

    // A file that was not compared. Hidden ones leave the list complete.
    fn pass_over(&mut self, path: &str) {
        if crate::project::visible(Path::new(path)) {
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
    stamp: Option<String>,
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
struct Entry {
    mode: String,
    oid: String,
    size: Option<usize>,
    // ctime, mtime, inode and size as the index last saw the file.
    stat: Option<[i64; 6]>,
}
enum Side {
    Blob(String, Option<usize>),
    Missing,
    Bytes(Vec<u8>),
    Large(usize),
    Other,
}

#[cfg(test)]
fn inspect(root: &Path) -> Result<Snapshot, &'static str> {
    inspect_scope(root, Scope::Tracked)
}

pub fn inspect_scope(root: &Path, scope: Scope) -> Result<Snapshot, &'static str> {
    compare(root, scope, None)
}

/// Reviews tracked files on disk against the commit where HEAD split from
/// `branch`, so it covers this branch's commits and its current edits.
pub fn inspect_since(root: &Path, branch: &branches::Branch) -> Result<Snapshot, &'static str> {
    compare(root, Scope::Tracked, Some(branch))
}

// The canonical project folder and Git's path to its index.
fn working_tree(root: &Path, deadline: Instant) -> Result<(PathBuf, String), &'static str> {
    let root = root
        .canonicalize()
        .ok()
        .filter(|r| r.is_dir())
        .ok_or("The project folder is not available.")?;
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

fn compare(
    root: &Path,
    scope: Scope,
    since: Option<&branches::Branch>,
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
        return untracked(&root, snapshot, deadline);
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
    let shown = |p: &str| crate::project::visible(Path::new(p));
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
    let mut snapshot = untracked(&root, snapshot, deadline)?;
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
                .any(|content| crate::drafts::sensitive(&format!("f:{path}"), content))
        {
            snapshot.withheld += 1;
            continue;
        }
        let kind = Kind::of(&before, &disk);
        if !crate::project::visible(Path::new(&path)) || full {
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
                        .any(|text| crate::drafts::sensitive(&format!("f:{path}"), text))
                {
                    pages.hold();
                }
                Change {
                    kind,
                    stamp: (scope.is_some() && matches!(disk, Side::Bytes(_)))
                        .then(|| crate::drafts::fingerprint(b.as_bytes())),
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
fn index_sizes(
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
    let data_root = crate::drafts::data_root();
    let mut bytes = 0;
    let mut written: usize = snapshot.files.iter().map(|f| f.patch.len()).sum();
    for name in records(&run.out, run.capped) {
        if data_root
            .as_ref()
            .is_some_and(|data| root.join(name).starts_with(data))
        {
            continue;
        }
        if !crate::project::visible(Path::new(name)) {
            snapshot.hidden += 1;
            continue;
        }
        if crate::drafts::sensitive_path(name) {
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
        if crate::drafts::sensitive(&format!("f:{name}"), content) {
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
            stamp: Some(crate::drafts::fingerprint(content.as_bytes())),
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
fn converted<'a>(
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

fn regular(mode: &str) -> bool {
    mode == "100644" || mode == "100755"
}
fn stat(lines: &str) -> Option<[i64; 6]> {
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
fn clean(_root: &Path, _path: &str, _entry: &Entry, _saved: Option<(i64, i64)>) -> bool {
    // Windows file IDs and timestamps cannot be compared to POSIX index stats.
    false
}
#[cfg(unix)]
fn clean(root: &Path, path: &str, entry: &Entry, saved: Option<(i64, i64)>) -> bool {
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
fn line(out: &[u8]) -> String {
    String::from_utf8_lossy(out).trim_end().to_owned()
}
fn records(out: &[u8], capped: bool) -> impl Iterator<Item = &str> {
    let mut parts: Vec<&[u8]> = out.split(|b| *b == 0).collect();
    // The last record is partial when the listing was cut short.
    if capped || parts.last().is_some_and(|p| p.is_empty()) {
        parts.pop();
    }
    parts
        .into_iter()
        .filter_map(|p| std::str::from_utf8(p).ok())
}
fn text(side: &Side) -> Option<&str> {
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

fn read(root: &Path, name: &str) -> Side {
    let file = root.join(name);
    let Ok(meta) = file.symlink_metadata() else {
        return Side::Missing;
    };
    // A linked folder on the way could lead outside the project.
    if meta.is_dir()
        && crate::disk::plain(&meta)
        && file.canonicalize().ok().as_deref() == Some(&file)
    {
        return Side::Missing;
    }
    if !meta.is_file()
        || !crate::disk::plain(&meta)
        || file.canonicalize().ok().as_deref() != Some(&file)
    {
        return Side::Other;
    }
    if meta.len() > LIMIT as u64 {
        return Side::Large(meta.len() as usize);
    }
    let mut data = Vec::new();
    match crate::disk::read(&file).and_then(|f| f.take(LIMIT as u64 + 1).read_to_end(&mut data)) {
        Ok(n) if n > LIMIT => Side::Large(n),
        Ok(_) => Side::Bytes(data),
        Err(_) => Side::Other,
    }
}

fn blobs(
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

struct Run {
    code: Option<i32>,
    ok: bool,
    out: Vec<u8>,
    capped: bool,
}
fn git_command() -> Command {
    #[cfg(unix)]
    let mut cmd = Command::new("/usr/bin/git");
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        let base = std::env::var_os("ProgramFiles")
            .map(std::path::PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| r"C:\Program Files".into());
        let mut c = Command::new(base.join("Git/cmd/git.exe"));
        c.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
        c
    };
    cmd.env_clear();
    #[cfg(unix)]
    cmd.env("PATH", "/usr/bin:/bin")
        .env("GIT_CONFIG_GLOBAL", "/dev/null");
    #[cfg(windows)]
    {
        cmd.env("GIT_CONFIG_GLOBAL", "NUL");
        if let Some(root) = std::env::var_os("SystemRoot") {
            cmd.env("SystemRoot", &root)
                .env("PATH", Path::new(&root).join("System32"));
        }
    }
    cmd
}
fn git(
    root: &Path,
    args: &[&str],
    input: Option<Vec<u8>>,
    cap: usize,
    deadline: Instant,
) -> Result<Run, &'static str> {
    let mut cmd = git_command();
    cmd.current_dir(root)
        .env("LC_ALL", "C")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_ATTR_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_ALLOW_PROTOCOL", "")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .args(["--no-optional-locks", "--no-replace-objects", "--no-pager"])
        .args([
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.untrackedCache=false",
        ])
        .args(["-c", "protocol.allow=never", "-c", "core.quotePath=false"])
        .args(args)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = cmd.spawn().map_err(|_| "Git is not available.")?;
    if let (Some(mut stdin), Some(input)) = (child.stdin.take(), input) {
        thread::spawn(move || stdin.write_all(&input));
    }
    let stdout = child.stdout.take().ok_or("Git is not available.")?;
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        let mut out = Vec::new();
        let read = stdout.take(cap as u64 + 1).read_to_end(&mut out);
        let _ = send.send(read.map(|_| out));
    });
    let left = deadline.saturating_duration_since(Instant::now());
    let out = match receive.recv_timeout(left) {
        Ok(Ok(out)) => out,
        Ok(Err(_)) | Err(_) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Git took too long to respond.");
        }
    };
    let capped = out.len() > cap;
    if capped {
        let _ = child.kill();
    }
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut out = out;
                out.truncate(cap);
                return Ok(Run {
                    code: status.code(),
                    ok: status.success() || capped,
                    out,
                    capped,
                });
            }
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(2)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Git took too long to respond.");
            }
        }
    }
}

pub(super) fn line_edits<'a>(a: &[&'a str], b: &[&'a str]) -> Vec<(u8, &'a str)> {
    let start = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let end = a[start..]
        .iter()
        .rev()
        .zip(b[start..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (x, y) = (&a[start..a.len() - end], &b[start..b.len() - end]);
    let mut ops: Vec<(u8, &str)> = a[..start].iter().map(|l| (b' ', *l)).collect();
    if !x.is_empty() && !y.is_empty() && x.len().saturating_mul(y.len()) <= CELLS {
        // Longest common subsequence over the changed middle.
        let w = y.len() + 1;
        let mut table = vec![0u32; (x.len() + 1) * w];
        for i in (0..x.len()).rev() {
            for j in (0..y.len()).rev() {
                table[i * w + j] = if x[i] == y[j] {
                    table[(i + 1) * w + j + 1] + 1
                } else {
                    table[(i + 1) * w + j].max(table[i * w + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < x.len() || j < y.len() {
            if i < x.len() && j < y.len() && x[i] == y[j] {
                ops.push((b' ', x[i]));
                (i, j) = (i + 1, j + 1);
            } else if j == y.len()
                || (i < x.len() && table[(i + 1) * w + j] >= table[i * w + j + 1])
            {
                ops.push((b'-', x[i]));
                i += 1;
            } else {
                ops.push((b'+', y[j]));
                j += 1;
            }
        }
    } else {
        // Stay linear for large files. Distant edits often leave most lines
        // aligned from one end, even with a block inserted at the other.
        let overlap = x.len().min(y.len());
        let offsets = (x.len() - overlap, y.len() - overlap);
        let matches =
            |(dx, dy): (usize, usize)| x[dx..].iter().zip(&y[dy..]).filter(|(a, b)| a == b).count();
        let (dx, dy) = if offsets != (0, 0) && matches(offsets) > matches((0, 0)) {
            offsets
        } else {
            (0, 0)
        };
        let (mut from, mut to) = (0, 0);
        for n in 0..overlap {
            let (i, j) = (dx + n, dy + n);
            if x[i] == y[j] {
                ops.extend(x[from..i].iter().map(|l| (b'-', *l)));
                ops.extend(y[to..j].iter().map(|l| (b'+', *l)));
                ops.push((b' ', x[i]));
                (from, to) = (i + 1, j + 1);
            }
        }
        ops.extend(x[from..].iter().map(|l| (b'-', *l)));
        ops.extend(y[to..].iter().map(|l| (b'+', *l)));
    }
    ops.extend(a[a.len() - end..].iter().map(|l| (b' ', *l)));

    ops
}

fn diff(old: &str, new: &str) -> (usize, usize, String) {
    let a: Vec<&str> = old.split_inclusive('\n').collect();
    let b: Vec<&str> = new.split_inclusive('\n').collect();
    let ops = line_edits(&a, &b);
    let added = ops.iter().filter(|(t, _)| *t == b'+').count();
    let removed = ops.iter().filter(|(t, _)| *t == b'-').count();
    let changed: Vec<usize> = (0..ops.len()).filter(|&i| ops[i].0 != b' ').collect();
    let mut patch = String::new();
    let mut k = 0;
    let (mut inserted, mut deleted) = (0, 0);
    while k < changed.len() {
        let first = changed[k];
        let mut last = first;
        while k + 1 < changed.len() && changed[k + 1] - last <= 2 * CONTEXT + 1 {
            k += 1;
            last = changed[k];
        }
        k += 1;
        let lo = first.saturating_sub(CONTEXT);
        let hi = (last + CONTEXT + 1).min(ops.len());
        let count =
            |range: &[(u8, &str)], skip: u8| range.iter().filter(|(t, _)| *t != skip).count();
        // Hunk ranges never overlap. Count each edit only once.
        let (old_at, new_at) = (lo - inserted, lo - deleted);
        let (old_n, new_n) = (count(&ops[lo..hi], b'+'), count(&ops[lo..hi], b'-'));
        inserted += hi - lo - old_n;
        deleted += hi - lo - new_n;
        let from = |at: usize, n: usize| if n == 0 { at } else { at + 1 };
        patch += &format!(
            "@@ -{},{old_n} +{},{new_n} @@\n",
            from(old_at, old_n),
            from(new_at, new_n)
        );
        for (tag, text) in &ops[lo..hi] {
            patch.push(*tag as char);
            match text.strip_suffix('\n') {
                Some(body) => {
                    patch += body;
                    patch.push('\n');
                }
                None => {
                    patch += text;
                    patch += "\n\\ No newline at end of file\n";
                }
            }
        }
    }
    (added, removed, patch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[cfg(unix)]
    use std::process::Command;

    pub(super) struct Repo(pub(super) PathBuf);
    impl Drop for Repo {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    impl Repo {
        pub(super) fn new() -> Repo {
            static ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "axio-changes-{}-{}",
                std::process::id(),
                ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            let repo = Repo(path.canonicalize().unwrap());
            repo.git(&["init", "-q", "-b", "main"]);
            repo
        }
        pub(super) fn git(&self, args: &[&str]) -> String {
            let out = git_command()
                .current_dir(&self.0)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .args([
                    "-c",
                    "user.name=Test",
                    "-c",
                    "user.email=test@example.invalid",
                ])
                .args(["-c", "commit.gpgsign=false"])
                .args(args)
                .output()
                .unwrap();
            assert!(out.status.success(), "{args:?}: {out:?}");
            String::from_utf8(out.stdout).unwrap().trim().to_owned()
        }
        pub(super) fn write(&self, name: &str, text: &str) {
            let path = self.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        pub(super) fn commit(&self) {
            self.git(&["add", "-A"]);
            self.git(&["commit", "-q", "-m", "fixture"]);
        }
    }
    pub(super) fn find<'a>(snap: &'a Snapshot, path: &str) -> &'a Change {
        snap.files.iter().find(|c| c.path == path).unwrap()
    }
    pub(super) fn paths(snap: &Snapshot) -> Vec<&str> {
        snap.files.iter().map(|c| c.path.as_str()).collect()
    }

    #[test]
    fn separates_index_from_worktree_even_when_the_combined_patch_is_empty() {
        let repo = Repo::new();
        repo.write("plan", "original\n");
        repo.write("delete", "gone\n");
        repo.commit();
        repo.write("plan", "staged\n");
        repo.write("new", "one\n");
        repo.git(&["add", "plan", "new"]);
        repo.git(&["rm", "-q", "delete"]);
        repo.write("plan", "original\n");
        repo.write("new", "two\n");
        let staged = inspect_scope(&repo.0, Scope::Staged).unwrap();
        let local = inspect_scope(&repo.0, Scope::Unstaged).unwrap();
        assert_eq!(paths(&staged), ["delete", "new", "plan"]);
        assert_eq!(paths(&local), ["new", "plan"]);
        assert!(find(&staged, "plan").patch.contains("-original\n+staged"));
        assert!(find(&local, "plan").patch.contains("-staged\n+original"));
        assert!(find(&local, "new").patch.contains("-one\n+two"));
        assert_eq!(paths(&inspect(&repo.0).unwrap()), ["delete", "new"]);
        assert!(!local.truncated && !staged.truncated);
        let mut project = crate::Project::open(&repo.0).unwrap();
        let index = fs::read(repo.0.join(".git/index")).unwrap();
        assert!(find(&staged, "delete").location(1).is_none());
        let at = find(&staged, "plan").location(1).unwrap();
        assert!(project.open_change(&at).is_err());
        assert!(project.active.is_none());
        let current = find(&local, "plan").location(1).unwrap();
        assert_eq!(project.open_change(&current).unwrap(), 1);
        assert_eq!(project.current().unwrap().text, "original\n");
        repo.write("plan", "staged\n");
        assert_eq!(project.open_change(&at).unwrap(), 1);
        assert_eq!(project.current().unwrap().text, "staged\n");
        assert_eq!(fs::read(repo.0.join(".git/index")).unwrap(), index);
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
    fn untracked_keeps_the_axio_data_folder_out_of_previews() {
        const FIXTURE: &str = "AXIO_TEST_UNTRACKED_ROOT";
        if let Some(root) = std::env::var_os(FIXTURE) {
            let snapshot = inspect_scope(Path::new(&root), Scope::Untracked).unwrap();
            assert_eq!(paths(&snapshot), ["notes.txt"]);
            assert!(snapshot.omitted().is_none());
            return;
        }
        let repo = Repo::new();
        repo.write("notes.txt", "show");
        repo.write("state/history.txt", "private");
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "changes::tests::untracked_keeps_the_axio_data_folder_out_of_previews",
            ])
            .env(FIXTURE, &repo.0)
            .env("AXIO_DIR", repo.0.join("state"))
            .status()
            .unwrap();
        assert!(status.success());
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
    fn large_sparse_edits_preserve_both_versions_and_skip_unchanged_lines() {
        let middle = (1..=2500)
            .map(|i| format!("line {i}\n"))
            .collect::<String>();
        let old = format!("one\n{middle}end\n");
        for (head, tail, added) in [
            ("two\n", "last\n", 2),
            ("two\nmore\n", "last\n", 3),
            ("two\n", "more\nlast\n", 3),
            ("", "last\n", 1),
        ] {
            let new = format!("{head}{middle}{tail}");
            let (a, r, patch) = diff(&old, &new);
            assert_eq!((a, r), (added, 2));
            assert!(patch.contains("@@ -2499,4 +"));
            assert!(!patch.contains("line 1000"));
            let review = crate::project::diff(&old, &new);
            for (skip, expect) in [(b'-', &new), (b'+', &old)] {
                let copy: String = review
                    .text
                    .split_inclusive('\n')
                    .zip(&review.marks)
                    .filter(|(_, tag)| **tag != skip)
                    .map(|(s, _)| s)
                    .collect();
                assert_eq!(&copy, expect);
            }
        }
    }

    #[test]
    fn diff_keeps_context_splits_hunks_and_marks_missing_newlines() {
        let old: String = (1..=20).map(|n| format!("{n}\n")).collect();
        let new: String = (1..=20)
            .map(|n| match n {
                2 => "two\n".to_owned(),
                18 => "eighteen\n".to_owned(),
                _ => format!("{n}\n"),
            })
            .collect();
        let (added, removed, patch) = diff(&old, &new);
        assert_eq!((added, removed), (2, 2));
        assert_eq!(
            patch,
            "@@ -1,5 +1,5 @@\n 1\n-2\n+two\n 3\n 4\n 5\n\
             @@ -15,6 +15,6 @@\n 15\n 16\n 17\n-18\n+eighteen\n 19\n 20\n"
        );
        assert_eq!(
            diff("a\nb", "a\nc").2,
            "@@ -1,2 +1,2 @@\n a\n-b\n\\ No newline at end of file\n+c\n\\ No newline at end of file\n"
        );
        assert_eq!(diff("same\n", "same\n"), (0, 0, String::new()));
    }
}

#[cfg(test)]
mod navigation_tests {
    use super::*;
    #[test]
    fn only_complete_visible_patches_can_be_added_to_the_selected_draft() {
        let root = crate::project::fixture();
        let mut p = crate::Project::open(&root).unwrap();
        p.dock = Some(crate::project::Dock::Changes);
        p.change_scope = Scope::Staged;
        p.patch = Some(0);
        let patch = diff("first\n", "```\n").2;
        p.snapshot = Some(Ok(Snapshot {
            files: vec![Change {
                kind: Kind::Changed,
                path: "story.md".into(),
                pages: Pages::new(&patch),
                patch: patch.clone(),
                stamp: None,
                added: 1,
                removed: 1,
            }],
            branch: String::new(),
            base: String::new(),
            ..Snapshot::default()
        }));
        p.chat_mut().note = "Explain".into();
        let target = p.patch_target(1).unwrap();
        assert_eq!(
            p.patch_context(1, &target).unwrap(),
            format!("\n\nstory.md · Staged patch (snapshot)\n````diff\n{patch}````\n")
        );
        assert!(p.patch_context(2, &target).is_err());
        p.new_chat();
        assert!(p.patch_context(1, &target).is_err());
        p.choose_chat(0);
        p.stale = true;
        assert!(p.patch_context(1, &target).is_err());
        p.stale = false;
        p.chat_mut().note = "x".repeat(65530);
        assert!(p.patch_context(1, &target).is_err());
        p.chat_mut().note.clear();
        for rejected in [
            "Binary file".to_string(),
            diff("a", "password=private").2,
            diff("a", &"x".repeat(1001)).2,
            diff("", &"a\n".repeat(400)).2,
            diff("a", "b\u{202e}").2,
        ] {
            p.snapshot.as_mut().unwrap().as_mut().unwrap().files[0].patch = rejected;
            assert!(p.patch_context(1, &target).is_err());
            if let Some(new) = p.patch_target(1) {
                assert!(p.patch_context(1, &new).is_err());
            }
        }
    }

    fn reviewing(path: &str, patch: String) -> crate::Project {
        let mut p = crate::Project::open(&crate::project::fixture()).unwrap();
        p.dock = Some(crate::project::Dock::Changes);
        p.change_scope = Scope::Unstaged;
        p.patch = Some(0);
        p.snapshot = Some(Ok(Snapshot {
            files: vec![Change {
                kind: Kind::Changed,
                path: path.into(),
                pages: Pages::new(&patch),
                patch,
                stamp: None,
                added: 1,
                removed: 1,
            }],
            branch: String::new(),
            base: String::new(),
            ..Snapshot::default()
        }));
        p
    }
    fn comments(p: &crate::Project, owner: usize) -> Vec<CommentTarget> {
        let patch = &p.snapshot.as_ref().unwrap().as_ref().unwrap().files[0].patch;
        numbered(patch)
            .enumerate()
            .filter_map(|(n, row)| p.comment_target(owner, n, &row))
            .collect()
    }

    #[test]
    fn a_line_comment_quotes_one_changed_line_with_its_side_and_number() {
        let patch = diff("one\ntwo\nthree\n", "one\nnew\n  ```rust\n\nthree").2;
        let mut p = reviewing("story.md", patch);
        let targets = comments(&p, 1);
        let blocks: Vec<_> = targets
            .iter()
            .map(|t| p.comment_context(1, t).unwrap())
            .collect();
        assert_eq!(
            blocks,
            [
                "story.md · Unstaged · removed, old line 2 (snapshot)\n```\ntwo\n```\n",
                "story.md · Unstaged · removed, old line 3 (snapshot)\n```\nthree\n```\n",
                "story.md · Unstaged · added, new line 2 (snapshot)\n```\nnew\n```\n",
                "story.md · Unstaged · added, new line 3 (snapshot)\n````\n  ```rust\n````\n",
                "story.md · Unstaged · added, new line 4 (snapshot)\n```\n\n```\n",
                "story.md · Unstaged · added, new line 5 (snapshot)\n```\nthree\n```\n",
            ]
        );
        assert_eq!(targets[0].label(), "Comment on removed line 2 of story.md");
        assert_eq!(targets[2].label(), "Comment on added line 2 of story.md");
        // A second note starts apart from the first and its comment.
        p.chat_mut().note = format!("{}Why?", blocks[0]);
        assert_eq!(
            p.comment_context(1, &targets[2]).unwrap(),
            format!("\n\n{}", blocks[2])
        );
    }

    #[test]
    fn updating_the_index_requires_a_current_file_and_the_right_view() {
        let mut p = reviewing("story.md", diff("old\n", "new\n").2);
        let target = p.index_target(1).unwrap();
        assert_eq!(target.action, stage::Action::Stage);
        assert!(!p.accepts_index(2, &target));
        assert!(p.accepts_index(1, &target));
        p.git_writing = true;
        assert!(!p.accepts_index(1, &target));
        assert!(!p.allows_turn(crate::agent::Mode::ReadOnly));
        p.git_writing = false;
        p.inspecting = true;
        assert!(!p.accepts_index(1, &target));
        p.inspecting = false;
        let saved = p.root.clone();
        p.root = saved.join("other");
        assert!(!p.accepts_index(1, &target));
        p.root = saved;
        p.stale = true;
        assert!(!p.accepts_index(1, &target));
        p.stale = false;
        p.snapshot.as_mut().unwrap().as_mut().unwrap().files[0]
            .patch
            .push_str("+more\n");
        assert!(!p.accepts_index(1, &target));
        p.change_scope = Scope::Staged;
        assert_eq!(p.index_target(1).unwrap().action, stage::Action::Unstage);
        p.change_scope = Scope::Tracked;
        assert!(p.index_target(1).is_none());
        // The combined list offers what the list a file came from offers.
        p.change_scope = Scope::All;
        assert!(p.index_target(1).is_none());
        assert!(p.commit_target(1).is_none() && !p.can_commit());
        p.snapshot.as_mut().unwrap().as_mut().unwrap().files[0].kind = Kind::Untracked;
        assert_eq!(p.index_target(1).unwrap().action, stage::Action::Stage);
        let patch = p.patch_target(1).unwrap();
        assert!(
            p.patch_context(1, &patch)
                .unwrap()
                .starts_with("story.md · Uncommitted patch (snapshot)\n")
        );
    }

    #[test]
    fn stale_or_incomplete_comparisons_cannot_authorize_a_commit() {
        let mut p = reviewing("story.md", diff("old\n", "new\n").2);
        assert!(p.commit_target(1).is_none());
        p.change_scope = Scope::Staged;
        let target = p.commit_target(1).unwrap();
        let snapshot = p.snapshot.as_mut().unwrap().as_mut().unwrap();
        assert!(target.matches(snapshot));
        snapshot.files[0].stamp = Some("unseen change".into());
        assert!(!target.matches(snapshot));
        snapshot.truncated = true;
        assert!(p.commit_target(1).is_none());
        p.snapshot.as_mut().unwrap().as_mut().unwrap().truncated = false;
        p.stale = true;
        assert!(p.commit_target(1).is_none());
    }

    #[test]
    fn identical_text_from_a_different_commit_cannot_replace_a_review_choice() {
        let mut p = reviewing("story.md", diff("one\n", "two\n").2);
        let reference = |suffix: &str| {
            std::sync::Arc::new(Reference::Commit(history::Commit {
                id: format!("{}{}", "a".repeat(39), suffix),
                subject: "same title".into(),
                date: "2000-01-01".into(),
            }))
        };
        p.reference = Some(reference("1"));
        let note = comments(&p, 1).pop().unwrap();
        let patch = p.patch_target(1).unwrap();
        assert!(
            p.comment_context(1, &note)
                .unwrap()
                .contains("Commit aaaaaaaaaa")
        );
        assert!(
            p.patch_context(1, &patch)
                .unwrap()
                .contains("Commit aaaaaaaaaa")
        );
        p.reference = Some(reference("2"));
        assert!(p.comment_context(1, &note).is_err());
        assert!(p.patch_context(1, &patch).is_err());
        p.change_scope = Scope::Staged;
        assert!(p.index_target(1).is_none() && !p.can_commit());
    }

    #[test]
    fn identical_patch_text_does_not_keep_a_previous_branch_choice_live() {
        let mut p = reviewing("story.md", diff("shore\n", "coast\n").2);
        p.change_scope = Scope::Tracked;
        let branch = |name: &str| {
            std::sync::Arc::new(Reference::Branch(branches::Branch {
                name: name.into(),
                head: "a".repeat(40),
            }))
        };
        p.reference = Some(branch("first"));
        let line = comments(&p, 1).pop().unwrap();
        let patch = p.patch_target(1).unwrap();
        assert!(p.patch_context(1, &patch).unwrap().contains("Branch patch"));
        assert!(
            p.comment_context(1, &line)
                .unwrap()
                .contains("Branch · added")
        );
        for next in [Some(branch("other")), None] {
            p.reference = next;
            assert!(p.comment_context(1, &line).is_err());
            assert!(p.patch_context(1, &patch).is_err());
        }
    }

    #[test]
    fn a_line_comment_is_refused_once_its_chat_or_comparison_changes() {
        let patch = diff("same\nold\n", "same\nnew\n").2;
        let mut p = reviewing("story.md", patch.clone());
        let target = comments(&p, 1).pop().unwrap();
        assert!(p.comment_context(1, &target).is_ok());
        assert!(p.comment_context(2, &target).is_err());
        p.new_chat();
        assert!(p.comment_context(1, &target).is_err());
        p.choose_chat(0);
        p.stale = true;
        assert!(comments(&p, 1).is_empty());
        assert!(p.comment_context(1, &target).is_err());
        p.stale = false;
        p.comparing = true;
        assert!(p.comment_context(1, &target).is_err());
        p.comparing = false;
        p.change_scope = Scope::Staged;
        assert!(p.comment_context(1, &target).is_err());
        p.change_scope = Scope::Unstaged;
        p.patch = None;
        assert!(p.comment_context(1, &target).is_err());
        p.patch = Some(0);
        p.dock = None;
        assert!(p.comment_context(1, &target).is_err());
        p.dock = Some(crate::project::Dock::Changes);
        for replaced in [
            diff("same\nold\n", "same\nother\n").2,
            diff("same\nextra\nold\n", "same\nextra\nnew\n").2,
            String::new(),
        ] {
            p.snapshot.as_mut().unwrap().as_mut().unwrap().files[0].patch = replaced;
            assert!(p.comment_context(1, &target).is_err());
        }
        let file = &mut p.snapshot.as_mut().unwrap().as_mut().unwrap().files[0];
        file.patch = patch;
        file.path = "other.md".into();
        assert!(p.comment_context(1, &target).is_err());
        p.snapshot.as_mut().unwrap().as_mut().unwrap().files[0].path = "story.md".into();
        assert!(p.comment_context(1, &target).is_ok());
    }

    #[test]
    fn a_line_comment_never_quotes_partial_private_or_oversized_text() {
        for unavailable in [
            "Binary file".to_string(),
            diff("", &"x".repeat(PREVIEW_WIDTH)).2,
        ] {
            assert!(comments(&reviewing("a.txt", unavailable), 1).is_empty());
        }
        // Later lines are hidden, so only the ones on screen are offered.
        let long = reviewing("a.txt", diff("", &"a\n".repeat(PREVIEW_LINES + 5)).2);
        assert_eq!(comments(&long, 1).len(), PREVIEW_LINES - 1);
        for (path, old, new) in [
            ("a.txt", "", "password=private\n"),
            ("a.txt", "", "b\u{202e}\n"),
            ("a.txt", "sk-synthetic\n", ""),
            ("secrets.json", "", "plain\n"),
        ] {
            let p = reviewing(path, diff(old, new).2);
            let target = comments(&p, 1).pop().unwrap();
            assert!(p.comment_context(1, &target).is_err(), "{path} {old}{new}");
        }
        let mut p = reviewing("a.txt", diff("", "plain\n").2);
        let target = comments(&p, 1).pop().unwrap();
        p.chat_mut().note = "x".repeat(65500);
        assert!(p.comment_context(1, &target).is_err());
    }

    #[test]
    fn patch_rows_count_insertions_deletions_and_hunk_boundaries() {
        let original = (1..=22).map(|line| format!("{line}\n")).collect::<String>();
        let edited = original
            .replacen("2\n", "new\n@@ +not a header\n", 1)
            .replace("21\n22\n", "last");
        let (_, _, patch) = diff(&original, &edited);
        let rows = numbered(&patch)
            .map(|r| (r.old, r.new, r.text))
            .collect::<Vec<_>>();
        assert_eq!(rows.iter().filter(|r| r.2.starts_with("@@")).count(), 2);
        assert!(rows.contains(&(Some(2), None, "-2")));
        assert!(rows.contains(&(None, Some(2), "+new")));
        assert!(rows.contains(&(None, Some(3), "+@@ +not a header")));
        assert!(rows.contains(&(Some(3), Some(4), " 3")));
        assert!(rows.contains(&(Some(20), Some(21), " 20")));
        assert!(rows.contains(&(None, Some(22), "+last")));
        assert_eq!(
            rows.last(),
            Some(&(None, None, "\\ No newline at end of file"))
        );
        let (_, _, removed) = diff("first\nsecond\n", "");
        assert!(numbered(&removed).all(|r| r.new.is_none()));
    }

    #[test]
    fn line_navigation_verifies_the_working_copy_and_keeps_unrelated_edits() {
        let root = crate::project::fixture();
        let mut p = crate::Project::open(&root).unwrap();
        p.select("README.md").unwrap();
        p.edit("my notes".into());
        let target = "src/clock.rs";
        let body = "first\r\nsecond\u{2028}extra\n👩‍💻\n";
        let at = Location {
            path: target.into(),
            stamp: crate::drafts::fingerprint(body.as_bytes()),
            line: 3,
        };
        assert!(p.open_change(&at).is_err());
        assert_eq!(p.active.as_deref(), Some("README.md"));
        assert!(!p.buffers.contains_key(target));
        std::fs::write(root.join(target), body).unwrap();
        assert_eq!(p.open_change(&at).unwrap(), 4);
        assert!(p.editing());
        p.edit("do not disturb".into());
        p.select("README.md").unwrap();
        assert!(p.open_change(&at).is_err());
        assert_eq!(p.current().unwrap().text, "my notes");
        assert_eq!(p.buffers[target].text, "do not disturb");
    }
}
