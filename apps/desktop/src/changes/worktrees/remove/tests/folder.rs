//! A worktree whose folder is there: it goes to the Trash, and then its record
//! goes as the tests beside this one show.
use super::*;
use crate::changes::worktrees::remove;

/// A fixture whose folder `fix` stays where it is until it is removed.
pub struct Folder(Fixture);
impl std::ops::Deref for Folder {
    type Target = Fixture;
    fn deref(&self) -> &Fixture {
        &self.0
    }
}

impl Folder {
    pub fn new() -> Folder {
        Folder(Fixture::new())
    }
    pub fn named(name: &str) -> Folder {
        Folder(Fixture::named(name))
    }
    /// As `fix` was right after Axio made it.
    fn made(&self) -> Made {
        let project = (self.main(), [Ok(None), Ok(None)]);
        Made::find(&self.fix(), &self.row("fix"), project).unwrap()
    }
    /// The reasons that keep `fix`, by kind, count and first names. Looking
    /// changes nothing, and nothing is removed without the second answer.
    fn unsaved(&self) -> Vec<(Kind, usize, Vec<String>)> {
        let before = self.files();
        let plan = self.plan();
        assert!(self.files() == before, "looking must only read");
        let Verdict::Unsaved(reasons) = &plan.verdict else {
            panic!("{:?}", plan.verdict);
        };
        assert!(self.remove(&plan, false).is_err());
        assert!(self.files() == before, "removed without the second answer");
        reasons
            .iter()
            .map(|r| (r.kind, r.count, r.names.clone()))
            .collect()
    }
    /// As `unsaved`, for a reason that no answer can overrule.
    fn blocked(&self) -> Vec<(Kind, usize, Vec<String>)> {
        let reasons = self.unsaved();
        assert!(
            reasons.iter().any(|(kind, ..)| kind.blocks()),
            "{reasons:?}"
        );
        let (plan, before) = (self.plan(), self.files());
        assert!(self.remove(&plan, true).is_err());
        assert!(self.files() == before, "removed although it is in use");
        reasons
    }
    /// Why Axio cannot tell. Neither answer removes anything.
    #[cfg(unix)]
    fn unknown(&self) -> &'static str {
        let before = self.files();
        let plan = self.plan();
        let Verdict::Unknown(why) = plan.verdict else {
            panic!("{:?}", plan.verdict);
        };
        for lose in [false, true] {
            assert!(self.remove(&plan, lose).is_err());
        }
        assert!(self.files() == before);
        why
    }
    fn saved(&self) -> Plan {
        let before = self.files();
        let plan = self.plan();
        assert_eq!(plan.verdict, Verdict::Saved, "{:?}", plan.notes);
        assert!(self.files() == before, "looking must only read");
        plan
    }
    /// A folder of the test, never the Trash of this computer.
    fn trash(&self) -> Trash {
        Trash::Folder(self.0.0.join("trash"))
    }
    fn throw_away(&self) {
        let which = identity(&self.fix()).unwrap();
        self.trash().take(&self.fix(), which).unwrap();
    }
    /// What is in it, in the order in which it came.
    pub fn trashed(&self) -> Vec<PathBuf> {
        let mut all: Vec<_> = fs::read_dir(self.0.0.join("trash"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        all.sort();
        all
    }
    pub fn remove(&self, plan: &Plan, lose: bool) -> Result<(), String> {
        remove::remove(plan, lose, &self.trash())
    }
    /// Does `act` at one step of a removal and returns how that went.
    fn during(
        &self,
        plan: &Plan,
        lose: bool,
        step: Step,
        mut act: impl FnMut(),
    ) -> Result<(), String> {
        carry_out(plan, lose, &self.trash(), &mut |now| {
            if now == step {
                act();
            }
        })
    }
    /// The folder is whole in the Trash, and Git knows only the branch.
    fn assert_removed(&self) {
        assert!(!self.fix().exists());
        assert!(!self.listed("fix") && !self.record().exists());
        assert!(
            !self
                .main()
                .join(".git/axio-worktrees/checking-fix")
                .exists()
        );
        assert!(self.trashed().last().unwrap().join(".git").is_file());
        self.git(&["show-ref", "--verify", "refs/heads/fix"]);
    }
    fn assert_kept(&self) {
        assert!(self.listed("fix") && self.trashed().is_empty());
        assert!(self.fix().join(".git").is_file());
    }
}

const TAG: &str = "Signature: 8a477f597d28d172789f06886806bc55\n";

#[test]
fn a_saved_worktree_goes_and_its_branch_and_everything_else_stays() {
    let f = Folder::new();
    f.git(&[
        "worktree",
        "add",
        "-q",
        "-b",
        "other",
        "--",
        &f.arg("other"),
    ]);
    f.write("other", "mine.txt", "unsaved elsewhere\n");
    f.write("main", "draft.txt", "unsaved in the main folder\n");
    f.write("fix", "work.txt", "saved\n");
    f.fix_git(&["add", "."]);
    let head = f.commit("fix", "work");
    let size = f.saved().bytes;
    f.write("fix", "target/CACHEDIR.TAG", TAG);
    let plan = f.saved();
    assert_eq!(plan.bytes, size + TAG.len() as u64);
    let kept = |f: &Folder| (files(&f.at("other")), files(&f.main().join("a folder")));
    let before = kept(&f);

    assert_eq!(f.remove(&plan, false), Ok(()));
    f.assert_removed();
    assert!(kept(&f) == before);
    assert_eq!(f.git(&["rev-parse", "refs/heads/fix"]), head);
    assert_eq!(f.git(&["show", "fix:work.txt"]), "saved");
    assert!(f.main().join("draft.txt").exists() && f.listed("other"));
    assert!(!f.main().join(".git/worktrees/fix").exists());
}

#[test]
fn changed_staged_and_new_files_need_the_second_answer() {
    let f = Folder::new();
    f.write("fix", "reef.txt", "edited\n");
    assert_eq!(f.unsaved(), [(Kind::Changed, 1, names(&["reef.txt"]))]);
    f.fix_git(&["add", "."]);
    assert_eq!(f.unsaved(), [(Kind::Staged, 1, names(&["reef.txt"]))]);
    f.write("fix", "reef.txt", "edited again\n");
    f.write("fix", "notes/one.txt", "1\n");
    f.write("fix", "notes/two.txt", "2\n");
    fs::remove_file(f.fix().join("a folder/tide.txt")).unwrap();
    assert_eq!(
        f.unsaved(),
        [
            (Kind::Changed, 1, names(&["reef.txt"])),
            (Kind::Deleted, 1, names(&["a folder/tide.txt"])),
            (Kind::New, 2, names(&["notes/one.txt", "notes/two.txt"])),
            (Kind::Staged, 1, names(&["reef.txt"])),
        ]
    );
    // Git can be told not to say that there are new files.
    f.git(&["config", "status.showUntrackedFiles", "no"]);
    assert_eq!(f.unsaved().len(), 4);
    assert_eq!(f.remove(&f.plan(), true), Ok(()));
    f.assert_removed();
}

#[cfg(target_os = "linux")]
#[test]
fn names_that_are_no_text_are_told_apart() {
    use std::os::unix::ffi::OsStrExt;
    let f = Folder::new();
    for byte in [0xf0, 0xf1] {
        let name = [b"tide", &[byte][..]].concat();
        fs::write(f.fix().join(std::ffi::OsStr::from_bytes(&name)), "new\n").unwrap();
    }
    assert_eq!(f.unsaved()[0].2, names(&[r"tide\xf0", r"tide\xf1"]));
}

#[test]
fn an_ignored_file_is_saved_only_as_the_same_file_in_the_main_folder() {
    let f = Folder::new();
    for tree in ["main", "fix"] {
        f.write(tree, "same.local", "the same\n");
        f.write(tree, "differs.local", &format!("in {tree}\n"));
    }
    f.write("fix", "kept/deep/only here.txt", "mine\n");
    f.write("fix", "only.local", "mine\n");
    assert_eq!(
        f.unsaved(),
        [(
            Kind::Ignored,
            3,
            names(&["differs.local", "only.local", "kept/deep/only here.txt"])
        )]
    );
    fs::remove_dir_all(f.fix().join("kept")).unwrap();
    fs::remove_file(f.fix().join("only.local")).unwrap();
    f.write("main", "differs.local", "in fix\n");
    let plan = f.saved();
    let note = "2 ignored files that are the same in the main folder: differs.local, same.local.";
    assert!(plan.notes.join("\n").contains(note), "{:?}", plan.notes);
    // They are compared again at the very end.
    f.write("main", "same.local", "new\n");
    assert_eq!(f.remove(&plan, false), Err(REVIEW.into()));
    f.assert_kept();
    assert_eq!(f.unsaved(), [(Kind::Ignored, 1, names(&["same.local"]))]);
    f.write("main", "same.local", "the same\n");
    assert_eq!(f.remove(&f.saved(), false), Ok(()));
    f.assert_removed();
    assert!(f.main().join("same.local").exists());
}

#[cfg(unix)]
#[test]
fn a_link_from_the_main_folder_into_the_worktree_is_no_copy() {
    let f = Folder::new();
    f.write("fix", "kept/results.txt", "a week of work\n");
    f.write("fix", "one.local", "mine\n");
    symlink(f.fix().join("kept"), f.main().join("kept")).unwrap();
    symlink(f.fix().join("one.local"), f.main().join("one.local")).unwrap();
    let found = f.unsaved();
    assert_eq!(
        found[0],
        (Kind::Ignored, 2, names(&["one.local", "kept/results.txt"]))
    );
}

#[test]
fn what_a_build_makes_again_is_named_with_its_size() {
    let f = Folder::new();
    f.write("fix", "target/CACHEDIR.TAG", TAG);
    f.write("fix", "target/debug/app", &"x".repeat(5000));
    f.write("fix", "node_modules/reef/index.js", "1\n");
    f.write("fix", "package-lock.json", "{}\n");
    f.fix_git(&["add", "."]);
    f.commit("fix", "lock");
    let plan = f.saved();
    let notes = plan.notes.join("\n");
    assert!(notes.contains("target (2 files, 5 KB)"), "{notes}");
    assert!(notes.contains("node_modules (1 file, 2 bytes)"), "{notes}");
    // A folder is not worthless because of its name alone.
    f.write("fix", "target/CACHEDIR.TAG", "mine\n");
    assert_eq!(f.unsaved()[0].1, 2);
    f.write("fix", "target/CACHEDIR.TAG", TAG);
    assert_eq!(f.remove(&f.plan(), false), Ok(()));
    f.assert_removed();
}

// Without a lock file nothing says what an install would bring back.
#[test]
fn installed_packages_count_as_work_unless_a_lock_file_is_beside_them() {
    let f = Folder::new();
    f.git(&["config", "core.excludesFile", ""]);
    f.write("fix", ".gitignore", "node_modules/\n__pycache__/\n*lock*\n");
    f.fix_git(&["add", "."]);
    f.commit("fix", "ignore");
    f.write("fix", "web/node_modules/reef/index.js", "1\n");
    let packages = (Kind::Ignored, 1, names(&["web/node_modules/reef/index.js"]));
    assert_eq!(f.unsaved(), std::slice::from_ref(&packages));
    for lock in LOCKS {
        // One further up belongs to something else, and a folder is none.
        f.write("fix", lock, "{}\n");
        fs::create_dir(f.fix().join("web").join(lock)).unwrap();
        let ignored = |f: &Folder| {
            let found = f.unsaved().into_iter();
            found.flat_map(|(_, _, names)| names).collect::<Vec<_>>()
        };
        assert!(ignored(&f).contains(&packages.2[0]), "{lock}");
        fs::remove_dir(f.fix().join("web").join(lock)).unwrap();
        fs::remove_file(f.fix().join(lock)).unwrap();
        f.write("fix", &format!("web/{lock}"), "{}\n");
        assert_eq!(ignored(&f), [format!("web/{lock}")]);
        fs::remove_file(f.fix().join("web").join(lock)).unwrap();
    }
    fs::remove_dir_all(f.fix().join("web")).unwrap();
    f.write("fix", "__pycache__/tide.pyc", "1\n");
    assert_eq!(f.unsaved()[0].0, Kind::Ignored);
}

#[test]
fn a_new_worktree_goes_again_only_if_nothing_was_written() {
    let f = Folder::new();
    let made = f.made();
    f.write("main", "same.local", "the same\n");
    for name in ["new.txt", "same.local", "target/CACHEDIR.TAG", "reef.txt"] {
        let before = fs::read(f.fix().join(name)).ok();
        f.write(
            "fix",
            name,
            if name.starts_with('t') {
                TAG
            } else {
                "the same\n"
            },
        );
        assert_eq!(undo(&made, &f.trash()), None, "{name}");
        f.assert_kept();
        match before {
            Some(text) => fs::write(f.fix().join(name), text).unwrap(),
            None => fs::remove_file(f.fix().join(name)).unwrap(),
        }
    }
    let _ = fs::remove_dir(f.fix().join("target"));
    f.commit("fix", "made by the command");
    assert_eq!(undo(&made, &f.trash()), None);
    f.assert_kept();
    f.fix_git(&["reset", "-q", "--hard", &made.row.head]);
    // Windows does not say who uses the folder, so there it stays.
    assert_eq!(undo(&made, &f.trash()), cfg!(unix).then_some(Ok(())));
    if cfg!(unix) {
        f.assert_removed();
    }
}

#[cfg(unix)]
#[test]
fn a_record_that_cannot_go_does_not_hide_where_the_folder_is() {
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    type Remove = fn(&Folder, &Made) -> Result<(), String>;
    let ways: [Remove; 2] = [
        |f, _| f.remove(&f.saved(), false),
        |f, made| undo(made, &f.trash()).expect("the folder is gone"),
    ];
    for way in ways {
        let f = Folder::new();
        let (made, record) = (f.made(), f.record());
        let mode = |mode| fs::set_permissions(&record, fs::Permissions::from_mode(mode)).unwrap();
        mode(0o500);
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| way(&f, &made)));
        mode(0o700);
        let why = done.unwrap().unwrap_err();
        let told = "The folder is in the Trash. Git’s record of the worktree could not be removed.";
        assert!(why.starts_with(told), "{why}");
        assert!(!f.fix().exists() && f.trashed().len() == 1);
        assert!(f.row("fix").gone);
    }
}

