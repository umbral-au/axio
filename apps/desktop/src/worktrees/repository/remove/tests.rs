use super::super::{drive, list, same};
use super::*;
use axio_git::run::git_command;
#[cfg(unix)]
use std::os::unix::fs::{PermissionsExt, symlink};

pub mod folder;

pub struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Everything below a folder, with the content of files and where links lead.
pub type Files = Vec<(PathBuf, Vec<u8>)>;

impl Fixture {
    /// A repository with one commit and a worktree `fix` beside it.
    pub fn new() -> Fixture {
        Fixture::named("fix")
    }
    fn named(name: &str) -> Fixture {
        let f = Fixture::bare_folder();
        let path = f.arg(name);
        f.git(&["worktree", "add", "-q", "-b", "fix", "--", &path]);
        f
    }
    fn bare_folder() -> Fixture {
        static ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "axio-remove-worktree-{}-{}",
            std::process::id(),
            ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        let f = Fixture(path.canonicalize().unwrap());
        fs::create_dir_all(f.main()).unwrap();
        fs::create_dir(f.0.join("trash")).unwrap();
        f.git(&["init", "-q", "-b", "main"]);
        f.write("main", "reef.txt", "one\n");
        f.write("main", "a folder/tide.txt", "two\n");
        f.write(
            "main",
            ".gitignore",
            "target/\nnode_modules/\nkept/\n*.local\n",
        );
        f.git(&["add", "."]);
        f.git(&["commit", "-q", "-m", "fixture"]);
        f
    }
    pub fn main(&self) -> PathBuf {
        self.at("main")
    }
    pub fn fix(&self) -> PathBuf {
        self.at("fix")
    }
    pub fn at(&self, name: &str) -> PathBuf {
        self.0.join("two words").join(name)
    }
    /// The same for Git, which refuses the verbatim prefix that a canonical
    /// path has on Windows.
    pub fn arg(&self, name: &str) -> String {
        let path = self.at(name).to_str().unwrap().to_owned();
        drive(&path).unwrap_or(path)
    }
    pub fn write(&self, tree: &str, name: &str, text: &str) {
        write(&self.at(tree), name, text);
    }
    pub fn git(&self, args: &[&str]) -> String {
        git(&self.main(), args)
    }
    /// Runs Git in the worktree, wherever it is now. It knows its record.
    pub fn fix_git(&self, args: &[&str]) -> String {
        git(&self.folder("fix"), args)
    }
    fn folder(&self, name: &str) -> PathBuf {
        let gone = name == "fix" && !self.fix().exists();
        self.at(if gone { "away" } else { name })
    }
    pub fn commit(&self, tree: &str, title: &str) -> String {
        let folder = self.folder(tree);
        git(&folder, &["commit", "-q", "--allow-empty", "-m", title]);
        git(&folder, &["rev-parse", "HEAD"])
    }
    pub fn row(&self, name: &str) -> Worktree {
        let path = self.at(name);
        let rows = list(&self.main()).unwrap().rows;
        rows.into_iter()
            .find(|row| same(&row.path, &path))
            .unwrap_or_else(|| panic!("{name} is not listed"))
    }
    pub fn listed(&self, name: &str) -> bool {
        let path = self.at(name);
        let rows = list(&self.main()).unwrap().rows;
        rows.iter().any(|row| same(&row.path, &path))
    }
    pub fn plan(&self) -> Plan {
        prepare(&self.main(), &self.row("fix")).unwrap()
    }
    fn files(&self) -> Files {
        files(&self.0)
    }
    /// Takes the folder away, as if somebody had moved it, and looks at what is
    /// left. Looking changes nothing.
    fn gone(&self) -> Plan {
        if self.fix().exists() {
            fs::rename(self.fix(), self.at("away")).unwrap();
        }
        let before = self.files();
        let plan = self.plan();
        assert!(plan.row.gone);
        assert!(self.files() == before, "looking must only read");
        plan
    }
    fn saved(&self) -> Plan {
        let plan = self.gone();
        assert_eq!(plan.verdict, Verdict::Saved, "{:?}", plan.notes);
        plan
    }
    /// What only the record holds, by kind, count and names. Nothing goes
    /// without the second answer.
    fn unsaved(&self) -> Vec<(Kind, usize, Vec<String>)> {
        let (plan, before) = (self.gone(), self.files());
        let Verdict::Unsaved(reasons) = &plan.verdict else {
            panic!("{:?}", plan.verdict);
        };
        assert!(remove(&plan, false).is_err());
        assert!(self.files() == before, "removed without the second answer");
        if reasons.iter().any(|r| r.kind.blocks()) {
            assert!(remove(&plan, true).is_err());
            assert!(self.files() == before, "removed although Git needs it");
        }
        let found = reasons.iter();
        found.map(|r| (r.kind, r.count, r.names.clone())).collect()
    }
    /// Why Axio cannot tell. Neither answer removes anything.
    fn unknown(&self) -> &'static str {
        let (plan, before) = (self.gone(), self.files());
        let Verdict::Unknown(why) = plan.verdict else {
            panic!("{:?}", plan.verdict);
        };
        for lose in [false, true] {
            assert!(remove(&plan, lose).is_err());
        }
        assert!(self.files() == before);
        why
    }
    pub fn record(&self) -> PathBuf {
        self.main().join(".git/worktrees/fix")
    }
    /// Git knows only the branch, and the folder has every file it had.
    fn assert_removed(&self) {
        assert!(!self.listed("fix") && !self.record().exists());
        // At most a note of its branch and commit stays.
        let left = self.main().join(".git/axio-worktrees");
        let left = if left.exists() {
            files(&left)
        } else {
            Vec::new()
        };
        assert!(
            left.iter().all(|(path, _)| path.ends_with("was-fix")),
            "{left:?}"
        );
        assert!(self.at("away").join(".git").is_file());
        self.git(&["show-ref", "--verify", "refs/heads/fix"]);
        assert_eq!(self.git(&["fsck", "--no-dangling"]), "");
    }
}

