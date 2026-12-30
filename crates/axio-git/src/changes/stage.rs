//! Stage or unstage one reviewed file, only after the user confirms it.
//! Preparing uses the read-only Git commands, so no filter or hook can run.
//! Applying repeats every check, then writes one exact index entry.
use super::write::{self, Own};
use super::{Entry, LISTING, Side, TIME, git};
use axio_files::names::{relative_name, visible};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Instant;

const KIND: &str = "Choose a regular file inside the project.";
const TEXT: &str = "Axio stages text files up to 1 MiB. Use Git for this file.";
const SECRET: &str = "This file may contain secrets, so Axio will not stage it.";
const INDEX: &str = "Git could not read the index.";
const SHARED: &str = "The index has a file and a folder at this same path. Stage or unstage \
                      the other one first.";
const STALE: &str = "This file changed since the review. Refresh Changes and try again.";
const UNSURE: &str = "Git finished, but the file or index changed at the same time. Refresh \
                      Changes and check what is staged.";

// Git's in-memory index flags, as printed by ls-files --debug.
const UNWATCHED: u32 = 0x4000_8000; // skip-worktree and assume-unchanged
const INTENT: u32 = 0x2000_0000; // intent-to-add

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Stage,
    Unstage,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Plan {
    pub path: String,
    pub action: Action,
    /// Something is already staged and the working copy differs from it.
    /// Either action drops that staged version.
    pub partial: bool,
    state: State,
}
#[derive(Clone, Debug, Eq, PartialEq)]
struct Object {
    mode: String,
    oid: String,
}
// Everything the user's decision relied on.
#[derive(Clone, Debug, Eq, PartialEq)]
struct State {
    root: PathBuf,
    branch: String,
    repository: String,
    prefix: String,
    /// Commit ID, or empty before the first commit.
    head: String,
    saved: Option<Object>,
    staged: Option<Object>,
    /// The index holds only the name, from git add --intent-to-add.
    intent: bool,
    /// Content fingerprint and executable bit, or None once deleted.
    working: Option<(String, bool)>,
}
struct Found {
    state: State,
    side: Side,
    differs: bool,
}

/// `data` says where Axio keeps its own files, which are never staged. It is
/// asked right at that check. If it gives nothing, nothing here keeps them out.
pub fn prepare(
    root: &Path,
    path: &str,
    action: Action,
    data: &dyn Fn() -> Option<PathBuf>,
) -> Result<Plan, String> {
    let Found {
        state,
        side,
        differs,
    } = inspect(root, path)?;
    let staged = state.intent || state.staged != state.saved;
    match action {
        Action::Unstage if !staged => {
            return Err("Nothing is staged for this file.".into());
        }
        Action::Stage if !differs => {
            return Err("This file has no unstaged changes.".into());
        }
        Action::Stage => stageable(&state, path, &side, data)?,
        Action::Unstage => {}
    }
    Ok(Plan {
        path: path.to_owned(),
        action,
        partial: staged && !state.intent && differs,
        state,
    })
}

pub fn apply(
    plan: &Plan,
    data: &dyn Fn() -> Option<PathBuf>,
    own: &dyn Fn(&Path) -> Own,
) -> Result<(), String> {
    let Plan {
        path,
        action,
        state,
        ..
    } = plan;
    if prepare(&state.root, path, *action, data)? != *plan {
        return Err(STALE.into());
    }
    let run = |args: &[&str]| write::run(&state.root, args, None, own);
    // update-index takes exact names. Unlike add and reset it never enters a
    // folder, and without --replace it never drops an entry that conflicts.
    match (action, &state.saved, &state.working) {
        (Action::Stage, _, Some(_)) => {
            if state.staged.is_none() {
                // Only the normal configuration knows a personal ignore file.
                // The writer already sets --literal-pathspecs.
                run(&["add", "--dry-run", "--", path]).map_err(
                    |_| "Git would not add this file. Check your ignore rules and sparse checkout.",
                )?;
            }
            run(&["update-index", "--add", "--", path])?;
        }
        (Action::Unstage, Some(Object { mode, oid }), _) => {
            // This form names the entry from the top of the repository.
            let entry = format!("{mode},{oid},{}{path}", state.prefix);
            run(&["update-index", "--add", "--cacheinfo", &entry])?;
        }
        // Removes the entry only. The working copy stays as it is.
        _ => run(&["update-index", "--force-remove", "--", path])?,
    }
    let now = inspect(&state.root, path).map_err(|_| UNSURE)?.state;
    let done = match action {
        Action::Stage => {
            now.working == state.working && now.staged.is_some() == state.working.is_some()
        }
        Action::Unstage => now.staged == state.saved,
    };
    if done && !now.intent && now.head == state.head && now.branch == state.branch {
        Ok(())
    } else {
        Err(UNSURE.into())
    }
}

