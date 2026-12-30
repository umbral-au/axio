//! Commits the staged changes a user has reviewed and confirmed. `prepare`
//! only reads. `apply` checks the whole plan again before Git runs once.
//!
//! Git takes its own lock after that last check, so another program can still
//! change the index or branch in between, and a hook may stage more. `apply`
//! compares the new commit with the plan and reports a difference. It never
//! undoes a commit.
use super::storage::same;
use super::write::Own;
use super::{BUDGET, FILES, LIMIT, LISTING, PATCHES, Side, TIME, git};
use axio_protocol::review_text;
use std::path::{Path, PathBuf};
use std::time::Instant;

const SUBJECT: usize = 200;
const COMMIT: [&str; 4] = ["commit", "--quiet", "--cleanup=verbatim", "--file=-"];
// Name every staged entry, whatever the project's settings leave out. Git
// commits nothing for a file marked with `add -N`, so neither does the plan.
const RAW: [&str; 6] = [
    "--raw",
    "-z",
    "--no-abbrev",
    "--no-renames",
    "--ignore-submodules=none",
    "--ita-invisible-in-index",
];
const UNFINISHED: [&str; 9] = [
    "MERGE_HEAD",
    "CHERRY_PICK_HEAD",
    "REVERT_HEAD",
    "MERGE_MSG",
    "SQUASH_MSG",
    "BISECT_LOG",
    "rebase-merge",
    "rebase-apply",
    "sequencer",
];

const FOLDER: &str = "Open the top folder of a Git working tree to commit.";
const LINKED: &str = "This repository keeps its data behind links. Commit in a terminal.";
const UNREAD: &str = "Git could not read the staged changes.";
// Reasons that follow the name of a file.
const CONFLICT: &str = "still has merge conflicts";
const UNSHOWN: &str = "can’t be shown in full as text";
const INVISIBLE: &str = "adds hidden characters";
const SECRET: &str = "may add secrets or credentials";
const CHANGED: &str = "The staged changes, branch or author changed. Review them again.";
const UNSURE: &str = "Axio could not check the result. Run git log before you try again.";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Plan {
    pub branch: String,
    pub author: String,
    pub message: String,
    /// Every path the commit changes, in Git's order.
    pub paths: Vec<String>,
    root: PathBuf,
    /// Full commit ID, or empty before the first commit.
    head: String,
    /// Modes and object IDs of each change from `head`, so equal text means
    /// an equal tree.
    staged: String,
}

pub fn prepare(root: &Path, message: &str, own: &dyn Fn(&Path) -> Own) -> Result<Plan, String> {
    let deadline = Instant::now() + TIME;
    if message.chars().count() > SUBJECT
        || !review_text::note(message)
        || axio_files::secrets::sensitive("prompt", message)
    {
        return Err(
            "Use one visible line of up to 200 characters, without credentials, as the message."
                .into(),
        );
    }
    let root = root.canonicalize().map_err(|_| FOLDER)?;
    let (admin, common) = super::storage::owned_storage(&root, true, deadline)?;
    let (branch, head) = super::write::head(&root, deadline)?;
    if branch.is_empty() {
        return Err("Switch to a branch before you commit.".into());
    }
    let name = format!("refs/heads/{branch}");
    if !["HEAD", "index"].iter().all(|n| direct(&admin, n))
        || !["objects", "refs/heads", &name]
            .iter()
            .all(|n| direct(&common, n))
    {
        return Err(LINKED.into());
    }
    let exists = |path: PathBuf| path.symlink_metadata().is_ok();
    if UNFINISHED.iter().any(|n| exists(admin.join(n))) {
        return Err("Finish or cancel the current Git operation before you commit.".into());
    }
    if ["index.lock", "HEAD.lock"]
        .iter()
        .any(|n| exists(admin.join(n)))
        || exists(common.join(format!("{name}.lock")))
    {
        return Err(
            "Another program is changing this repository. Try again when it finishes.".into(),
        );
    }
    let base = base(&root, &head, deadline)?;
    let staged = raw(&root, &["diff-index", "--cached"], &[&base], deadline)?;
    let paths = screen(&root, &staged, deadline)?;
    let author = super::write::identity(&root, own)?;
    if !review_text::visible(&author, false) {
        return Err("Set a visible Git name and email before you commit.".into());
    }
    Ok(Plan {
        branch,
        author,
        message: message.to_owned(),
        paths,
        root,
        head,
        staged,
    })
}