fn write(folder: &Path, name: &str, text: &str) {
    let path = folder.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

pub fn command(folder: &Path, args: &[&str]) -> std::process::Command {
    let mut cmd = git_command();
    cmd.current_dir(folder)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_EDITOR", "true")
        .args(["-c", "maintenance.auto=false", "-c", "gc.auto=0"])
        .args(["-c", "protocol.file.allow=always"])
        .args(["-c", "user.name=Test", "-c", "commit.gpgsign=false"])
        .args(["-c", "user.email=test@example.invalid"])
        .args(args);
    cmd
}

pub fn git(folder: &Path, args: &[&str]) -> String {
    let out = command(folder, args).output().unwrap();
    assert!(out.status.success(), "{args:?}: {out:?}");
    String::from_utf8(out.stdout).unwrap().trim_end().to_owned()
}

pub fn files(root: &Path) -> Files {
    let (mut found, mut folders) = (Vec::new(), vec![root.to_owned()]);
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            let meta = path.symlink_metadata().unwrap();
            let data = if meta.is_dir() {
                folders.push(path.clone());
                Vec::new()
            } else if meta.is_symlink() {
                let to = fs::read_link(&path).unwrap();
                to.as_os_str().as_encoded_bytes().to_vec()
            } else {
                fs::read(&path).unwrap_or_default()
            };
            found.push((path, data));
        }
    }
    found.sort();
    found
}

fn names(of: &[&str]) -> Vec<String> {
    of.iter().map(|name| (*name).to_owned()).collect()
}

/// Only a folder goes to the Trash, so without one there is no need for it.
fn no_trash(_: &Path, _: Identity) -> Result<(), String> {
    Err("There is no Trash.".into())
}

/// Axio's own data, which is in none of the folders here.
fn elsewhere() -> OwnData {
    OwnData::At("/no such data".into())
}

pub fn prepare(root: &Path, row: &Worktree) -> Result<Plan, &'static str> {
    super::prepare(root, row, &elsewhere)
}

fn check(root: &Path, row: &Worktree, limits: &Limits) -> Result<Plan, &'static str> {
    super::check(root, row, &elsewhere, limits)
}

fn remove(plan: &Plan, lose: bool) -> Result<(), String> {
    super::remove(plan, lose, &elsewhere, &no_trash)
}