fn stageable(
    state: &State,
    path: &str,
    side: &Side,
    data: &dyn Fn() -> Option<PathBuf>,
) -> Result<(), String> {
    let screen = |before: &str, after: &str| {
        super::commit::screen_text(path, before, after)
            .map_err(|why| format!("This file {why}, so Axio will not stage it."))
    };
    let text = super::text(side).ok_or(TEXT)?;
    let private = data().is_some_and(|d| state.root.join(path).starts_with(d));
    if private || axio_files::secrets::sensitive_name(path) {
        return Err(SECRET.into());
    }
    if let Some(entry) = &state.staged {
        let before = git(
            &state.root,
            &["cat-file", "blob", &entry.oid],
            None,
            super::LIMIT,
            Instant::now() + TIME,
        )?;
        let previous = std::str::from_utf8(&before.out)
            .ok()
            .filter(|s| before.ok && !before.capped && !s.contains('\0'))
            .ok_or(TEXT)?;
        screen(previous, text)?;
    } else {
        if axio_files::secrets::sensitive(&format!("f:{path}"), text) {
            return Err(SECRET.into());
        }
        screen("", text)?;
    }
    if state.staged.is_none() {
        let only = literal(path);
        let args = [
            "ls-files",
            "--others",
            "--exclude-standard",
            "-z",
            "--",
            &only,
        ];
        let run = git(&state.root, &args, None, LISTING, Instant::now() + TIME)?;
        if !run.ok || run.out.strip_suffix(b"\0") != Some(path.as_bytes()) {
            return Err("Git ignores this file, so Axio will not stage it.".into());
        }
    }
    Ok(())
}

fn literal(path: &str) -> String {
    format!(":(literal){path}")
}