/// Creates the commit. An error can also mean that Git made a commit which
/// needs a look, and then says so.
pub fn apply(plan: &Plan, own: &dyn Fn(&Path) -> Own) -> Result<(), String> {
    if prepare(&plan.root, &plan.message, own)? != *plan {
        return Err(CHANGED.into());
    }
    let input = format!("{}\n", plan.message);
    let run = super::write::run(&plan.root, &COMMIT, Some(input.as_bytes()), own);
    if committed(plan)? {
        run.map_err(|_| "The commit was created, but Git reported a problem after it.".into())
    } else {
        Err(run.err().unwrap_or("Git did not create a commit.").into())
    }
}

// A failed run may still have committed, for example when a later hook hangs.
fn committed(plan: &Plan) -> Result<bool, &'static str> {
    let deadline = Instant::now() + TIME;
    let args = ["rev-list", "--parents", "--max-count=1", "HEAD"];
    let run = git(&plan.root, &args, None, 4096, deadline).map_err(|_| UNSURE)?;
    if !run.ok {
        return if plan.head.is_empty() {
            Ok(false)
        } else {
            Err(UNSURE)
        };
    }
    let line = super::line(&run.out);
    let (commit, parent) = line.split_once(' ').unwrap_or((&line, ""));
    if commit == plan.head {
        return Ok(false);
    }
    let base = base(&plan.root, &plan.head, deadline).map_err(|_| UNSURE)?;
    let made = raw(&plan.root, &["diff-tree", "-r"], &[&base, commit], deadline);
    let object = git(
        &plan.root,
        &["cat-file", "commit", commit],
        None,
        65536,
        deadline,
    )
    .map_err(|_| UNSURE)?;
    let Some((_, message)) = std::str::from_utf8(&object.out)
        .ok()
        .filter(|_| object.ok && !object.capped)
        .and_then(|s| s.split_once("\n\n"))
    else {
        return Err(UNSURE);
    };
    let (branch, tip) = super::write::head(&plan.root, deadline).map_err(|_| UNSURE)?;
    if branch != plan.branch
        || tip != commit
        || parent != plan.head
        || made.map_err(|_| UNSURE)? != plan.staged
        || message.strip_suffix('\n') != Some(plan.message.as_str())
    {
        return Err(
            "The branch has a new commit that differs from your review. Check it with git show.",
        );
    }
    Ok(true)
}

// Whether a file or folder is absent or stored exactly where its name says.
fn direct(base: &Path, name: &str) -> bool {
    let path = name
        .split('/')
        .fold(base.to_owned(), |path, part| path.join(part));
    match path.canonicalize() {
        Ok(real) => same(&real, &path),
        Err(_) => path.symlink_metadata().is_err(),
    }
}

// What to compare with: the current commit, or the empty tree before the first.
fn base(root: &Path, head: &str, deadline: Instant) -> Result<String, &'static str> {
    if !head.is_empty() {
        return Ok(head.to_owned());
    }
    let args = ["hash-object", "-t", "tree", "--stdin"];
    let run = git(root, &args, Some(Vec::new()), 256, deadline)?;
    run.ok.then(|| super::line(&run.out)).ok_or(UNREAD)
}

fn raw(
    root: &Path,
    command: &[&str],
    trees: &[&str],
    deadline: Instant,
) -> Result<String, &'static str> {
    let args = [command, &RAW, trees, &["--"]].concat();
    let run = git(root, &args, None, LISTING, deadline)?;
    if !run.ok || run.capped {
        return Err(UNREAD);
    }
    String::from_utf8(run.out)
        .map_err(|_| "A staged path is not valid text. Commit it in a terminal.")
}

/// One sentence that names the first file that stops a commit and counts the
/// others.
pub fn refusal(blocked: &[(String, &str)]) -> Option<String> {
    let (path, why) = blocked.first()?;
    let more = match blocked.len() - 1 {
        0 => String::new(),
        1 => ", and 1 more file can’t be committed here either".into(),
        n => format!(", and {n} more files can’t be committed here either"),
    };
    Some(format!("Can’t commit here because {path} {why}{more}."))
}

// Why a path may not be committed, with a name for it that is safe to show.
fn unnamed(path: &str) -> Option<(String, &'static str)> {
    let staged = || "a staged file".to_owned();
    if !review_text::visible(path, false) {
        Some((staged(), "has hidden characters in its path"))
    } else if axio_files::secrets::sensitive("prompt", path) {
        Some((staged(), "may have a credential in its path"))
    } else if !axio_files::names::visible(Path::new(path)) {
        Some((path.to_owned(), "is in a hidden path"))
    } else if axio_files::secrets::sensitive_name(path) {
        Some((
            path.to_owned(),
            "has a path that is often used for credentials",
        ))
    } else {
        None
    }
}