/// Does `act` at one step of a removal and returns how that went.
fn during(plan: &Plan, lose: bool, step: Step, mut act: impl FnMut()) -> Result<(), String> {
    carry_out(plan, lose, &elsewhere, &no_trash, &mut |now| {
        if now == step {
            act();
        }
    })
}

#[test]
fn a_record_goes_alone_and_its_branch_and_everything_else_stays() {
    let f = Fixture::new();
    for name in ["other", "also gone", "held"] {
        let branch = name.replace(' ', "-");
        f.git(&["worktree", "add", "-q", "-b", &branch, "--", &f.arg(name)]);
    }
    f.git(&["worktree", "lock", "--", &f.arg("held")]);
    for name in ["also gone", "held"] {
        fs::remove_dir_all(f.at(name)).unwrap();
    }
    f.commit("fix", "one");
    f.commit("fix", "two");
    let plan = f.saved();
    let notes = plan.notes.join("\n");
    let told = "2 commits are only on the branch fix. The branch fix stays.";
    assert!(notes.contains(told), "{notes}");
    assert_eq!(prepare(&f.at("other"), &plan.row), Ok(plan.clone()));
    let (main, away) = (files(&f.main().join("a folder")), files(&f.at("away")));
    assert_eq!(remove(&plan, false), Ok(()));
    f.assert_removed();
    assert!(files(&f.main().join("a folder")) == main && files(&f.at("away")) == away);
    assert_eq!(f.git(&["rev-list", "--count", "main..fix"]), "2");
    for name in ["other", "also gone", "held"] {
        assert!(f.listed(name), "{name}");
    }
    // Git itself keeps the record of one that is locked.
    let held = prepare(&f.main(), &f.row("held")).unwrap();
    let lock = Reason::new(Kind::Lock, []);
    assert_eq!(held.verdict, Verdict::Unsaved(vec![lock]));
    assert!(remove(&held, true).is_err() && f.listed("held"));
}

#[test]
fn a_worktree_that_is_there_is_never_taken_for_one_that_is_gone() {
    let f = Fixture::new();
    let plan = f.saved();
    let refuses = |case: &str| {
        let before = f.files();
        assert!(prepare(&f.main(), &plan.row).is_err(), "{case}");
        assert!(remove(&plan, true).is_err(), "{case}");
        assert!(f.files() == before, "{case}");
    };
    fs::rename(f.at("away"), f.fix()).unwrap();
    refuses("back at its place");
    fs::rename(f.fix(), f.at("away")).unwrap();
    f.write("fix", "mine.txt", "not a worktree\n");
    refuses("another folder");
    fs::remove_dir_all(f.fix()).unwrap();
    #[cfg(unix)]
    {
        symlink("nowhere", f.fix()).unwrap();
        refuses("a link that leads nowhere");
        fs::remove_file(f.fix()).unwrap();
    }
    assert_eq!(remove(&plan, false), Ok(()));
    f.assert_removed();
}

#[test]
fn work_that_only_a_record_holds_needs_the_second_answer() {
    let f = Fixture::new();
    f.fix_git(&["switch", "-q", "--detach"]);
    f.commit("fix", "found the reef");
    f.write("fix", "reef.txt", "staged\n");
    f.fix_git(&["add", "."]);
    let plan = f.gone();
    let Verdict::Unsaved(found) = &plan.verdict else {
        panic!("{:?}", plan.verdict)
    };
    let kinds: Vec<_> = found.iter().map(|r| (r.kind, r.count)).collect();
    assert_eq!(kinds, [(Kind::Staged, 1), (Kind::Commits, 1)]);
    assert_eq!(found[0].names, ["reef.txt"]);
    assert!(found[1].names[0].ends_with("found the reef"));
    assert_eq!(remove(&plan, false), Err(REVIEW.into()));
    assert!(f.record().exists());
    assert_eq!(remove(&plan, true), Ok(()));
    f.assert_removed();
}

