//! Read one commit without consulting the working files or index.

use super::{LISTING, Side, Snapshot, TIME, git, patches, regular, working_tree};
use std::path::Path;
use std::time::Instant;

const INVALID: &str = "Git could not read the recent commits.";
const STALE: &str = "This commit is no longer in the list. Open History and choose it again.";
const MISSING: &str = "The first parent is unavailable. Check for a shallow checkout.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    pub id: String,
    pub date: String,
    pub subject: String,
}

fn oid(s: &str) -> bool {
    matches!(s.len(), 40 | 64) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn list(root: &Path) -> Result<Vec<Commit>, &'static str> {
    let deadline = Instant::now() + TIME;
    let (root, _) = working_tree(root, deadline)?;
    recent(&root, deadline)
}

fn recent(root: &Path, deadline: Instant) -> Result<Vec<Commit>, &'static str> {
    let prefix = git(root, &["rev-parse", "--show-prefix"], None, 8192, deadline)?;
    if !prefix.ok || prefix.capped {
        return Err(INVALID);
    }
    let mut args = vec![
        "log",
        "--max-count=100",
        "--topo-order",
        "--no-show-signature",
        "--no-notes",
        "--no-decorate",
        "--no-patch",
        "--no-color",
        "--format=%H %cs %s",
        "-z",
        "HEAD",
        "--",
    ];
    // A pathspec at the repository root would simplify away empty
    // commits and some merges. For a subfolder, omit unrelated history.
    if prefix.out.iter().any(|&b| b != b'\n' && b != b'\r') {
        args.push(".");
    }
    let log = git(root, &args, None, 1024 * 1024, deadline)?;
    if !log.ok || log.capped || !log.out.ends_with(&[0]) {
        return Err(
            "Cannot read history. Check that this repository has a commit and the log fits in 1 MiB.",
        );
    }
    let mut rows = Vec::new();
    for item in log.out[..log.out.len() - 1].split(|&b| b == 0) {
        let item = String::from_utf8_lossy(item);
        let mut parts = item.splitn(3, ' ');
        let id = parts.next().filter(|s| oid(s)).ok_or(INVALID)?;
        let date = parts
            .next()
            .filter(|s| s.len() == 10 && s.bytes().all(|b| b == b'-' || b.is_ascii_digit()))
            .ok_or(INVALID)?;
        let subject = parts.next().unwrap_or("").trim();
        let subject = if subject.is_empty() {
            "Untitled commit"
        } else if subject.len() > 1024
            || !axio_protocol::review_text::visible(subject, false)
            || axio_files::secrets::sensitive("commit", subject)
        {
            "Subject hidden"
        } else {
            subject
        };
        rows.push(Commit {
            id: id.into(),
            date: date.into(),
            subject: subject.into(),
        });
    }
    Ok(rows)
}

// Git's log can make a shallow boundary look like an initial commit. The
// object header still records the parent. Do not treat it as an empty tree.
fn parent(root: &Path, id: &str, deadline: Instant) -> Result<Option<String>, &'static str> {
    let object = git(
        root,
        &["cat-file", "commit", id],
        None,
        1024 * 1024,
        deadline,
    )?;
    if !object.ok || object.capped {
        return Err(INVALID);
    }
    let mut lines = object.out.split(|&b| b == b'\n');
    if !lines.next().is_some_and(|l| l.starts_with(b"tree ")) {
        return Err(INVALID);
    }
    let next = lines.next().ok_or(INVALID)?;
    if next.starts_with(b"author ") {
        return Ok(None);
    }
    let parent = next
        .strip_prefix(b"parent ")
        .and_then(|p| std::str::from_utf8(p).ok())
        .filter(|s| oid(s))
        .ok_or(INVALID)?;
    let verify = git(
        root,
        &["rev-parse", "--verify", &format!("{id}^1")],
        None,
        128,
        deadline,
    )?;
    if !verify.ok || super::line(&verify.out) != parent {
        return Err(MISSING);
    }
    Ok(Some(parent.to_owned()))
}