/// Each of these is a clean worktree of the same commit in the same place.
#[test]
fn another_worktree_in_its_place_stays_after_a_cancel() {
    type Change = fn(&Folder);
    let changes: [(&str, Change); 5] = [
        ("made anew", |f| {
            f.git(&["worktree", "remove", "--", &f.arg("fix")]);
            f.git(&["worktree", "add", "-q", "--", &f.arg("fix"), "fix"]);
        }),
        ("made anew on another branch", |f| {
            f.git(&["worktree", "remove", "--", &f.arg("fix")]);
            let args = ["worktree", "add", "-q", "-b", "other", "--"];
            f.git(&[&args[..], &[&f.arg("fix")]].concat());
        }),
        ("another one moved there", |f| {
            f.git(&["worktree", "remove", "--", &f.arg("fix")]);
            f.git(&["worktree", "add", "-q", "--", &f.arg("other"), "fix"]);
            f.git(&["worktree", "move", &f.arg("other"), &f.arg("fix")]);
        }),
        ("switched to another branch", |f| {
            f.fix_git(&["switch", "-q", "-c", "other"]);
        }),
        ("detached", |f| {
            f.fix_git(&["switch", "-q", "--detach"]);
        }),
    ];
    for (case, change) in changes {
        let f = Folder::new();
        let made = f.made();
        assert_eq!(made.stands(), Ok(()), "{case}");
        change(&f);
        let before = f.files();
        assert!(made.stands().is_err(), "{case}");
        assert_eq!(undo(&made, &f.trash()), None, "{case}");
        assert!(f.files() == before, "{case}");
    }
}

