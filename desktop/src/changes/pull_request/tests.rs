//! A made-up `gh` answers for GitHub. Nothing here reaches a network.
use super::gh::page;
use super::remote::Repository;
use super::*;
use crate::changes::tests::Repo;
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::time::{Duration, Instant};

const HOST: &str = "github.example";

struct Sea {
    work: Repo,
    // Holds the program and what it was asked.
    out: Repo,
    tools: Tools,
}

fn script(path: &Path, text: &str) {
    fs::write(path, format!("#!/bin/sh\n{text}")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

impl Sea {
    /// A project whose branch tide-fix is one commit past main.
    fn new() -> Sea {
        let (work, out) = (Repo::new(), Repo::new());
        fs::create_dir(out.0.join("bin")).unwrap();
        // Each kind of question has a file of its own that a test can replace.
        script(
            &out.0.join("bin/gh"),
            r#"here="${0%/*}"
printf '%s\n' "$*" >> "$here/asked"
env > "$here/env-gh"
case "$*" in
  "auth status"*) kind=status ;;
  *"--method GET"*) kind=find ;;
  api*) kind=home ;;
  *) echo "unexpected" >&2; exit 9 ;;
esac
. "$here/$kind"
"#,
        );
        let bin = out.0.join("bin");
        let path = std::env::join_paths([&bin, Path::new("/usr/bin"), Path::new("/bin")]).unwrap();
        let sea = Sea {
            tools: Tools::new(path, &out.0),
            work,
            out,
        };
        sea.does(
            "status",
            "echo 'github.example'; echo '  - Logged in to github.example account tide-keeper (keyring)'; echo '  - Active account: true'; echo '  - Token: gho_************'",
        );
        sea.answers("home", &home(None));
        sea.answers("find", &json!([]));
        sea.work.git(&[
            "remote",
            "add",
            "origin",
            "git@github.example:example/project.git",
        ]);
        sea.work.write("story.txt", "one\n");
        sea.work.commit();
        sea.work.git(&["checkout", "-q", "-b", "tide-fix"]);
        sea.commit("feat: follow the tide", "It moves twice a day.");
        sea
    }
    fn does(&self, kind: &str, text: &str) {
        fs::write(self.out.0.join("bin").join(kind), text).unwrap();
    }
    fn answers(&self, kind: &str, value: &Value) {
        fs::write(self.file(&format!("answer-{kind}")), value.to_string()).unwrap();
        self.does(kind, &format!("cat \"$here/answer-{kind}\""));
    }
    fn asked(&self) -> String {
        fs::read_to_string(self.out.0.join("bin/asked")).unwrap_or_default()
    }
    fn file(&self, name: &str) -> PathBuf {
        self.out.0.join("bin").join(name)
    }
    fn commit(&self, subject: &str, body: &str) {
        self.work
            .git(&["commit", "-q", "--allow-empty", "-m", subject, "-m", body]);
    }
    fn head(&self) -> String {
        self.work.git(&["rev-parse", "HEAD"])
    }
    fn look(&self) -> Result<Looked, Trouble> {
        look(&self.tools, &self.work.0, None, &Stop::default())
    }
    fn refusal(&self) -> String {
        self.look().unwrap_err().say()
    }
}

fn home(parent: Option<&str>) -> Value {
    let row = |full: &str| json!({"full_name": full, "default_branch": "main", "private": false});
    match parent {
        None => {
            let mut row = row("example/project");
            row["fork"] = false.into();
            row
        }
        Some(parent) => {
            json!({"full_name": "tide-keeper/project", "default_branch": "main", "private": false,
                "fork": true, "parent": row(parent)})
        }
    }
}

fn listed(number: u64, state: &str, owner: &str) -> Value {
    json!({"number": number, "title": "feat: follow the tide", "state": state, "draft": false,
        "html_url": format!("https://{HOST}/example/project/pull/{number}"),
        "head": {"ref": "tide-fix", "sha": "a".repeat(40), "user": {"login": owner}},
        "base": {"ref": "main"}})
}

#[test]
fn says_whether_gh_is_absent_signed_out_or_ready() {
    let sea = Sea::new();
    assert_eq!(sea.look().unwrap().pull, None);
    sea.does("status", "echo 'Token: gho_marker'; exit 1");
    let said = sea.look().unwrap_err();
    assert_eq!(said, Trouble::SignedOut(HOST.into()));
    assert!(
        said.say()
            .contains("gh auth login --hostname github.example")
    );
    let said = Trouble::SignedOut("github.com".into()).say();
    assert!(said.contains("run gh auth login in a terminal"));
    // Only Git is there. The usual folders may hold a real gh.
    let few = sea.file("few");
    fs::create_dir(&few).unwrap();
    script(&few.join("git"), "exec /usr/bin/git \"$@\"\n");
    let tools = Tools::new(few, &sea.out.0);
    let said = look(&tools, &sea.work.0, None, &Stop::default()).unwrap_err();
    assert_eq!(said, Trouble::Missing);
    // A gh that the project brings along is never started.
    let own = sea.work.0.join("bin");
    fs::create_dir(&own).unwrap();
    script(&own.join("gh"), "exit 0\n");
    let path = std::env::join_paths([&own, Path::new("/usr/bin")]).unwrap();
    assert_eq!(
        Tools::new(path, &sea.out.0)
            .find(&sea.work.0, "gh")
            .filter(|p| p.starts_with(&own)),
        None
    );
}