#[test]
fn an_unfinished_git_operation_is_work() {
    let conflict = || {
        let f = Fixture::new();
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

// Git sets these edits aside in the worktree's own records, not as a stash.
#[test]
fn edits_that_a_rebase_set_aside_are_found() {
    let f = Fixture::new();
    f.write("main", "reef.txt", "theirs\n");
    f.git(&["commit", "-q", "-a", "-m", "theirs"]);
    f.write("fix", "reef.txt", "ours\n");
    f.fix_git(&["commit", "-q", "-a", "-m", "ours"]);
    f.write("fix", "a folder/tide.txt", "unsaved\n");
    let run = command(&f.fix(), &["rebase", "-q", "--autostash", "main"]).output();
    assert!(!run.unwrap().status.success());
    let found = f.unsaved();
    let commits = found.iter().find(|(kind, ..)| *kind == Kind::Commits);
    assert!(
        commits.is_some_and(|(_, _, names)| names.iter().any(|n| n.contains("autostash"))),
        "{found:?}"
    );
}

#[test]
fn commits_that_nothing_else_holds_are_kept() {
    let f = Fixture::new();
    f.fix_git(&["switch", "-q", "--detach"]);
    f.saved();
    let head = f.commit("fix", "found the reef");
    let found = f.unsaved();
    assert_eq!((found[0].0, found[0].1), (Kind::Commits, 1));
    assert!(found[0].2[0].ends_with("found the reef"), "{found:?}");
    // Git still knows such a commit from this worktree's own history.
    f.fix_git(&["switch", "-q", "fix"]);
    assert_eq!(f.unsaved()[0].0, Kind::Commits);
    for reference in [
        "refs/remotes/origin/reef",
        "refs/heads/reef",
        "refs/tags/v1",
    ] {
        f.git(&["update-ref", reference, &head]);
        f.saved();
        f.git(&["update-ref", "-d", reference]);
        assert_eq!(f.unsaved()[0].0, Kind::Commits, "{reference}");
    }
    f.git(&["tag", "-a", "-m", "named", "v2", &head]);
    f.saved();
    f.git(&["tag", "-d", "v2"]);
    // A reference that belongs to this worktree goes with it.
    f.fix_git(&["update-ref", "refs/worktree/reef", &head]);
    assert_eq!(f.unsaved()[0].0, Kind::Commits);
}

// The branch stays with its own history, so removal changes nothing here.
#[test]
fn a_commit_that_was_amended_on_a_branch_does_not_count() {
    let f = Fixture::new();
    f.commit("fix", "first try");
    f.fix_git(&["commit", "-q", "--amend", "--allow-empty", "-m", "better"]);
    f.saved();
}

#[test]
fn a_new_history_without_a_commit_hides_the_earlier_one() {
    let f = Fixture::new();
    f.fix_git(&["switch", "-q", "--orphan", "fresh"]);
    assert_eq!(f.unknown(), UNBORN);
}

#[test]
fn stashes_stay() {
    let f = Fixture::new();
    f.write("fix", "reef.txt", "for later\n");
    f.fix_git(&["stash", "-q"]);
    let plan = f.saved();
    assert!(plan.notes.iter().any(|n| n.contains("Stashes")));
    assert_eq!(remove(&plan, false), Ok(()));
    f.assert_removed();
    assert!(f.git(&["stash", "show", "-p"]).contains("for later"));
}

#[test]
fn settings_of_the_worktree_alone_are_work() {
    let f = Fixture::new();
    f.git(&["config", "extensions.worktreeConfig", "true"]);
    f.git(&["config", "--worktree", "user.nick", "tide"]);
    // Git gives a new worktree what the main folder has.
    f.fix_git(&["config", "--worktree", "user.nick", "tide"]);
    f.saved();
    f.fix_git(&["config", "--worktree", "user.email", "me@example.invalid"]);
    f.fix_git(&["config", "--worktree", "user.nick", "reef"]);
    let own = (Kind::Settings, 2, names(&["user.nick", "user.email"]));
    // The value can be private.
    assert_eq!(f.unsaved(), [own]);
    assert_eq!(remove(&f.gone(), true), Ok(()));
    f.assert_removed();
    assert_eq!(f.git(&["config", "--worktree", "user.nick"]), "tide");
}

#[test]
fn only_the_first_names_show_and_none_can_hide_what_it_is() {
    let f = Fixture::new();
    let staged = |names: &[&str]| {
        for name in names {
            write(&f.fix(), name, "new\n");
        }
        f.fix_git(&["add", "."]);
    };
    staged(&["0", "1", "2", "3", "4", "5", "6", "7", "8"]);
    let line = |f: &Fixture| {
        let Verdict::Unsaved(reasons) = f.gone().verdict else {
            panic!()
        };
        // Each can be read before anything is deleted.
        assert_eq!(reasons[0].count, reasons[0].names.len());
        reasons[0].line()
    };
    assert_eq!(
        line(&f),
        "9 files with staged changes: 0, 1, 2, 3, 4, 5 and 3 more"
    );
    #[cfg(unix)]
    {
        fs::rename(f.at("away"), f.fix()).unwrap();
        f.fix_git(&["rm", "-q", "-f", "?"]);
        let long = "x".repeat(200);
        staged(&["a\nb", "c\u{1b}[31m", "\u{202e}txt.exe", &long]);
        let line = line(&f);
        assert!(
            !line.contains(axio_protocol::review_text::hidden),
            "{line:?}"
        );
        assert!(line.len() < 300, "{line}");
    }
}

#[test]
fn a_long_list_of_names_ends_and_says_how_much_is_left() {
    let names = (0..ALL + 7).map(|n| format!("{n}.txt"));
    let reason = Reason::new(Kind::Staged, names);
    assert_eq!((reason.count, reason.names.len()), (ALL + 7, ALL));
    assert!(reason.cut());
    let all = reason.all();
    assert!(all.starts_with("1007 files with staged changes\n0.txt\n1.txt\n"));
    assert!(all.ends_with("\n999.txt\nand 7 more"), "{all}");
    let few = Reason::new(Kind::Staged, ["a.txt".to_owned()]);
    assert!(!few.cut());
    assert_eq!(few.all(), "1 file with staged changes\na.txt");
}

#[test]
fn the_whole_list_tells_names_apart_that_look_alike() {
    let long = "deep/".repeat(30);
    let names = [
        format!("{long}one.txt"),
        format!("{long}two.txt"),
        "tide.txt".into(),
        "tide\u{200b}.txt".into(),
        "tide.txt ".into(),
        "a\nb".into(),
        "\u{202e}txt.exe".into(),
    ];
    let reason = Reason::new(Kind::Staged, names.clone());
    let all = reason.all();
    let lines: Vec<_> = all.lines().skip(1).collect();
    assert_eq!(
        lines,
        [
            &names[0],
            &names[1],
            "tide.txt",
            r"tide\u{200b}.txt",
            r"tide.txt\u{20}",
            r"a\nb",
            r"\u{202e}txt.exe"
        ]
    );
    let shown = Reason::new(Kind::Staged, [names[0].clone()]);
    assert!(shown.line().len() < 130 && shown.line().ends_with('…'));
    assert!(shown.cut(), "a name that is cut short can be read in full");
}

#[cfg(target_os = "linux")]
#[test]
fn names_that_are_no_text_are_told_apart() {
    use std::os::unix::ffi::OsStrExt;
    let f = Fixture::new();
    for byte in [0xf0, 0xf1] {
        let name = [b"tide", &[byte][..]].concat();
        fs::write(f.fix().join(std::ffi::OsStr::from_bytes(&name)), "new\n").unwrap();
    }
    f.fix_git(&["add", "."]);
    assert_eq!(f.unsaved()[0].2, names(&[r"tide\xf0", r"tide\xf1"]));
}

#[test]
fn a_record_that_git_still_needs_stays() {
    for (name, kind) in [
        ("index.lock", Kind::Busy),
        ("HEAD.lock", Kind::Busy),
        ("modules/reef/HEAD", Kind::Submodule),
    ] {
        let f = Fixture::new();
        write(&f.record(), name, "");
        assert_eq!(f.unsaved(), [(kind, 0, Vec::new())], "{name}");
    }
    let f = Fixture::new();
    let plan = f.saved();
    f.git(&["worktree", "lock", "--", &f.arg("fix")]);
    assert!(remove(&plan, true).is_err(), "locked after the review");
    assert_eq!(f.unsaved()[0].0, Kind::Lock);
}

#[test]
fn a_limit_that_runs_out_keeps_the_record() {
    let f = Fixture::new();
    let row = f.saved().row;
    let look = |time| {
        let limits = Limits { time, ..LIMITS };
        check(&f.main(), &row, &limits).unwrap().verdict
    };
    assert_eq!(look(LIMITS.time), Verdict::Saved);
    assert!(matches!(look(Duration::ZERO), Verdict::Unknown(_)));
}

/// Git finds its record from the folder that was moved as well.
#[test]
fn work_that_reaches_the_record_at_the_last_moment_keeps_it() {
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
        let f = Fixture::new();
        let plan = f.saved();
        let done = during(&plan, false, Step::Checked, || change(&f.at("away")));
        assert_eq!(done, Err(RECORD_STAYS.into()), "{kind:?}");
        let found = f.unsaved();
        assert_eq!((found.len(), found[0].0), (1, kind), "{found:?}");
        // The first answer was for less than this.
        assert!(remove(&plan, true).is_err() && f.record().exists());
    }
}

#[test]
fn a_commit_that_loses_its_last_branch_after_the_review_is_kept() {
    let f = Fixture::new();
    f.fix_git(&["switch", "-q", "--detach"]);
    let id = f.commit("fix", "found the reef");
    f.git(&["branch", "other", &id]);
    let (plan, before) = (f.saved(), files(&f.record()));
    f.git(&["branch", "-q", "-D", "other"]);
    assert_eq!(remove(&plan, true), Err(REVIEW.into()));
    assert!(files(&f.record()) == before);
    assert_eq!(f.unsaved()[0].0, Kind::Commits);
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
        let f = Fixture::new();
        f.git(&["config", "extensions.worktreeConfig", "true"]);
        write(&f.record(), "MERGE_HEAD", &f.git(&["rev-parse", "HEAD"]));
        write(&f.record(), name, first);
        let plan = f.gone();
        write(&f.record(), name, second);
        let before = files(&f.record());
        assert_eq!(remove(&plan, true), Err(REVIEW.into()), "{name}");
        assert!(files(&f.record()) == before, "{name}");
        let plan = f.gone();
        let done = during(&plan, true, Step::Checked, || {
            write(&f.record(), name, first);
        });
        assert_eq!(done, Err(RECORD_STAYS.into()), "{name}");
        write(&f.record(), name, second);
        assert!(files(&f.record()) == before, "{name}");
        assert_eq!(remove(&plan, true), Ok(()));
        f.assert_removed();
    }
}