#[test]
fn a_new_worktree_stays_if_the_system_cannot_say_who_uses_it() {
    let f = Folder::new();
    let limits = Limits {
        programs: |_| Err(()),
        ..LIMITS
    };
    let unsure = check(&f.main(), &f.row("fix"), &limits).unwrap();
    assert!(!untouched(&unsure));
    // A person can still decide, and is told.
    assert_eq!(unsure.verdict, Verdict::Saved);
    let note = "does not say whether another program is using the folder";
    assert!(unsure.notes.iter().any(|n| n.contains(note)), "{unsure:?}");
    let limits = Limits {
        programs: |_| Ok(Vec::new()),
        ..LIMITS
    };
    let sure = check(&f.main(), &f.row("fix"), &limits).unwrap();
    assert!(untouched(&sure));
    // A check that stops working in between is a change like any other.
    assert_ne!(unsure, sure);
}

#[test]
fn a_submodule_keeps_the_folder_and_its_own_work_is_named() {
    let f = Folder::new();
    let library = f.at("library");
    fs::create_dir(&library).unwrap();
    git(&library, &["init", "-q", "-b", "main"]);
    git(
        &library,
        &["commit", "-q", "--allow-empty", "-m", "library"],
    );
    f.fix_git(&["submodule", "add", "-q", "../library", "libs/reef"]);
    f.fix_git(&["commit", "-q", "-m", "submodule"]);
    assert_eq!(f.blocked(), [(Kind::Submodule, 1, names(&["libs/reef"]))]);
    let inside = f.fix().join("libs/reef");
    let own = names(&["libs/reef (has work of its own)"]);
    write(&inside, "new.txt", "mine\n");
    assert_eq!(f.blocked(), [(Kind::Submodule, 1, own.clone())]);
    git(&inside, &["add", "."]);
    git(&inside, &["commit", "-q", "-m", "mine"]);
    let found = f.blocked();
    assert!(found.contains(&(Kind::Submodule, 1, own)), "{found:?}");
    // The submodule's history stays in the worktree's own records.
    f.fix_git(&["add", "."]);
    f.fix_git(&["commit", "-q", "-m", "newer submodule"]);
    f.fix_git(&["submodule", "deinit", "-q", "-f", "libs/reef"]);
    assert_eq!(f.blocked()[0].0, Kind::Submodule);
}

#[test]
fn an_empty_submodule_folder_is_no_obstacle_but_files_in_it_are() {
    let f = Folder::new();
    let head = f.git(&["rev-parse", "HEAD"]);
    let entry = format!("160000,{head},nested");
    f.fix_git(&["update-index", "--add", "--cacheinfo", &entry]);
    f.fix_git(&["commit", "-q", "-m", "submodule"]);
    fs::create_dir(f.fix().join("nested")).unwrap();
    f.saved();
    // Git says nothing about files in such a folder.
    f.write("fix", "nested/mine.txt", "mine\n");
    assert_eq!(f.fix_git(&["status", "--porcelain"]), "");
    assert_eq!(
        f.unsaved(),
        [(Kind::Ignored, 1, names(&["nested/mine.txt"]))]
    );
}