#[test]
fn a_fork_has_its_pull_request_where_it_came_from() {
    let sea = Sea::new();
    sea.answers("home", &home(Some("example/project")));
    sea.answers("find", &json!([listed(12, "open", "tide-keeper")]));
    let looked = sea.look().unwrap();
    assert_eq!(looked.pull.unwrap().number, 12);
    let asked = sea.asked();
    assert!(asked.contains("repos/example/project/pulls -f head=tide-keeper:tide-fix"));
}

#[test]
fn asks_for_no_pull_request_of_what_is_no_branch_of_its_own() {
    let sea = Sea::new();
    sea.work.git(&["checkout", "-q", "--detach"]);
    assert_eq!(sea.refusal(), DETACHED);
    sea.work.git(&["checkout", "-q", "main"]);
    assert_eq!(sea.look().unwrap().pull, None);
    assert!(!sea.asked().contains("pulls"));
    // Git refuses to make this one by its usual commands.
    let head = sea.head();
    sea.work.git(&["update-ref", "refs/heads/--repo=x", &head]);
    sea.work
        .git(&["symbolic-ref", "HEAD", "refs/heads/--repo=x"]);
    let before = sea.asked();
    assert_eq!(sea.refusal(), NAMED);
    assert_eq!(sea.asked(), before);
}

#[test]
fn asks_for_the_remote_only_when_nothing_names_one() {
    let sea = Sea::new();
    let git = |args: &[&str]| sea.work.git(args);
    let goes = |wanted| {
        let to = remote::choose(&sea.tools, &sea.work.0, "tide-fix", wanted);
        to.unwrap().full()
    };
    git(&["remote", "rename", "origin", "north"]);
    assert_eq!(goes(None), "example/project", "the only one");
    git(&[
        "remote",
        "add",
        "south",
        "git@github.example:deep/other.git",
    ]);
    let both = Trouble::Which(vec!["north".into(), "south".into()]);
    assert_eq!(sea.look().unwrap_err(), both);
    let look = |branch: &str| {
        let chosen = (branch.to_owned(), "north".to_owned());
        look(&sea.tools, &sea.work.0, Some(&chosen), &Stop::default())
    };
    assert!(look("tide-fix").is_ok());
    assert_eq!(goes(Some("north")), "example/project");
    assert_eq!(
        look("other").unwrap_err(),
        both,
        "chosen for another branch"
    );
    git(&["config", "branch.tide-fix.remote", "south"]);
    assert_eq!(goes(None), "deep/other");
    git(&["config", "branch.tide-fix.pushRemote", "north"]);
    assert_eq!(goes(None), "example/project");
    git(&[
        "remote",
        "set-url",
        "--add",
        "--push",
        "north",
        "git@github.example:a/b.git",
    ]);
    git(&[
        "remote",
        "set-url",
        "--add",
        "--push",
        "north",
        "git@github.example:c/d.git",
    ]);
    assert!(sea.refusal().contains("several addresses"));
}

#[test]
fn a_remote_that_reads_and_pushes_elsewhere_is_refused_before_anybody_is_asked() {
    let sea = Sea::new();
    let set = |key: &str, value: &str| sea.work.git(&["config", key, value]);
    let split = |why: &str| {
        let before = sea.asked();
        assert_eq!(sea.refusal(), remote::SPLIT, "{why}");
        assert_eq!(sea.asked(), before, "{why}");
    };
    set("remote.origin.pushurl", "git@github.example:deep/other.git");
    split("another repository");
    set(
        "remote.origin.pushurl",
        "git@code.example:example/project.git",
    );
    split("another server");
    sea.work
        .git(&["config", "--unset", "remote.origin.pushurl"]);
    let key = "url.git@code.example:.pushInsteadOf";
    set(key, "git@github.example:");
    split("another server by a rule");
    sea.work.git(&["config", "--unset", key]);
    set(
        "remote.origin.pushurl",
        "ssh://git@github.example:2222/example/project.git",
    );
    split("another door of the same server");
    set(
        "remote.origin.pushurl",
        "git@github.example:example/project.git\n",
    );
    assert_eq!(sea.refusal(), remote::FOREIGN);

    // Another way to the same repository is fine.
    set(
        "remote.origin.pushurl",
        "ssh://git@github.example/Example/project",
    );
    assert!(sea.look().is_ok());
    // A place that is no server is refused for reading as well.
    set("remote.origin.url", "/srv/project.git");
    assert_eq!(sea.refusal(), remote::FOREIGN);
    // A rule that leads both the same way decides what is shown.
    sea.work
        .git(&["config", "--unset", "remote.origin.pushurl"]);
    set("remote.origin.url", "tide:example/project");
    set("url.git@github.example:.insteadOf", "tide:");
    assert!(sea.look().is_ok());
    assert!(
        sea.asked()
            .contains("auth status --hostname github.example")
    );
}