fn inspect(root: &Path, path: &str) -> Result<Found, &'static str> {
    let deadline = Instant::now() + TIME;
    let name = Path::new(path);
    if !visible(name)
        || relative_name(name) != path
        || !axio_protocol::review_text::visible(path, false)
    {
        return Err(KIND);
    }
    let root = root
        .canonicalize()
        .ok()
        .filter(|r| r.is_dir())
        .ok_or("The project folder is not available.")?;
    super::storage::owned_storage(&root, false, deadline)?;
    let query = |args: &[&str], input: Option<Vec<u8>>| -> Result<Option<String>, &'static str> {
        let run = git(&root, args, input, LISTING, deadline)?;
        if !run.ok || run.capped {
            return Ok(None);
        }
        Ok(String::from_utf8(run.out).ok())
    };

    let file = root.join(path);
    let linked = |p: &Path| {
        root.join(p)
            .symlink_metadata()
            .is_ok_and(|m| !axio_files::disk::plain(&m))
    };
    if name.ancestors().any(linked) {
        return Err(KIND);
    }
    let side = super::read(&root, path);
    let meta = file.symlink_metadata();
    let working = match (&side, &meta) {
        (Side::Bytes(data), Ok(m)) => Some((axio_files::digest::fingerprint(data), executable(m))),
        (Side::Large(size), Ok(m)) => {
            Some((format!("{size} {:?}", m.modified().ok()), executable(m)))
        }
        // An unreadable folder must not look like a deletion.
        (Side::Missing, Ok(m)) if m.is_dir() => None,
        (Side::Missing, Err(e))
            if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) =>
        {
            None
        }
        _ => return Err(KIND),
    };

    let args = [
        "rev-parse",
        "--is-inside-work-tree",
        "--absolute-git-dir",
        "--show-prefix",
        "--git-path",
        "index",
    ];
    let place = query(&args, None)?.unwrap_or_default();
    let place: Vec<&str> = place.lines().collect();
    let ["true", repository, prefix, index] = place[..] else {
        return Err("This project is not a Git working tree.");
    };
    let (branch, head) = write::head(&root, deadline)?;
    let only = literal(path);
    let mut saved = None;
    if !head.is_empty() {
        let tree = query(&["ls-tree", "-z", &head, "--", &only], None)?
            .ok_or("Git could not read the last commit.")?;
        saved = tree
            .split_terminator('\0')
            .filter_map(|record| record.split_once('\t'))
            .find(|(meta, p)| *p == path && !meta.starts_with("040000"))
            .and_then(|(meta, _)| object(meta, 2));
    }

    let list = query(&["ls-files", "-s", "-z", "--debug", "--", &only], None)?.ok_or(INDEX)?;
    let (mut staged, mut intent, mut clean) = (None, false, false);
    if let Some((record, details)) = list.split_once('\0') {
        let (meta, found) = record.split_once('\t').ok_or(INDEX)?;
        if found != path {
            return Err(SHARED);
        }
        if !meta.ends_with(" 0") {
            return Err("Resolve the merge conflict in this file first.");
        }
        let flags = details
            .split_once("flags: ")
            .and_then(|(_, f)| u32::from_str_radix(f.split_whitespace().next()?, 16).ok())
            .ok_or(INDEX)?;
        if flags & UNWATCHED != 0 {
            return Err("Git is set to ignore changes to this file.");
        }
        intent = flags & INTENT != 0;
        let entry = object(meta, 1).ok_or(INDEX)?;
        let stat = Entry {
            mode: entry.mode.clone(),
            oid: entry.oid.clone(),
            size: None,
            stat: super::stat(details),
        };
        clean = super::clean(&root, path, &stat, written(&root.join(index)));
        staged = Some(entry);
    } else {
        let folders: String = name
            .ancestors()
            .skip(1)
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| format!(":0:./{}\n", relative_name(p)))
            .collect();
        if !folders.is_empty() {
            let check = query(&["cat-file", "--batch-check"], Some(folders.into_bytes()))?;
            if !check.ok_or(INDEX)?.lines().all(|l| l.ends_with(" missing")) {
                return Err(SHARED);
            }
        }
    }
    let entries = [&saved, &staged];
    if !entries
        .into_iter()
        .flatten()
        .all(|o| super::regular(&o.mode))
    {
        return Err(KIND);
    }

    let differs = match (&staged, &working) {
        (None, None) => false,
        (Some(entry), Some((_, executable))) => {
            intent
                || !clean
                    && (cfg!(unix) && *executable != (entry.mode == "100755")
                        || match &side {
                            Side::Bytes(data) => {
                                // Without a path, hash-object applies no filter.
                                let different = |bytes| -> Result<bool, &'static str> {
                                    let hash = query(&["hash-object", "--stdin"], Some(bytes))?;
                                    Ok(hash.ok_or("Git could not compare this file.")?.trim_end()
                                        != entry.oid)
                                };
                                different(data.clone())?
                                    && match super::text(&side) {
                                        Some(s)
                                            if s.contains("\r\n")
                                                && super::converted(&root, [path], deadline)?
                                                    .contains(path) =>
                                        {
                                            different(s.replace("\r\n", "\n").into_bytes())?
                                        }
                                        _ => true,
                                    }
                            }
                            _ => true,
                        })
        }
        _ => true,
    };
    let state = State {
        repository: repository.to_owned(),
        prefix: prefix.to_owned(),
        branch,
        head,
        root,
        saved,
        staged,
        intent,
        working,
    };
    Ok(Found {
        state,
        side,
        differs,
    })
}

// A listing starts with the mode and has the object ID in a later column.
fn object(meta: &str, column: usize) -> Option<Object> {
    let mut parts = meta.split(' ');
    Some(Object {
        mode: parts.next()?.to_owned(),
        oid: parts.nth(column - 1)?.to_owned(),
    })
}

#[cfg(unix)]
fn executable(meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    meta.mode() & 0o100 != 0
}
#[cfg(windows)]
fn executable(_meta: &std::fs::Metadata) -> bool {
    false
}
#[cfg(unix)]
fn written(index: &Path) -> Option<(i64, i64)> {
    use std::os::unix::fs::MetadataExt;
    let meta = index.metadata().ok()?;
    Some((meta.mtime(), meta.mtime_nsec()))
}
#[cfg(windows)]
fn written(_index: &Path) -> Option<(i64, i64)> {
    None
}

#[cfg(test)]
mod tests {
    use super::Action::{Stage, Unstage};
    use super::*;
    use crate::changes::tests::plain;
    use std::fs;
    use std::path::PathBuf;

    // Nothing of Axio's own and nothing of the person who runs the tests.
    fn prepare(root: &Path, path: &str, action: Action) -> Result<Plan, String> {
        super::prepare(root, path, action, &|| None)
    }
    fn apply(plan: &Plan) -> Result<(), String> {
        super::apply(plan, &|| None, &|_| Own::default())
    }