#[test]
fn files_that_git_was_told_to_pass_over_are_compared() {
    for flag in ["--skip-worktree", "--assume-unchanged"] {
        let f = Folder::new();
        f.fix_git(&["update-index", flag, "reef.txt", "a folder/tide.txt"]);
        f.saved();
        f.write("fix", "reef.txt", "mine\n");
        assert_eq!(f.fix_git(&["status", "--porcelain"]), "", "not a test");
        assert_eq!(f.unsaved(), [(Kind::Hidden, 1, names(&["reef.txt"]))]);
        f.write("fix", "a folder/tide.txt", "mine\n");
        let (_, _, mut both) = f.unsaved().remove(0);
        both.sort();
        assert_eq!(both, ["a folder/tide.txt", "reef.txt"]);
        #[cfg(unix)]
        {
            f.write("fix", "a folder/tide.txt", "two\n");
            let reef = f.fix().join("reef.txt");
            f.write("fix", "reef.txt", "one\n");
            f.saved();
            fs::set_permissions(&reef, fs::Permissions::from_mode(0o755)).unwrap();
            assert_eq!(f.fix_git(&["status", "--porcelain"]), "", "not a test");
            assert_eq!(f.unsaved(), [(Kind::Hidden, 1, names(&["reef.txt"]))]);
            // A link to a file with the same text is not that file.
            fs::rename(&reef, f.at("reef.txt")).unwrap();
            symlink(f.at("reef.txt"), &reef).unwrap();
            fs::set_permissions(f.at("reef.txt"), fs::Permissions::from_mode(0o644)).unwrap();
            assert_eq!(f.unsaved(), [(Kind::Hidden, 1, names(&["reef.txt"]))]);
        }
    }
    // A sparse checkout leaves such files out, so only the choice of paths,
    // which is a setting of this worktree, can be lost.
    let f = Folder::new();
    f.fix_git(&[
        "sparse-checkout",
        "set",
        "--no-cone",
        "/reef.txt",
        "/.gitignore",
    ]);
    assert!(!f.fix().join("a folder/tide.txt").exists(), "not a test");
    let found = f.unsaved();
    assert_eq!((found.len(), found[0].0), (1, Kind::Settings), "{found:?}");
    let paths = "the paths of its sparse checkout".to_owned();
    assert!(found[0].2.contains(&paths), "{found:?}");
}

#[test]
fn an_unfinished_git_operation_keeps_the_folder() {
    let conflict = || {
        let f = Folder::new();
        f.write("main", "reef.txt", "theirs\n");
        f.git(&["commit", "-q", "-a", "-m", "theirs"]);
        f.write("fix", "reef.txt", "ours\n");
        f.fix_git(&["commit", "-q", "-a", "-m", "ours"]);
        f
    };
    for (args, name) in [
        (&["merge", "main"][..], "merge"),
        (&["rebase", "main"], "rebase"),
        (&["cherry-pick", "main"], "cherry-pick"),
        (&["revert", "main"], "revert"),
    ] {
        let f = conflict();
        if name == "revert" {
            f.fix_git(&["reset", "-q", "--hard", "main"]);
            f.write("fix", "reef.txt", "later\n");
            f.fix_git(&["commit", "-q", "-a", "-m", "later"]);
        }
        let out = command(&f.fix(), args).output().unwrap();
        assert!(!out.status.success(), "{name} must stop at the conflict");
        let found = f.unsaved();
        assert!(
            found.contains(&(Kind::Operation, 1, names(&[name]))),
            "{name}: {found:?}"
        );
    }
    let f = conflict();
    f.commit("fix", "later");
    f.fix_git(&["bisect", "start", "HEAD", "HEAD~2"]);
    let found = f.unsaved();
    assert!(
        found.contains(&(Kind::Operation, 1, names(&["bisect"]))),
        "{found:?}"
    );
}

#[test]
fn commits_only_on_the_branch_are_saved_and_said() {
    let f = Folder::new();
    f.saved();
    f.commit("fix", "one");
    f.commit("fix", "two");
    let plan = f.saved();
    let notes = plan.notes.join("\n");
    assert!(
        notes.contains("2 commits are only on the branch fix"),
        "{notes}"
    );
    assert_eq!(f.remove(&plan, false), Ok(()));
    f.assert_removed();
    assert_eq!(f.git(&["rev-list", "--count", "main..fix"]), "2");
}

#[test]
fn a_separate_repository_inside_is_found_wherever_it_is() {
    for place in ["tools", "kept/tools", "node_modules/reef/tools"] {
        let f = Folder::new();
        let inside = f.fix().join(place);
        fs::create_dir_all(&inside).unwrap();
        git(&inside, &["init", "-q", "-b", "main"]);
        write(&inside, "tool.txt", "mine\n");
        assert_eq!(f.unsaved(), [(Kind::Repository, 1, names(&[place]))]);
        git(&inside, &["add", "."]);
        git(&inside, &["commit", "-q", "-m", "mine"]);
        assert_eq!(f.unsaved(), [(Kind::Repository, 1, names(&[place]))]);
    }
    let f = Folder::new();
    let bare = f.fix().join("kept/store.git");
    fs::create_dir_all(&bare).unwrap();
    git(&bare, &["init", "-q", "--bare"]);
    assert_eq!(f.unsaved()[0].0, Kind::Repository);
}

#[test]
fn another_worktree_inside_blocks() {
    let f = Folder::new();
    let inside = f.arg("fix/kept/inner");
    f.git(&["worktree", "add", "-q", "-b", "inner", "--", &inside]);
    let inner = (Kind::Worktree, 1, names(&["kept/inner"]));
    let found = f.blocked();
    assert!(found.contains(&inner), "{found:?}");
    // The same folder can be written in another case there.
    #[cfg(windows)]
    {
        let record = f.main().join(".git/worktrees/inner/gitdir");
        let place = fs::read_to_string(&record).unwrap();
        fs::write(&record, place.replace("/fix/", "/FIX/")).unwrap();
        let found = f.blocked();
        assert!(found.contains(&inner), "{found:?}");
    }
}

#[test]
fn a_locked_worktree_blocks() {
    let f = Folder::new();
    f.git(&[
        "worktree",
        "lock",
        "--reason",
        "on a stick",
        "--",
        &f.arg("fix"),
    ]);
    assert_eq!(f.blocked()[0].0, Kind::Lock);
    f.git(&["worktree", "unlock", "--", &f.arg("fix")]);
    let plan = f.saved();
    f.git(&["worktree", "lock", "--", &f.arg("fix")]);
    assert!(f.remove(&plan, true).is_err(), "locked after the review");
    f.assert_kept();
    f.git(&["worktree", "unlock", "--", &f.arg("fix")]);
    fs::write(f.main().join(".git/worktrees/fix/index.lock"), "").unwrap();
    assert_eq!(f.blocked()[0].0, Kind::Busy);
}

#[test]
fn a_folder_that_moved_or_is_another_one_is_left_alone() {
    let f = Folder::new();
    let (row, plan) = (f.row("fix"), f.saved());
    let away = f.at("away");
    fs::rename(f.fix(), &away).unwrap();
    let refuses = |f: &Folder, case: &str| {
        let before = f.files();
        assert!(prepare(&f.main(), &row).is_err(), "{case}");
        assert!(f.remove(&plan, true).is_err(), "{case}");
        assert!(f.files() == before, "{case}");
    };
    refuses(&f, "moved");
    #[cfg(unix)]
    {
        symlink(&away, f.fix()).unwrap();
        refuses(&f, "linked");
        fs::remove_file(f.fix()).unwrap();
    }
    fs::create_dir(f.fix()).unwrap();
    f.write("fix", "mine.txt", "not a worktree\n");
    refuses(&f, "another folder");
    // A copy has the same records and files, but is not the folder reviewed.
    fs::remove_dir_all(f.fix()).unwrap();
    fs::create_dir(f.fix()).unwrap();
    for name in [".git", ".gitignore", "reef.txt"] {
        fs::copy(away.join(name), f.fix().join(name)).unwrap();
    }
    fs::create_dir(f.fix().join("a folder")).unwrap();
    let tide = "a folder/tide.txt";
    fs::copy(away.join(tide), f.fix().join(tide)).unwrap();
    let before = f.files();
    assert_eq!(f.remove(&plan, true), Err(REVIEW.into()));
    assert!(f.files() == before, "a copy");
    fs::remove_dir_all(f.fix()).unwrap();
    fs::rename(&away, f.fix()).unwrap();
    f.commit("fix", "later");
    assert!(f.remove(&plan, true).is_err(), "the branch moved on");
    f.assert_kept();
}