#[test]
fn names_that_lead_nowhere_are_refused() {
    let sea = Sea::new();
    let set = |key: &str, value: &str| sea.work.git(&["config", key, value]);
    set("remote.pushDefault", "gone");
    assert_eq!(sea.refusal(), remote::ODD);
    set(
        "branch.tide-fix.pushRemote",
        "git@github.example:deep/other.git",
    );
    assert_eq!(sea.refusal(), remote::ODD);
    set("branch.tide-fix.pushRemote", "origin");
    assert!(sea.look().is_ok());
}

#[test]
fn a_password_in_an_address_is_never_shown() {
    let sea = Sea::new();
    let secret = "https://name:hunter2@files.example/example/project/more";
    sea.work.git(&["remote", "set-url", "origin", secret]);
    assert!(!sea.refusal().contains("hunter2"));
    let said = Trouble::quoting("No.", &format!("unable to access '{secret}/'"));
    assert!(said.say().contains("https://files.example/example"));
    assert!(!said.say().contains("hunter2") && !said.say().contains("name:"));
    sea.work.git(&[
        "remote",
        "set-url",
        "origin",
        "https://name:hunter2@github.example/example/project",
    ]);
    // The remote itself can't be reached that way here.
    let looked = remote::choose(&sea.tools, &sea.work.0, "tide-fix", None).unwrap();
    assert_eq!(looked.full(), "example/project");
    assert!(!sea.asked().contains("hunter2"));
}

#[test]
fn the_open_pull_request_wins_and_then_the_newest() {
    let sea = Sea::new();
    // The same branch name in somebody’s fork is another branch.
    let mut rows = vec![
        listed(30, "open", "stranger"),
        listed(12, "open", "Example"),
        listed(14, "closed", "example"),
    ];
    sea.answers("find", &json!(rows));
    let pull = || sea.look().unwrap().pull.unwrap();
    assert_eq!((pull().number, pull().state), (12, State::Open));
    rows[1]["draft"] = true.into();
    sea.answers("find", &json!(rows));
    assert_eq!(pull().state, State::Draft);
    rows.remove(1);
    sea.answers("find", &json!(rows));
    assert_eq!((pull().number, pull().state), (14, State::Closed));
    rows[1]["merged_at"] = "2026-12-30T01:00:00Z".into();
    sea.answers("find", &json!(rows));
    assert_eq!(pull().state, State::Merged);
}

#[test]
fn an_answer_that_makes_no_sense_is_not_guessed_at() {
    let sea = Sea::new();
    let strange = "gh answered in a way Axio doesn’t understand. Update gh, then try again.";
    for (kind, text) in [
        ("home", "echo '<html>'"),
        ("home", "echo '{}'"),
        ("find", "echo '{\"message\":\"odd\"}'"),
        ("find", "exec yes tide"),
    ] {
        let before = fs::read_to_string(sea.file(kind)).unwrap();
        sea.does(kind, text);
        let from = Instant::now();
        assert_eq!(sea.look().unwrap_err().say(), strange, "{kind}: {text}");
        assert!(from.elapsed() < Duration::from_secs(20), "{text}");
        sea.does(kind, &before);
    }
    // Missing and new fields are fine where nothing depends on them.
    let mut row = listed(12, "open", "example");
    row["title"] = Value::Null;
    row["html_url"] = Value::Null;
    row["moon"] = json!([1]);
    sea.answers("find", &json!([row]));
    let pull = sea.look().unwrap().pull.unwrap();
    assert_eq!((pull.title.as_str(), pull.address), ("", None));
}