// Reads blobs by the object IDs in `staged`, so what is checked here is what
// the plan pins even if the index changes meanwhile.
fn screen(root: &Path, staged: &str, deadline: Instant) -> Result<Vec<String>, String> {
    // Each change is ":<mode> <mode> <oid> <oid> <status>" NUL <path> NUL.
    let mut fields = staged.split_terminator('\0');
    let (mut changes, mut blocked) = (Vec::new(), Vec::new());
    while let Some(meta) = fields.next() {
        let path = fields.next().ok_or(UNREAD)?;
        let meta: Vec<&str> = meta.trim_start_matches(':').split(' ').collect();
        let [old_mode, new_mode, old, new, status] = meta[..] else {
            return Err(UNREAD.into());
        };
        if let Some(problem) = unnamed(path) {
            blocked.push(problem);
            continue;
        }
        let side = |mode: &str, oid: &str| match mode {
            "000000" => Some(Side::Missing),
            _ => super::regular(mode).then(|| Side::Blob(oid.to_owned(), None)),
        };
        let sides = side(old_mode, old).zip(side(new_mode, new));
        let mode =
            (status == "M" && old_mode != new_mode) || (status == "A" && new_mode == "100755");
        match sides {
            _ if status == "U" => blocked.push((path.to_owned(), CONFLICT)),
            Some((before, after)) if !mode => changes.push((path.to_owned(), before, after)),
            _ => blocked.push((path.to_owned(), UNSHOWN)),
        }
    }
    if changes.is_empty() && blocked.is_empty() {
        return Err("Stage a change before you commit.".into());
    }
    const MANY: &str =
        "Too many staged changes to review at once. Commit fewer, or use a terminal.";
    if changes.len() > FILES {
        return Err(MANY.into());
    }
    let mut sizes = super::index_sizes(root, &changes, deadline)?;
    changes.retain(|(path, before, after)| {
        let large =
            |side: &Side| matches!(side, Side::Blob(oid, _) if sizes.get(oid) > Some(&LIMIT));
        let fits = !large(before) && !large(after);
        if !fits {
            blocked.push((path.clone(), UNSHOWN));
        }
        fits
    });
    sizes.retain(|_, size| *size <= LIMIT);
    let sizes: Vec<_> = sizes.into_iter().collect();
    if sizes.iter().map(|(_, size)| size).sum::<usize>() > BUDGET {
        return Err(MANY.into());
    }
    let blobs = super::blobs(root, &sizes, deadline)?;
    let read = |side: &Side| match side {
        Side::Blob(oid, _) => {
            let data = blobs.get(oid).ok_or(UNREAD)?;
            Ok(std::str::from_utf8(data).ok().filter(|t| !t.contains('\0')))
        }
        _ => Ok::<_, &'static str>(Some("")),
    };
    let mut written = 0;
    for (path, before, after) in &changes {
        let checked = match (read(before)?, read(after)?) {
            (Some(before), Some(after)) => screen_text(path, before, after),
            _ => Err(UNSHOWN),
        };
        match checked {
            Ok(size) => written += size,
            Err(why) => blocked.push((path.clone(), why)),
        }
        if written > PATCHES {
            return Err(MANY.into());
        }
    }
    // In the order of the list, not of the checks.
    blocked.sort();
    match refusal(&blocked) {
        Some(refusal) => Err(refusal),
        None => Ok(changes.into_iter().map(|(path, ..)| path).collect()),
    }
}