/// Nothing reaches the record while Axio compares it for the last time. If the
/// folder is back, the record is back as it was.
#[test]
fn a_record_goes_back_whole_if_the_folder_does() {
    let f = Fixture::new();
    f.fix_git(&["switch", "-q", "--detach"]);
    let (plan, before) = (f.saved(), files(&f.record()));
    let done = during(&plan, false, Step::Aside, || {
        let there = f.at("away");
        let run = command(&there, &["commit", "-q", "--allow-empty", "-m", "late"]).output();
        assert!(!run.unwrap().status.success(), "the record was in reach");
        fs::rename(there, f.fix()).unwrap();
    });
    assert_eq!(done, Err(CAME_BACK.into()));
    assert!(files(&f.record()) == before);
    assert!(!f.main().join(".git/axio-worktrees").exists());
    assert_eq!(f.fix_git(&["status", "--porcelain"]), "");
}

#[cfg(unix)]
const VICTIM: &str = "AXIO_TEST_STOPPED_AT";

/// The victim of the test below. It does nothing without being told to.
#[cfg(unix)]
#[test]
fn a_removal_that_is_killed() {
    let Ok(told) = std::env::var(VICTIM) else {
        return;
    };
    let (step, main) = told.split_once(' ').unwrap();
    let main = Path::new(main);
    let trash = folder::into(main.join("../../trash"));
    let rows = list(main).unwrap().rows;
    let row = rows.iter().find(|row| row.path.ends_with("fix")).unwrap();
    let plan = prepare(main, row).unwrap();
    let _ = carry_out(&plan, true, &elsewhere, &trash, &mut |now| {
        if format!("{now:?}") == step {
            // SAFETY: the signal goes to this program alone.
            unsafe { libc::kill(libc::getpid(), libc::SIGKILL) };
            // Another thread may take the signal, so this one could go on.
            loop {
                std::thread::park();
            }
        }
    });
    unreachable!("it went on after {step}");
}

