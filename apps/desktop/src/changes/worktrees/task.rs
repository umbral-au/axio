//! Creates a worktree for a task once the user has confirmed its plan.
//! `prepare` only reads. `create` prepares again and continues only if the
//! plan is unchanged. Git can run hooks and filters here, so a repository that
//! has them is refused, never created with them turned off. Axio makes the
//! folder itself, so it is never one that somebody else made. A failure is
//! reported, and only a folder that is still empty is removed.
use super::made::{Made, mark};
use super::{
    BRANCH, FAILED, OUTPUT, Place, Worktree, absent, folder, key, network, repository, same, scan,
    verify, visible,
};
use crate::changes::{LISTING, TIME, git, line};
use std::collections::BTreeSet;
use std::fs::File;
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub(super) const PREPARING: &str = "Axio checkout incomplete";
const CHECKOUT: Duration = Duration::from_secs(120);
const NAME: usize = 100;
/// The project's own Axio settings: the shared file and the local one.
pub(super) const SETTINGS: [&str; 2] = [".axio/project-settings.json", ".axio/local-settings.json"];
/// The most the engine reads from one of them.
const SETTINGS_SIZE: usize = 256 * 1024;
/// Hooks that adding a worktree or checking out its files can run.
const HOOKS: [&str; 3] = [
    "post-checkout",
    "post-index-change",
    "reference-transaction",
];

const BAD_NAME: &str = "Use a short name of letters, digits, '-', '_' or '.', such as fix-help.";
const NO_BASE: &str = "Choose an existing local branch to start from.";
const NO_COMMIT: &str = "Make a first commit before creating a worktree.";
const NO_PLACE: &str = "A worktree cannot be created beside this project.";
const FOREIGN: &str = "This project's Git records belong to another folder.";
const BRANCH_USED: &str = "A branch with this name already exists.";
const PATH_USED: &str = "A file or folder with this name already exists beside the project.";
const RECORD_USED: &str = "Git already has a worktree with this name.";
const CONFIG: &str = "Git could not read this repository's settings.";
const PROGRAMS: &str =
    "This repository can run its own programs here. Create the worktree in a terminal instead.";
const PARTIAL: &str =
    "This is a partial clone, so files may be missing. Create the worktree in a terminal instead.";
const FILTERS: &str =
    "Some files need a Git filter, such as Git LFS. Create the worktree in a terminal instead.";
const UNCHECKED: &str = "Git could not check file filters. Creating a worktree needs Git with check-attr --source support.";
const UNREAD: &str = "Git could not check for uncommitted changes.";
const MOVED: &str = "The project changed. Review the new worktree again.";
const NOTHING: &str = "Git could not create the worktree. No branch or folder was added.";
const UNFINISHED: &str = "The worktree is not ready. Its branch or folder may exist but be incomplete. Nothing was removed.";

/// What `create` will do, for the user to confirm.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Plan {
    pub branch: String,
    /// The local branch asked for, or empty for the current commit.
    pub base: String,
    /// Full ID of the commit the new branch starts from.
    pub head: String,
    pub path: PathBuf,
    /// The project's own Axio settings, which the user answers under.
    settings: OwnSettings,
    root: PathBuf,
    common: PathBuf,
    store: (u64, u64),
}

/// Plans a new branch in a new folder of the same name beside the project.
pub fn prepare(root: &Path, branch: &str, base: &str) -> Result<Plan, &'static str> {
    if !portable(branch) {
        return Err(BAD_NAME);
    }
    if !base.is_empty() && (base.len() > BRANCH || !visible(base)) {
        return Err(NO_BASE);
    }
    let deadline = Instant::now() + TIME;
    let project = repository(root, deadline)?;
    if !project.owner().is_some_and(|o| same(&o, &project.top)) {
        return Err(FOREIGN);
    }
    let path = project
        .top
        .parent()
        .and_then(|p| folder(p.join(branch).to_str()?.as_bytes()))
        .ok_or(NO_PLACE)?;
    if !absent(&path) {
        return Err(PATH_USED);
    }
    settings(&project, deadline)?;
    unused(&project, branch, &path, deadline)?;
    let head = commit(&project.top, base, deadline)?;
    filters(&project.top, &head, deadline)?;
    Ok(Plan {
        branch: branch.into(),
        base: base.into(),
        head,
        path,
        store: identity(&project.common).ok_or(FAILED)?,
        settings: own_settings(&project.top),
        root: project.top,
        common: project.common,
    })
}

/// Plans a worktree at the current commit, with a free name from the prompt.
pub fn propose(root: &Path, prompt: &str) -> Result<Plan, &'static str> {
    let deadline = Instant::now() + TIME;
    let project = repository(root, deadline)?;
    let args = [
        "for-each-ref",
        "--format=%(refname:lstrip=2)",
        "refs/heads/",
    ];
    let run = git(&project.top, &args, None, LISTING, deadline)?;
    let list = String::from_utf8_lossy(&run.out).to_ascii_lowercase();
    let used: BTreeSet<_> = list.lines().filter_map(|b| b.split('/').next()).collect();
    let stem = name_for(prompt);
    let mut found = Err(BRANCH_USED);
    for n in 1..1000 {
        let name = if n == 1 {
            stem.clone()
        } else {
            format!("{stem}-{n}")
        };
        if used.contains(name.as_str()) || !absent(&project.top.with_file_name(&name)) {
            continue;
        }
        found = prepare(root, &name, "");
        if !matches!(found, Err(BRANCH_USED | PATH_USED | RECORD_USED)) {
            break;
        }
    }
    found
}

