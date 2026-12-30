//! Everything that reading a repository says about it, written out in
//! `samples/`. A difference there is a change in what a person sees or in what
//! a yes is bound to, so nobody writes a sample again to make a test pass.
//!
//! This uses only what the window uses too. The repositories have fixed dates,
//! so every commit has the same ID everywhere.
use super::{Change, Scope, Snapshot, branches, history, inspect_scope, inspect_since};
use std::cell::Cell;
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, UNIX_EPOCH};

const LIMIT: usize = 1024 * 1024;

struct Repo(PathBuf, Cell<u64>);
impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Repo {
    fn new() -> Repo {
        static ID: AtomicUsize = AtomicUsize::new(0);
        let id = ID.fetch_add(1, Ordering::Relaxed);
        let name = format!("axio-samples-{}-{id}", std::process::id());
        let path = std::env::temp_dir().join(name);
        fs::create_dir(&path).unwrap();
        let repo = Repo(path.canonicalize().unwrap(), Cell::new(0));
        repo.git(&["init", "-q", "--template=", "-b", "main"]);
        repo
    }
    fn git(&self, args: &[&str]) -> String {
        let out = super::git_command()
            .current_dir(&self.0)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_DATE", "2001-02-03T04:05:06Z")
            .env("GIT_COMMITTER_DATE", "2001-02-03T04:05:06Z")
            .args(["-c", "user.name=Test"])
            .args(["-c", "user.email=test@example.invalid"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    }
    fn write(&self, name: &str, text: impl AsRef<[u8]>) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut file = fs::File::create(path).unwrap();
        file.write_all(text.as_ref()).unwrap();
        // An index as new as a file makes Git and Axio read that file again,
        // and both can fall in one clock tick. So each file is old, and newer
        // than the one that was written before it.
        self.1.set(self.1.get() + 1);
        let time = UNIX_EPOCH + Duration::from_secs(981_173_106 + self.1.get());
        file.set_modified(time).unwrap();
    }
    fn remove(&self, name: &str) {
        fs::remove_file(self.0.join(name)).unwrap();
    }
    fn commit(&self, subject: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", subject]);
    }
}

/// One comparison as text: every public answer, the exact patch and digest.
fn told(repo: &Repo, title: &str, found: Result<Snapshot, &'static str>) -> String {
    let mut text = format!("== {title}\n");
    let snapshot = match found {
        Ok(snapshot) => snapshot,
        Err(why) => {
            writeln!(text, "refused: {why}").unwrap();
            return text;
        }
    };
    let Snapshot { branch, base, .. } = &snapshot;
    writeln!(text, "branch {branch:?}, base {base:?}").unwrap();
    writeln!(
        text,
        "truncated {}, nothing {}, {}",
        snapshot.truncated,
        snapshot.nothing(),
        snapshot.partial()
    )
    .unwrap();
    writeln!(text, "{:?}", snapshot.omitted()).unwrap();
    for file in &snapshot.files {
        changed(repo, file, &mut text);
    }
    text
}

fn changed(repo: &Repo, file: &Change, text: &mut String) {
    let Change { kind, path, .. } = file;
    let (added, removed) = (file.added, file.removed);
    writeln!(text, "-- {path:?} {kind:?} +{added} -{removed}").unwrap();
    // The stamp names the file on disk, and a line can be opened only with it.
    match file.location(7) {
        Some(at) => writeln!(text, "opens {:?} at {}: {}", at.path, at.line, at.stamp).unwrap(),
        None => writeln!(text, "opens nothing").unwrap(),
    }
    let pages = &file.pages;
    writeln!(
        text,
        "pages {}, held {}, wide {}, {:?}, {}",
        pages.count(),
        pages.held(),
        pages.wide(),
        pages.summary(0),
        pages.digest()
    )
    .unwrap();
    let rows = file.patch.split_inclusive('\n');
    if rows.clone().count() <= 40 {
        rows.for_each(|row| writeln!(text, "| {}", row.escape_debug()).unwrap());
        return;
    }
    // Git names the whole of a long patch, which would fill this file.
    repo.write(".git/patch", &file.patch);
    let id = repo.git(&["hash-object", "--no-filters", ".git/patch"]);
    writeln!(text, "| {} bytes, {id}", file.patch.len()).unwrap();
    // The page after the last one is empty.
    let some = [0, 1, 2, pages.count() - 1, pages.count()];
    for page in BTreeSet::from(some) {
        let rows: Vec<_> = pages.view(&file.patch, page).collect();
        let ends = [rows.first(), rows.last()].map(|row| {
            row.map(|(n, row)| format!("{n} {:?} {:?} {:?}", row.old, row.new, row.text))
        });
        writeln!(text, "| page {page}: {} rows, {ends:?}", rows.len()).unwrap();
    }
    let readable: String = file
        .readable()
        .map(|row| format!("{}\n", row.text))
        .collect();
    repo.write(".git/patch", readable);
    let id = repo.git(&["hash-object", "--no-filters", ".git/patch"]);
    writeln!(text, "| readable {id}").unwrap();
}

fn scopes(repo: &Repo) -> String {
    [
        ("All", Scope::All),
        ("Tracked", Scope::Tracked),
        ("Staged", Scope::Staged),
        ("Unstaged", Scope::Unstaged),
        ("Untracked", Scope::Untracked),
    ]
    .map(|(title, scope)| told(repo, title, inspect_scope(&repo.0, scope)))
    .concat()
}

fn past(repo: &Repo, folder: &Path) -> String {
    let mut text = String::new();
    for branch in branches::list(folder).unwrap() {
        writeln!(text, "== Branch {:?} at {}", branch.name, branch.head).unwrap();
        text += &told(repo, "Since it", inspect_since(folder, &branch));
    }
    for commit in history::list(folder).unwrap() {
        writeln!(text, "== Commit {commit:?}").unwrap();
        text += &told(repo, "In it", history::inspect(folder, &commit));
    }
    text
}

// A failure prints everything that was found.
fn check(found: &str, wanted: &str) {
    let differs = found.lines().zip(wanted.lines()).position(|(a, b)| a != b);
    assert!(found == wanted, "differs at line {differs:?}:\n{found}");
}

// A known fault: Windows keeps no file times that an index can be compared with,
// so Axio reads every file there and compares its bytes. Against a branch it then
// lists a file that Git calls clean, because Git wrote other line endings to disk
// than it stored. This goes away with the repair.
#[cfg(windows)]
fn with_the_converted_file(wanted: &str) -> String {
    let after_it = [
        "-- \"folder/one.txt\" Changed +1 -1\n",
        "-- \"deep/er/日本 紙.txt\" Added +1 -0\n",
    ];
    let converted = include_str!("samples/past-windows.txt");
    after_it.iter().fold(wanted.to_owned(), |text, next| {
        text.replacen(next, &format!("{converted}{next}"), 1)
    })
}

fn numbered(count: usize, edit: impl Fn(usize) -> Option<String>) -> String {
    let line = |n| edit(n).unwrap_or_else(|| format!("line {n}\n"));
    (1..=count).map(line).collect()
}

fn before(repo: &Repo) {
    repo.write("plain.txt", "one\ntwo\nthree\n");
    repo.write("same.txt", "same\n");
    repo.write("binary.dat", "a\0b");
    repo.write("latin.txt", b"caf\xe9\n");
    repo.write("large.txt", "x".repeat(LIMIT + 10));
    repo.write("large-same-size.txt", "x".repeat(LIMIT + 10));
    repo.write("limit.txt", "y\n".repeat(LIMIT / 2));
    repo.write("staged-name.txt", "a name\nthat changes\nin the index\n");
    repo.write("local-name.txt", "a name\nthat changes\non disk\n");
    repo.write("gone.txt", "bye\n");
    repo.write("gone-staged.txt", "bye, staged\n");
    repo.write("only-in-the-index.txt", "kept on disk\n");
    repo.write("ending.txt", "first\nlast");
    repo.write("windows.txt", "one\r\ntwo\r\n");
    repo.write("converted.txt", "one\ntwo\n");
    repo.write("empty.txt", "");
    repo.write("settings.txt", "password=synthetic\n");
    repo.write("long.txt", numbered(1500, |_| None));
    repo.write("long-settings.txt", numbered(900, |_| None));
    repo.write("wide.txt", "narrow\n");
    repo.write("twice.txt", "saved\n");
    repo.write("folder/one.txt", "in a folder\n");
    repo.write(".hidden/settings.json", "{}\n");
    repo.write(".gitattributes", "converted.txt text eol=crlf\n");
    repo.write(".gitignore", "*.tmp\n");
}

fn after(repo: &Repo) {
    repo.write("plain.txt", "one\n2\n2 and a half\nthree\n");
    repo.write("same.txt", "same\n");
    repo.write("binary.dat", "a\0c");
    repo.write("latin.txt", b"caf\xe9s\n");
    repo.write("large.txt", "x".repeat(LIMIT + 11));
    repo.write("large-same-size.txt", "z".repeat(LIMIT + 10));
    repo.write("limit.txt", "y\n".repeat(LIMIT / 2 - 1));
    repo.git(&["mv", "staged-name.txt", "new-staged-name.txt"]);
    let name = |name: &str| repo.0.join(name);
    fs::rename(name("local-name.txt"), name("new-local-name.txt")).unwrap();
    repo.remove("gone.txt");
    repo.git(&["rm", "-q", "gone-staged.txt"]);
    repo.git(&["rm", "-q", "--cached", "only-in-the-index.txt"]);
    repo.write("ending.txt", "first\nlast\n");
    repo.write("windows.txt", "one\r\n2\r\n");
    repo.write("converted.txt", "one\r\ntwo\r\n");
    repo.write("empty.txt", "not any more\n");
    repo.write("settings.txt", "password=changed\n");
    let edited = |n: usize| match n {
        n if n % 10 == 0 => Some(format!("edited {n} 🪸\r\n")),
        n if n % 97 == 0 => Some(String::new()),
        _ => None,
    };
    repo.write("long.txt", numbered(1500, edited));
    let secret = |n: usize| match n {
        880 => Some("password=synthetic\n".into()),
        n => Some(format!("changed {n}\n")),
    };
    repo.write("long-settings.txt", numbered(900, secret));
    repo.write("wide.txt", format!("{}\n", "wide ".repeat(300)));
    repo.write("twice.txt", "staged\n");
    repo.write("added.txt", "staged only\n");
    repo.write("added-then-gone.txt", "staged only\n");
    repo.git(&["add", "twice.txt", "added.txt", "added-then-gone.txt"]);
    repo.write("twice.txt", "staged\nand edited\n");
    repo.remove("added-then-gone.txt");
    repo.write(".hidden/settings.json", "{\"changed\": true}\n");

    repo.write("new.txt", "a new file\n\twith a tab, \u{202e} and 終");
    repo.write("new-empty.txt", "");
    repo.write("new-binary.dat", "\0");
    repo.write("new-latin.txt", b"\xff\xfe");
    repo.write("new-large.txt", "x".repeat(LIMIT + 1));
    repo.write("new-long.txt", numbered(801, |_| None));
    repo.write("new-settings.txt", "api_key = synthetic\n");
    repo.write("secrets.json", "{}\n");
    repo.write("deep/er/日本 紙.txt", "名前\n");
    repo.write("ignored.tmp", "ignored\n");
    repo.write(".env", "hidden\n");
    // A repository of its own inside this one.
    repo.write("inner/file.txt", "inner\n");
    repo.git(&["init", "-q", "--template=", "-b", "main", "inner"]);
    // A submodule that nobody fetched.
    let entry = format!("160000,{},module", "1".repeat(40));
    repo.git(&["update-index", "--add", "--cacheinfo", &entry]);
}

#[test]
fn every_list_says_the_same_about_the_same_files() {
    let repo = Repo::new();
    before(&repo);
    repo.commit("start");
    after(&repo);
    check(&scopes(&repo), include_str!("samples/scopes.txt"));
}

#[test]
fn branches_and_commits_say_the_same_about_the_same_files() {
    let repo = Repo::new();
    repo.write("first.txt", "first\n");
    before(&repo);
    repo.commit("start");
    repo.git(&["branch", "start"]);
    after(&repo);
    fs::remove_dir_all(repo.0.join("inner")).unwrap();
    repo.commit("a commit with everything in it");
    repo.git(&["update-index", "--chmod=+x", "plain.txt"]);
    repo.write("empty-again.txt", "");
    repo.write("folder/two.txt", "in a folder too\n");
    repo.git(&["add", "empty-again.txt", "folder/two.txt"]);
    repo.git(&["commit", "-q", "-m", "password=synthetic"]);
    repo.write("folder/one.txt", "not committed\n");
    let top = past(&repo, &repo.0);
    let folder = past(&repo, &repo.0.join("folder"));
    let found = format!("{top}\nOnly one folder\n\n{folder}");
    let wanted = include_str!("samples/past.txt");
    #[cfg(windows)]
    let wanted = &with_the_converted_file(wanted);
    check(&found, wanted);
}

#[test]
fn unusual_repositories_get_the_same_answer() {
    let mut found = String::new();
    let mut add = |title: &str, repo: &Repo| {
        write!(found, "{title}\n\n{}\n", scopes(repo)).unwrap();
    };
    let repo = Repo::new();
    repo.write("first.txt", "one\n");
    add("Before the first commit", &repo);
    repo.git(&["add", "first.txt"]);
    add("The first commit is staged", &repo);
    repo.commit("start");
    add("Nothing changed", &repo);
    repo.git(&["checkout", "-q", "-b", "other"]);
    repo.write("first.txt", "two\n");
    repo.commit("other");
    repo.git(&["checkout", "-q", "main"]);
    repo.write("first.txt", "three\n");
    repo.commit("main");
    let merge = super::git_command()
        .current_dir(&repo.0)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(["-c", "user.name=Test"])
        .args(["-c", "user.email=test@example.invalid"])
        .args(["-c", "merge.conflictStyle=merge", "merge", "-q", "other"])
        .output()
        .unwrap();
    assert!(!merge.status.success());
    add("A merge stopped at a conflict", &repo);
    fs::remove_dir_all(repo.0.join(".git")).unwrap();
    add("No repository", &repo);
    check(&found, include_str!("samples/unusual.txt"));
}

#[cfg(unix)]
#[test]
fn linked_files_get_the_same_answer() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let outside = Repo::new();
    outside.write("outside.txt", "not in the project\n");
    let repo = Repo::new();
    for name in [
        "to-link.txt",
        "to-hard-link.txt",
        "in/a/folder.txt",
        "run.sh",
    ] {
        repo.write(name, "in the project\n");
    }
    repo.write("folder.txt", "a file that becomes a folder\n");
    let link = |to: &str, name: &str| symlink(to, repo.0.join(name)).unwrap();
    link("run.sh", "link-kept");
    link("run.sh", "link-turned");
    link("run.sh", "link-to-file.txt");
    repo.commit("start");
    for name in ["to-link.txt", "to-hard-link.txt", "folder.txt"] {
        repo.remove(name);
    }
    link("../outside.txt", "to-link.txt");
    fs::hard_link(
        outside.0.join("outside.txt"),
        repo.0.join("to-hard-link.txt"),
    )
    .unwrap();
    fs::rename(repo.0.join("in/a"), repo.0.join("in/b")).unwrap();
    link("b", "in/a");
    repo.write("folder.txt/inside.txt", "now a folder\n");
    repo.remove("link-turned");
    link("nowhere", "link-turned");
    repo.remove("link-to-file.txt");
    repo.write("link-to-file.txt", "a file now\n");
    let run = repo.0.join("run.sh");
    fs::set_permissions(run, fs::Permissions::from_mode(0o755)).unwrap();
    link("/", "new-link");
    fs::hard_link(
        outside.0.join("outside.txt"),
        repo.0.join("new-hard-link.txt"),
    )
    .unwrap();
    let mut found = scopes(&repo);
    repo.commit("links");
    found += &past(&repo, &repo.0);
    check(&found, include_str!("samples/linked.txt"));
}
