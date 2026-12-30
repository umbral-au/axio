// Changes for a project: which comparison it shows, what a person does with it,
// every question before Axio writes to a repository, worktrees and pull requests.
// Reading a repository, staging and committing are in axio-git.
mod commands;
mod compare;
pub(crate) mod lines;
mod message;
mod navigation;
mod own;
mod place;
pub mod pull_request;
#[cfg(test)]
#[path = "../../../crates/axio-git/src/changes/repo.rs"]
mod repo;
pub mod review;
#[cfg(test)]
#[path = "../../../crates/axio-git/src/changes/samples.rs"]
mod samples;
mod stale;
#[path = "worktrees/repository/mod.rs"]
pub mod worktrees;
pub use axio_git::changes::{
    Change, Kind, Location, PREVIEW_WIDTH, Reference, Scope, Snapshot, branches, history,
};
use axio_git::changes::{LISTING, commit, compare, link, stage, storage, write};
#[cfg(test)]
pub(crate) use axio_git::changes::{PREVIEW_LINES, Pages, numbered};
#[cfg(test)]
use axio_git::lines::diff;
pub(crate) use axio_git::lines::line_edits;
#[cfg(test)]
pub(crate) use axio_git::run::git_command;
#[cfg(all(test, windows))]
pub(crate) use axio_git::run::starter;
use axio_git::run::{Run, TIME, git, line};
pub use commands::Here;
pub(crate) use message::CommitMessage;
pub use navigation::{CommentTarget, PatchTarget};
#[cfg(test)]
pub(crate) use place::long_snapshot;
pub use place::{PageTarget, Place};
pub use stale::{Activity, outdates};
use std::path::Path;

#[derive(Clone)]
pub enum Command {
    IndexFile(std::sync::Arc<review::IndexTarget>),
    CommitStaged,
    ReviewCommit(String),
    AddPatch(PatchTarget),
    CommentLine(CommentTarget),
    PullRequest(pull_request::Action),
    Toggle,
    Compare,
    CompareScope(Scope),
    Lines,
    Open(usize, Location),
    Patch(usize),
    PatchPage(PageTarget),
    ReviewDraft(String),
}

/// What Changes shows for one project, and what reads or writes Git for it.
#[derive(Default)]
pub struct Comparison {
    /// A comparison that replaces the list. Its result is shown in any case.
    pub comparing: bool,
    /// A worker is reading Git for Changes. There is never more than one.
    pub inspecting: bool,
    pub git_writing: bool,
    pub scope: Scope,
    pub reference: Option<std::sync::Arc<Reference>>,
    pub snapshot: Option<Result<Snapshot, &'static str>>,
    pub patch: Option<usize>,
    pub place: Option<Place>,
    pub scroll: gpui::ScrollHandle,
    /// The file that a refresh holds in place, and where its row should be.
    pub settling: Option<(usize, gpui::Pixels)>,
    pub stale: bool,
}

#[cfg(test)]
fn inspect(root: &Path) -> Result<Snapshot, &'static str> {
    inspect_scope(root, Scope::Tracked)
}

pub fn inspect_scope(root: &Path, scope: Scope) -> Result<Snapshot, &'static str> {
    let data = crate::drafts::data_root();
    compare(root, scope, None, data.as_deref())
}

/// Reviews tracked files on disk against the commit where HEAD split from
/// `branch`, so it covers this branch's commits and its current edits.
pub fn inspect_since(root: &Path, branch: &branches::Branch) -> Result<Snapshot, &'static str> {
    // Only a list of new files could show one of Axio's own.
    compare(root, Scope::Tracked, Some(branch), None)
}

#[cfg(test)]
mod tests {
    pub(super) use super::repo::{Repo, find, paths};
    use super::*;
    use std::fs;
    use std::process::Command;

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
        let test = "changes::tests::untracked_keeps_the_axio_data_folder_out_of_previews";
        let run = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test])
            .env(FIXTURE, &repo.0)
            .env("AXIO_DIR", repo.0.join("state"))
            .output()
            .unwrap();
        assert!(run.status.success(), "{run:?}");
        let stdout = String::from_utf8_lossy(&run.stdout);
        assert!(
            stdout.contains("1 passed"),
            "Check the test name {test}. {stdout}"
        );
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
}