    struct Repo(PathBuf);
    impl Drop for Repo {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    impl Repo {
        fn new() -> Repo {
            static ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "axio-stage-{}-{}",
                std::process::id(),
                ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            let repo = Repo(path.canonicalize().unwrap());
            repo.git(&["init", "-q", "--template=", "-b", "main"]);
            // Writes use the normal Git configuration. Pin what a personal
            // one could change in these fixtures.
            for (key, value) in [
                ("core.autocrlf", "false"),
                ("core.fsmonitor", "false"),
                ("core.hooksPath", "hooks"),
            ] {
                repo.git(&["config", key, value]);
            }
            repo
        }
        fn git(&self, args: &[&str]) -> String {
            let out = super::super::git_command()
                .current_dir(&self.0)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .args(["-c", "user.name=Test"])
                .args(["-c", "user.email=test@example.invalid"])
                .args(["-c", "commit.gpgsign=false"])
                .args(args)
                .output()
                .unwrap();
            assert!(out.status.success(), "{args:?}: {out:?}");
            String::from_utf8(out.stdout).unwrap().trim_end().to_owned()
        }
        fn write(&self, name: &str, text: &str) {
            let path = self.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        fn read(&self, name: &str) -> String {
            fs::read_to_string(self.0.join(name)).unwrap()
        }
        fn remove(&self, name: &str) {
            fs::remove_file(self.0.join(name)).unwrap();
        }
        fn commit(&self) {
            self.git(&["add", "-A"]);
            self.git(&["commit", "-q", "-m", "fixture"]);
        }
        fn staged(&self, name: &str) -> String {
            self.git(&["cat-file", "blob", &format!(":0:{name}")])
        }
        fn index(&self) -> Vec<u8> {
            fs::read(self.0.join(".git/index")).unwrap_or_default()
        }
        // Every entry except one, which no action may touch.
        fn others(&self, name: &str) -> Vec<String> {
            self.git(&["ls-files", "-s", "-v", "-z"])
                .split_terminator('\0')
                .filter(|l| l.split_once('\t').unwrap().1 != name)
                .map(str::to_owned)
                .collect()
        }
        fn status(&self, name: &str) -> String {
            self.git(&["--literal-pathspecs", "status", "--short", "--", name])
        }
        fn plan(&self, name: &str, action: Action) -> Result<Plan, String> {
            let before = self.index();
            let plan = prepare(&self.0, name, action);
            assert_eq!(self.index(), before, "preparing changed the index");
            plan
        }
        fn run(&self, name: &str, action: Action) -> Plan {
            let others = self.others(name);
            let plan = self.plan(name, action).unwrap();
            assert_eq!((plan.path.as_str(), plan.action), (name, action));
            apply(&plan).unwrap();
            assert_eq!(self.others(name), others);
            plan
        }
        fn refuse(&self, name: &str, action: Action) -> String {
            self.plan(name, action).unwrap_err()
        }
    }

    #[test]
    fn stages_and_unstages_one_file_without_touching_other_entries() {
        let repo = Repo::new();
        repo.write("plan", "one\n");
        repo.write("other", "one\n");
        repo.write("gone", "one\n");
        repo.commit();
        repo.write("other", "staged\n");
        repo.git(&["add", "other"]);
        repo.write("other", "local\n");
        repo.write("plan", "two\n");
        repo.remove("gone");

        assert!(!repo.run("plan", Stage).partial);
        assert_eq!(repo.status("plan"), "M  plan");
        assert_eq!(repo.staged("plan"), "two");
        assert!(repo.refuse("plan", Stage).contains("no unstaged"));

        assert!(!repo.run("gone", Stage).partial);
        assert_eq!(repo.status("gone"), "D  gone");
        assert!(!repo.run("gone", Unstage).partial);
        assert_eq!(repo.status("gone"), " D gone");
        assert!(!repo.0.join("gone").exists());

        assert!(!repo.run("plan", Unstage).partial);
        assert_eq!(repo.status("plan"), " M plan");
        assert_eq!(repo.read("plan"), "two\n");
        assert!(repo.refuse("plan", Unstage).contains("Nothing is staged"));
        assert_eq!(repo.staged("other"), "staged");
        assert_eq!(repo.read("other"), "local\n");
    }

    #[test]
    fn reports_partly_staged_files_for_both_actions() {
        let repo = Repo::new();
        repo.write("plan", "one\n");
        repo.commit();
        repo.write("plan", "two\n");
        repo.git(&["add", "plan"]);
        repo.write("plan", "three\n");
        assert!(repo.plan("plan", Unstage).unwrap().partial);
        assert!(repo.run("plan", Stage).partial);
        assert_eq!(repo.staged("plan"), "three");
        repo.remove("plan");
        assert!(repo.plan("plan", Stage).unwrap().partial);
        assert!(repo.run("plan", Unstage).partial);
        assert_eq!(repo.staged("plan"), "one");
        assert!(!repo.0.join("plan").exists());
        // A new file kept on disk after its deletion was staged.
        repo.git(&["rm", "-q", "--cached", "plan"]);
        repo.write("plan", "back\n");
        assert!(repo.run("plan", Stage).partial);
        assert_eq!(repo.staged("plan"), "back");
    }