/// Whether the project has changes that a new worktree will not have. Call it
/// after `prepare`, which refuses filters that this could run.
pub fn uncommitted(root: &Path) -> Result<bool, &'static str> {
    let args = ["status", "--porcelain", "-z", "--ignore-submodules=all"];
    let run = git(root, &args, None, 1, Instant::now() + TIME)?;
    run.ok.then_some(!run.out.is_empty()).ok_or(UNREAD)
}

/// Whether the new worktree may not hold the project's own Axio settings as
/// they are now. This compares the files, since Git can be told to pass over
/// them in its status. Anything that cannot be compared counts.
pub fn settings_stay(plan: &Plan) -> bool {
    let there = SETTINGS.map(|name| committed(plan, name));
    differ(&own_settings(&plan.root), &there)
}

/// Whether the worktree made from `plan` lacks those settings. A checkout can
/// leave files out, and they can change after the review.
pub fn settings_missing(plan: &Plan, made: &Made) -> bool {
    differ(&own_settings(&plan.root), &made.settings)
}

/// The content of each of those settings files, or `None` for one that is not
/// there.
pub(super) type OwnSettings = [Result<Option<String>, &'static str>; 2];

pub(super) fn own_settings(folder: &Path) -> OwnSettings {
    SETTINGS.map(|name| saved(&folder.join(name)))
}

pub(super) fn differ(one: &OwnSettings, other: &OwnSettings) -> bool {
    one != other || one.iter().any(Result::is_err)
}

fn saved(path: &Path) -> Result<Option<String>, &'static str> {
    if absent(path) {
        return Ok(None);
    }
    let kind = path.symlink_metadata().map_err(|_| UNREAD)?;
    if !kind.is_file() || kind.len() > SETTINGS_SIZE as u64 {
        return Err(UNREAD);
    }
    text(std::fs::read(path).map_err(|_| UNREAD)?).map(Some)
}

fn committed(plan: &Plan, name: &str) -> Result<Option<String>, &'static str> {
    let object = format!("{}:{name}", plan.head);
    let input = format!("{object}\n").into_bytes();
    let args = ["cat-file", "--batch"];
    let deadline = Instant::now() + TIME;
    let run = git(
        &plan.root,
        &args,
        Some(input),
        SETTINGS_SIZE + 128,
        deadline,
    )?;
    if !run.ok || run.capped {
        return Err(UNREAD);
    }
    if run.out == format!("{object} missing\n").as_bytes() {
        return Ok(None);
    }
    // An ID, the kind and the size on one line, then the file and a newline.
    let end = run.out.iter().position(|b| *b == b'\n').ok_or(UNREAD)?;
    let (head, file) = run.out.split_at(end);
    let file = file[1..].strip_suffix(b"\n").ok_or(UNREAD)?;
    if !head.ends_with(format!(" blob {}", file.len()).as_bytes()) {
        return Err(UNREAD);
    }
    text(file.to_vec()).map(Some)
}

// Git may write other line endings, which never change what settings mean.
pub(super) fn text(bytes: Vec<u8>) -> Result<String, &'static str> {
    let text = String::from_utf8(bytes).map_err(|_| UNREAD)?;
    Ok(text.replace("\r\n", "\n"))
}

/// A few plain words from the prompt. The name shows in the repository and
/// may be pushed, so anything that could be private is left out.
fn name_for(prompt: &str) -> String {
    let mut lines = prompt.lines().map(words).filter(|name| !name.is_empty());
    lines
        .next()
        .filter(|name| portable(name) && !crate::drafts::sensitive("", prompt))
        .unwrap_or_else(|| "task".into())
}

fn words(line: &str) -> String {
    let accents = icu_normalizer::DecomposingNormalizer::new_nfd();
    let mut name = String::new();
    let mut count = 0;
    for token in line.split_whitespace() {
        // Paths, links and addresses can name a person or a machine.
        if token.contains(['/', '\\', '@']) {
            continue;
        }
        let mut plain = accents.normalize(token).to_ascii_lowercase();
        plain.retain(|c| !matches!(c, '\u{300}'..='\u{36f}' | '\'' | '’'));
        if plain.chars().any(|c| !c.is_ascii() && c.is_alphanumeric()) {
            continue;
        }
        for word in plain.split(|c: char| !c.is_ascii_alphanumeric()) {
            if word.is_empty() || word.len() > 24 {
                continue;
            }
            if count == 6 || name.len() + word.len() > 48 {
                return name;
            }
            if count > 0 {
                name.push('-');
            }
            name.push_str(word);
            count += 1;
        }
    }
    name
}

/// Creates the confirmed worktree.
pub fn create(plan: &Plan) -> Result<Made, &'static str> {
    if prepare(&plan.root, &plan.branch, &plan.base)? != *plan {
        return Err(MOVED);
    }
    make(plan)
}