/// Runs a removal of `fix` in a second process that is killed at `step`.
#[cfg(unix)]
fn killed(f: &Fixture, step: Step) {
    use std::os::unix::process::ExitStatusExt;
    let (_, here) = module_path!().split_once("::").unwrap();
    let name = format!("{here}::a_removal_that_is_killed");
    let run = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &name, "--test-threads=1"])
        .env(VICTIM, format!("{step:?} {}", f.main().display()))
        .output()
        .unwrap();
    assert_eq!(run.status.signal(), Some(libc::SIGKILL), "{run:?}");
}

/// Axio is killed at each step, and the next one finds the record whole.
#[cfg(unix)]
#[test]
fn a_kill_in_the_middle_loses_nothing() {
    for step in [Step::Checked, Step::Looked, Step::Aside] {
        let f = Fixture::new();
        f.fix_git(&["switch", "-q", "--detach"]);
        f.commit("fix", "found the reef");
        let (agreed, before) = (f.gone(), files(&f.record()));
        killed(&f, step);
        assert_eq!(f.record().exists(), step != Step::Aside, "{step:?}");
        assert!(f.row("fix").gone, "{step:?}");
        assert!(files(&f.record()) == before, "{step:?}");
        // The work in it needs the same two answers as before.
        assert_eq!(f.gone(), agreed);
        assert_eq!(f.unsaved()[0].0, Kind::Commits);
        assert_eq!(remove(&agreed, true), Ok(()));
        f.assert_removed();
    }
}