    #[test]
    fn handles_new_files_before_and_after_the_first_commit() {
        let repo = Repo::new();
        repo.write("docs/new file.txt", "one\n");
        repo.write("beside", "one\n");
        assert!(!repo.run("docs/new file.txt", Stage).partial);
        assert_eq!(repo.git(&["ls-files"]), "docs/new file.txt");
        repo.run("beside", Stage);
        repo.write("beside", "two\n");
        assert!(repo.run("beside", Unstage).partial);
        assert_eq!(repo.git(&["ls-files"]), "docs/new file.txt");
        assert_eq!(repo.read("beside"), "two\n");
        repo.git(&["commit", "-q", "-m", "first"]);
        repo.run("beside", Stage);
        repo.run("beside", Unstage);
        assert_eq!(repo.status("beside"), "?? beside");

        // Git only records the name of a file added with --intent-to-add.
        repo.git(&["add", "-N", "beside"]);
        assert!(!repo.run("beside", Stage).partial);
        assert_eq!(repo.staged("beside"), "two");
        repo.write("empty", "");
        repo.git(&["add", "-N", "empty"]);
        assert!(!repo.run("empty", Unstage).partial);
        assert_eq!(repo.status("empty"), "?? empty");
        repo.git(&["add", "-N", "empty"]);
        repo.run("empty", Stage);
        assert_eq!(repo.status("empty"), "A  empty");
    }

    #[test]
    fn treats_every_path_literally() {
        let repo = Repo::new();
        let mut names = vec!["[ab]", "-n", "--all", "a, b", "sub/[ab]", "の ノート"];
        if cfg!(unix) {
            names.extend(["*", ":(top)a", ":a", "a\\b", "\"a\""]);
        }
        for name in ["a", "b", "n", "sub/a"].iter().chain(&names) {
            repo.write(name, "one\n");
        }
        repo.commit();
        for name in ["a", "b", "n", "sub/a", "sub/new"].iter().chain(&names) {
            repo.write(name, "two\n");
        }
        for name in names {
            repo.run(name, Stage);
            assert_eq!(repo.staged(name), "two", "{name}");
            repo.run(name, Unstage);
            assert_eq!(repo.staged(name), "one", "{name}");
            repo.remove(name);
            repo.run(name, Stage);
            repo.run(name, Unstage);
            assert_eq!(repo.staged(name), "one", "{name}");
        }
        for name in [
            "", ".", "..", "sub", "sub/", "./a", "sub/./a", "sub//a", "../a",
        ] {
            for action in [Stage, Unstage] {
                repo.refuse(name, action);
            }
        }
        repo.refuse(repo.0.join("a").to_str().unwrap(), Stage);
    }

    #[test]
    fn works_from_a_folder_inside_the_repository() {
        let repo = Repo::new();
        repo.write("app/plan", "one\n");
        repo.write("plan", "one\n");
        repo.commit();
        repo.write("app/plan", "two\n");
        repo.write("plan", "two\n");
        let app = repo.0.join("app");
        apply(&prepare(&app, "plan", Stage).unwrap()).unwrap();
        assert_eq!(repo.git(&["diff", "--cached", "--name-only"]), "app/plan");
        apply(&prepare(&app, "plan", Unstage).unwrap()).unwrap();
        assert_eq!(repo.git(&["diff", "--cached", "--name-only"]), "");
        assert_eq!(repo.git(&["ls-files"]), "app/plan\nplan");
        assert!(prepare(&app, "../plan", Stage).is_err());
    }

    #[test]
    fn refuses_files_that_cannot_be_reviewed_or_may_hold_secrets() {
        let repo = Repo::new();
        repo.write("notes", "one\n");
        repo.write("secrets.json", "one\n");
        repo.commit();
        repo.write("notes", "password = hunter\n");
        repo.write("secrets.json", "two\n");
        for name in ["notes", "secrets.json"] {
            assert!(repo.refuse(name, Stage).contains("secrets"), "{name}");
            repo.git(&["add", name]);
            repo.run(name, Unstage);
            assert_eq!(repo.staged(name), "one");
        }
        repo.write(".hidden", "one\n");
        repo.write("logs/a", "one\n");
        repo.write(".gitignore", "logs\n");
        repo.write("binary", "a\0b");
        repo.write("large", &"x\n".repeat(super::super::LIMIT));
        for name in [".hidden", "logs/a", "binary", "large"] {
            repo.refuse(name, Stage);
        }
        for name in ["binary", "large"] {
            repo.git(&["add", name]);
            repo.run(name, Unstage);
            assert_eq!(repo.status(name), format!("?? {name}"));
        }
        for flag in ["skip-worktree", "assume-unchanged"] {
            repo.git(&["update-index", &format!("--{flag}"), "notes"]);
            assert!(repo.refuse("notes", Stage).contains("ignore changes"));
            repo.git(&["update-index", &format!("--no-{flag}"), "notes"]);
        }
        assert!(prepare(&repo.0.join("missing"), "notes", Stage).is_err());
    }