#[test]
fn text_from_github_is_short_and_plain_and_only_its_own_pages_open() {
    let sea = Sea::new();
    let mut row = listed(12, "open", "example");
    row["title"] = format!("a\u{1b}[31m\nb\u{202e}{}", "x".repeat(5000)).into();
    row["html_url"] = "https://evil.example/pull/12".into();
    sea.answers("find", &json!([row]));
    let pull = sea.look().unwrap().pull.unwrap();
    assert!(pull.title.starts_with("a[31m bxxx") && pull.title.chars().count() == 201);
    assert_eq!(pull.address, None);
    let project = Repository::named(HOST, "example/project").unwrap();
    for (address, inside) in [
        (
            "https://github.example/example/project/runs/1",
            Some("runs/1"),
        ),
        (
            "https://github.example/Example/Project/pull/12",
            Some("pull/12"),
        ),
        ("https://github.example/example/project/", Some("")),
        ("https://github.example/example/project", None),
        ("https://github.example/example/project-2/runs/1", None),
        ("https://github.example/example/other/runs/1", None),
        (
            "https://github.example/example/project/../other/runs/1",
            None,
        ),
        ("https://github.example/example/project/runs/%2E%2e/1", None),
        ("https://github.example/example/project/runs/.%2e/1", None),
        (
            "https://github.example/login?to=/example/project/runs/1",
            None,
        ),
        ("http://github.example/example/project/runs/1", None),
        ("https://github.example", None),
        (
            "https://github.example.evil.example/example/project/x",
            None,
        ),
        (
            "https://github.example@evil.example/example/project/x",
            None,
        ),
        ("https://github.example:81/example/project/x", None),
        ("https://github.example/example/project/a b", None),
        ("https://github.example/example/project/a\\b", None),
        ("https://github.example/example/project/ä", None),
        ("javascript:alert(1)", None),
        ("file:///etc/passwd", None),
    ] {
        assert_eq!(page(address, &project), inside, "{address}");
    }
}

#[test]
fn only_the_page_of_the_pull_request_itself_opens() {
    let project = Repository::named(HOST, "example/project").unwrap();
    for (address, opens) in [
        ("https://github.example/example/project/pull/12", true),
        ("https://github.example/Example/Project/pull/12", true),
        ("https://github.example/example/project/pull/13", false),
        (
            "https://github.example/example/project/pull/12/files",
            false,
        ),
        ("https://github.example/example/project/pull/12?x=1", false),
        ("https://github.example/example/project/pull/012", false),
        ("https://github.example/example/other/pull/12", false),
        ("https://github.example/example/project/settings", false),
    ] {
        let mut row = listed(12, "open", "example");
        row["html_url"] = address.into();
        let pull = Pull::listed(&row, &project).unwrap();
        assert_eq!(pull.address.is_some(), opens, "{address}");
    }
}

#[test]
fn a_stopped_look_ends_gh_and_what_it_started() {
    let sea = Sea::new();
    // Neither listens to a polite end, and the second holds the output open.
    sea.does(
        "status",
        "trap '' TERM; sleep 60 & echo \"$$ $!\" > \"$here/waits\"; wait; sleep 60",
    );
    let (stop, waits) = (Stop::default(), sea.file("waits"));
    let person = stop.clone();
    let click = std::thread::spawn(move || {
        let end = Instant::now() + Duration::from_secs(20);
        let started = || fs::read_to_string(&waits).is_ok_and(|text| text.ends_with('\n'));
        while !started() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
        person.now();
        Instant::now()
    });
    let looked = look(&sea.tools, &sea.work.0, None, &stop);
    assert_eq!(looked.unwrap_err(), Trouble::Stopped);
    assert!(click.join().unwrap().elapsed() < Duration::from_secs(10));
    let text = fs::read_to_string(sea.file("waits")).unwrap();
    let programs: Vec<i32> = text
        .split_whitespace()
        .map(|n| n.parse().unwrap())
        .collect();
    assert_eq!(programs.len(), 2);
    let end = Instant::now() + Duration::from_secs(5);
    // SAFETY: signal 0 only asks whether the process is there.
    while programs
        .iter()
        .any(|pid| unsafe { libc::kill(*pid, 0) } == 0)
    {
        assert!(Instant::now() < end, "gh or its helper goes on");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn gh_gets_neither_axios_own_variables_nor_a_terminal() {
    // The test's own environment stands for Axio's.
    let sea = Sea::new();
    sea.does(
        "status",
        "(: < /dev/tty) 2>/dev/null && touch \"$here/terminal\"; true",
    );
    sea.look().unwrap();
    assert!(!sea.file("terminal").exists());
    let env = fs::read_to_string(sea.file("env-gh")).unwrap();
    for line in [
        "GH_PROMPT_DISABLED=1",
        "GH_NO_UPDATE_NOTIFIER=1",
        "NO_COLOR=1",
        "GH_PAGER=cat",
    ] {
        assert!(env.lines().any(|l| l == line), "no {line}");
    }
    let leaked = env.lines().find(|l| {
        [
            "AXIO",
            "CARGO",
            "OPENAI",
            "ANTHROPIC",
            "GH_TOKEN",
            "GH_REPO",
            "GH_HOST",
            "GIT_DIR",
            "GITHUB_TOKEN",
        ]
        .iter()
        .any(|p| l.starts_with(p))
    });
    assert_eq!(leaked, None);
}