fn make(plan: &Plan) -> Result<Made, &'static str> {
    let deadline = Instant::now() + CHECKOUT;
    let path = plan.path.to_str().ok_or(NO_PLACE)?;
    // Git would also fill an empty folder that somebody else has just made.
    std::fs::create_dir(&plan.path).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => PATH_USED,
        _ => NOTHING,
    })?;
    let own = mark(&plan.path).ok_or(UNFINISHED)?;
    // Keep unfinished checkouts recognisable across restarts, even when
    // the app stops between registration and population of the index.
    let add = [
        "worktree",
        "add",
        "--quiet",
        "--no-checkout",
        "--no-track",
        "--lock",
        "--reason",
        PREPARING,
    ];
    let add = [&add[..], &["-b", &plan.branch, "--", path, &plan.head]].concat();
    let added = git(&plan.root, &add, None, OUTPUT, deadline);
    if !added.as_ref().is_ok_and(|run| run.ok) {
        // This only removes the folder while it is empty.
        let _ = std::fs::remove_dir(&plan.path);
        // If Git has exited, what it left behind can be checked.
        let nothing = added.is_ok() && absent(&plan.path) && !exists(plan, deadline);
        return Err(if nothing { NOTHING } else { UNFINISHED });
    }
    let mut row = Worktree {
        path: plan.path.clone(),
        branch: plan.branch.clone(),
        head: plan.head.clone(),
        locked: true,
        incomplete: true,
        gone: false,
    };
    // A separate checkout is one process that the time limit can stop. Without
    // --reset it never replaces a file that is already in the folder.
    let real = super::registered(&plan.root, &row).map_err(|_| UNFINISHED)?;
    let fill = ["-c", "checkout.workers=1", "read-tree", "-m", "-u"];
    let fill = [&fill[..], &["--no-recurse-submodules", &plan.head]].concat();
    let finish = |folder: &Path, args: &[&str]| {
        git(folder, args, None, OUTPUT, deadline)
            .ok()
            .filter(|r| r.ok && !r.capped)
            .map(|_| ())
            .ok_or(UNFINISHED)
    };
    finish(&real, &fill)?;
    // Do not remove a lock the user has replaced.
    super::registered(&plan.root, &row).map_err(|_| UNFINISHED)?;
    finish(&plan.root, &["worktree", "unlock", "--", path])?;
    row.locked = false;
    row.incomplete = false;
    let real = verify(&plan.root, &row).map_err(|_| UNFINISHED)?;
    let project = (plan.root.clone(), plan.settings.clone());
    let made = Made::find(&real, &row, project).map_err(|_| UNFINISHED)?;
    made.stands_in(own).then_some(made).ok_or(UNFINISHED)
}

// The name is both a branch and a folder, on any system the project is used.
fn portable(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    name.len() <= NAME
        && name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        && crate::disk::windows_name(name)
        && !name.contains("..")
        && !lower.ends_with(".lock")
        && lower != "head"
        // Git would read this as a commit ID.
        && !(matches!(name.len(), 40 | 64) && name.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn exists(plan: &Plan, deadline: Instant) -> bool {
    let name = format!("refs/heads/{}", plan.branch);
    let args = ["for-each-ref", "--format=%(refname)", &name];
    !git(&plan.root, &args, None, OUTPUT, deadline).is_ok_and(|run| run.ok && run.out.is_empty())
}

fn settings(project: &Place, deadline: Instant) -> Result<(), &'static str> {
    let args = ["config", "--list", "-z"];
    let run = git(&project.top, &args, None, OUTPUT, deadline)?;
    if !run.ok || run.capped {
        return Err(CONFIG);
    }
    let mut hooks = project.common.join("hooks");
    for entry in run.out.split(|b| *b == 0) {
        let entry = String::from_utf8_lossy(entry);
        let (key, value) = entry.split_once('\n').unwrap_or((&entry, ""));
        if key == "core.hookspath" {
            // Git looks for a relative folder in the new worktree, where the
            // base branch decides what it holds.
            if !Path::new(value).is_absolute() || network(value) {
                return Err(PROGRAMS);
            }
            hooks = value.into();
        }
        // A conditional include can apply to the new worktree alone.
        if key.starts_with("filter.")
            || key.starts_with("includeif.")
            || (key.starts_with("hook.") && HOOKS.contains(&value))
        {
            return Err(PROGRAMS);
        }
        if key == "extensions.partialclone"
            || (key.starts_with("remote.") && key.ends_with(".promisor"))
        {
            return Err(PARTIAL);
        }
    }
    let clear =
        |name: &str| absent(&hooks.join(name)) && absent(&hooks.join(name).with_extension("exe"));
    HOOKS.into_iter().all(clear).then_some(()).ok_or(PROGRAMS)
}

fn unused(
    project: &Place,
    branch: &str,
    path: &Path,
    deadline: Instant,
) -> Result<(), &'static str> {
    // Some disks ignore case, and a branch cannot share its name with a group
    // of branches such as name/one.
    let name = format!("refs/heads/{branch}");
    let group = format!("{name}/**");
    let args = ["for-each-ref", "--ignore-case", "--count=1"];
    let args = [&args[..], &["--format=%(refname)", &name, &group]].concat();
    let run = git(&project.top, &args, None, OUTPUT, deadline)?;
    if !run.ok || !run.out.is_empty() {
        return Err(if run.ok { BRANCH_USED } else { FAILED });
    }
    // The listing leaves out some records that Git keeps. It also refuses
    // network records before Git looks for them.
    scan(project, deadline)?;
    let args = ["worktree", "list", "--porcelain", "-z"];
    let run = git(&project.top, &args, None, OUTPUT, deadline)?;
    if !run.ok || run.capped {
        return Err(FAILED);
    }
    let path = key(path);
    let used = run.out.split(|b| *b == 0).any(|field| {
        let field = String::from_utf8_lossy(field);
        let place = field.strip_prefix("worktree ");
        let head = field.strip_prefix("branch refs/heads/");
        place.is_some_and(|p| key(Path::new(p)).as_os_str().eq_ignore_ascii_case(&path))
            || head
                .and_then(|h| h.split('/').next())
                .is_some_and(|h| h.eq_ignore_ascii_case(branch))
    });
    if used { Err(RECORD_USED) } else { Ok(()) }
}