#[cfg(test)]
mod navigation_tests {
    use super::*;
    #[test]
    fn only_complete_visible_patches_can_be_added_to_the_selected_draft() {
        let root = crate::project::fixture();
        let mut p = crate::Project::open(&root).unwrap();
        p.dock = Some(crate::project::Dock::Changes);
        p.changes.scope = Scope::Staged;
        p.changes.patch = Some(0);
        let patch = diff("first\n", "```\n").2;
        p.changes.snapshot = Some(Ok(Snapshot {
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
        p.changes.stale = true;
        assert!(p.patch_context(1, &target).is_err());
        p.changes.stale = false;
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
            p.changes.snapshot.as_mut().unwrap().as_mut().unwrap().files[0].patch = rejected;
            assert!(p.patch_context(1, &target).is_err());
            if let Some(new) = p.patch_target(1) {
                assert!(p.patch_context(1, &new).is_err());
            }
        }
    }

    fn reviewing(path: &str, patch: String) -> crate::Project {
        let mut p = crate::Project::open(&crate::project::fixture()).unwrap();
        p.dock = Some(crate::project::Dock::Changes);
        p.changes.scope = Scope::Unstaged;
        p.changes.patch = Some(0);
        p.changes.snapshot = Some(Ok(Snapshot {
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
        let patch = &p.changes.snapshot.as_ref().unwrap().as_ref().unwrap().files[0].patch;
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
        p.changes.git_writing = true;
        assert!(!p.accepts_index(1, &target));
        assert!(!p.allows_turn(crate::agent::Mode::ReadOnly));
        p.changes.git_writing = false;
        p.changes.inspecting = true;
        assert!(!p.accepts_index(1, &target));
        p.changes.inspecting = false;
        let saved = p.root.clone();
        p.root = saved.join("other");
        assert!(!p.accepts_index(1, &target));
        p.root = saved;
        p.changes.stale = true;
        assert!(!p.accepts_index(1, &target));
        p.changes.stale = false;
        let file = &mut p.changes.snapshot.as_mut().unwrap().as_mut().unwrap().files[0];
        file.patch.push_str("+more\n");
        file.pages = Pages::new(&file.patch);
        assert!(!p.accepts_index(1, &target));
        p.changes.scope = Scope::Staged;
        assert_eq!(p.index_target(1).unwrap().action, stage::Action::Unstage);
        p.changes.scope = Scope::Tracked;
        assert!(p.index_target(1).is_none());
        // The combined list offers what the list a file came from offers.
        p.changes.scope = Scope::All;
        assert!(p.index_target(1).is_none());
        assert!(p.commit_target(1).is_none() && !p.can_commit());
        p.changes.snapshot.as_mut().unwrap().as_mut().unwrap().files[0].kind = Kind::Untracked;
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
        p.changes.scope = Scope::Staged;
        let target = p.commit_target(1).unwrap();
        let snapshot = p.changes.snapshot.as_mut().unwrap().as_mut().unwrap();
        assert!(target.matches(snapshot));
        snapshot.files[0].stamp = Some("unseen change".into());
        assert!(!target.matches(snapshot));
        snapshot.truncated = true;
        assert!(p.commit_target(1).is_none());
        p.changes
            .snapshot
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap()
            .truncated = false;
        p.changes.stale = true;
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
        p.changes.reference = Some(reference("1"));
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
        p.changes.reference = Some(reference("2"));
        assert!(p.comment_context(1, &note).is_err());
        assert!(p.patch_context(1, &patch).is_err());
        p.changes.scope = Scope::Staged;
        assert!(p.index_target(1).is_none() && !p.can_commit());
    }

    #[test]
    fn identical_patch_text_does_not_keep_a_previous_branch_choice_live() {
        let mut p = reviewing("story.md", diff("shore\n", "coast\n").2);
        p.changes.scope = Scope::Tracked;
        let branch = |name: &str| {
            std::sync::Arc::new(Reference::Branch(branches::Branch {
                name: name.into(),
                head: "a".repeat(40),
            }))
        };
        p.changes.reference = Some(branch("first"));
        let line = comments(&p, 1).pop().unwrap();
        let patch = p.patch_target(1).unwrap();
        assert!(p.patch_context(1, &patch).unwrap().contains("Branch patch"));
        assert!(
            p.comment_context(1, &line)
                .unwrap()
                .contains("Branch · added")
        );
        for next in [Some(branch("other")), None] {
            p.changes.reference = next;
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
        p.changes.stale = true;
        assert!(comments(&p, 1).is_empty());
        assert!(p.comment_context(1, &target).is_err());
        p.changes.stale = false;
        p.changes.comparing = true;
        assert!(p.comment_context(1, &target).is_err());
        p.changes.comparing = false;
        p.changes.scope = Scope::Staged;
        assert!(p.comment_context(1, &target).is_err());
        p.changes.scope = Scope::Unstaged;
        p.changes.patch = None;
        assert!(p.comment_context(1, &target).is_err());
        p.changes.patch = Some(0);
        p.dock = None;
        assert!(p.comment_context(1, &target).is_err());
        p.dock = Some(crate::project::Dock::Changes);
        for replaced in [
            diff("same\nold\n", "same\nother\n").2,
            diff("same\nextra\nold\n", "same\nextra\nnew\n").2,
            String::new(),
        ] {
            p.changes.snapshot.as_mut().unwrap().as_mut().unwrap().files[0].patch = replaced;
            assert!(p.comment_context(1, &target).is_err());
        }
        let file = &mut p.changes.snapshot.as_mut().unwrap().as_mut().unwrap().files[0];
        file.patch = patch;
        file.path = "other.md".into();
        assert!(p.comment_context(1, &target).is_err());
        p.changes.snapshot.as_mut().unwrap().as_mut().unwrap().files[0].path = "story.md".into();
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
