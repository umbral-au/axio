use super::super::remove::tests::{Files, command, files, folder::Folder, git};
use super::super::{list, remove, verify};
use super::*;
use crate::changes::inspect;
use axio_git::changes::link::LOST;
use std::fs;
use std::path::PathBuf;

/// Everything but Git's own link in the folder.
fn own(folder: &Path) -> Files {
    let mut all = files(folder);
    all.retain(|(path, _)| *path != folder.join(".git"));
    all
}

/// As the user meets it: `fix` with work of each kind went to the Trash with
/// Axio and came back to `place`.
fn back(f: &Folder, place: &str) -> (PathBuf, String) {
    f.write("fix", "reef.txt", "edited\n");
    f.write("fix", "new.txt", "new\n");
    f.write("fix", "secret.local", "ignored\n");
    let status = f.fix_git(&["status", "--porcelain"]);
    assert_eq!(f.remove(&f.plan(), true), Ok(()));
    let folder = f.at(place);
    fs::rename(f.trashed().last().unwrap(), &folder).unwrap();
    (folder, status)
}

/// Runs what Axio shows, just as it is.
fn follow(f: &Folder, folder: &Path) -> Way {
    let before = own(folder);
    let way = way_back(folder).unwrap();
    assert!(
        own(folder) == before && lost(folder),
        "looking must only read"
    );
    let mut shell = std::process::Command::new("/bin/sh");
    let run = shell
        .args(["-c", way.command.as_ref().unwrap()])
        .current_dir(f.main())
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(run.status.success(), "{way:?} {run:?}");
    assert!(own(folder) == before, "a file changed");
    assert!(!lost(folder));
    let rows = list(folder).unwrap().rows;
    let row = rows
        .iter()
        .find(|row| super::super::same(&row.path, folder));
    assert_eq!(verify(&f.main(), row.unwrap()).unwrap(), folder);
    assert_eq!(f.git(&["fsck", "--no-dangling"]), "");
    way
}

#[test]
fn a_folder_that_came_back_says_what_is_missing() {
    let f = Folder::new();
    assert!(!lost(&f.fix()) && !lost(&f.main()) && !lost(&f.at("nowhere")));
    let (folder, _) = back(&f, "fix");
    let before = files(&folder);
    // It opens like any folder, and nothing of it changes.
    let project = crate::project::Project::open(&folder).unwrap();
    assert_eq!(project.root, folder);
    assert_eq!(inspect(&folder).err(), Some(LOST));
    assert!(list(&folder).is_err() && !f.listed("fix"));
    assert!(files(&folder) == before);
    // Git makes no worktree where there are files.
    let path = f.arg("fix");
    let add = command(&f.main(), &["worktree", "add", "--", &path, "fix"]).output();
    assert!(!add.unwrap().status.success() && files(&folder) == before);
    // Where the folder stays in the Trash, the same place is free again.
    fs::rename(&folder, f.at("away")).unwrap();
    f.git(&["worktree", "add", "-q", "--", &path, "fix"]);
    assert!(f.listed("fix") && lost(&f.at("away")) && !lost(&folder));
}

#[test]
fn the_steps_bring_the_worktree_back_with_all_files() {
    for (name, place) in [
        ("fix", "fix"),
        ("fix", "it's here"),
        ("other name", "other name"),
    ] {
        let f = Folder::named(name);
        if name != "fix" {
            // The branch does not have the name of its folder.
            fs::create_dir(f.at("aside")).unwrap();
            let plan = remove::prepare(&f.main(), &f.row(name)).unwrap();
            assert_eq!(f.remove(&plan, true), Ok(()));
            fs::rename(f.trashed().last().unwrap(), f.at(place)).unwrap();
            let way = follow(&f, &f.at(place));
            assert!(way.text.contains("gets the branch fix again"), "{way:?}");
            continue;
        }
        let (folder, status) = back(&f, place);
        let way = follow(&f, &folder);
        assert!(way.text.contains("gets the branch fix again"), "{way:?}");
        assert_eq!(git(&folder, &["branch", "--show-current"]), "fix");
        assert_eq!(git(&folder, &["status", "--porcelain"]), status);
        // It is a worktree like any other, also for the next removal.
        let row = f.row(place);
        let plan = remove::prepare(&f.main(), &row).unwrap();
        assert_eq!(f.remove(&plan, true), Ok(()));
        assert!(!f.listed(place));
    }
}