// show-ref takes the name literally, so main~1 is not a branch.
fn commit(top: &Path, base: &str, deadline: Instant) -> Result<String, &'static str> {
    let (name, missing) = match base {
        "" => ("HEAD".to_owned(), NO_COMMIT),
        base => (format!("refs/heads/{base}"), NO_BASE),
    };
    let args = ["show-ref", "--verify", "--hash", &name];
    let run = git(top, &args, None, 128, deadline)?;
    let head = line(&run.out);
    let full = matches!(head.len(), 40 | 64) && head.bytes().all(|b| b.is_ascii_hexdigit());
    (run.ok && full).then_some(head).ok_or(missing)
}

// Axio does not read the user's global settings, where Git LFS usually is. Its
// files would be left as pointers without a word.
fn filters(top: &Path, head: &str, deadline: Instant) -> Result<(), &'static str> {
    let args = ["ls-tree", "-r", "-z", "--name-only", "--full-tree", head];
    let names = git(top, &args, None, LISTING, deadline)?;
    if !names.ok || names.capped {
        return Err(UNCHECKED);
    }
    let args = ["check-attr", "--source", head, "--stdin", "-z", "filter"];
    let run = git(top, &args, Some(names.out), 4 * LISTING, deadline)?;
    if !run.ok || run.capped {
        return Err(UNCHECKED);
    }
    // Each file gives its path, the attribute's name and its value.
    let mut values = run.out.split(|b| *b == 0).skip(2).step_by(3);
    let plain = values.all(|v| matches!(v, b"unspecified" | b"unset" | b"set"));
    plain.then_some(()).ok_or(FILTERS)
}

// Tells a repository from another one put in its place.
pub(super) fn identity(folder: &Path) -> Option<(u64, u64)> {
    number(&crate::disk::read(folder).ok()?)
}

pub(super) fn number(file: &File) -> Option<(u64, u64)> {
    #[cfg(unix)]
    let found = file.metadata().map(|m| (m.dev(), m.ino()));
    #[cfg(windows)]
    let found = crate::disk::info(file).map(|(volume, index, _)| (volume, index));
    found.ok()
}