// Checks what a change adds, so that a credential or hidden character already
// committed can still be removed. Returns the size of the patch, or a reason.
pub(super) fn screen_text(path: &str, before: &str, after: &str) -> Result<usize, &'static str> {
    let patch = super::diff(before, after).2;
    // An added line can hold the value of a name on the line above it.
    let (mut added, mut above) = (String::new(), "");
    let mut lines = patch.split('\n').peekable();
    while let Some(line) = lines.next() {
        match line.split_at_checked(1) {
            Some(("+", text)) => {
                // Only a CR immediately before a real LF is a line ending.
                // The diff appends its own LF to the last unterminated line.
                let text = if lines.peek() == Some(&"\\ No newline at end of file") {
                    text
                } else {
                    text.strip_suffix('\r').unwrap_or(text)
                };
                if text.chars().any(|c| c != '\t' && review_text::hidden(c)) {
                    return Err(INVISIBLE);
                }
                for text in [std::mem::take(&mut above), text] {
                    added += text;
                    added.push('\n');
                }
            }
            Some((" ", text)) => above = text,
            _ => {}
        }
    }
    // Added lines alone can look worse than they are. Only a whole Rust file
    // shows which names are code, so a file that passes complete is fine.
    if axio_files::secrets::sensitive("prompt", &added)
        && axio_files::secrets::sensitive(&format!("f:{path}"), after)
    {
        return Err(SECRET);
    }
    Ok(patch.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::changes::tests::plain;
    use crate::changes::{Scope, git_command, inspect_scope};
    use std::fs;

    // Nothing of the person who runs the tests.
    fn prepare(root: &Path, message: &str) -> Result<Plan, String> {
        super::prepare(root, message, &|_| Own::default())
    }
    fn apply(plan: &Plan) -> Result<(), String> {
        super::apply(plan, &|_| Own::default())
    }

    struct Repo(PathBuf);
    impl Drop for Repo {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    impl Repo {
        // The project sits one level down, so that a linked worktree or a
        // second repository beside it is removed with it.
        fn empty() -> Repo {
            static ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "axio-commit-{}-{}",
                std::process::id(),
                ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            let repo = Repo(path.canonicalize().unwrap());
            repo.init("main");
            repo
        }
        fn new() -> Repo {
            let repo = Repo::empty();
            repo.write("plan", "one\n");
            repo.git(&["add", "plan"]);
            repo.git(&["commit", "-q", "-m", "fixture"]);
            repo
        }
        fn init(&self, name: &str) {
            fs::create_dir(self.0.join(name)).unwrap();
            self.at(name, &["init", "-q", "-b", "main"]);
            // Local values keep the owner's signing key, hooks, identity and
            // credential helpers out of the fixture.
            for (key, value) in [
                ("user.name", "Test"),
                ("user.email", "test@example.invalid"),
                ("commit.gpgSign", "false"),
                ("core.hooksPath", ".git/hooks"),
                ("credential.helper", ""),
            ] {
                self.at(name, &["config", key, value]);
            }
        }
        fn root(&self) -> PathBuf {
            self.0.join("main")
        }
        fn at(&self, name: &str, args: &[&str]) -> String {
            let out = git_command()
                .current_dir(self.0.join(name))
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .args(args)
                .output()
                .unwrap();
            assert!(out.status.success(), "{args:?}: {out:?}");
            String::from_utf8(out.stdout).unwrap().trim().to_owned()
        }
        fn git(&self, args: &[&str]) -> String {
            self.at("main", args)
        }
        fn write(&self, name: &str, text: impl AsRef<[u8]>) {
            let path = self.root().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        fn stage(&self, name: &str, text: impl AsRef<[u8]>) {
            self.write(name, text);
            self.git(&["add", "-f", "--", name]);
        }
        fn plan(&self) -> Result<Plan, String> {
            prepare(&self.root(), "feat: update the plan")
        }
        fn hook(&self, name: &str, body: &str) {
            let path = self.root().join(".git/hooks").join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
        // The branch, index and working files that a refusal must not touch.
        fn state(&self) -> (String, Vec<u8>, String) {
            (
                self.git(&["for-each-ref"]),
                fs::read(self.root().join(".git/index")).unwrap_or_default(),
                fs::read_to_string(self.root().join("plan")).unwrap_or_default(),
            )
        }
        #[track_caller]
        fn refuses(&self, reason: &str) {
            let before = self.state();
            let error = self.plan().unwrap_err();
            assert!(error.contains(reason), "{error}");
            assert_eq!(self.state(), before);
        }
    }

    #[test]
    fn commits_only_the_reviewed_index_of_a_partially_staged_file() {
        let repo = Repo::new();
        let parent = repo.git(&["rev-parse", "HEAD"]);
        repo.stage("src/new.rs", "fn main() {}\n");
        repo.stage("plan", "two\n");
        repo.write("plan", "three\n");
        repo.write("loose", "untracked\n");
        let plan = repo.plan().unwrap();
        assert_eq!(plan.branch, "main");
        assert_eq!(plan.message, "feat: update the plan");
        assert!(plan.author.contains("Test") && plan.author.contains("test@example.invalid"));
        assert_eq!(plan.paths, ["plan", "src/new.rs"]);
        let shown = inspect_scope(&repo.root(), Scope::Staged).unwrap();
        assert!(shown.files.iter().map(|f| &f.path).eq(&plan.paths));
        assert_eq!(repo.git(&["rev-parse", "HEAD"]), parent);

        apply(&plan).unwrap();
        assert_eq!(repo.git(&["rev-parse", "HEAD^"]), parent);
        assert_eq!(
            repo.git(&["log", "-1", "--format=%an <%ae>%n%B"]),
            "Test <test@example.invalid>\nfeat: update the plan"
        );
        assert_eq!(repo.git(&["show", "HEAD:plan"]), "two");
        assert_eq!(
            fs::read_to_string(repo.root().join("plan")).unwrap(),
            "three\n"
        );
        assert_eq!(repo.git(&["status", "--short"]), "M plan\n?? loose");
        assert!(apply(&plan).is_err());
        assert_eq!(repo.git(&["rev-parse", "HEAD^"]), parent);
    }

    #[test]
    fn makes_the_first_commit_and_refuses_an_empty_index() {
        let repo = Repo::empty();
        repo.refuses("Stage a change");
        repo.stage("plan", "one\n");
        repo.stage("empty", "");
        let plan = repo.plan().unwrap();
        assert_eq!(plan.paths, ["empty", "plan"]);
        apply(&plan).unwrap();
        assert_eq!(repo.git(&["rev-list", "--count", "HEAD"]), "1");
        repo.refuses("Stage a change");
        // Git leaves a file marked with add -N out of the commit.
        repo.write("later", "text\n");
        repo.git(&["add", "-N", "later"]);
        repo.refuses("Stage a change");
        repo.stage("plan", "two\n");
        let plan = repo.plan().unwrap();
        assert_eq!(plan.paths, ["plan"]);
        apply(&plan).unwrap();
    }

    #[test]
    fn refuses_a_plan_once_anything_it_showed_has_changed() {
        type Change = fn(&Repo);
        let changes: [Change; 6] = [
            |r| r.stage("plan", "three\n"),
            |r| r.stage("more", "text\n"),
            |r| {
                r.git(&["reset", "-q"]);
            },
            |r| {
                r.git(&["commit", "-q", "-m", "other"]);
                r.stage("plan", "three\n");
            },
            |r| {
                r.git(&["switch", "-q", "-c", "other"]);
            },
            |r| {
                r.git(&["config", "user.name", "Someone"]);
            },
        ];
        for (n, change) in changes.iter().enumerate() {
            let repo = Repo::new();
            repo.stage("plan", "two\n");
            let plan = repo.plan().unwrap();
            assert_eq!(repo.plan().unwrap(), plan);
            change(&repo);
            let before = repo.state();
            assert!(apply(&plan).is_err(), "{n}");
            assert_eq!(repo.state(), before, "{n}");
        }
        // A working file is not part of the plan.
        let repo = Repo::new();
        repo.stage("plan", "two\n");
        let plan = repo.plan().unwrap();
        repo.write("plan", "three\n");
        apply(&plan).unwrap();
    }

    #[test]
    fn a_hook_refusal_keeps_the_branch_index_and_files() {
        let repo = Repo::new();
        repo.stage("plan", "two\n");
        repo.write("plan", "three\n");
        let plan = repo.plan().unwrap();
        for hook in ["pre-commit", "commit-msg"] {
            repo.hook(hook, "exit 1");
            // Git may save its tree cache in the index file before a hook
            // runs, so compare the entries rather than the bytes.
            let state = || {
                let (refs, _, file) = repo.state();
                (refs, repo.git(&["ls-files", "--stage", "--debug"]), file)
            };
            let before = state();
            assert!(apply(&plan).is_err(), "{hook}");
            assert_eq!(state(), before, "{hook}");
            assert_eq!(repo.plan().unwrap(), plan);
            fs::remove_file(repo.root().join(".git/hooks").join(hook)).unwrap();
        }
        apply(&plan).unwrap();
    }

    #[test]
    fn reports_a_commit_that_differs_from_the_review() {
        let repo = Repo::new();
        let parent = repo.git(&["rev-parse", "HEAD"]);
        repo.stage("plan", "two\n");
        repo.hook("pre-commit", "echo more > more\ngit add more");
        let error = apply(&repo.plan().unwrap()).unwrap_err();
        assert!(error.contains("differs"), "{error}");
        assert_eq!(repo.git(&["rev-parse", "HEAD^"]), parent);
    }

    #[test]
    fn accepts_only_one_visible_subject_without_credentials() {
        let repo = Repo::new();
        repo.stage("plan", "two\n");
        for message in [
            "",
            " ",
            " padded",
            "padded ",
            "two\nlines",
            "two\r\nlines",
            "hidden\u{200b}space",
            "turned\u{202e}around",
            "set password=hunter2",
            concat!("use ghp_", "0123456789abcdefghijABCDEFGHIJ"),
            &"x ".repeat(150),
        ] {
            assert!(prepare(&repo.root(), message).is_err(), "{message:?}");
        }
        // A leading # is a comment only when Git cleans up the message.
        repo.git(&["config", "commit.cleanup", "strip"]);
        let message = "#12 café 山";
        apply(&prepare(&repo.root(), message).unwrap()).unwrap();
        assert_eq!(repo.git(&["log", "-1", "--format=%B"]), message);
    }

    #[test]
    fn refuses_a_locked_unfinished_or_detached_repository() {
        let repo = Repo::new();
        repo.stage("plan", "two\n");
        let git = repo.root().join(".git");
        for name in ["index.lock", "HEAD.lock", "refs/heads/main.lock"] {
            fs::write(git.join(name), "").unwrap();
            repo.refuses("Another program");
            fs::remove_file(git.join(name)).unwrap();
        }
        for name in [
            "MERGE_HEAD",
            "CHERRY_PICK_HEAD",
            "REVERT_HEAD",
            "SQUASH_MSG",
            "BISECT_LOG",
            "rebase-merge",
            "rebase-apply",
            "sequencer",
        ] {
            fs::create_dir(git.join(name)).unwrap();
            repo.refuses("Finish");
            fs::remove_dir(git.join(name)).unwrap();
        }
        repo.plan().unwrap();
        repo.git(&["config", "user.name", ""]);
        assert!(repo.plan().is_err());
        repo.git(&["config", "user.name", "Test"]);
        repo.git(&["switch", "-q", "--detach"]);
        repo.refuses("branch");
        for folder in [repo.0.clone(), git, repo.0.join("none")] {
            assert!(prepare(&folder, "subject").is_err(), "{folder:?}");
        }
    }

    #[test]
    fn refuses_a_conflicted_index() {
        let repo = Repo::new();
        let blob = repo.git(&["rev-parse", "HEAD:plan"]);
        repo.git(&["rm", "-q", "--cached", "plan"]);
        let entry = repo.root().join("entry");
        fs::write(&entry, format!("100644 {blob} 2\tplan\n")).unwrap();
        let out = git_command()
            .current_dir(repo.root())
            .args(["update-index", "--index-info"])
            .stdin(fs::File::open(&entry).unwrap())
            .status();
        assert!(out.unwrap().success());
        repo.refuses("conflicts");
    }

    #[test]
    fn refuses_hidden_or_credential_paths() {
        for name in [
            ".env",
            ".github/build.yml",
            "secrets.json",
            "deploy.pem",
            "notes\u{200b}.txt",
        ] {
            let repo = Repo::new();
            repo.stage("plan", "two\n");
            repo.stage(name, "text\n");
            repo.refuses("path");
        }
    }

    #[test]
    fn a_refusal_names_the_first_file_and_counts_the_others() {
        let repo = Repo::new();
        repo.stage("plan", "two\n");
        repo.stage(".github/build.yml", "text\n");
        let error = |repo: &Repo| repo.plan().unwrap_err().to_string();
        assert_eq!(
            error(&repo),
            "Can’t commit here because .github/build.yml is in a hidden path."
        );
        repo.stage("chart.bin", b"a\0b");
        assert_eq!(
            error(&repo),
            "Can’t commit here because .github/build.yml is in a hidden path, and 1 more file can’t be committed here either."
        );
        repo.stage("ebb.txt", "a\u{202e}b\n");
        repo.git(&["reset", "-q", "--", ".github"]);
        repo.stage("keys.txt", "password = hunter2\n");
        assert_eq!(
            error(&repo),
            "Can’t commit here because chart.bin can’t be shown in full as text, and 2 more files can’t be committed here either."
        );
        // A name that could mislead or hold a secret itself is left out.
        repo.git(&["reset", "-q"]);
        repo.stage("notes\u{200b}.txt", "text\n");
        assert_eq!(
            error(&repo),
            "Can’t commit here because a staged file has hidden characters in its path."
        );
    }

    #[test]
    fn refuses_added_text_that_is_hidden_unreadable_or_like_a_credential() {
        for (reason, data) in [
            ("hidden", "a\u{202e}b\n".as_bytes()),
            ("hidden", b"windows\r\r\n"),
            ("credential", b"password = hunter2\n"),
            ("credential", b"key 0123456789abcdef0123456789abcdef\n"),
            ("text", b"a\0b"),
            ("text", b"\xff\xfe"),
            ("text", &[b'x'; crate::changes::LIMIT + 1]),
        ] {
            let repo = Repo::new();
            repo.stage("plan", data);
            // The staged copy counts, whatever the working file says now.
            repo.write("plan", "one\n");
            repo.refuses(reason);
        }
    }

    #[test]
    fn screens_what_a_change_adds_rather_than_what_it_removes_or_keeps() {
        let old = "password = hunter2\na\u{200b}b\n1\n2\n3\n";
        let repo = Repo::new();
        repo.stage("plan", old);
        repo.git(&["commit", "-q", "-m", "old"]);
        repo.stage("plan", format!("{old}4\n"));
        repo.plan().unwrap();
        repo.stage("plan", "1\n2\n3\n");
        repo.plan().unwrap();
        // The value may sit on the line below its name.
        repo.stage("plan", old.replace("hunter2\n", "hunter2\nmore\n"));
        repo.refuses("credential");
        // Rust that only names a credential is ordinary code.
        repo.git(&["reset", "-q", "--hard"]);
        repo.stage("lib.rs", "struct A {\n    token: Option<String>,\n}\n");
        repo.plan().unwrap();
    }

    #[test]
    fn refuses_a_change_the_staged_view_does_not_show() {
        let repo = Repo::new();
        repo.git(&["update-index", "--chmod=+x", "plan"]);
        repo.refuses("text");
        repo.git(&["reset", "-q"]);
        let head = repo.git(&["rev-parse", "HEAD"]);
        let blob = repo.git(&["rev-parse", "HEAD:plan"]);
        // Without --ignore-submodules=none Git would leave this change out of
        // the list and still commit it.
        repo.write(
            ".gitmodules",
            "[submodule \"linked\"]\n\tpath = linked\n\turl = ./linked\n\tignore = all\n",
        );
        for entry in [
            format!("160000,{head},linked"),
            format!("120000,{blob},linked"),
        ] {
            repo.git(&["update-index", "--add", "--cacheinfo", &entry]);
            repo.refuses("text");
            repo.git(&["rm", "-q", "--cached", "linked"]);
        }
        for n in 0..=crate::changes::FILES {
            repo.write(&format!("many/{n}"), "text\n");
        }
        repo.git(&["add", "many"]);
        repo.refuses("Too many");
    }

    #[test]
    fn commits_in_a_linked_worktree_with_its_own_index() {
        let repo = Repo::new();
        repo.stage("plan", "two\n");
        repo.git(&["worktree", "add", "-q", "-b", "topic/side", "../side"]);
        let side = repo.0.join("side");
        assert!(prepare(&side, "subject").is_err());
        fs::write(side.join("plan"), "side\n").unwrap();
        repo.at("side", &["add", "plan"]);
        let before = repo.git(&["rev-parse", "main"]);
        let plan = prepare(&side, "subject").unwrap();
        assert_eq!(plan.branch, "topic/side");
        apply(&plan).unwrap();
        assert_eq!(repo.git(&["show", "topic/side:plan"]), "side");
        assert_eq!(repo.git(&["rev-parse", "main"]), before);
        repo.plan().unwrap();

        // A copied .git file would commit another worktree's index.
        repo.git(&["worktree", "add", "-q", "-b", "third", "../third"]);
        repo.at("third", &["rm", "-q", "--cached", "plan"]);
        fs::copy(repo.0.join("third/.git"), side.join(".git")).unwrap();
        assert!(prepare(&side, "subject").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn refuses_repository_data_reached_through_a_link() {
        use std::os::unix::fs::symlink;
        for name in ["index", "HEAD", "refs", "refs/heads/main", "objects"] {
            let repo = Repo::new();
            repo.stage("plan", "two\n");
            let path = repo.root().join(".git").join(name);
            let moved = repo.0.join("moved");
            fs::rename(&path, &moved).unwrap();
            symlink(&moved, &path).unwrap();
            assert!(repo.plan().is_err(), "{name}");
        }
        let repo = Repo::new();
        repo.stage("plan", "two\n");
        repo.init("other");
        fs::rename(repo.root().join(".git"), repo.0.join("other/moved")).unwrap();
        fs::remove_dir_all(repo.0.join("other/.git")).unwrap();
        fs::rename(repo.0.join("other/moved"), repo.0.join("other/.git")).unwrap();
        symlink(repo.0.join("other/.git"), repo.root().join(".git")).unwrap();
        assert!(repo.plan().is_err());
        // Opening the project itself through a link is fine.
        symlink(repo.0.join("other"), repo.0.join("alias")).unwrap();
        prepare(&repo.0.join("alias"), "subject").unwrap();
    }
    #[test]
    fn a_hook_can_change_the_subject_but_success_requires_the_reviewed_message() {
        #[cfg(windows)]
        let _kept = crate::run::starter::keep();
        let repo = Repo::new();
        repo.stage("plan", "new\n");
        repo.hook("commit-msg", r#"echo rewritten > "$1""#);
        let error = apply(&repo.plan().unwrap()).unwrap_err();
        assert!(error.contains("differs"), "{error}");
        assert_eq!(repo.git(&["log", "-1", "--format=%s"]), "rewritten");
        assert_eq!(repo.git(&["rev-list", "--count", "HEAD"]), "2");
    }

    #[test]
    fn a_new_executable_needs_more_than_a_text_preview() {
        let repo = Repo::new();
        repo.stage("script", "#!/bin/sh\nexit 0\n");
        repo.git(&["update-index", "--chmod=+x", "script"]);
        repo.refuses("text");
    }

    #[test]
    fn ordinary_windows_lines_are_reviewable_but_embedded_returns_are_not() {
        let repo = Repo::new();
        repo.git(&["config", "core.autocrlf", "false"]);
        repo.stage("plan", b"windows\r\n");
        repo.write("plan", "one\n");
        let plan = repo.plan().unwrap();
        apply(&plan).unwrap();
        assert_eq!(
            repo.git(&["rev-parse", "HEAD:plan"]),
            repo.git(&["rev-parse", ":plan"])
        );
        assert_eq!(fs::read(repo.root().join("plan")).unwrap(), b"one\n");
        repo.stage("plan", "first\r\nsecond\r\n");
        repo.plan().unwrap();
        repo.stage("plan", "first\rhidden\r\n");
        repo.refuses("hidden");
        repo.stage("plan", "bare\r");
        repo.refuses("hidden");
    }

    #[test]
    fn reports_a_hook_switching_to_a_different_branch() {
        let repo = Repo::new();
        repo.stage("plan", "update\n");
        repo.git(&["branch", "other"]);
        repo.hook("pre-commit", "git symbolic-ref HEAD refs/heads/other");
        let err = apply(&repo.plan().unwrap()).unwrap_err();
        assert!(err.contains("differs") || err.contains("check"), "{err}");
        assert_eq!(repo.git(&["show", "main:plan"]), "one");
    }

    #[test]
    fn a_copied_git_file_cannot_stage_into_another_worktree() {
        let repo = Repo::new();
        repo.git(&["worktree", "add", "-q", "-b", "topic", "../side"]);
        let alias = repo.0.join("alias");
        fs::create_dir(&alias).unwrap();
        fs::copy(repo.0.join("side/.git"), alias.join(".git")).unwrap();
        fs::write(alias.join("plan"), "foreign\n").unwrap();
        use crate::changes::stage;
        assert!(stage::prepare(&alias, "plan", stage::Action::Stage, &|| None).is_err());
    }

    #[test]
    fn asks_what_git_may_use_only_for_a_command_that_needs_it() {
        let repo = Repo::new();
        let never = |_: &Path| -> Own { panic!("asked before anything needs it") };
        let long = "x".repeat(SUBJECT + 1);
        assert!(super::prepare(&repo.root(), &long, &never).is_err());
        assert!(super::prepare(&repo.root(), "subject", &never).is_err());
        repo.stage("plan", "two\n");
        let asked = std::cell::Cell::new(0);
        let count = |root: &Path| {
            assert_eq!(root, repo.root());
            asked.set(asked.get() + 1);
            Own::default()
        };
        let plan = super::prepare(&repo.root(), "subject", &count).unwrap();
        // The author and the committer, each in a command of its own.
        assert_eq!(asked.replace(0), 2);
        super::apply(&plan, &count).unwrap();
        assert_eq!(asked.get(), 3);
    }

    #[test]
    fn a_commit_carries_the_name_that_the_caller_hands_in() {
        let repo = Repo::new();
        for key in ["user.name", "user.email"] {
            repo.git(&["config", "--unset", key]);
        }
        repo.stage("plan", "two\n");
        repo.refuses("Set a Git author");
        let home = repo.0.join("home");
        fs::create_dir(&home).unwrap();
        let named = "[user]\n\tname = Tide\n\temail = tide@example.invalid\n";
        fs::write(home.join(".gitconfig"), named).unwrap();
        let own = |_: &Path| Own {
            settings: true,
            folders: vec![("HOME", plain(&home))],
            path: None,
        };
        let plan = super::prepare(&repo.root(), "feat: update the plan", &own).unwrap();
        assert_eq!(plan.author, "Tide <tide@example.invalid>");
        assert!(apply(&plan).is_err());
        super::apply(&plan, &own).unwrap();
        assert_eq!(repo.git(&["log", "-1", "--format=%an, %cn"]), "Tide, Tide");
    }
}