#[test]
fn a_limit_that_runs_out_keeps_the_folder() {
    let f = Folder::new();
    let look = |time, files| {
        let limits = Limits {
            time,
            files,
            ..LIMITS
        };
        check(&f.main(), &f.row("fix"), &limits).unwrap().verdict
    };
    assert_eq!(look(LIMITS.time, 3), Verdict::Saved);
    assert_eq!(look(LIMITS.time, 2), Verdict::Unknown(MANY));
    assert!(matches!(look(Duration::ZERO, 100), Verdict::Unknown(_)));
}

#[cfg(unix)]
#[test]
fn a_link_to_axio_data_is_checked_again_after_review_and_on_undo() {
    // The child alone gets a different data folder. The link starts outside
    // the worktree and later points into it without changing a file there.
    const CHILD: &str = "AXIO_TEST_DATA_LINK";
    if std::env::var_os(CHILD).is_none() {
        let temp = crate::project::fixture();
        let run = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "changes::worktrees::remove::tests::folder::a_link_to_axio_data_is_checked_again_after_review_and_on_undo"])
            .env("AXIO_DIR", temp.join("data"))
            .env(CHILD, "1")
            .output()
            .unwrap();
        let out = String::from_utf8_lossy(&run.stdout);
        assert!(run.status.success() && out.contains("1 passed;"), "{run:?}");
        return;
    }
    let f = Folder::new();
    let data = crate::places::data_dir().unwrap();
    symlink(f.main(), &data).unwrap();
    let made = f.made();
    let plan = f.saved();
    fs::remove_file(&data).unwrap();
    symlink(f.fix().join("a folder"), &data).unwrap();
    let before = f.files();
    assert_eq!(prepare(&f.main(), &plan.row).unwrap_err(), HOLDS);
    assert_eq!(f.remove(&plan, false), Err(HOLDS.into()));
    assert_eq!(undo(&made, &f.trash()), None);
    assert!(f.files() == before);
    f.assert_kept();
}

#[test]
fn never_the_main_folder_or_one_that_holds_the_repository() {
    let f = Folder::new();
    for root in [f.main(), f.fix()] {
        let before = f.files();
        assert_eq!(prepare(&root, &f.row("main")).unwrap_err(), MAIN);
        assert!(f.files() == before);
    }
    // The repository itself can be kept inside one of its worktrees.
    let f = Folder(Fixture::bare_folder());
    let home = f.at("home");
    fs::create_dir(&home).unwrap();
    git(&home, &["init", "-q", "--bare", "-b", "main", "store"]);
    let store = home.join("store");
    let main = f.arg("main");
    git(&store, &["fetch", "-q", &main, "main:main"]);
    // Git refuses to fill the folder around the repository, so point it there.
    let tree = f.arg("home/tree");
    git(
        &store,
        &["worktree", "add", "-q", "-b", "tree", "--", &tree],
    );
    fs::copy(home.join("tree/.git"), home.join(".git")).unwrap();
    let link = store.join("worktrees/tree/gitdir");
    fs::write(link, format!("{}/.git\n", f.arg("home"))).unwrap();
    fs::remove_dir_all(home.join("tree")).unwrap();
    git(&home, &["checkout", "-q", "-f", "tree"]);
    let rows = list(&home).unwrap().rows;
    let row = rows.iter().find(|r| r.branch == "tree").unwrap();
    let before = f.files();
    assert_eq!(prepare(&home, row).unwrap_err(), HOLDS);
    assert!(f.files() == before);
}

#[cfg(unix)]
struct Program(std::process::Child);
#[cfg(unix)]
impl Program {
    fn in_folder(folder: &Path) -> Program {
        let mut cmd = std::process::Command::new("/bin/sleep");
        Program(cmd.arg("60").current_dir(folder).spawn().unwrap())
    }
}
#[cfg(unix)]
impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(unix)]
#[test]
fn a_program_that_runs_in_the_folder_blocks() {
    let f = Folder::new();
    let plan = f.saved();
    for folder in [f.fix(), f.fix().join("a folder")] {
        let program = Program::in_folder(&folder);
        let found = f.blocked();
        assert_eq!((found[0].0, found[0].1), (Kind::Program, 1), "{found:?}");
        assert!(found[0].2[0].starts_with("sleep"), "{found:?}");
        assert!(f.remove(&plan, true).is_err(), "started after the review");
        f.assert_kept();
        drop(program);
    }
    // One beside it, in a folder whose name starts the same, does not.
    let beside = f.at("fix-more");
    fs::create_dir(&beside).unwrap();
    let _program = Program::in_folder(&beside);
    f.saved();
}

/// The check of a large folder takes a while, so one can start after it.
#[cfg(unix)]
#[test]
fn a_program_that_starts_during_the_check_keeps_the_folder() {
    let f = Folder::new();
    let mut program = None;
    let done = f.during(&f.saved(), false, Step::Checked, || {
        program = Some(Program::in_folder(&f.fix()));
    });
    let why = done.unwrap_err();
    assert!(
        why.contains("sleep") && why.contains("nothing was removed"),
        "{why}"
    );
    f.assert_kept();
}

#[test]
fn another_folder_that_took_its_place_is_put_back() {
    let f = Folder::new();
    let plan = f.saved();
    let before = files(&f.fix());
    let done = f.during(&plan, false, Step::Checked, || {
        fs::rename(f.fix(), f.at("elsewhere")).unwrap();
        f.write("fix", "mine.txt", "mine\n");
    });
    let why = done.unwrap_err();
    assert!(why.contains("Another folder"), "{why}");
    assert_eq!(
        fs::read_to_string(f.fix().join("mine.txt")).unwrap(),
        "mine\n"
    );
    assert!(f.trashed().is_empty() && f.record().join("HEAD").exists());
    fs::remove_dir_all(f.fix()).unwrap();
    fs::rename(f.at("elsewhere"), f.fix()).unwrap();
    assert!(files(&f.fix()) == before);
    f.assert_kept();
}