#[test]
fn a_branch_that_went_on_or_away_is_left_alone() {
    type Change = fn(&Folder);
    let cases: [(&str, &str, Change); 3] = [
        ("is in use at", "fix-2", |f| {
            f.git(&["worktree", "add", "-q", "--", &f.arg("elsewhere"), "fix"]);
        }),
        ("has other commits now", "fix-2", |f| {
            let tree = f.git(&["rev-parse", "fix^{tree}"]);
            let next = f.git(&["commit-tree", "-p", "fix", "-m", "next", &tree]);
            f.git(&["update-ref", "refs/heads/fix", &next]);
        }),
        ("is gone", "fix", |f| {
            f.git(&["branch", "-q", "-D", "fix"]);
        }),
    ];
    for (why, name, change) in cases {
        let f = Folder::new();
        let commit = f.commit("fix", "found the reef");
        f.git(&["branch", "keeps-it", &commit]);
        let (folder, status) = back(&f, "back");
        change(&f);
        let before = f.git(&["for-each-ref"]);
        let elsewhere = f.at("elsewhere");
        let other = elsewhere.exists().then(|| files(&elsewhere));
        let way = follow(&f, &folder);
        assert!(
            way.text.contains(why) && way.text.contains(&format!("new branch {name} ")),
            "{way:?}"
        );
        assert_eq!(git(&folder, &["branch", "--show-current"]), name);
        assert_eq!(git(&folder, &["rev-parse", "HEAD"]), commit);
        assert_eq!(git(&folder, &["status", "--porcelain"]), status);
        assert_eq!(other, elsewhere.exists().then(|| files(&elsewhere)));
        f.git(&["update-ref", "-d", &format!("refs/heads/{name}")]);
        let after = f.git(&["for-each-ref"]);
        assert!(
            before
                .lines()
                .filter(|l| !l.ends_with(&format!("refs/heads/{name}")))
                .all(|l| after.contains(l))
        );
    }
}

#[test]
fn a_worktree_on_no_branch_comes_back_at_its_commit() {
    let f = Folder::new();
    f.fix_git(&["switch", "-q", "--detach"]);
    let commit = f.commit("fix", "found the reef");
    let (folder, _) = back(&f, "fix");
    let way = follow(&f, &folder);
    assert!(way.text.contains("on no branch"), "{way:?}");
    assert_eq!(git(&folder, &["rev-parse", "HEAD"]), commit);
    assert_eq!(git(&folder, &["branch", "--show-current"]), "");
}

/// Git gives the name of the record away again. It would then take the folder
/// for the other worktree and change that one's index.
#[test]
fn a_folder_never_speaks_for_another_worktree() {
    let f = Folder::new();
    let (folder, _) = back(&f, "back");
    f.git(&["worktree", "add", "-q", "-b", "new", "--", &f.arg("fix")]);
    f.write("fix", "staged.txt", "theirs\n");
    f.fix_git(&["add", "."]);
    let before = files(&f.record());
    assert!(lost(&folder) && !lost(&f.fix()));
    assert_eq!(inspect(&folder).err(), Some(LOST));
    let way = follow(&f, &folder);
    assert!(
        way.text.contains("belongs to another worktree now"),
        "{way:?}"
    );
    assert!(files(&f.record()) == before && f.listed("fix"));
}

#[test]
fn without_a_note_only_the_name_can_tell() {
    let f = Folder::new();
    let (folder, _) = back(&f, "fix");
    let notes = f.main().join(".git/axio-worktrees");
    fs::remove_dir_all(&notes).unwrap();
    let way = follow(&f, &folder);
    assert!(way.text.contains("gets the branch fix again"), "{way:?}");
    // Here it can't.
    let f = Folder::named("other name");
    let plan = remove::prepare(&f.main(), &f.row("other name")).unwrap();
    assert_eq!(f.remove(&plan, true), Ok(()));
    fs::rename(&f.trashed()[0], f.at("other name")).unwrap();
    fs::remove_dir_all(f.main().join(".git/axio-worktrees")).unwrap();
    let way = way_back(&f.at("other name")).unwrap();
    assert!(
        way.command.is_none() && way.text.contains("Make a new worktree"),
        "{way:?}"
    );
    // The whole repository can be elsewhere.
    fs::rename(f.main(), f.at("moved")).unwrap();
    let way = way_back(&f.at("other name")).unwrap();
    assert!(
        way.command.is_none() && way.text.contains("is not at"),
        "{way:?}"
    );
}