#[cfg(unix)]
#[test]
fn a_note_before_the_last_move_does_not_give_up_the_record() {
    let f = Fixture::new();
    let plan = f.saved();
    let before = files(&f.record());
    killed(&f, Step::Noted);
    assert_eq!(
        aside::was(&plan.common, "fix"),
        Some((plan.row.branch, plan.row.head))
    );
    assert!(!f.record().exists());
    fs::rename(f.at("away"), f.fix()).unwrap();
    f.write("fix", "mine.txt", "came back");
    let returned = files(&f.fix());
    for _ in 0..2 {
        assert!(!f.row("fix").gone);
        assert!(files(&f.record()) == before);
        assert!(files(&f.fix()) == returned);
    }
}

/// What a stop leaves inside `aside`, between one call to the system and the
/// next.
#[test]
fn the_next_look_ends_what_a_crash_cut_short() {
    let f = Fixture::new();
    f.saved();
    let (common, record) = (f.main().join(".git"), f.record());
    let before = files(&record);
    // While Axio compared the record, that one still counts, also if another
    // worktree has got its name meanwhile.
    aside::take(&common, &record).unwrap();
    let new = f.arg("new/fix");
    f.git(&["worktree", "add", "-q", "-b", "new", "--", &new]);
    assert!(record.exists());
    assert!(f.row("fix").gone && !f.row("new/fix").gone);
    assert_eq!(files(&common.join("worktrees/fix-2")).len(), before.len());
    assert_eq!(remove(&f.plan(), false), Ok(()));
    assert!(!f.listed("fix") && f.listed("new/fix"));
    // Once Axio began to delete it, the rest goes too.
    for left in [&["HEAD", "gitdir"][..], &["index"], &[]] {
        let f = Fixture::new();
        f.saved();
        let done = f.main().join(".git/axio-worktrees/done-fix");
        fs::create_dir(done.parent().unwrap()).unwrap();
        fs::rename(f.record(), &done).unwrap();
        for name in left {
            fs::remove_file(done.join(name)).unwrap();
        }
        f.assert_removed();
    }
}