/// Windows moves no folder while a file in it is open.
#[cfg(unix)]
#[test]
fn whatever_is_written_at_the_last_moment_is_in_the_trash() {
    for name in ["late.txt", "late.local", "target/late.txt", "reef.txt"] {
        let f = Folder::new();
        f.write("fix", "target/CACHEDIR.TAG", TAG);
        let mut open = fs::File::create(f.fix().join("target/open.txt")).unwrap();
        let plan = f.saved();
        let done = f.during(&plan, false, Step::Checked, || {
            f.write("fix", name, "at the last second\n");
        });
        assert_eq!(done, Ok(()), "{name}");
        f.assert_removed();
        std::io::Write::write_all(&mut open, b"even later\n").unwrap();
        let there = f.trashed().remove(0);
        let text = |name: &str| fs::read_to_string(there.join(name)).unwrap();
        assert_eq!(text(name), "at the last second\n");
        assert_eq!(text("target/open.txt"), "even later\n");
    }
}

#[test]
fn a_change_after_the_answer_needs_a_new_one() {
    let f = Folder::new();
    f.write("fix", "draft.txt", "this may go\n");
    let plan = f.plan();
    f.write("fix", "draft.txt", "but not this\n");
    assert_eq!(f.remove(&plan, true), Err(REVIEW.into()));
    // Writing the first text again makes it another file than the one the
    // user agreed to.
    f.write("fix", "draft.txt", "this may go\n");
    assert_eq!(f.remove(&plan, true), Err(REVIEW.into()));
    f.assert_kept();
    assert_eq!(f.remove(&f.plan(), true), Ok(()));
    f.assert_removed();
}

/// Git finds its record from the Trash as well.
#[test]
fn work_that_reaches_only_the_record_at_the_last_moment_keeps_it() {
    type Change = fn(&Path);
    let changes: [(Kind, Change); 3] = [
        (Kind::Commits, |folder| {
            git(folder, &["switch", "-q", "--detach"]);
            git(folder, &["commit", "-q", "--allow-empty", "-m", "late"]);
        }),
        (Kind::Staged, |folder| {
            write(folder, "late.txt", "late\n");
            git(folder, &["add", "late.txt"]);
        }),
        (Kind::Settings, |folder| {
            git(folder, &["config", "extensions.worktreeConfig", "true"]);
            git(folder, &["config", "--worktree", "user.email", "late"]);
        }),
    ];
    for (kind, change) in changes {
        for step in [Step::Checked, Step::Moved, Step::Looked] {
            let f = Folder::new();
            let done = f.during(&f.saved(), false, step, || match step {
                Step::Checked => change(&f.fix()),
                _ => change(&f.trashed()[0]),
            });
            assert_eq!(done, Err(in_trash(RECORD_STAYS)), "{kind:?} {step:?}");
            assert_eq!(f.trashed().len(), 1);
            let row = f.row("fix");
            assert!(row.gone);
            let found = prepare(&f.main(), &row).unwrap().verdict;
            let Verdict::Unsaved(found) = found else {
                panic!("{found:?}")
            };
            assert_eq!(found.len(), 1, "{found:?}");
            assert_eq!(found[0].kind, kind);
        }
    }
}

fn in_trash(why: &str) -> String {
    format!("The folder is in the Trash. {why}")
}

/// Fails unless Git still has everything it had, and Axio still lists it.
fn assert_record_kept(f: &Folder, done: Result<(), String>, before: &Files) {
    assert_eq!(done, Err(in_trash(RECORD_STAYS)));
    assert!(f.row("fix").gone && f.trashed().len() == 1);
    assert!(files(&f.record()) == *before, "the record changed");
}

#[test]
fn a_commit_that_loses_its_last_branch_meanwhile_is_kept() {
    let f = Folder::new();
    f.fix_git(&["switch", "-q", "--detach"]);
    let id = f.commit("fix", "found the reef");
    f.git(&["branch", "other", &id]);
    let (plan, before) = (f.saved(), files(&f.record()));
    let done = f.during(&plan, false, Step::Moved, || {
        f.git(&["branch", "-q", "-D", "other"]);
    });
    assert_record_kept(&f, done, &before);
    // It now needs the second answer.
    let left = prepare(&f.main(), &f.row("fix")).unwrap();
    assert!(matches!(left.verdict, Verdict::Unsaved(found) if found[0].kind == Kind::Commits));
}

#[test]
fn a_second_look_that_cannot_tell_keeps_the_record() {
    let f = Folder::new();
    // The history of the worktree itself names only the last of the two.
    f.git(&["switch", "-q", "-c", "other"]);
    let first = f.commit("main", "one");
    let last = f.commit("main", "two");
    f.fix_git(&["switch", "-q", "--detach", &last]);
    f.git(&["switch", "-q", "main"]);
    f.git(&["branch", "-q", "-D", "other"]);
    let object = f.main().join(".git/objects").join(&first[..2]);
    let away = f.0.0.join("away");
    let (plan, before) = (f.plan(), files(&f.record()));
    assert!(matches!(&plan.verdict, Verdict::Unsaved(found) if found[0].count == 2));
    let done = f.during(&plan, true, Step::Moved, || {
        fs::rename(&object, &away).unwrap();
    });
    fs::rename(&away, &object).unwrap();
    assert_record_kept(&f, done, &before);
}

#[test]
fn the_history_of_a_submodule_that_appears_is_kept() {
    let f = Folder::new();
    let plan = f.saved();
    let mut before = Vec::new();
    let done = f.during(&plan, false, Step::Moved, || {
        write(&f.record(), "modules/reef/HEAD", "ref: refs/heads/main\n");
        before = files(&f.record());
    });
    assert_record_kept(&f, done, &before);
}

/// The instructions of a rebase, a message that was written for a merge, or a
/// comment in the settings are the user's as well.
#[test]
fn whatever_the_record_holds_is_what_the_user_agreed_to() {
    for (name, first, second) in [
        ("rebase-merge/git-rebase-todo", "pick 1\n", "drop 1\n"),
        ("rebase-merge/message", "one\n", "two\n"),
        ("MERGE_MSG", "one\n", "two\n"),
        (
            "config.worktree",
            "[user]\nnick = tide\n",
            "[user]\nnick = tide # mine\n",
        ),
    ] {
        let fixture = || {
            let f = Folder::new();
            f.git(&["config", "extensions.worktreeConfig", "true"]);
            write(&f.record(), "MERGE_HEAD", &f.git(&["rev-parse", "HEAD"]));
            write(&f.record(), name, first);
            f
        };
        let f = fixture();
        let plan = f.plan();
        write(&f.record(), name, second);
        assert_eq!(f.remove(&plan, true), Err(REVIEW.into()), "{name}");
        f.assert_kept();
        let f = fixture();
        let plan = f.plan();
        let mut before = Vec::new();
        let done = f.during(&plan, true, Step::Moved, || {
            write(&f.record(), name, second);
            before = files(&f.record());
        });
        assert_record_kept(&f, done, &before);
    }
}