    #[test]
    fn refuses_unmerged_files_but_not_their_neighbours() {
        let repo = Repo::new();
        repo.write("plan", "one\n");
        repo.write("other", "one\n");
        repo.commit();
        let blob = repo.git(&["rev-parse", "HEAD:plan"]);
        repo.git(&["rm", "-q", "--cached", "plan"]);
        for stage in ["1", "2", "3"] {
            let line = format!("100644 {blob} {stage}\tplan");
            let file = repo.0.join("entry");
            fs::write(&file, line + "\n").unwrap();
            let done = super::super::git_command()
                .current_dir(&repo.0)
                .args(["update-index", "--index-info"])
                .stdin(fs::File::open(&file).unwrap())
                .status()
                .unwrap();
            assert!(done.success());
        }
        repo.write("other", "two\n");
        for action in [Stage, Unstage] {
            assert!(repo.refuse("plan", action).contains("merge conflict"));
        }
        repo.run("other", Stage);
        assert_eq!(repo.git(&["ls-files", "-u"]).lines().count(), 3);
    }

    #[test]
    fn a_plan_expires_when_the_file_index_or_commit_changes() {
        let repo = Repo::new();
        repo.write("plan", "one\n");
        repo.commit();
        repo.write("plan", "two\n");
        let expired = |plan: &Plan| {
            let index = repo.index();
            assert!(apply(plan).unwrap_err().contains("changed"));
            assert_eq!(repo.index(), index);
        };
        let plan = repo.plan("plan", Stage).unwrap();
        repo.write("plan", "three\n");
        expired(&plan);
        repo.remove("plan");
        expired(&plan);
        repo.write("plan", "two\n");
        assert_eq!(repo.plan("plan", Stage).unwrap(), plan);

        repo.write("plan", "staged\n");
        repo.git(&["add", "plan"]);
        repo.write("plan", "two\n");
        expired(&plan);
        let unstage = repo.plan("plan", Unstage).unwrap();
        repo.git(&["commit", "-q", "--allow-empty", "--only", "-m", "next"]);
        expired(&unstage);

        // Staging another file does not affect what was confirmed.
        let plan = repo.plan("plan", Stage).unwrap();
        repo.write("other", "one\n");
        repo.git(&["add", "other"]);
        apply(&plan).unwrap();
        assert_eq!(repo.staged("plan"), "two");
        assert_eq!(repo.staged("other"), "one");
        let index = repo.index();
        assert!(apply(&plan).is_err());
        assert_eq!(repo.index(), index);
    }

    #[test]
    fn never_replaces_entries_that_share_the_path_or_breaks_a_lock() {
        let repo = Repo::new();
        repo.write("a", "one\n");
        repo.write("d/b", "one\n");
        repo.commit();
        repo.remove("a");
        repo.write("a/b", "two\n");
        fs::remove_dir_all(repo.0.join("d")).unwrap();
        repo.write("d", "two\n");
        for name in ["a/b", "d"] {
            let index = repo.index();
            let done = prepare(&repo.0, name, Stage).and_then(|plan| apply(&plan));
            assert!(done.is_err(), "{name}");
            assert_eq!(repo.index(), index);
        }
        // Staging the removed file first makes room, as Git asks.
        repo.run("d/b", Stage);
        repo.run("d", Stage);
        assert!(repo.refuse("d/b", Unstage).contains("same path"));

        repo.write("free", "one\n");
        let plan = repo.plan("free", Stage).unwrap();
        repo.write(".git/index.lock", "");
        let index = repo.index();
        assert!(apply(&plan).is_err());
        assert_eq!(repo.index(), index);
        assert!(repo.0.join(".git/index.lock").exists());
    }