/// A repository can come with anything in it.
#[cfg(unix)]
#[test]
fn a_link_among_the_records_leads_nowhere() {
    let f = Fixture::new();
    let outside = f.at("outside");
    write(&outside, "mine.txt", "mine\n");
    let folder = f.main().join(".git/axio-worktrees");
    symlink(&outside, &folder).unwrap();
    symlink(&outside, outside.join("done-fix")).unwrap();
    assert!(f.listed("fix"));
    let done = remove(&f.saved(), false);
    assert!(done.unwrap_err().contains("could not be removed"));
    assert!(f.row("fix").gone && outside.join("mine.txt").exists());
    fs::remove_file(&folder).unwrap();
    fs::create_dir(&folder).unwrap();
    symlink(&outside, folder.join("done-fix")).unwrap();
    assert!(f.listed("fix") && outside.join("mine.txt").exists());
}

#[cfg(unix)]
#[test]
fn a_record_that_cannot_go_is_still_there() {
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    let f = Fixture::new();
    let (plan, before) = (f.saved(), files(&f.record()));
    let all = f.main().join(".git/worktrees");
    let mode = |mode| fs::set_permissions(&all, fs::Permissions::from_mode(mode)).unwrap();
    mode(0o500);
    let done = remove(&plan, false);
    mode(0o700);
    let why = done.unwrap_err();
    assert!(why.contains("could not be removed"), "{why}");
    assert!(files(&f.record()) == before);
}

#[test]
fn a_worktree_of_a_bare_repository_goes_too() {
    let f = Fixture::new();
    let store = f.arg("store.git");
    f.git(&["clone", "-q", "--bare", ".", &store]);
    let store = f.at("store.git");
    git(&store, &["worktree", "add", "-q", "--", "../linked", "fix"]);
    git(&store, &["worktree", "add", "-q", "--detach", "../other"]);
    fs::remove_dir_all(f.at("linked")).unwrap();
    let rows = list(&f.at("other")).unwrap().rows;
    let row = rows.iter().find(|row| row.branch == "fix").unwrap();
    let plan = prepare(&f.at("other"), row).unwrap();
    assert_eq!(remove(&plan, false), Ok(()));
    let left = fs::read_dir(store.join("worktrees")).unwrap();
    assert_eq!(left.count(), 1);
    assert_eq!(list(&f.at("other")).unwrap().rows.len(), 1);
}

/// Git can also write the place of a worktree relative to its record. One that
/// can't ignores the setting, and then this is a worktree like any other.
#[test]
fn a_record_with_a_relative_place_is_found() {
    let f = Fixture::new();
    f.git(&["worktree", "remove", "--", &f.arg("fix")]);
    let relative = ["-c", "worktree.useRelativePaths=true"];
    let add = ["worktree", "add", "-q", "--", &f.arg("fix"), "fix"];
    f.git(&[&relative[..], &add].concat());
    let plan = f.saved();
    assert_eq!(remove(&plan, false), Ok(()));
    f.assert_removed();
}

/// Git starts none of these to read a record.
#[cfg(unix)]
#[test]
fn no_program_of_the_repository_runs() {
    let f = Fixture::new();
    let (ran, program) = (f.0.join("ran"), f.0.join("run.sh"));
    let script = format!("#!/bin/sh\ntouch '{}'\ncat\n", ran.display());
    fs::write(&program, script).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    f.write(
        "main",
        ".git/info/attributes",
        "* filter=probe diff=probe\n",
    );
    let hooks = f.main().join(".git/hooks");
    fs::create_dir_all(&hooks).unwrap();
    for hook in [
        "post-index-change",
        "reference-transaction",
        "post-checkout",
    ] {
        symlink(&program, hooks.join(hook)).unwrap();
    }
    f.write("fix", "reef.txt", "staged\n");
    f.fix_git(&["add", "."]);
    let run = program.to_str().unwrap();
    for key in [
        "filter.probe.clean",
        "filter.probe.smudge",
        "filter.probe.process",
        "diff.probe.textconv",
        "diff.external",
        "core.fsmonitor",
        "core.pager",
    ] {
        f.git(&["config", key, run]);
    }
    let _ = fs::remove_file(&ran);
    assert_eq!(f.unsaved(), [(Kind::Staged, 1, names(&["reef.txt"]))]);
    assert_eq!(remove(&f.gone(), true), Ok(()));
    assert!(!ran.exists(), "a repository program ran");
}