// The same file can be staged again with something else in it.
#[test]
fn what_is_staged_at_the_last_moment_is_not_what_the_user_agreed_to() {
    let f = Folder::new();
    f.write("fix", "reef.txt", "first\n");
    f.fix_git(&["add", "."]);
    let done = f.during(&f.plan(), true, Step::Checked, || {
        f.write("fix", "reef.txt", "second\n");
        f.fix_git(&["add", "."]);
    });
    assert_eq!(done, Err(in_trash(RECORD_STAYS)));
    assert!(f.row("fix").gone);
}

#[test]
fn a_folder_that_cannot_go_to_the_trash_stays() {
    let f = Folder::new();
    f.write("fix", "mine.txt", "mine\n");
    let before = f.files();
    let none = Trash::Folder(f.0.0.join("no such trash"));
    let why = remove::remove(&f.plan(), true, &none).unwrap_err();
    assert!(why.contains("so nothing was removed"), "{why}");
    assert!(f.files() == before);
    f.assert_kept();
}

#[test]
fn a_new_folder_in_the_old_place_is_never_touched() {
    let f = Folder::new();
    let done = f.during(&f.saved(), false, Step::Moved, || {
        f.write("fix", "saved by an editor.txt", "mine\n");
    });
    assert_eq!(done, Err(in_trash(CAME_BACK)));
    assert_eq!(files(&f.fix()).len(), 1);
    assert_eq!(f.trashed().len(), 1);
    // Once it is out of the way, the record can go.
    assert!(!f.listed("fix") && f.record().exists());
    fs::rename(f.fix(), f.at("elsewhere")).unwrap();
    let plan = prepare(&f.main(), &f.row("fix")).unwrap();
    assert_eq!(f.remove(&plan, false), Ok(()));
    f.assert_removed();
}

/// Axio is killed at each step. The folder is then whole in one of the two
/// places, and its record as well.
#[cfg(unix)]
#[test]
fn a_kill_in_the_middle_loses_nothing() {
    for step in [Step::Checked, Step::Moved, Step::Looked, Step::Aside] {
        let f = Folder::new();
        f.fix_git(&["switch", "-q", "--detach"]);
        f.commit("fix", "found the reef");
        f.write("fix", "reef.txt", "staged\n");
        f.fix_git(&["add", "."]);
        f.write("fix", "mine.txt", "mine\n");
        let (agreed, before) = (f.plan(), files(&f.record()));
        let folder = files(&f.fix());
        killed(&f, step);
        assert_eq!(f.fix().exists(), step == Step::Checked, "{step:?}");
        assert_eq!(f.row("fix").gone, step != Step::Checked, "{step:?}");
        assert!(files(&f.record()) == before, "{step:?}");
        if step == Step::Checked {
            assert!(f.trashed().is_empty());
            assert_eq!(f.plan(), agreed);
            continue;
        }
        // What only the record holds needs the second answer again.
        let left = f.plan();
        assert!(f.remove(&left, false).is_err());
        let Verdict::Unsaved(found) = &left.verdict else {
            panic!("{:?}", left.verdict)
        };
        let kinds: Vec<_> = found.iter().map(|r| r.kind).collect();
        assert_eq!(kinds, [Kind::Staged, Kind::Commits]);
        // Taken out of the Trash, it is the worktree it was.
        fs::rename(&f.trashed()[0], f.fix()).unwrap();
        assert!(files(&f.fix()) == folder, "{step:?}");
        assert_eq!(f.plan().verdict, agreed.verdict);
        assert_eq!(f.remove(&f.plan(), true), Ok(()));
        f.assert_removed();
    }
}

/// Nothing reaches the record while Axio compares it for the last time. If the
/// answer no longer holds, it is back as it was.
#[test]
fn a_record_goes_back_whole_if_the_folder_does() {
    let f = Folder::new();
    f.fix_git(&["switch", "-q", "--detach"]);
    let (plan, before) = (f.saved(), files(&f.record()));
    let done = f.during(&plan, false, Step::Aside, || {
        let there = f.trashed().remove(0);
        let run = command(&there, &["commit", "-q", "--allow-empty", "-m", "late"]).output();
        assert!(!run.unwrap().status.success(), "the record was in reach");
        fs::rename(there, f.fix()).unwrap();
    });
    assert_eq!(done, Err(in_trash(CAME_BACK)));
    assert!(files(&f.record()) == before);
    f.assert_kept();
    assert!(!f.main().join(".git/axio-worktrees").exists());
    f.saved();
}

#[test]
fn a_record_stays_if_something_is_at_its_place() {
    let f = Folder::new();
    f.throw_away();
    let row = f.row("fix");
    let plan = prepare(&f.main(), &row).unwrap();
    // Out of the Trash again, it is a worktree like any other.
    fs::rename(&f.trashed()[0], f.fix()).unwrap();
    let before = f.files();
    assert!(prepare(&f.main(), &row).is_err() && f.remove(&plan, true).is_err());
    assert!(f.files() == before);
    f.saved();
    f.assert_kept();
    f.throw_away();
    let done = f.during(&plan, false, Step::Checked, || {
        f.write("fix", "mine.txt", "mine\n");
    });
    assert_eq!(done, Err(CAME_BACK.into()));
    assert!(f.record().join("HEAD").exists() && f.fix().join("mine.txt").exists());
}

#[test]
fn a_worktree_of_a_bare_repository_goes_too() {
    let f = Folder::new();
    let store = f.arg("store.git");
    f.git(&["clone", "-q", "--bare", ".", &store]);
    let store = f.at("store.git");
    let add = ["worktree", "add", "-q", "--", "../linked", "fix"];
    git(&store, &add);
    git(&store, &["worktree", "add", "-q", "--detach", "../other"]);
    let rows = list(&f.at("linked")).unwrap().rows;
    let row = rows.iter().find(|row| row.branch == "fix").unwrap();
    let plan = prepare(&f.at("linked"), row).unwrap();
    assert_eq!(f.remove(&plan, false), Ok(()));
    assert!(!f.at("linked").exists() && f.trashed().len() == 1);
    let left = fs::read_dir(store.join("worktrees")).unwrap();
    assert_eq!(left.count(), 1);
    assert_eq!(list(&f.at("other")).unwrap().rows.len(), 1);
}