#[cfg(test)]
pub(crate) use tests::{Fixture, fixture};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::changes::git_command;
    use std::fs;

    pub(crate) struct Fixture(pub(crate) PathBuf);
    pub(crate) fn fixture() -> Fixture {
        Fixture::new()
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    impl Fixture {
        fn empty() -> Fixture {
            static ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "axio-task-worktree-{}-{}",
                std::process::id(),
                ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            let f = Fixture(path.canonicalize().unwrap());
            fs::create_dir_all(f.main()).unwrap();
            f.git(&["init", "-q", "-b", "main"]);
            f
        }
        fn new() -> Fixture {
            let f = Fixture::empty();
            f.write("a file.txt", "one\n");
            f.write("folder/b.txt", "two\n");
            f.commit();
            f
        }
        fn main(&self) -> PathBuf {
            self.0.join("two words").join("main")
        }
        fn beside(&self, name: &str) -> PathBuf {
            self.main().with_file_name(name)
        }
        fn write(&self, name: &str, text: &str) {
            let path = self.main().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        fn at(&self, folder: &Path, args: &[&str]) -> String {
            let out = git_command()
                .current_dir(folder)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                // Detached maintenance after a fixture commit can race the
                // byte-for-byte snapshots of the entire repository.
                .args(["-c", "maintenance.auto=false"])
                .args(["-c", "user.name=Test", "-c", "commit.gpgsign=false"])
                .args(["-c", "user.email=test@example.invalid"])
                .args(args)
                .output()
                .unwrap();
            assert!(out.status.success(), "{args:?}: {out:?}");
            String::from_utf8(out.stdout).unwrap().trim_end().to_owned()
        }
        fn git(&self, args: &[&str]) -> String {
            self.at(&self.main(), args)
        }
        fn commit(&self) {
            self.git(&["add", "."]);
            self.git(&["commit", "-q", "--allow-empty", "-m", "fixture"]);
        }
        fn prepare(&self, branch: &str, base: &str) -> Result<Plan, &'static str> {
            prepare(&self.main(), branch, base)
        }
        // Every file in the fixture, with its content.
        fn files(&self) -> Vec<(PathBuf, Vec<u8>)> {
            let (mut found, mut folders) = (Vec::new(), vec![self.0.clone()]);
            while let Some(folder) = folders.pop() {
                for entry in fs::read_dir(&folder).unwrap() {
                    let path = entry.unwrap().path();
                    if path.symlink_metadata().unwrap().is_dir() {
                        found.push((path.clone(), Vec::new()));
                        folders.push(path);
                    } else {
                        let data = fs::read(&path).unwrap_or_default();
                        found.push((path, data));
                    }
                }
            }
            found.sort();
            found
        }
        fn assert_unchanged(&self, before: &[(PathBuf, Vec<u8>)]) {
            let after = self.files();
            if before != after {
                let changed: std::collections::BTreeSet<_> = before
                    .iter()
                    .filter(|entry| !after.contains(entry))
                    .chain(after.iter().filter(|entry| !before.contains(entry)))
                    .map(|(path, _)| path.strip_prefix(&self.0).unwrap())
                    .collect();
                panic!("fixture paths changed: {changed:?}");
            }
        }
        fn refuses(&self, branch: &str, base: &str, why: &str) {
            let before = self.files();
            assert_eq!(self.prepare(branch, base), Err(why), "{branch:?} {base:?}");
            self.assert_unchanged(&before);
        }
        fn refuses_plan(&self, plan: &Plan, why: &str) {
            let before = self.files();
            assert_eq!(create(plan), Err(why), "{plan:?}");
            self.assert_unchanged(&before);
        }
    }

    #[test]
    fn a_prompt_becomes_a_short_portable_name() {
        for (prompt, name) in [
            ("Fix the tide table", "fix-the-tide-table"),
            ("\n  ## Don't  break `main.rs`!\nMore", "dont-break-main-rs"),
            ("src/tide/main.rs: fix the panic", "fix-the-panic"),
            (
                "/opt/reef/a.rs D:\\reef\\b.rs mai@example.invalid explain",
                "explain",
            ),
            ("Réparer le menu", "reparer-le-menu"),
            ("修复 the menu", "the-menu"),
            ("修复菜单", "task"),
            ("🌊 !!! ---", "task"),
            ("", "task"),
            ("/opt/reef/a.rs", "task"),
            ("con", "task"),
            ("HEAD", "task"),
            ("password: lagoon", "task"),
            ("Use sk-lagoon to sign in", "task"),
            ("Rotate a1b2c3d4e5f6a7b8c9d0e1f2 now", "task"),
        ] {
            assert_eq!(name_for(prompt), name, "{prompt:?}");
        }
        for long in ["tide ".repeat(9000), "tide".repeat(9000)] {
            let name = name_for(&long);
            assert!(portable(&name) && name.len() <= 48, "{name}");
        }
    }

    #[test]
    fn proposes_a_name_that_no_branch_or_folder_uses() {
        let f = Fixture::new();
        let propose = || propose(&f.main(), "Fix help").unwrap();
        assert_eq!(propose().branch, "fix-help");
        f.git(&["branch", "Fix-Help"]);
        f.git(&["branch", "fix-help-2/one"]);
        fs::create_dir(f.beside("fix-help-3")).unwrap();
        let before = f.files();
        let plan = propose();
        assert!(before == f.files(), "proposing must only read");
        assert_eq!(plan, f.prepare("fix-help-4", "").unwrap());
        create(&plan).unwrap();
        // Git keeps a record of a worktree whose folder and branch are gone.
        fs::remove_dir_all(f.beside("fix-help-4")).unwrap();
        f.git(&["update-ref", "-d", "refs/heads/fix-help-4"]);
        assert_eq!(propose().branch, "fix-help-5");
    }

    #[test]
    fn finds_every_kind_of_uncommitted_change_without_writing() {
        let f = Fixture::new();
        assert_eq!(uncommitted(&f.main()), Ok(false));
        for (name, text) in [("a file.txt", "edited\n"), ("new.txt", "new\n")] {
            f.write(name, text);
            let before = f.files();
            assert_eq!(uncommitted(&f.main()), Ok(true), "{name}");
            f.assert_unchanged(&before);
            f.commit();
            assert_eq!(uncommitted(&f.main()), Ok(false));
        }
        f.write("a file.txt", "staged\n");
        f.git(&["add", "."]);
        assert_eq!(uncommitted(&f.main()), Ok(true));
        assert!(uncommitted(&f.0).is_err());
    }

    #[test]
    fn finds_axio_settings_that_a_new_worktree_will_not_have() {
        let f = Fixture::new();
        let stay = || settings_stay(&f.prepare("task", "").unwrap());
        let (shared, local) = (".axio/project-settings.json", ".axio/local-settings.json");
        fs::create_dir(f.main().join(".axio")).unwrap();
        f.write(".axio/notes.txt", "not settings\n");
        f.write("a file.txt", "edited\n");
        assert!(!stay());
        f.write(shared, "{}\n");
        assert!(stay(), "untracked");
        f.commit();
        assert!(!stay(), "committed");
        f.write(shared, "{}\r\n");
        assert!(!stay(), "only the line endings differ");
        f.write(shared, "{ }\n");
        assert!(stay(), "edited");
        f.commit();
        for ignored in [local, ".axio/"] {
            f.write(".gitignore", &format!("{ignored}\n"));
            f.commit();
            assert!(!stay(), "{ignored}");
            f.write(local, "{}\n");
            let before = f.files();
            assert!(stay(), "{ignored}");
            f.assert_unchanged(&before);
            fs::remove_file(f.main().join(local)).unwrap();
        }
        fs::remove_file(f.main().join(shared)).unwrap();
        assert!(stay(), "deleted here but still committed");
        fs::create_dir(f.main().join(shared)).unwrap();
        assert!(stay(), "not a file");
        fs::remove_dir(f.main().join(shared)).unwrap();
        for text in [&b"\xff\n"[..], &[b' '; SETTINGS_SIZE + 1]] {
            fs::write(f.main().join(shared), text).unwrap();
            f.commit();
            assert!(stay(), "cannot be compared: {} bytes", text.len());
        }
        fs::write(f.main().join(shared), [b' '; SETTINGS_SIZE]).unwrap();
        f.commit();
        assert!(!stay(), "the largest file the engine reads");
        let mut plan = f.prepare("task", "").unwrap();
        plan.head = "0".repeat(40);
        assert!(settings_stay(&plan), "Git cannot read the commit");
    }

    #[test]
    fn finds_axio_settings_that_the_checkout_left_out_or_that_changed() {
        const SHARED: &str = ".axio/project-settings.json";
        let f = Fixture::new();
        f.write(SHARED, "{}\n");
        f.commit();
        let make = |name| {
            let plan = f.prepare(name, "").unwrap();
            assert!(!settings_stay(&plan), "{name}");
            let made = create(&plan).unwrap();
            (plan, made)
        };
        let (plan, made) = make("whole");
        assert!(!settings_missing(&plan, &made));
        f.write(SHARED, "{ }\n");
        assert!(settings_missing(&plan, &made), "edited after the review");
        f.write(SHARED, "{}\n");
        // New worktrees leave out the same files, but one can be put back here.
        f.git(&["sparse-checkout", "set", "--no-cone", "/*", "!/.axio/"]);
        f.write(SHARED, "{}\n");
        let (plan, made) = make("sparse");
        assert!(!made.folder.join(SHARED).exists(), "not a test");
        assert!(settings_missing(&plan, &made), "left out");
    }

    // Git can be told to pass over a file, so `git status` cannot say what a
    // new worktree will hold.
    #[test]
    fn finds_axio_settings_that_git_status_passes_over() {
        const SHARED: &str = ".axio/project-settings.json";
        let deny = "{\"permissions\": {\"deny\": [\"shell\"]}}\n";
        let mut missed = Vec::new();
        let mut quiet = |f: &Fixture, case: &'static str| {
            assert_eq!(uncommitted(&f.main()), Ok(false), "{case}: not a test");
            if !settings_stay(&f.prepare("task", "").unwrap()) {
                missed.push(case);
            }
        };
        let f = Fixture::new();
        f.git(&["config", "status.showUntrackedFiles", "no"]);
        f.write(".axio/local-settings.json", deny);
        quiet(&f, "untracked files not shown");

        for flag in ["--skip-worktree", "--assume-unchanged"] {
            let f = Fixture::new();
            f.write(SHARED, "{}\n");
            f.commit();
            f.write(SHARED, deny);
            f.git(&["update-index", flag, SHARED]);
            quiet(&f, flag);
        }

        let f = Fixture::new();
        f.write(SHARED, deny);
        let own = f.main().join(".axio");
        f.at(&own, &["init", "-q", "-b", "main"]);
        f.at(&own, &["add", "."]);
        f.at(&own, &["commit", "-q", "-m", "rules"]);
        f.git(&["-c", "advice.addEmbeddedRepo=false", "add", ".axio"]);
        f.git(&["commit", "-q", "-m", "own repository"]);
        quiet(&f, "own repository");
        assert!(missed.is_empty(), "{missed:?}");
    }

    #[test]
    fn creates_from_head_and_keeps_staged_and_unstaged_edits() {
        let f = Fixture::new();
        f.write("a file.txt", "staged\n");
        f.git(&["add", "a file.txt"]);
        f.write("a file.txt", "unstaged\n");
        f.write("untracked.txt", "mine\n");
        let before = f.files();
        let plan = f.prepare("fix-help", "").unwrap();
        assert!(before == f.files(), "preparing must only read");
        assert_eq!((plan.branch.as_str(), plan.base.as_str()), ("fix-help", ""));
        assert_eq!(plan.head, f.git(&["rev-parse", "HEAD"]));
        assert_eq!(plan.path.file_name().unwrap(), "fix-help");
        assert!(same(&plan.path, &f.beside("fix-help")));

        let made = create(&plan).unwrap().folder;
        assert_eq!(made, f.beside("fix-help").canonicalize().unwrap());
        let listed = super::super::list(&f.main())
            .unwrap()
            .rows
            .into_iter()
            .find(|row| row.branch == "fix-help")
            .unwrap();
        assert!(!listed.locked);
        assert_eq!(super::super::verify(&f.main(), &listed).unwrap(), made);
        assert_eq!(fs::read(made.join("a file.txt")).unwrap(), b"one\n");
        assert_eq!(fs::read(made.join("folder/b.txt")).unwrap(), b"two\n");
        assert!(!made.join("untracked.txt").exists());
        assert_eq!(f.at(&made, &["status", "--porcelain"]), "");
        assert_eq!(
            f.at(&made, &["symbolic-ref", "HEAD"]),
            "refs/heads/fix-help"
        );
        assert_eq!(f.at(&made, &["rev-parse", "HEAD"]), plan.head);

        // Everything that was there is still there, byte for byte, except
        // that Git may list the new branch in its own records.
        let after = f.files();
        for file in &before {
            assert!(after.contains(file), "{:?} changed", file.0);
        }
        assert_eq!(f.git(&["symbolic-ref", "HEAD"]), "refs/heads/main");
        let config = f.git(&["config", "--local", "--list"]);
        assert!(!config.contains("branch."), "{config}");
        f.refuses_plan(&plan, PATH_USED);
    }

    #[test]
    fn creates_from_a_picked_branch_and_from_a_linked_worktree() {
        let f = Fixture::new();
        f.git(&["switch", "-q", "-c", "topic/base"]);
        f.write("a file.txt", "topic\n");
        let oid = f.git(&["rev-parse", "HEAD"]);
        let entry = format!("160000,{oid},nested");
        f.git(&["add", "."]);
        f.git(&["update-index", "--add", "--cacheinfo", &entry]);
        f.git(&["commit", "-q", "-m", "topic"]);
        f.git(&["switch", "-q", "main"]);
        for (key, value) in [
            ("submodule.recurse", "true"),
            ("branch.autoSetupMerge", "always"),
        ] {
            f.git(&["config", key, value]);
        }
        let plan = f.prepare("one", "topic/base").unwrap();
        assert_eq!(plan.base, "topic/base");
        assert_eq!(plan.head, f.git(&["rev-parse", "topic/base"]));
        let one = create(&plan).unwrap().folder;
        assert_eq!(fs::read(one.join("a file.txt")).unwrap(), b"topic\n");
        assert_eq!(fs::read_dir(one.join("nested")).unwrap().count(), 0);
        assert!(
            !f.git(&["config", "--local", "--list"])
                .contains("branch.one")
        );

        let two = create(&prepare(&one, "two", "").unwrap()).unwrap().folder;
        assert_eq!(two, f.beside("two").canonicalize().unwrap());
        assert_eq!(f.at(&two, &["rev-parse", "HEAD"]), plan.head);
    }

    #[test]
    fn accepts_only_simple_portable_names() {
        let f = Fixture::new();
        let long = "a".repeat(101);
        let oid = "a1".repeat(20);
        for name in [
            "",
            " ",
            "a b",
            " a",
            "a ",
            ".",
            "..",
            ".a",
            "-a",
            "_a",
            "a/b",
            r"a\b",
            "../a",
            "/a",
            "a.",
            "a..b",
            "a.lock",
            "a.LOCK",
            "HEAD",
            "head",
            "con",
            "NUL",
            "aux.txt",
            "com1",
            "a:b",
            "a~1",
            "a^",
            "a*",
            "a?",
            "a[b",
            "@",
            "a@{1}",
            "a\nb",
            "a\0b",
            "a\u{200b}b",
            "a\u{202e}b",
            "\u{e9}",
            "\u{212a}",
            "--force",
            &long,
            &oid,
        ] {
            f.refuses(name, "", BAD_NAME);
        }
        for name in ["fix-help", "v1.2_x", "7", &"a".repeat(100)] {
            assert_eq!(f.prepare(name, "").unwrap().branch, name);
        }
    }

    #[test]
    fn accepts_only_an_existing_local_branch_as_the_base() {
        let f = Fixture::new();
        f.git(&["tag", "v1"]);
        f.git(&["update-ref", "refs/remotes/origin/far", "HEAD"]);
        let head = f.git(&["rev-parse", "HEAD"]);
        for base in [
            "none",
            "main~0",
            "main^{commit}",
            "main@{0}",
            "refs/heads/main",
            "HEAD",
            "v1",
            "origin/far",
            "../heads/main",
            "-main",
            "--help",
            " main",
            "main ",
            "ma\u{200b}in",
            "main\n",
            "main\0",
            "*",
            &head,
        ] {
            f.refuses("new", base, NO_BASE);
        }
        assert_eq!(f.prepare("new", "main").unwrap().head, head);
        let f = Fixture::empty();
        f.refuses("new", "", NO_COMMIT);
        f.refuses("new", "main", NO_BASE);
    }

    #[test]
    fn refuses_a_name_that_is_already_in_use() {
        let f = Fixture::new();
        for branch in ["topic", "Mixed", "group/one", "Upper/one"] {
            f.git(&["branch", branch]);
        }
        fs::create_dir(f.beside("folder")).unwrap();
        fs::write(f.beside("file"), "keep").unwrap();
        for name in ["topic", "Topic", "mixed", "group", "GROUP", "upper"] {
            f.refuses(name, "", BRANCH_USED);
        }
        for name in ["main", "folder", "file"] {
            f.refuses(name, "", PATH_USED);
        }
        f.prepare("top", "").unwrap();
        // A missing folder that Git still has a record of.
        let gone = f.beside("gone");
        f.git(&["worktree", "add", "-q", "--detach", "../gone"]);
        fs::remove_dir_all(&gone).unwrap();
        f.refuses("gone", "", RECORD_USED);
        f.refuses("Gone", "", RECORD_USED);
        // A branch that is checked out before its first commit.
        let other = f.beside("other");
        f.git(&["worktree", "add", "-q", "--detach", "../other"]);
        f.at(&other, &["symbolic-ref", "HEAD", "refs/heads/unborn"]);
        f.refuses("unborn", "", RECORD_USED);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("nowhere", f.beside("dangling")).unwrap();
            f.refuses("dangling", "", PATH_USED);
        }
    }

    #[test]
    fn create_refuses_a_plan_that_no_longer_holds() {
        let f = Fixture::new();
        f.git(&["branch", "base"]);
        let head = f.prepare("new", "").unwrap();
        let base = f.prepare("new", "base").unwrap();
        for edit in [
            |p: &mut Plan| p.branch = "other".into(),
            |p: &mut Plan| p.head = "1".repeat(40),
            |p: &mut Plan| p.path = p.path.with_file_name("other"),
        ] {
            let mut plan = head.clone();
            edit(&mut plan);
            f.refuses_plan(&plan, MOVED);
        }
        f.write("a file.txt", "later\n");
        f.commit();
        f.refuses_plan(&head, MOVED);
        f.git(&["branch", "-f", "base", "main"]);
        f.refuses_plan(&base, MOVED);

        // The user agreed to what the agent may do under the rules of then.
        let plan = f.prepare("new", "").unwrap();
        f.write(".git/info/exclude", ".axio/\n");
        f.write(".axio/local-settings.json", "{}\n");
        f.refuses_plan(&plan, MOVED);
        fs::remove_dir_all(f.main().join(".axio")).unwrap();

        f.git(&["branch", "new"]);
        f.refuses_plan(&plan, BRANCH_USED);
        f.git(&["branch", "-D", "new"]);
        fs::create_dir(f.beside("new")).unwrap();
        f.refuses_plan(&plan, PATH_USED);
        fs::remove_dir(f.beside("new")).unwrap();

        // Another repository with the same commits in the same place.
        let old = f.beside("old");
        fs::rename(f.main(), &old).unwrap();
        let main = f.main();
        f.at(main.parent().unwrap(), &["clone", "-q", "old", "main"]);
        assert_eq!(f.git(&["rev-parse", "HEAD"]), plan.head);
        f.refuses_plan(&plan, MOVED);
        fs::remove_dir_all(&main).unwrap();
        f.refuses_plan(&plan, "The project folder is not available.");
        fs::rename(&old, &main).unwrap();
        create(&plan).unwrap();
    }

    #[test]
    fn requires_the_top_of_a_project_that_owns_its_records() {
        let f = Fixture::new();
        let apart = f.beside("apart");
        fs::create_dir(&apart).unwrap();
        f.at(&apart, &["init", "-q", "--separate-git-dir", "../store"]);
        f.at(&apart, &["commit", "-q", "--allow-empty", "-m", "fixture"]);
        for root in [
            f.main().join("folder"),
            f.0.clone(),
            apart,
            f.beside("none"),
        ] {
            assert!(prepare(&root, "new", "").is_err(), "{root:?}");
        }
        // A copied .git file leads to another worktree's records.
        let copy = f.beside("copy");
        let made = create(&f.prepare("made", "").unwrap()).unwrap().folder;
        fs::create_dir(&copy).unwrap();
        fs::copy(made.join(".git"), copy.join(".git")).unwrap();
        assert!(prepare(&copy, "new", "").is_err());
    }

    #[test]
    fn refuses_repositories_that_would_run_programs() {
        let f = Fixture::new();
        let marker = f.0.join("ran");
        let script = format!("#!/bin/sh\ntouch '{}'\n", marker.display());
        let program = |path: &Path| {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, &script).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
            }
        };
        let plan = f.prepare("new", "").unwrap();
        let hooks = f.main().join(".git/hooks");
        let shared = f.0.join("shared hooks");
        let run = f.0.join("run.sh");
        program(&run);
        for name in [
            "post-checkout",
            "post-index-change",
            "reference-transaction",
        ] {
            program(&hooks.join(name));
            f.refuses("new", "", PROGRAMS);
            f.refuses_plan(&plan, PROGRAMS);
            fs::remove_file(hooks.join(name)).unwrap();
        }
        program(&shared.join("post-checkout"));
        for (key, value) in [
            ("core.hooksPath", shared.to_str().unwrap()),
            // This would lead into the new worktree, so its files are unknown.
            ("core.hooksPath", ".githooks"),
            ("hook.probe.event", "post-checkout"),
            ("filter.probe.smudge", run.to_str().unwrap()),
            ("filter.probe.process", run.to_str().unwrap()),
            ("includeIf.onbranch:new.path", "/nowhere"),
            ("extensions.partialClone", "origin"),
            ("remote.origin.promisor", "true"),
        ] {
            let partial = key.starts_with("extensions") || key.starts_with("remote");
            let why = if partial { PARTIAL } else { PROGRAMS };
            f.git(&["config", key, value]);
            f.refuses("new", "", why);
            f.refuses_plan(&plan, why);
            f.git(&["config", "--unset", key]);
        }
        // Programs that creating a worktree never runs are no obstacle.
        program(&hooks.join("pre-commit"));
        f.git(&["config", "hook.probe.event", "pre-commit"]);
        f.git(&["config", "hook.probe.command", run.to_str().unwrap()]);
        f.git(&["config", "core.fsmonitor", run.to_str().unwrap()]);
        create(&plan).unwrap();
        assert!(!marker.exists(), "a repository program ran");
    }

    #[test]
    fn refuses_files_that_need_a_filter() {
        let f = Fixture::new();
        f.git(&["branch", "plain"]);
        f.write("folder/.gitattributes", "*.bin filter=lfs -text\n");
        f.write("folder/large.bin", "pointer\n");
        f.commit();
        f.refuses("new", "", FILTERS);
        f.prepare("new", "plain").unwrap();
        f.write(".git/info/attributes", "*.txt filter=other\n");
        f.refuses("new", "plain", FILTERS);
    }

    /// Git would fill an empty folder that somebody else made a moment ago, and
    /// a cancel would then take it away.
    #[test]
    fn a_folder_that_somebody_else_just_made_is_never_filled() {
        let f = Fixture::new();
        let plan = f.prepare("new", "").unwrap();
        fs::create_dir(&plan.path).unwrap();
        assert_eq!(make(&plan), Err(PATH_USED));
        assert_eq!(fs::read_dir(&plan.path).unwrap().count(), 0);
        assert_eq!(f.git(&["branch", "--list", "new"]), "");
        fs::remove_dir(&plan.path).unwrap();
        make(&plan).unwrap();
    }

    #[test]
    fn a_failure_reports_what_is_left_and_removes_nothing() {
        let f = Fixture::new();
        // Git cannot add the branch while something else holds its lock.
        let lock = f.main().join(".git/refs/heads/held.lock");
        let plan = f.prepare("held", "").unwrap();
        fs::write(&lock, "").unwrap();
        assert_eq!(create(&plan), Err(NOTHING));
        assert!(!plan.path.exists() && lock.exists());

        let blob = f.git(&["rev-parse", "HEAD:folder/b.txt"]);
        let blob = format!(".git/objects/{}/{}", &blob[..2], &blob[2..]);
        let plan = f.prepare("partial", "").unwrap();
        fs::remove_file(f.main().join(blob)).unwrap();
        assert_eq!(create(&plan), Err(UNFINISHED));
        assert!(plan.path.join(".git").exists());
        let listed = super::super::list(&f.main())
            .unwrap()
            .rows
            .into_iter()
            .find(|row| row.branch == "partial")
            .unwrap();
        assert!(listed.locked, "an interrupted checkout must stay locked");
        assert!(
            super::super::verify(&f.main(), &listed).is_err(),
            "interrupted worktrees cannot be opened as complete"
        );
        assert_eq!(f.git(&["rev-parse", "refs/heads/partial"]), plan.head);
        f.refuses_plan(&plan, PATH_USED);
    }
}