fn side(mode: &str, hash: &str) -> Result<Side, &'static str> {
    if !oid(hash) {
        return Err(INVALID);
    }
    Ok(if mode == "000000" {
        Side::Missing
    } else if regular(mode) {
        Side::Blob(hash.to_owned(), None)
    } else {
        Side::Other
    })
}

pub fn inspect(root: &Path, commit: &Commit) -> Result<Snapshot, &'static str> {
    let deadline = Instant::now() + TIME;
    let (root, _) = working_tree(root, deadline)?;
    if !recent(&root, deadline)?.contains(commit) {
        return Err(STALE);
    }
    let parent = parent(&root, &commit.id, deadline)?;
    let mut args = vec![
        "diff-tree",
        "--raw",
        "--no-abbrev",
        "--no-renames",
        "--no-commit-id",
        "--no-textconv",
        "--no-ext-diff",
        "--ignore-submodules=all",
        "--relative",
        "-r",
        "-z",
    ];
    args.push(parent.as_deref().unwrap_or("--root"));
    args.extend([&commit.id, "--", "."]);
    let listing = git(&root, &args, None, LISTING, deadline)?;
    if !listing.ok || listing.capped || (!listing.out.is_empty() && !listing.out.ends_with(&[0])) {
        return Err(INVALID);
    }
    let mut snapshot = Snapshot {
        branch: commit.id[..10].to_owned(),
        base: parent.map(|s| s[..10].to_owned()).unwrap_or_default(),
        ..Snapshot::default()
    };
    let mut pending = Vec::new();
    let mut items = listing
        .out
        .split_inclusive(|&b| b == 0)
        .map(|part| &part[..part.len() - 1]);
    while let Some(meta) = items.next() {
        let path = items.next().ok_or(INVALID)?;
        let Ok(path) = std::str::from_utf8(path) else {
            snapshot.unsupported += 1;
            continue;
        };
        if !axio_files::names::visible(Path::new(path)) {
            snapshot.hidden += 1;
            continue;
        }
        if !axio_protocol::review_text::visible(path, false) {
            snapshot.unsupported += 1;
            continue;
        }
        if axio_files::secrets::sensitive_name(path) {
            snapshot.withheld += 1;
            continue;
        }
        let meta = std::str::from_utf8(meta)
            .ok()
            .and_then(|m| m.strip_prefix(':'))
            .ok_or(INVALID)?;
        let mut fields = meta.split_whitespace();
        let mut next = || fields.next().ok_or(INVALID);
        let old = next()?;
        let new = next()?;
        let left = next()?;
        let right = next()?;
        if !matches!(next()?, "A" | "D" | "M" | "T") {
            return Err(INVALID);
        }
        pending.push((path.to_owned(), side(old, left)?, side(new, right)?));
    }
    patches(&root, None, pending, 0, snapshot, deadline)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::changes::tests::Repo;

    #[test]
    fn history_uses_only_the_selected_commit_and_its_first_parent() {
        let repo = Repo::new();
        assert!(list(&repo.0).is_err());
        repo.write("story.md", "first\n");
        repo.commit();
        repo.git(&["branch", "other"]);
        repo.write("story.md", "chapter two\n");
        repo.git(&["commit", "-qam", "A second chapter 🪸"]);
        repo.git(&["checkout", "-q", "other"]);
        repo.write("extra.md", "other\n");
        repo.commit();
        repo.git(&["checkout", "-q", "main"]);
        repo.git(&["merge", "-q", "--no-ff", "-m", "Join the branches", "other"]);
        repo.write("story.md", "staged\n");
        repo.git(&["add", "story.md"]);
        repo.write("story.md", "not staged\n");
        let before = repo.git(&["status", "--porcelain"]);
        let rows = list(&repo.0).unwrap();
        assert_eq!(rows.len(), 4);
        let second = rows
            .iter()
            .find(|c| c.subject == "A second chapter 🪸")
            .unwrap();
        let snap = inspect(&repo.0, second).unwrap();
        assert_eq!(snap.files.len(), 1);
        let file = &snap.files[0];
        assert!(file.patch.contains("-first\n+chapter two"));
        assert!(!file.patch.contains("staged"));
        assert!(file.stamp.is_none());
        let merge = inspect(&repo.0, &rows[0]).unwrap();
        assert_eq!(merge.files.len(), 1);
        assert_eq!(merge.files[0].path, "extra.md");
        assert!(merge.files[0].patch.contains("+other"));
        let root = inspect(&repo.0, rows.last().unwrap()).unwrap();
        assert!(root.base.is_empty());
        assert_eq!(root.files.len(), 1);
        assert!(root.files[0].patch.contains("+first"));
        assert_eq!(before, repo.git(&["status", "--porcelain"]));
        repo.git(&["symbolic-ref", "HEAD", "refs/heads/other"]);
        assert!(inspect(&repo.0, second).is_err());
    }

    #[test]
    fn history_stays_under_the_open_folder_and_screens_commit_subjects() {
        let repo = Repo::new();
        repo.write("inside/local.txt", "local\n");
        repo.write("outside.txt", "outside\n");
        repo.write("inside/.env", "hidden\n");
        repo.git(&["add", "-A"]);
        repo.git(&["commit", "-qm", "a misleading \u{202e} title"]);
        repo.write("outside.txt", "another edit");
        repo.git(&["commit", "-qam", "unrelated history"]);
        let folder = repo.0.join("inside");
        let rows = list(&folder).unwrap();
        assert_eq!(rows.len(), 1);
        assert!(!rows[0].subject.contains("misleading"));
        let snap = inspect(&folder, &rows[0]).unwrap();
        assert_eq!(snap.files.len(), 1);
        assert_eq!(snap.files[0].path, "local.txt");
        let mut stale = rows[0].clone();
        stale.id = "--help".into();
        assert!(inspect(&folder, &stale).is_err());
    }

    #[test]
    fn history_explains_empty_files_and_executable_bit_changes() {
        let repo = Repo::new();
        repo.write("script", "a line\n");
        repo.write("empty", "");
        repo.commit();
        let first = inspect(&repo.0, &list(&repo.0).unwrap()[0]).unwrap();
        assert!(
            first
                .files
                .iter()
                .any(|f| f.path == "empty" && f.patch.contains("empty file"))
        );
        repo.git(&["update-index", "--chmod=+x", "script"]);
        repo.git(&["rm", "-q", "empty"]);
        repo.git(&["commit", "-qm", "change mode"]);
        let second = inspect(&repo.0, &list(&repo.0).unwrap()[0]).unwrap();
        assert!(
            second
                .files
                .iter()
                .any(|f| f.path == "script" && f.patch.contains("executable"))
        );
        assert!(
            second
                .files
                .iter()
                .any(|f| f.path == "empty" && f.patch.contains("Deleted"))
        );
    }

    #[test]
    fn history_hides_sensitive_subjects_paths_and_removed_lines() {
        let repo = Repo::new();
        repo.write("plain", "password=example\n");
        repo.write("public", "before\n");
        repo.commit();
        repo.write("plain", "redacted\n");
        repo.write("public", "after\n");
        repo.write("secret.txt", "text\n");
        repo.git(&["add", "-A"]);
        repo.git(&["commit", "-qm", "password=example"]);
        let selected = &list(&repo.0).unwrap()[0];
        assert_eq!(selected.subject, "Subject hidden");
        let snapshot = inspect(&repo.0, selected).unwrap();
        assert_eq!(snapshot.withheld, 2);
        assert_eq!(snapshot.files.len(), 1);
        assert_eq!(snapshot.files[0].path, "public");
    }

    #[test]
    fn history_refuses_a_missing_parent_instead_of_showing_a_false_root() {
        let repo = Repo::new();
        repo.write("story.md", "first\n");
        repo.commit();
        repo.write("story.md", "next\n");
        repo.commit();
        let head = repo.git(&["rev-parse", "HEAD"]);
        repo.write(".git/shallow", &format!("{head}\n"));
        let rows = list(&repo.0).unwrap();
        assert_eq!(rows.len(), 1);
        assert!(inspect(&repo.0, &rows[0]).is_err());
    }
}