/// Git can also write the places relative to each other.
#[test]
fn a_worktree_with_a_relative_place_goes_too() {
    let f = Folder::new();
    f.git(&["worktree", "remove", "--", &f.arg("fix")]);
    let relative = ["-c", "worktree.useRelativePaths=true"];
    let add = ["worktree", "add", "-q", "--", &f.arg("fix"), "fix"];
    f.git(&[&relative[..], &add].concat());
    assert_eq!(f.remove(&f.saved(), false), Ok(()));
    f.assert_removed();
}

#[cfg(unix)]
#[test]
fn links_are_removed_and_never_followed() {
    let f = Folder::new();
    let outside = f.at("outside");
    write(&outside, "mine.txt", "mine\n");
    symlink(&outside, f.fix().join("way out")).unwrap();
    symlink(&outside, f.fix().join("way.local")).unwrap();
    f.write("fix", "yarn.lock", "1\n");
    f.fix_git(&["add", "yarn.lock"]);
    f.commit("fix", "lock");
    f.write("fix", "node_modules/a.js", "1\n");
    symlink(&outside, f.fix().join("node_modules/linked")).unwrap();
    let before = files(&outside);
    assert_eq!(
        f.unsaved(),
        [
            (Kind::New, 1, names(&["way out"])),
            (Kind::Ignored, 1, names(&["way.local"])),
        ]
    );
    assert_eq!(f.remove(&f.plan(), true), Ok(()));
    f.assert_removed();
    assert!(files(&outside) == before);
}

#[test]
fn any_name_a_folder_or_file_can_have_is_safe() {
    for name in ["-rf", "--force", "a b", "it's $HOME"] {
        let f = Folder::named(name);
        let row = f.row(name);
        let plan = prepare(&f.main(), &row).unwrap();
        assert_eq!(plan.verdict, Verdict::Saved);
        assert_eq!(f.remove(&plan, false), Ok(()), "{name}");
        assert!(!f.at(name).exists() && !f.listed(name));
    }
    let f = Folder::new();
    let mut odd = vec!["-rf", "a b.local", "--force"];
    if cfg!(unix) {
        odd.extend(["line\nbreak", "\"quoted\"", "line\nbreak.local"]);
    }
    for name in &odd {
        f.write("fix", name, "mine\n");
    }
    let count: usize = f.unsaved().iter().map(|(_, n, _)| n).sum();
    assert_eq!(count, odd.len());
    // The flags of files with such names are read as well.
    #[cfg(unix)]
    {
        f.fix_git(&["add", "--", "line\nbreak", "\"quoted\"", "-rf"]);
        f.fix_git(&["commit", "-q", "-m", "odd"]);
        for name in ["line\nbreak", "\"quoted\"", "-rf"] {
            f.fix_git(&["update-index", "--skip-worktree", "--", name]);
            f.write("fix", name, "changed\n");
        }
        let found = f.unsaved();
        assert!(
            found
                .iter()
                .any(|(kind, n, _)| (*kind, *n) == (Kind::Hidden, 3)),
            "{found:?}"
        );
    }
    assert_eq!(f.remove(&f.plan(), true), Ok(()));
    f.assert_removed();
}

// Such a folder is not in the list, so nothing can choose it.
#[cfg(unix)]
#[test]
fn a_worktree_with_a_line_break_in_its_path_is_not_offered() {
    let f = Folder::named("fix\nit");
    assert!(!f.listed("fix\nit"));
    let row = Worktree {
        path: f.at("fix\nit"),
        ..f.row("main")
    };
    let before = f.files();
    assert!(prepare(&f.main(), &row).is_err());
    assert!(f.files() == before);
}

#[test]
fn a_worktree_inside_the_main_folder_goes_alone() {
    let f = Folder::named("main/trees/fix");
    f.write("main", "trees/mine.txt", "mine\n");
    let row = f.row("main/trees/fix");
    let plan = prepare(&f.main(), &row).unwrap();
    assert_eq!(f.remove(&plan, false), Ok(()));
    assert_eq!(files(&f.main().join("trees")).len(), 1);
    assert!(f.main().join("reef.txt").exists());
}

#[test]
fn the_worktree_on_screen_can_be_checked_from_itself() {
    let f = Folder::new();
    let plan = prepare(&f.fix(), &f.row("fix")).unwrap();
    assert_eq!(f.remove(&plan, false), Ok(()));
    f.assert_removed();
}

#[cfg(unix)]
#[test]
fn no_program_of_the_repository_runs() {
    let f = Folder::new();
    let marker = f.0.0.join("ran");
    let script = format!("#!/bin/sh\necho \"$0\" >> '{}'\n", marker.display());
    let run = f.0.0.join("run.sh");
    let program = |path: &Path| {
        fs::write(path, &script).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    };
    program(&run);
    let hooks = f.main().join(".git/hooks");
    fs::create_dir_all(&hooks).unwrap();
    for name in [
        "post-checkout",
        "post-index-change",
        "reference-transaction",
        "pre-auto-gc",
        "fsmonitor-watchman",
    ] {
        program(&hooks.join(name));
    }
    let run = run.to_str().unwrap();
    for (key, value) in [
        ("core.fsmonitor", run),
        ("core.pager", run),
        ("log.showSignature", "true"),
        ("gpg.program", run),
        ("diff.external", run),
    ] {
        f.git(&["config", key, value]);
    }
    f.write("fix", "reef.txt", "edited\n");
    let _ = fs::remove_file(&marker);
    let plan = f.plan();
    assert!(!marker.exists(), "{:?}", fs::read_to_string(&marker));

    // A filter would run to compare a file, so Axio does not ask Git to.
    for key in ["filter.probe.clean", "filter.probe.process"] {
        f.git(&["config", key, run]);
        f.write("fix", ".gitattributes", "*.txt filter=probe\n");
        let _ = fs::remove_file(&marker);
        assert_eq!(f.unknown(), FILTERS, "{key}");
        assert!(f.remove(&plan, true).is_err());
        assert!(!marker.exists(), "{key} ran");
        f.git(&["config", "--unset", key]);
    }
    // The filter may belong to the user, whose settings Axio does not read.
    assert_eq!(f.unknown(), FILTERS);
    fs::remove_file(f.fix().join(".gitattributes")).unwrap();
    let _ = fs::remove_file(&marker);
    assert_eq!(f.remove(&f.plan(), true), Ok(()));
    assert!(!marker.exists(), "{:?}", fs::read_to_string(&marker));
    f.assert_removed();
}

#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_read_keeps_everything() {
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    let f = Folder::new();
    f.write("fix", "kept/private/a.txt", "mine\n");
    let folder = f.fix().join("kept/private");
    let mode = |mode| fs::set_permissions(&folder, fs::Permissions::from_mode(mode)).unwrap();
    mode(0o000);
    let verdict = f.plan().verdict;
    mode(0o700);
    assert_eq!(verdict, Verdict::Unknown(UNREAD));
}
