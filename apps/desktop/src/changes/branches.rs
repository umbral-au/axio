//! Local branches of the open repository, and the commit where the current
//! branch split from a chosen one. Both only read the repository's records.
use super::{TIME, git, line, working_tree};
use std::path::Path;
use std::time::Instant;

const SHOWN: usize = 1000;
const OUTPUT: usize = 1024 * 1024;
const NAME: usize = 1024;

const HIDDEN: &str =
    "A local branch name is too long or has hidden characters. Rename it and try again.";
const MANY: &str = "This repository has too many local branches to list.";
const MISSING: &str = "This branch no longer exists. Refresh the list and choose another.";
const CHANGED: &str = "This branch changed. Refresh the list and choose it again.";
const APART: &str = "Git could not find a commit shared with this branch.";
const CROSSED: &str =
    "These branches were merged into each other and have more than one shared starting point.";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Branch {
    /// Short name, without `refs/heads/`.
    pub name: String,
    /// Full commit ID.
    pub head: String,
}

/// Every local branch, including the current one once it has a commit.
/// A list that cannot be shown whole is an error, never a partial list.
pub fn list(root: &Path) -> Result<Vec<Branch>, &'static str> {
    let deadline = Instant::now() + TIME;
    let (root, _) = working_tree(root, deadline)?;
    scan(&root, deadline)
}

/// Checks a chosen branch again and returns the full ID of the one commit
/// where HEAD split from it.
pub(super) fn split(
    root: &Path,
    chosen: &Branch,
    deadline: Instant,
) -> Result<String, &'static str> {
    // Only an ID that Git just listed reaches a command, never the given text.
    let rows = scan(root, deadline)?;
    let found = rows.iter().find(|b| b.name == chosen.name).ok_or(MISSING)?;
    if found.head != chosen.head {
        return Err(CHANGED);
    }
    let args = ["merge-base", "--all", "HEAD", &found.head];
    let run = git(root, &args, None, 4096, deadline)?;
    let shared = line(&run.out);
    if !run.ok || shared.is_empty() {
        return Err(APART);
    }
    // Any one of several would bring in work from the chosen branch.
    if run.capped || shared.contains('\n') {
        return Err(CROSSED);
    }
    Ok(shared)
}

fn scan(root: &Path, deadline: Instant) -> Result<Vec<Branch>, &'static str> {
    let count = format!("--count={}", SHOWN + 1);
    // Git's own short names change when a tag has the same name.
    let args = [
        "for-each-ref",
        &count,
        "--format=%(objectname) %(refname)",
        "refs/heads/",
    ];
    let run = git(root, &args, None, OUTPUT, deadline)?;
    if !run.ok {
        return Err("Git could not list the local branches.");
    }
    let rows: Vec<_> = run.out.split_inclusive(|b| *b == b'\n').collect();
    if run.capped || rows.len() > SHOWN {
        return Err(MANY);
    }
    rows.into_iter()
        .map(|row| branch(row).ok_or(HIDDEN))
        .collect()
}