    #[cfg(unix)]
    fn script(repo: &Repo, name: &str, text: &str) {
        use std::os::unix::fs::PermissionsExt;
        repo.write(name, text);
        fs::set_permissions(repo.0.join(name), fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn refuses_links_and_keeps_the_executable_bit() {
        use std::os::unix::fs::symlink;
        let repo = Repo::new();
        repo.write("plan", "one\n");
        repo.write("dir/a", "one\n");
        repo.write("dir/b", "one\n");
        symlink("plan", repo.0.join("link")).unwrap();
        repo.commit();
        repo.remove("link");
        for action in [Stage, Unstage] {
            assert!(repo.refuse("link", action).contains("regular"));
        }
        fs::rename(repo.0.join("dir"), repo.0.join("moved")).unwrap();
        repo.remove("moved/b");
        symlink("moved", repo.0.join("dir")).unwrap();
        repo.write("source", "one\n");
        fs::hard_link(repo.0.join("source"), repo.0.join("hard")).unwrap();
        repo.remove("plan");
        symlink("source", repo.0.join("plan")).unwrap();
        for name in ["dir/a", "dir/b", "dir", "hard", "plan"] {
            assert!(repo.refuse(name, Stage).contains("regular"), "{name}");
        }
        script(&repo, "tool", "echo\n");
        repo.run("tool", Stage);
        assert!(repo.git(&["ls-files", "-s", "tool"]).starts_with("100755"));
        repo.git(&["commit", "-q", "-m", "tool"]);
        repo.write("tool", "echo two\n");
        repo.run("tool", Stage);
        repo.run("tool", Unstage);
        assert!(repo.git(&["ls-files", "-s", "tool"]).starts_with("100755"));
    }

    #[cfg(unix)]
    #[test]
    fn an_unreadable_folder_is_not_a_deletion() {
        use std::os::unix::fs::PermissionsExt;
        let repo = Repo::new();
        repo.write("dir/a", "one\n");
        repo.commit();
        let mode = |bits| fs::Permissions::from_mode(bits);
        fs::set_permissions(repo.0.join("dir"), mode(0o000)).unwrap();
        let plan = prepare(&repo.0, "dir/a", Stage);
        fs::set_permissions(repo.0.join("dir"), mode(0o755)).unwrap();
        assert!(plan.is_err());
    }

    #[cfg(unix)]
    #[test]
    fn filters_and_hooks_run_only_when_applying() {
        let repo = Repo::new();
        repo.write("plan", "one\n");
        repo.write(".gitattributes", "plan filter=mark\n");
        repo.commit();
        script(
            &repo,
            "hooks/post-index-change",
            "#!/bin/sh\n: > hook.log\n",
        );
        let clean = "sh -c ': > filter.log; tr a-z A-Z'";
        repo.git(&["config", "filter.mark.clean", clean]);
        repo.write("plan", "two\n");
        let ran = |name: &str| repo.0.join(name).exists();
        let plan = repo.plan("plan", Stage).unwrap();
        assert!(!ran("filter.log") && !ran("hook.log"));
        // A file saved in the same instant as the index always looks changed.
        std::thread::sleep(std::time::Duration::from_millis(20));
        apply(&plan).unwrap();
        assert!(ran("filter.log") && ran("hook.log"));
        assert_eq!(repo.staged("plan"), "TWO");
        assert_eq!(repo.read("plan"), "two\n");
        repo.remove("filter.log");
        assert!(repo.refuse("plan", Stage).contains("no unstaged"));
        assert!(!repo.plan("plan", Unstage).unwrap().partial);
        assert!(!ran("filter.log"));

        // Saved again while Git was reading it, so do not report success.
        let clean = "sh -c 'cat; echo later > plan'";
        repo.git(&["config", "filter.mark.clean", clean]);
        repo.write("plan", "again\n");
        let plan = repo.plan("plan", Stage).unwrap();
        assert!(apply(&plan).unwrap_err().contains("same time"));
        assert_eq!(repo.read("plan"), "later\n");
        assert_eq!(repo.staged("plan"), "again");

        // A required filter that fails leaves the index alone.
        repo.git(&["config", "filter.mark.clean", "false"]);
        repo.git(&["config", "filter.mark.required", "true"]);
        repo.write("plan", "three\n");
        let plan = repo.plan("plan", Stage).unwrap();
        assert!(apply(&plan).is_err());
        assert_eq!(repo.staged("plan"), "again");
    }

    #[test]
    fn a_branch_switch_at_the_same_commit_expires_a_plan() {
        let repo = Repo::new();
        repo.write("plan", "old\n");
        repo.commit();
        repo.write("plan", "updated\n");
        let plan = repo.plan("plan", Stage).unwrap();
        repo.git(&["switch", "-c", "different"]);
        assert!(apply(&plan).is_err());
        assert_eq!(repo.staged("plan"), "old");
    }

    #[test]
    fn a_broken_branch_is_not_an_unborn_branch() {
        let repo = Repo::new();
        repo.write("plan", "staged\n");
        repo.git(&["add", "plan"]);
        let branch = repo.0.join(".git/refs/heads/main");
        fs::write(branch, "broken\n").unwrap();
        assert!(repo.plan("plan", Unstage).is_err());
        assert_eq!(repo.staged("plan"), "staged");
    }
    #[test]
    fn rejects_hidden_formatting_in_a_path() {
        let repo = Repo::new();
        let file = "a\u{202e}b";
        repo.write(file, "review me\n");
        assert!(repo.plan(file, Stage).is_err());
    }

    #[test]
    fn stage_a_real_edit_when_an_unchanged_line_looks_private() {
        let repo = Repo::new();
        repo.write("plan", "password = hunter2\n1\n2\n3\n4\n");
        repo.commit();
        repo.write("plan", "password = hunter2\n1\n2\n3\n5\n");
        repo.run("plan", Stage);
        repo.write("plan", "password = hunter2\n1\n2\n3\npassword = changeMe\n");
        assert!(repo.refuse("plan", Stage).contains("credential"));
    }

    #[test]
    fn git_line_endings_do_not_make_stageable_edits() {
        let repo = Repo::new();
        repo.git(&["config", "core.autocrlf", "true"]);
        repo.write("plan", "original\n");
        repo.commit();
        repo.write("plan", "original\r\n");
        assert!(repo.plan("plan", Stage).is_err());
        let snap = super::super::inspect_scope(&repo.0, super::super::Scope::Unstaged).unwrap();
        assert!(snap.files.is_empty());
        repo.write("plan", "updated\r\n");
        repo.run("plan", Stage);
        repo.write("plan", "updated\r\n");
        assert!(!repo.plan("plan", Unstage).unwrap().partial);
    }

    #[test]
    fn replacing_a_tracked_file_with_a_folder_stages_only_the_deletion() {
        let repo = Repo::new();
        repo.write("a", "one\n");
        repo.commit();
        repo.remove("a");
        repo.write("a/b", "child\n");
        repo.run("a", Stage);
        assert!(repo.git(&["ls-files"]).is_empty());
        repo.run("a/b", Stage);
        assert_eq!(repo.git(&["ls-files"]), "a/b");
    }

    #[test]
    fn asks_for_the_data_folder_at_its_check_and_again_before_writing() {
        let repo = Repo::new();
        let never = || -> Option<PathBuf> { panic!("asked before anything needs it") };
        repo.write("plan", "one\n");
        assert!(super::prepare(&repo.0, "../plan", Stage, &never).is_err());
        assert!(super::prepare(&repo.0, "plan", Unstage, &never).is_err());
        let nothing = |_: &Path| Own::default();
        let plan = super::prepare(&repo.0, "plan", Stage, &|| None).unwrap();
        // The folder can change while a person reads the question.
        let moved = || Some(repo.0.clone());
        let refused = super::apply(&plan, &moved, &nothing).unwrap_err();
        assert!(refused.contains("secrets"), "{refused}");
        assert_eq!(repo.git(&["ls-files"]), "");
        super::apply(&plan, &|| None, &nothing).unwrap();
        let plan = super::prepare(&repo.0, "plan", Unstage, &never).unwrap();
        super::apply(&plan, &never, &nothing).unwrap();
        assert_eq!(repo.git(&["ls-files"]), "");
    }

    #[test]
    fn a_personal_ignore_file_and_axios_own_folder_are_kept_out() {
        let (repo, home) = (Repo::new(), Repo::new());
        repo.write("personal.txt", "one\n");
        repo.write("state/history.txt", "one\n");
        home.write(".config/git/ignore", "personal.txt\n");
        let own = |_: &Path| Own {
            folders: vec![("HOME", plain(&home.0))],
            ..Own::default()
        };
        let plan = repo.plan("personal.txt", Stage).unwrap();
        let refused = super::apply(&plan, &|| None, &own).unwrap_err();
        assert!(refused.contains("ignore"), "{refused}");

        let name = "state/history.txt";
        let data = || Some(repo.0.join("state"));
        let refused = super::prepare(&repo.0, name, Stage, &data).unwrap_err();
        assert!(refused.contains("secrets"), "{refused}");
        let plan = repo.plan(name, Stage).unwrap();
        assert!(super::apply(&plan, &data, &own).is_err());
        assert_eq!(repo.git(&["ls-files"]), "");
        super::apply(&plan, &|| None, &own).unwrap();
        assert_eq!(repo.git(&["ls-files"]), name);
    }
}