fn branch(row: &[u8]) -> Option<Branch> {
    let (head, name) = std::str::from_utf8(row)
        .ok()?
        .strip_suffix('\n')?
        .split_once(" refs/heads/")?;
    (matches!(head.len(), 40 | 64)
        && head.bytes().all(|b| b.is_ascii_hexdigit())
        && !name.is_empty()
        && name.len() <= NAME
        && axio_protocol::review_text::visible(name, false))
    .then(|| Branch {
        name: name.into(),
        head: head.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::changes::tests::{Repo, find, paths};
    use crate::changes::{Scope, inspect_scope, inspect_since};
    use std::fs;

    fn pick(repo: &Repo, name: &str) -> Branch {
        let rows = list(&repo.0).unwrap();
        rows.into_iter().find(|b| b.name == name).unwrap()
    }
    fn refused(repo: &Repo, branch: &Branch) -> &'static str {
        inspect_since(&repo.0, branch).err().unwrap()
    }
    // main gains its own work after task splits from it.
    fn diverged() -> Repo {
        let repo = Repo::new();
        repo.write("shared.txt", "one\ntwo\n");
        repo.write("gone.txt", "bye\n");
        repo.write("kept.txt", "kept\n");
        repo.write("other.txt", "start\n");
        repo.commit();
        repo.git(&["checkout", "-q", "-b", "task"]);
        repo.write("shared.txt", "one\n2\n");
        repo.write("added.txt", "first\n");
        repo.git(&["rm", "-q", "gone.txt"]);
        repo.commit();
        repo.git(&["checkout", "-q", "main"]);
        repo.write("other.txt", "unrelated\n");
        repo.write("elsewhere.txt", "unrelated\n");
        repo.commit();
        repo.git(&["checkout", "-q", "task"]);
        repo
    }

    #[test]
    fn lists_local_branches_by_short_name_and_full_commit() {
        let repo = diverged();
        repo.git(&["branch", "fix/窓", "main"]);
        repo.git(&["update-ref", "refs/remotes/origin/far", "main"]);
        // A tag with the same name must not change the name or the commit.
        repo.git(&["tag", "main", "task"]);
        let rows = list(&repo.0).unwrap();
        let names: Vec<_> = rows.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["fix/窓", "main", "task"]);
        for row in &rows {
            let full = format!("refs/heads/{}", row.name);
            assert_eq!(row.head, repo.git(&["rev-parse", &full]));
        }
        let main = inspect_since(&repo.0, &pick(&repo, "main")).unwrap();
        assert_eq!(paths(&main), ["added.txt", "gone.txt", "shared.txt"]);
    }

    #[test]
    fn listing_explains_other_folders_and_allows_an_unborn_branch() {
        let repo = Repo::new();
        assert_eq!(list(&repo.0), Ok(Vec::new()));
        assert!(list(&repo.0.join("missing")).is_err());
        fs::remove_dir_all(repo.0.join(".git")).unwrap();
        assert!(list(&repo.0).is_err());
    }

    #[test]
    fn listing_refuses_hidden_names_and_too_many_branches() {
        let repo = diverged();
        repo.git(&["branch", "ma\u{200b}in"]);
        assert_eq!(list(&repo.0), Err(HIDDEN));
        repo.git(&["branch", "-D", "ma\u{200b}in"]);
        let head = repo.git(&["rev-parse", "HEAD"]);
        let main = pick(&repo, "main");
        // Packed references are plain text, so a crowd needs no Git calls.
        let crowd = |count: usize| {
            let rows: String = (0..count)
                .map(|n| format!("{head} refs/heads/n{n:04}\n"))
                .collect();
            fs::write(repo.0.join(".git/packed-refs"), rows).unwrap();
        };
        crowd(SHOWN - 2);
        assert_eq!(list(&repo.0).unwrap().len(), SHOWN);
        crowd(SHOWN - 1);
        assert_eq!(list(&repo.0), Err(MANY));
        assert_eq!(refused(&repo, &main), MANY);
    }

    #[test]
    fn review_covers_branch_commits_and_current_edits_but_not_the_other_branch() {
        let repo = diverged();
        repo.write("second.txt", "second\n");
        repo.commit();
        repo.write("added.txt", "first\nsaved\n");
        repo.write("kept.txt", "staged\n");
        repo.git(&["add", "kept.txt"]);
        repo.write("untracked.txt", "new\n");
        let index = repo.0.join(".git/index");
        let state = || {
            (
                fs::read(&index).unwrap(),
                index.metadata().unwrap().modified().unwrap(),
                repo.git(&["--no-optional-locks", "status", "--porcelain"]),
                repo.git(&["for-each-ref"]),
                fs::read(repo.0.join("added.txt")).unwrap(),
            )
        };
        let before = state();

        let snap = inspect_since(&repo.0, &pick(&repo, "main")).unwrap();
        assert_eq!(snap.branch, "task");
        let split = repo.git(&["merge-base", "main", "task"]);
        assert_eq!(snap.base, repo.git(&["rev-parse", "--short", &split]));
        assert_eq!(
            paths(&snap),
            [
                "added.txt",
                "gone.txt",
                "kept.txt",
                "second.txt",
                "shared.txt"
            ]
        );
        assert!(!snap.truncated);
        assert_eq!(
            find(&snap, "added.txt").patch,
            "@@ -0,0 +1,2 @@\n+first\n+saved\n"
        );
        assert_eq!(find(&snap, "gone.txt").patch, "@@ -1,1 +0,0 @@\n-bye\n");
        assert!(find(&snap, "kept.txt").patch.contains("-kept\n+staged"));
        assert!(find(&snap, "shared.txt").patch.contains("-two\n+2"));
        assert_eq!(state(), before);

        // An edit that undoes the branch's commit leaves nothing to review.
        repo.write("shared.txt", "one\ntwo\n");
        let undone = inspect_since(&repo.0, &pick(&repo, "main")).unwrap();
        assert!(!paths(&undone).contains(&"shared.txt"));
    }

    #[test]
    fn line_navigation_follows_the_file_on_disk() {
        let repo = diverged();
        let snap = inspect_since(&repo.0, &pick(&repo, "main")).unwrap();
        let at = find(&snap, "shared.txt").location(2).unwrap();
        assert_eq!(at.stamp, axio_files::digest::fingerprint(b"one\n2\n"));
        assert!(find(&snap, "gone.txt").location(1).is_none());
    }

    #[test]
    fn choosing_the_current_branch_matches_the_tracked_review() {
        let repo = diverged();
        repo.write("shared.txt", "one\n3\n");
        let since = inspect_since(&repo.0, &pick(&repo, "task")).unwrap();
        let tracked = inspect_scope(&repo.0, Scope::Tracked).unwrap();
        assert_eq!(since.base, tracked.base);
        assert_eq!(paths(&since), ["shared.txt"]);
        assert_eq!(since.files[0].patch, tracked.files[0].patch);
        // A detached commit still has a starting point.
        repo.git(&["checkout", "-q", "--detach"]);
        let detached = inspect_since(&repo.0, &pick(&repo, "main")).unwrap();
        assert_eq!(detached.branch, "");
        assert_eq!(paths(&detached), ["added.txt", "gone.txt", "shared.txt"]);
    }

    #[test]
    fn review_stays_inside_the_open_folder() {
        let repo = diverged();
        repo.write("app/new.txt", "new\n");
        repo.commit();
        let app = repo.0.join("app");
        assert_eq!(list(&app), list(&repo.0));
        let snap = inspect_since(&app, &pick(&repo, "main")).unwrap();
        assert_eq!(paths(&snap), ["new.txt"]);
    }

    #[test]
    fn review_refuses_a_branch_that_moved_or_was_removed() {
        let repo = diverged();
        let main = pick(&repo, "main");
        repo.git(&["update-ref", "refs/heads/main", "task"]);
        assert_eq!(refused(&repo, &main), CHANGED);
        repo.git(&["branch", "-D", "main"]);
        assert_eq!(refused(&repo, &main), MISSING);
    }

    #[test]
    fn review_refuses_unrelated_and_crossed_histories() {
        let repo = diverged();
        repo.git(&["checkout", "-q", "--orphan", "island"]);
        repo.commit();
        assert_eq!(refused(&repo, &pick(&repo, "main")), APART);
        repo.git(&["checkout", "-q", "--orphan", "unborn"]);
        assert_eq!(refused(&repo, &pick(&repo, "main")), APART);

        let repo = diverged();
        repo.git(&["branch", "before", "task"]);
        repo.git(&["merge", "-q", "--no-edit", "main"]);
        repo.git(&["checkout", "-q", "main"]);
        repo.git(&["merge", "-q", "--no-edit", "before"]);
        assert_eq!(refused(&repo, &pick(&repo, "task")), CROSSED);
    }

    #[test]
    fn review_never_treats_a_selection_as_an_option_or_revision() {
        let repo = diverged();
        let main = pick(&repo, "main");
        let marker = repo.0.join("written");
        let output = format!("--output={}", marker.display());
        for name in [
            "",
            "--all",
            "-h",
            "main~0",
            "main^{commit}",
            "refs/heads/main",
            "../heads/main",
            "main\n",
            "ma\0in",
            "*",
            &output,
        ] {
            let branch = Branch {
                name: name.into(),
                head: main.head.clone(),
            };
            assert_eq!(refused(&repo, &branch), MISSING, "{name:?}");
        }
        for head in ["", "main", "HEAD", "--all", &main.head[..12], &output] {
            let branch = Branch {
                name: "main".into(),
                head: head.into(),
            };
            assert_eq!(refused(&repo, &branch), CHANGED, "{head:?}");
        }
        assert!(!marker.exists());
        // Git can store such a name, and it stays plain data.
        repo.git(&["update-ref", "refs/heads/--all", "main"]);
        let odd = inspect_since(&repo.0, &pick(&repo, "--all")).unwrap();
        assert_eq!(paths(&odd), ["added.txt", "gone.txt", "shared.txt"]);
    }
}
