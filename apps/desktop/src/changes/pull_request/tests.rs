//! A made-up `gh` answers for GitHub, and a made-up `ssh` leads to a bare
//! repository beside the project. Nothing here reaches a network.
use super::gh::{Broken, Checks, page};
use super::question::{question, yes};
use super::*;
use crate::changes::tests::Repo;
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;

const HOST: &str = "github.example";

struct Sea {
    work: Repo,
    // Holds the programs, what they were asked and the bare repository.
    out: Repo,
    tools: Tools,
}

fn script(path: &Path, text: &str) {
    fs::write(path, format!("#!/bin/sh\n{text}")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

impl Sea {
    /// A project whose branch tide-fix is one commit past a pushed main.
    fn new() -> Sea {
        let (work, out) = (Repo::new(), Repo::new());
        out.git(&["init", "-q", "--bare", "-b", "main", "remote.git"]);
        fs::create_dir(out.0.join("bin")).unwrap();
        // Each kind of question has a file of its own that a test can replace.
        script(
            &out.0.join("bin/gh"),
            r#"here="${0%/*}"
printf '%s\n' "$*" >> "$here/asked"
env > "$here/env-gh"
case "$*" in
  --version) kind=version ;;
  "auth status"*) kind=status ;;
  *"--method GET"*) kind=find ;;
  *"--method POST"*) kind=open ;;
  api*) kind=home ;;
  "pr view"*) kind=view ;;
  *) echo "unexpected" >&2; exit 9 ;;
esac
. "$here/$kind"
"#,
        );
        script(
            &out.0.join("bin/ssh"),
            r#"here="${0%/*}"
for last; do :; done
env > "$here/env-ssh"
case "$last" in
  *receive-pack*) . "$here/receive" ;;
  *upload-pack*) . "$here/upload" ;;
esac
"#,
        );
        let bin = out.0.join("bin");
        let path = std::env::join_paths([&bin, Path::new("/usr/bin"), Path::new("/bin")]).unwrap();
        let sea = Sea {
            tools: Tools::new(path, &out.0),
            work,
            out,
        };
        sea.does("version", "echo 'gh version 2.63.2 (2024-12-05)'");
        sea.does(
            "status",
            "echo 'github.example'; echo '  - Logged in to github.example account tide-keeper (keyring)'; echo '  - Active account: true'; echo '  - Token: gho_************'",
        );
        sea.does("receive", r#"git receive-pack "$here/../remote.git""#);
        sea.does("upload", r#"git upload-pack "$here/../remote.git""#);
        sea.answers("home", &home(None));
        sea.answers("find", &json!([]));
        sea.does("open", "cat > \"$here/sent\"; echo '{\"number\":12,\"title\":\"new\",\"state\":\"open\",\"draft\":false,\"html_url\":\"https://github.example/example/project/pull/12\"}'");
        sea.answers("view", &view(12));
        sea.work.git(&[
            "remote",
            "add",
            "origin",
            "git@github.example:example/project.git",
        ]);
        sea.work.write("story.txt", "one\n");
        sea.work.commit();
        sea.publish("main");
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
    /// What the bare repository has for a branch.
    fn there(&self, branch: &str) -> Option<String> {
        let name = format!("refs/heads/{branch}");
        let args = ["for-each-ref", "--format=%(objectname)", &name];
        let bare = self.out.0.join("remote.git").display().to_string();
        let found = self.out.git(&[&["--git-dir", &bare][..], &args].concat());
        (!found.is_empty()).then_some(found)
    }
    fn refs(&self) -> String {
        let bare = self.out.0.join("remote.git").display().to_string();
        self.out
            .git(&["--git-dir", &bare, "for-each-ref", "--format=%(refname)"])
    }
    /// Puts a branch on the remote as another program would.
    fn publish(&self, branch: &str) {
        let bare = self.out.0.join("remote.git").display().to_string();
        self.work.git(&["push", "-q", &bare, branch]);
        let to = format!("refs/remotes/origin/{branch}");
        self.work.git(&["update-ref", &to, branch]);
    }
    fn commit(&self, subject: &str, body: &str) {
        self.work
            .git(&["commit", "-q", "--allow-empty", "-m", subject, "-m", body]);
    }
    fn head(&self) -> String {
        self.work.git(&["rev-parse", "HEAD"])
    }
    fn look(&self) -> Result<Looked, Trouble> {
        look(&self.tools, &self.work.0, None, &Stop::default(), &|| None)
    }
    fn plan(&self) -> Plan {
        self.look().unwrap().plan.unwrap()
    }
    fn refusal(&self) -> String {
        match self.look() {
            Ok(looked) => looked.plan.unwrap_err().say(),
            Err(trouble) => trouble.say(),
        }
    }
    fn carry_out(&self, plan: &Plan, words: Option<&Words>) -> Result<Done, Trouble> {
        carry_out(&self.tools, plan, words, &Stop::default(), &|_| {
            Own::default()
        })
    }
    /// Starts it, waits until the push has got as far as `started`, and stops.
    fn stopped(&self, plan: &Plan, words: Option<&Words>) -> String {
        self.stopping(plan, words).unwrap_err().say()
    }
    fn stopping(&self, plan: &Plan, words: Option<&Words>) -> Result<Done, Trouble> {
        let stop = Stop::default();
        std::thread::scope(|s| {
            let work = s.spawn(|| carry_out(&self.tools, plan, words, &stop, &|_| Own::default()));
            let end = Instant::now() + Duration::from_secs(20);
            while !self.file("started").exists() {
                assert!(Instant::now() < end && !work.is_finished());
                std::thread::sleep(Duration::from_millis(5));
            }
            let from = Instant::now();
            stop.now();
            let result = work.join().unwrap();
            assert!(from.elapsed() < Duration::from_secs(10));
            result
        })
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

fn view(number: u64) -> Value {
    json!({"number": number, "title": "feat: follow the tide", "state": "OPEN", "isDraft": false,
        "url": format!("https://{HOST}/example/project/pull/{number}"), "mergeable": "MERGEABLE",
        "reviewDecision": "REVIEW_REQUIRED", "baseRefName": "main", "headRefOid": "a".repeat(40),
        "statusCheckRollup": [
            {"__typename": "CheckRun", "name": "check", "workflowName": "ci", "status": "COMPLETED",
             "conclusion": "SUCCESS", "startedAt": "2026-12-30T01:00:00Z"}]})
}

fn all(done: Done) -> (Pull, String) {
    match done {
        Done::All { pull, say } => (*pull, say),
        Done::Pushed { say, .. } => panic!("not opened: {say}"),
    }
}

fn half(done: Result<Done, Trouble>) -> (String, Trouble) {
    match done.unwrap() {
        Done::Pushed { say, why } => (say, why),
        Done::All { say, .. } => panic!("opened: {say}"),
    }
}

fn words() -> Words {
    Words {
        title: "Follow the \"tide\" & $(moon)".into(),
        text: "It moves twice a day.\n\n- once\n- again ⚠️".into(),
        draft: true,
    }
}

#[test]
fn says_whether_gh_is_absent_signed_out_or_ready() {
    let sea = Sea::new();
    let looked = sea.look().unwrap();
    assert_eq!(looked.place.signed.version, "2.63.2");
    assert_eq!(looked.place.signed.account, "tide-keeper");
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
    let said = look(&tools, &sea.work.0, None, &Stop::default(), &|| None).unwrap_err();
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
fn reads_the_account_in_use_from_old_and_new_versions() {
    for (status, expected) in [
        (
            "  ✓ Logged in to github.example account ebb (keyring)",
            "ebb",
        ),
        (
            "  ✓ Logged in to github.example as ebb (/x/hosts.yml)",
            "ebb",
        ),
        (
            "  ✓ Logged in to github.example account ebb (keyring)\n  - Active account: false\n  ✓ Logged in to github.example account flood (keyring)\n  - Active account: true",
            "flood",
        ),
    ] {
        let sea = Sea::new();
        fs::write(sea.file("said"), status).unwrap();
        for stream in ["", " >&2"] {
            sea.does("status", &format!("cat \"$here/said\"{stream}"));
            assert_eq!(sea.look().unwrap().place.signed.account, expected);
        }
    }
}

#[test]
fn a_plan_names_everything_that_would_leave_and_what_stays() {
    let sea = Sea::new();
    sea.commit("docs: explain the moon", "");
    sea.work.write("story.txt", "two\n");
    sea.work.write("new.txt", "new\n");
    let plan = sea.plan();
    assert_eq!((plan.branch.as_str(), plan.commits), ("tide-fix", 2));
    assert_eq!(plan.words.title, "feat: follow the tide");
    assert_eq!(
        plan.words.text,
        "- feat: follow the tide\n- docs: explain the moon"
    );
    let ids = sea.work.git(&["log", "--format=%h", "--abbrev=10", "-2"]);
    let ids: Vec<_> = ids.lines().collect();
    let folder = sea.work.0.file_name().unwrap().to_string_lossy();
    let from = format!(
        "From: tide-fix in the folder {folder}, at commit {}.",
        ids[0]
    );
    let first = format!("• {} docs: explain the moon", ids[0]);
    let second = format!("• {} feat: follow the tide", ids[1]);
    let expected = [
        from.as_str(),
        "To: tide-fix in example/project on github.example, which is public. Everyone can read it.",
        "2 commits go out:",
        &first,
        &second,
        "The pull request asks to merge them into main. Its title and text go to GitHub too.",
        "Not committed, so staying on this computer: 2 changed files.",
        "gh 2.63.2 is signed in as tide-keeper.",
    ];
    assert_eq!(says(&plan, 5), expected);
    assert_eq!(says(&plan, 1)[3..5], [first.as_str(), "and 1 more"]);
    assert_eq!(verb(&plan), "Push and open");
    let (title, detail) = question(&plan);
    assert_eq!(title, "Push tide-fix and open a pull request?");
    assert_eq!(detail, expected.join("\n"));
    // Nothing was sent yet, and the token was never asked for.
    assert_eq!(sea.there("tide-fix"), None);
    assert!(!sea.asked().contains("POST") && !sea.asked().contains("token"));
}

#[test]
fn one_commit_gives_its_whole_message() {
    let plan = Sea::new().plan();
    assert_eq!(plan.words.title, "feat: follow the tide");
    assert_eq!(plan.words.text, "It moves twice a day.");
}

#[test]
fn a_fork_opens_its_pull_request_where_it_came_from() {
    let sea = Sea::new();
    sea.answers("home", &home(Some("example/project")));
    let plan = sea.plan();
    assert_eq!(plan.place.head.full(), "tide-keeper/project");
    assert!(
        says(&plan, 5)
            .iter()
            .any(|line| line.starts_with("The pull request opens in example/project, which"))
    );
    sea.carry_out(&plan, Some(&words())).unwrap();
    let sent: Value = serde_json::from_slice(&fs::read(sea.file("sent")).unwrap()).unwrap();
    assert_eq!(sent["head"], "tide-keeper:tide-fix");
    assert!(
        sea.asked()
            .contains("--method POST repos/example/project/pulls")
    );
}

#[test]
fn refuses_what_is_no_branch_of_its_own() {
    let sea = Sea::new();
    sea.work.git(&["checkout", "-q", "--detach"]);
    assert_eq!(sea.refusal(), DETACHED);
    sea.work.git(&["checkout", "-q", "main"]);
    assert!(
        sea.refusal()
            .starts_with("main is the branch that pull requests go into.")
    );
    sea.work.git(&["checkout", "-q", "-b", "still"]);
    assert!(
        sea.refusal()
            .starts_with("still has no commits that main doesn’t have.")
    );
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
    git(&["remote", "rename", "origin", "north"]);
    assert_eq!(sea.plan().place.remote, "north", "the only one");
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
        look(
            &sea.tools,
            &sea.work.0,
            Some(&chosen),
            &Stop::default(),
            &|| None,
        )
    };
    assert_eq!(look("tide-fix").unwrap().place.remote, "north");
    assert_eq!(
        look("other").unwrap_err(),
        both,
        "chosen for another branch"
    );
    git(&["config", "branch.tide-fix.remote", "south"]);
    assert_eq!(sea.look().unwrap().place.remote, "south");
    git(&["config", "branch.tide-fix.pushRemote", "north"]);
    assert_eq!(sea.look().unwrap().place.remote, "north");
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
        assert!(!sea.file("env-ssh").exists(), "{why}");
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
    assert_eq!(sea.plan().place.head.full(), "example/project");
    // A place that is no server is refused for reading as well.
    let bare = sea.out.0.join("remote.git").display().to_string();
    set("remote.origin.url", &bare);
    assert_eq!(sea.refusal(), remote::FOREIGN);
    // A rule that leads both the same way decides what is shown.
    sea.work
        .git(&["config", "--unset", "remote.origin.pushurl"]);
    set("remote.origin.url", "tide:example/project");
    set("url.git@github.example:.insteadOf", "tide:");
    let plan = sea.plan();
    assert_eq!(plan.place.head.host, HOST);
    // Either address belongs to what was reviewed.
    set(
        "remote.origin.url",
        "ssh://git@github.example/example/project",
    );
    set("remote.origin.pushurl", "tide:example/project");
    let said = sea.carry_out(&plan, Some(&words())).unwrap_err();
    assert_eq!(said, CHANGED.into());
}

#[test]
fn mirrors_and_names_that_lead_nowhere_are_refused() {
    let sea = Sea::new();
    let set = |key: &str, value: &str| sea.work.git(&["config", key, value]);
    set("remote.origin.mirror", "true");
    assert_eq!(sea.refusal(), remote::MIRROR);
    set("remote.origin.mirror", "false");
    set("remote.pushDefault", "gone");
    assert_eq!(sea.refusal(), remote::ODD);
    set(
        "branch.tide-fix.pushRemote",
        "git@github.example:deep/other.git",
    );
    assert_eq!(sea.refusal(), remote::ODD);
    set("branch.tide-fix.pushRemote", "origin");
    assert_eq!(sea.plan().place.remote, "origin");
}

#[test]
fn a_password_in_an_address_is_never_shown() {
    let sea = Sea::new();
    let secret = "https://name:hunter2@files.example/example/project/more";
    sea.work.git(&["remote", "set-url", "origin", secret]);
    assert!(!sea.refusal().contains("hunter2"));
    let said = refused(&format!("fatal: unable to access '{secret}/': no route\n"));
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
    assert_eq!(looked.repository.full(), "example/project");
    assert!(!sea.asked().contains("hunter2"));
}

#[test]
fn pushes_the_reviewed_commit_and_opens_one_pull_request() {
    let sea = Sea::new();
    sea.work.git(&["tag", "-a", "v1", "-m", "tag"]);
    sea.work.git(&["branch", "other"]);
    sea.work.git(&["config", "push.followTags", "true"]);
    let plan = sea.plan();
    let (pull, say) = all(sea.carry_out(&plan, Some(&words())).unwrap());
    assert_eq!(
        say,
        "Pushed 1 commit to example/project and opened pull request #12 in example/project."
    );
    assert_eq!((pull.number, pull.checks.passed), (12, 1));
    assert_eq!(sea.there("tide-fix"), Some(sea.head()));
    assert_eq!(sea.refs(), "refs/heads/main\nrefs/heads/tide-fix");
    assert_eq!(
        sea.work.git(&["rev-parse", "--abbrev-ref", "@{upstream}"]),
        "origin/tide-fix"
    );
    let sent: Value = serde_json::from_slice(&fs::read(sea.file("sent")).unwrap()).unwrap();
    let Words { title, text, .. } = words();
    assert_eq!(
        sent,
        json!({"title": title, "body": text, "head": "example:tide-fix", "base": "main", "draft": true})
    );
    let asked = sea.asked();
    assert!(
        !asked.contains("moon") && !asked.contains("twice"),
        "{asked}"
    );
    assert_eq!(asked.matches("--method POST").count(), 1);
}

#[test]
fn only_what_the_remote_has_now_is_left_out_of_the_count() {
    let sea = Sea::new();
    let line = |plan: &Plan, start: &str| {
        let lines = says(plan, 5);
        assert!(lines.iter().any(|l| l.starts_with(start)), "{lines:?}");
    };
    // Its first commit was on the remote once, in a branch that is gone now.
    sea.work
        .git(&["update-ref", "refs/remotes/origin/gone", "tide-fix"]);
    sea.commit("fix: a second one", "");
    let plan = sea.plan();
    assert_eq!(plan.commits, 2);
    line(&plan, "2 commits go out:");

    // An old copy of main has this work, but main itself was put back.
    sea.work
        .git(&["update-ref", "refs/remotes/origin/main", "HEAD~1"]);
    assert_eq!(sea.plan().commits, 2);

    // Main has moved to a commit that isn't here, so only the old copy is
    // left to count against, and that may miss some.
    let far = Repo::new();
    far.write("far.txt", "far\n");
    far.commit();
    let bare = sea.out.0.join("remote.git").display().to_string();
    far.git(&["push", "-q", "--force", &bare, "main"]);
    let plan = sea.plan();
    assert_eq!((plan.commits, plan.floor), (1, true));
    line(&plan, "At least 1 commit goes out:");
    let (_, say) = all(sea.carry_out(&plan, Some(&words())).unwrap());
    assert!(
        say.starts_with("Pushed at least 1 commit to example/project and opened"),
        "{say}"
    );

    // Once the branch is there, its own tip gives a sure number.
    sea.commit("fix: a third one", "");
    let plan = sea.plan();
    assert_eq!((plan.commits, plan.floor), (1, false));
    line(&plan, "1 commit goes out:");
}

#[test]
fn a_branch_without_a_commit_has_nothing_to_push() {
    let sea = Sea::new();
    sea.work.git(&["checkout", "-q", "--orphan", "empty"]);
    let before = sea.asked();
    assert_eq!(sea.refusal(), UNBORN);
    assert_eq!(sea.asked(), before);
}

#[test]
fn exactly_the_reviewed_commit_goes_to_exactly_the_reviewed_branch() {
    let sea = Sea::new();
    // Git takes a full ID for a branch of that name, if there is one.
    let named = format!("refs/heads/{}", sea.head());
    sea.work.git(&["update-ref", &named, "main"]);
    sea.carry_out(&sea.plan(), Some(&words())).unwrap();
    assert_eq!(sea.there("tide-fix"), Some(sea.head()));

    // And it takes a branch for another one whose name only ends like it.
    for other in [
        "refs/heads/refs/heads/tide-fix",
        "refs/tags/refs/heads/tide-fix",
        "refs/refs/heads/tide-fix",
        "refs/remotes/refs/heads/tide-fix",
        "refs/remotes/refs/heads/tide-fix/HEAD",
    ] {
        let sea = Sea::new();
        let bare = sea.out.0.join("remote.git").display().to_string();
        let main = sea.work.git(&["rev-parse", "main"]);
        sea.out
            .git(&["--git-dir", &bare, "update-ref", other, &main]);
        assert!(sea.refusal().contains(other), "{other}: {}", sea.refusal());
    }
}

#[test]
fn the_place_that_gets_the_push_says_whether_it_arrived() {
    // GitHub takes names in any case, so these lead to one repository.
    let sea = Sea::new();
    let to = "git@github.example:Example/project.git";
    sea.work.git(&["config", "remote.origin.pushurl", to]);
    let push = |upload: &str| {
        sea.does(
            "upload",
            &format!("case \"$last\" in *Example*) {upload} ;; *) exit 1 ;; esac"),
        );
    };
    let real = r#"git upload-pack "$here/../remote.git""#;
    push(real);
    let plan = sea.plan();
    sea.does(
        "receive",
        &format!("{}; exit 1", r#"git receive-pack "$here/../remote.git""#),
    );
    all(sea.carry_out(&plan, Some(&words())).unwrap());
    assert_eq!(sea.there("tide-fix"), Some(sea.head()));

    // The other address knows nothing about a push, so it isn’t asked.
    sea.commit("fix: a second one", "");
    let plan = sea.plan();
    sea.does("receive", "exit 1");
    sea.does(
        "upload",
        &format!("case \"$last\" in *Example*) exit 1 ;; *) {real} ;; esac"),
    );
    let said = sea.carry_out(&plan, None).unwrap_err().say();
    assert_eq!(said, UNKNOWN);
}

#[test]
fn nothing_from_the_settings_goes_along_with_a_push() {
    for (key, value) in [("push.pushOption", "ci.skip"), ("push.gpgSign", "true")] {
        let sea = Sea::new();
        let bare = sea.out.0.join("remote.git");
        let at = bare.display().to_string();
        sea.out.git(&[
            "--git-dir",
            &at,
            "config",
            "receive.advertisePushOptions",
            "true",
        ]);
        script(
            &bare.join("hooks/pre-receive"),
            "echo \"$GIT_PUSH_OPTION_COUNT\" > options\n",
        );
        sea.work.git(&["config", key, value]);
        sea.carry_out(&sea.plan(), Some(&words())).unwrap();
        let options = fs::read_to_string(bare.join("options")).unwrap();
        assert!(matches!(options.trim(), "" | "0"), "{key}: {options}");
    }
}

#[test]
fn a_changed_branch_remote_or_hook_is_reviewed_again() {
    let sea = Sea::new();
    let refused = |plan: &Plan| {
        assert_eq!(
            sea.carry_out(plan, Some(&words())).unwrap_err().say(),
            CHANGED
        );
        assert_eq!(sea.there("tide-fix"), None);
    };
    let plan = sea.plan();
    sea.commit("fix: one more", "");
    refused(&plan);
    let plan = sea.plan();
    sea.work.git(&[
        "remote",
        "set-url",
        "origin",
        "git@github.example:deep/other.git",
    ]);
    refused(&plan);
    let plan = sea.plan();
    script(&sea.work.0.join(".git/hooks/pre-push"), "exit 0\n");
    refused(&plan);
    assert!(!sea.asked().contains("POST"));
}

#[test]
fn what_changes_while_gh_answers_is_not_pushed() {
    for change in [
        "remote set-url origin git@github.example:deep/other.git",
        "commit -q --allow-empty -m late",
    ] {
        let sea = Sea::new();
        let plan = sea.plan();
        let work = sea.work.0.display();
        sea.does(
            "find",
            &format!(
                "git -C '{work}' -c user.name=T -c user.email=t@example.invalid {change}; echo '[]'"
            ),
        );
        let said = sea.carry_out(&plan, Some(&words())).map(|_| ());
        assert_eq!(said, Err(CHANGED.into()), "{change}");
        assert_eq!(sea.there("tide-fix"), None, "{change}");
        assert!(!sea.asked().contains("POST"));
    }
}

#[test]
fn what_gh_or_github_says_otherwise_by_now_is_reviewed_again() {
    let fork = |change: fn(&mut Value)| {
        let mut row = home(Some("example/project"));
        row["private"] = true.into();
        change(&mut row);
        row.to_string()
    };
    let account = "echo '  - Logged in to github.example account ebb (keyring)'";
    let changes = [
        ("another account", "status", account.to_owned()),
        (
            "private to public",
            "answer-home",
            fork(|row| row["private"] = false.into()),
        ),
        // The pull request would still go where the review said.
        (
            "this branch is the default one",
            "answer-home",
            fork(|row| row["default_branch"] = "tide-fix".into()),
        ),
        (
            "another branch to merge into",
            "answer-home",
            fork(|row| row["parent"]["default_branch"] = "ebb".into()),
        ),
        (
            "forked from another one",
            "answer-home",
            fork(|row| row["parent"]["full_name"] = "deep/project".into()),
        ),
    ];
    for (change, file, now) in &changes {
        // The second time, the commits are there and only opening is left, as
        // it is for Try again.
        for (late, pushed) in [(false, false), (true, false), (false, true), (true, true)] {
            let sea = Sea::new();
            sea.answers("home", &serde_json::from_str(&fork(|_| {})).unwrap());
            if pushed {
                sea.publish("tide-fix");
            }
            let plan = sea.plan();
            assert_eq!(plan.pushes, !pushed);
            fs::write(sea.file("now"), now).unwrap();
            let change_it = format!("cp \"$here/now\" \"$here/{file}\"");
            if late {
                sea.does("find", &format!("{change_it}; echo '[]'"));
            } else {
                fs::copy(sea.file("now"), sea.file(file)).unwrap();
            }
            let before = sea.there("tide-fix");
            let said = sea.carry_out(&plan, Some(&words())).map(|_| ());
            assert_eq!(said, Err(CHANGED.into()), "{change}");
            assert_eq!(sea.there("tide-fix"), before, "{change}");
            assert!(!sea.asked().contains("POST"), "{change}");
        }
    }
}

#[test]
fn a_new_commit_never_carries_the_checks_of_the_old_one() {
    let sea = Sea::new();
    sea.publish("tide-fix");
    let mut row = view(12);
    row["headRefOid"] = sea.head().into();
    sea.answers("view", &row);
    sea.answers("find", &json!([listed(12, "open", "example")]));
    sea.commit("fix: a second one", "");
    let plan = sea.plan();
    sea.does("view", "exit 1");
    let done = sea.carry_out(&plan, None).unwrap();
    let (pull, _) = all(done);
    assert_eq!(pull.head, sea.head());
    assert_eq!(pull.checks, Checks::default());
    assert_eq!(pull.merges, None);
}

#[test]
fn a_hook_is_named_before_it_runs_and_can_stop_the_push() {
    let sea = Sea::new();
    let hook = sea.work.0.join(".git/hooks/pre-push");
    script(&hook, "echo 'The tide test failed.' >&2\nexit 1\n");
    let plan = sea.plan();
    let said = says(&plan, 5).join(" ");
    assert!(
        said.contains("a program that can do whatever you can: .git/hooks/pre-push."),
        "{said}"
    );
    let said = sea.carry_out(&plan, Some(&words())).unwrap_err().say();
    assert_eq!(said, format!("{HOOK} It said: The tide test failed."));
    assert_eq!(sea.there("tide-fix"), None);
    script(&hook, "touch \"$HOME/ran\"\n");
    sea.carry_out(&sea.plan(), Some(&words())).unwrap();
    assert!(sea.out.0.join("ran").exists());
}

#[test]
fn a_remote_that_moved_changes_nothing() {
    let sea = Sea::new();
    sea.publish("tide-fix");
    let plan = {
        sea.commit("fix: mine", "");
        sea.plan()
    };
    assert_eq!((plan.commits, plan.pushes), (1, true));
    // Somebody else pushes between the review and the click.
    let other = sea.work.git(&[
        "commit-tree",
        "HEAD~1^{tree}",
        "-p",
        "HEAD~1",
        "-m",
        "theirs",
    ]);
    let bare = sea.out.0.join("remote.git").display().to_string();
    sea.work
        .git(&["push", "-q", &bare, &format!("{other}:refs/heads/tide-fix")]);
    let said = sea.carry_out(&plan, Some(&words())).unwrap_err().say();
    assert!(
        said.starts_with("tide-fix on GitHub has commits that"),
        "{said}"
    );
    assert_eq!(sea.there("tide-fix"), Some(other.clone()));
    assert_eq!(sea.refusal(), said);
    assert_eq!(sea.there("tide-fix"), Some(other));
    assert!(!sea.asked().contains("POST"));
}

#[test]
fn what_the_remote_says_about_a_refusal_is_quoted() {
    let sea = Sea::new();
    let hook = sea.out.0.join("remote.git/hooks/pre-receive");
    script(
        &hook,
        "printf 'Rule 7: \\033[31msign\\033[0m your work.\\n' >&2\nexit 1\n",
    );
    let said = sea
        .carry_out(&sea.plan(), Some(&words()))
        .unwrap_err()
        .say();
    assert!(
        said.starts_with("example/project refused the push. It said: Rule 7: "),
        "{said}"
    );
    assert!(said.contains("sign") && !said.contains('\u{1b}'));
}

#[test]
fn a_push_stopped_in_the_middle_says_whether_it_arrived() {
    let sea = Sea::new();
    let plan = sea.plan();
    sea.does("receive", "touch \"$here/started\"; sleep 30");
    assert_eq!(sea.stopped(&plan, Some(&words())), STOPPED);
    assert_eq!(sea.there("tide-fix"), None);

    fs::remove_file(sea.file("started")).unwrap();
    sea.does(
        "receive",
        "git receive-pack \"$here/../remote.git\"; touch \"$here/started\"; sleep 30",
    );
    // It had arrived, and that wins over the stop.
    let (said, why) = half(sea.stopping(&plan, Some(&words())));
    assert_eq!(
        said,
        "Pushed. You stopped before the pull request was opened."
    );
    assert_eq!(why, Trouble::Stopped);
    assert_eq!(sea.there("tide-fix"), Some(sea.head()));
    assert!(!sea.asked().contains("POST"));
    // The next look knows it, and offers only what is left to do.
    let plan = sea.plan();
    assert_eq!(
        (plan.pushes, plan.commits, verb(&plan).as_str()),
        (false, 0, "Open pull request")
    );

    sea.commit("fix: again", "");
    let plan = sea.plan();
    fs::remove_file(sea.file("started")).unwrap();
    sea.does("receive", "touch \"$here/started\"; sleep 30");
    sea.does("upload", "exit 1");
    assert_eq!(sea.stopped(&plan, Some(&words())), UNKNOWN);
}

#[test]
fn a_pull_request_opened_before_an_error_is_found_and_not_opened_twice() {
    let sea = Sea::new();
    let plan = sea.plan();
    let made = json!([listed(12, "open", "example")]);
    fs::write(sea.file("made"), made.to_string()).unwrap();
    sea.does(
        "open",
        "cat > /dev/null; cp \"$here/made\" \"$here/answer-find\"; echo 'gh: timeout' >&2; exit 1",
    );
    let (pull, say) = all(sea.carry_out(&plan, Some(&words())).unwrap());
    assert_eq!(pull.number, 12);
    assert!(say.contains("opened pull request #12"));
    // Asking once more only shows it.
    let (_, say) = all(sea.carry_out(&plan, Some(&words())).unwrap());
    assert_eq!(
        say,
        "tide-fix already has pull request #12, so nothing was pushed or opened."
    );
    assert_eq!(sea.asked().matches("--method POST").count(), 1);
}

#[test]
fn pushing_and_opening_are_two_results_and_only_the_second_is_tried_again() {
    let sea = Sea::new();
    script(
        &sea.work.0.join(".git/hooks/pre-push"),
        "echo run >> \"$HOME/runs\"\n",
    );
    let mut plan = sea.plan();
    let opens = fs::read_to_string(sea.file("open")).unwrap();
    sea.does(
        "open",
        "cat > /dev/null; echo 'gh: Draft pull requests are not supported (HTTP 422)' >&2; exit 1",
    );
    let (said, _) = half(sea.carry_out(&plan, Some(&words())));
    assert!(
        said.starts_with("Pushed. The pull request couldn’t be opened: GitHub didn’t do that."),
        "{said}"
    );
    assert!(said.contains("Draft pull requests are not supported"));
    assert_eq!(sea.there("tide-fix"), Some(sea.head()));

    // From here on nothing can be pushed, and nothing needs to be.
    plan.pushed();
    assert_eq!(question(&plan).0, "Open a pull request for tide-fix?");
    assert!(!says(&plan, 5).join(" ").contains("hook"));
    sea.does("receive", "exit 1");
    // Signed out in the middle, so not even the second look works.
    let finds = fs::read_to_string(sea.file("find")).unwrap();
    sea.does(
        "open",
        "cat > /dev/null; echo 'exit 4' > \"$here/find\"; exit 4",
    );
    let (said, why) = half(sea.carry_out(&plan, Some(&words())));
    assert!(
        said.starts_with("Axio can’t tell whether the pull request was opened:"),
        "{said}"
    );
    assert_eq!(
        why.sign_in().unwrap(),
        "gh auth login --hostname github.example"
    );

    sea.does("find", &finds);
    sea.does("open", &opens);
    let (pull, say) = all(sea.carry_out(&plan, Some(&words())).unwrap());
    assert_eq!(pull.number, 12);
    assert_eq!(say, "Opened pull request #12 in example/project.");
    assert_eq!(fs::read_to_string(sea.out.0.join("runs")).unwrap(), "run\n");
}

#[test]
fn an_open_pull_request_is_shown_and_takes_more_commits() {
    let sea = Sea::new();
    sea.publish("tide-fix");
    let on_github = |state: &str| {
        let mut row = view(12);
        row["headRefOid"] = sea.there("tide-fix").into();
        row["state"] = state.into();
        sea.answers("view", &row);
        let state = if state == "OPEN" { "open" } else { "closed" };
        // The same branch name in somebody's fork is another branch.
        sea.answers(
            "find",
            &json!([
                listed(30, "open", "stranger"),
                listed(12, state, "Example"),
                listed(3, "closed", "example")
            ]),
        );
    };
    on_github("OPEN");
    let looked = sea.look().unwrap();
    assert_eq!(looked.pull.as_ref().unwrap().number, 12);
    assert_eq!(looked.glance.ahead, Some(0));
    assert!(
        looked
            .plan
            .unwrap_err()
            .say()
            .starts_with("GitHub already has every commit")
    );

    sea.commit("fix: a second one", "");
    let looked = sea.look().unwrap();
    assert_eq!(looked.glance.ahead, Some(1));
    let plan = looked.plan.unwrap();
    assert_eq!(
        (verb(&plan).as_str(), yes(&plan)),
        ("Push 1 commit", "Push")
    );
    assert!(says(&plan, 5).contains(&"They join pull request #12 into main.".to_owned()));
    assert_eq!(question(&plan).0, "Push 1 commit to pull request #12?");
    let (_, say) = all(sea.carry_out(&plan, None).unwrap());
    assert_eq!(
        say,
        "Pushed 1 commit to example/project, for pull request #12."
    );
    assert_eq!(sea.there("tide-fix"), Some(sea.head()));

    // It is merged between the review and the click.
    on_github("OPEN");
    sea.commit("fix: a third one", "");
    let plan = sea.plan();
    let before = sea.there("tide-fix");
    on_github("MERGED");
    let said = sea.carry_out(&plan, None).unwrap_err().say();
    assert!(
        said.starts_with("Pull request #12 is no longer open."),
        "{said}"
    );
    assert_eq!(sea.there("tide-fix"), before);
    // A merged one is shown, and new commits can have another.
    let looked = sea.look().unwrap();
    assert_eq!(looked.pull.unwrap().state, State::Merged);
    assert_eq!(verb(&looked.plan.unwrap()), "Push and open");
}

#[test]
fn an_answer_that_makes_no_sense_is_not_guessed_at() {
    let sea = Sea::new();
    sea.publish("tide-fix");
    sea.answers("find", &json!([listed(12, "open", "example")]));
    let strange = "gh answered in a way Axio doesn’t understand. Update gh, then try again.";
    for (kind, text) in [
        ("home", "echo '<html>'"),
        ("home", "echo '{}'"),
        ("find", "echo '{\"message\":\"odd\"}'"),
        ("view", "echo '{\"number\":12}'"),
        ("view", "echo '{\"number\":12,\"state\":\"LOST\"}'"),
        ("view", "echo '{\"number\":13,\"state\":\"OPEN\"}'"),
        ("view", "exec yes tide"),
    ] {
        let before = fs::read_to_string(sea.file(kind)).unwrap();
        sea.does(kind, text);
        let from = Instant::now();
        assert_eq!(sea.look().unwrap_err().say(), strange, "{kind}: {text}");
        assert!(from.elapsed() < Duration::from_secs(20), "{text}");
        sea.does(kind, &before);
    }
    // Missing and new fields are fine where nothing depends on them.
    sea.does(
        "view",
        "echo '{\"number\":12,\"state\":\"OPEN\",\"moon\":[1]}'",
    );
    let pull = sea.look().unwrap().pull.unwrap();
    assert_eq!(
        (pull.title.as_str(), pull.address, pull.merges),
        ("", None, None)
    );
    assert_eq!(pull.checks.all(), "No checks");
}

#[test]
fn text_from_github_is_short_and_plain_and_only_its_own_pages_open() {
    let sea = Sea::new();
    let mut row = view(12);
    row["title"] = format!("a\u{1b}[31m\nb\u{202e}{}", "x".repeat(5000)).into();
    row["url"] = "https://evil.example/pull/12".into();
    row["statusCheckRollup"] = json!([
        {"name": "far", "status": "COMPLETED", "conclusion": "FAILURE", "detailsUrl": "https://evil.example/x"},
        {"name": "beside", "status": "COMPLETED", "conclusion": "FAILURE", "detailsUrl": "https://github.example/example/other/actions/runs/1"},
        {"name": "near", "status": "COMPLETED", "conclusion": "TIMED_OUT", "detailsUrl": "https://github.example/example/project/actions/runs/1"},
        {"context": "old", "state": "ERROR"},
    ]);
    sea.answers("find", &json!([listed(12, "open", "example")]));
    sea.answers("view", &row);
    let pull = sea.look().unwrap().pull.unwrap();
    assert!(pull.title.starts_with("a[31m bxxx") && pull.title.chars().count() == 201);
    assert_eq!(pull.address, None);
    let near = "https://github.example/example/project/actions/runs/1".to_owned();
    let broken = |name: &str, address| Broken {
        name: name.into(),
        address,
    };
    assert_eq!(
        pull.checks.broken,
        [
            broken("far", None),
            broken("beside", None),
            broken("near", Some(near)),
            broken("old", None)
        ]
    );
    assert_eq!(pull.checks.summary().unwrap(), "4 checks failing");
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
        let mut row = view(12);
        row["url"] = address.into();
        let pull = Pull::viewed(&row, &project).unwrap();
        assert_eq!(pull.address.is_some(), opens, "{address}");
    }
}

#[test]
fn checks_are_summed_up_by_their_last_run() {
    let project = Repository::named(HOST, "example/project").unwrap();
    let run = |name: &str, status: &str, conclusion: &str, start: &str| json!({"name": name, "workflowName": "ci", "status": status, "conclusion": conclusion, "startedAt": start});
    let read = |rows: Value| {
        let mut row = view(12);
        row["statusCheckRollup"] = rows;
        Pull::viewed(&row, &project).unwrap().checks
    };
    let checks = read(json!([
        run("linux", "COMPLETED", "FAILURE", "2026-12-30T01:00:00Z"),
        run("linux", "COMPLETED", "SUCCESS", "2026-12-30T02:00:00Z"),
        run("docs", "COMPLETED", "SKIPPED", ""),
        run("notes", "COMPLETED", "NEUTRAL", ""),
        {"context": "deploy", "state": "SUCCESS"},
    ]));
    assert_eq!(
        checks,
        Checks {
            passed: 2,
            skipped: 2,
            ..Checks::default()
        }
    );
    assert_eq!(checks.summary().unwrap(), "2 checks passed");
    assert_eq!(checks.all(), "Checks: 2 passed, 2 skipped");
    let checks = read(json!([
        run("linux", "COMPLETED", "SUCCESS", ""),
        run("macos", "IN_PROGRESS", "", ""),
        run("windows", "QUEUED", "", ""),
    ]));
    assert_eq!(checks.summary().unwrap(), "Checks running · 1 of 3");
    let checks = read(json!([run("reef", "COMPLETED", "MELTED", "")]));
    assert_eq!(checks.summary().unwrap(), "1 check failing");
    assert_eq!(read(Value::Null).summary(), None);
    // A check says nothing about a commit it never saw.
    let pull = Pull::viewed(&view(12), &project).unwrap();
    assert_eq!(pull.checked().unwrap(), "1 check passed on aaaaaaaaaa");
}

#[test]
fn a_repeated_read_follows_the_branch_and_notices_a_limit() {
    let sea = Sea::new();
    let place = sea.look().unwrap().place;
    let read = |last| {
        let stop = Stop::default();
        read(&sea.tools, &sea.work.0, &place, None, last, &stop)
    };
    assert_eq!(read(None).unwrap().unwrap().pull, None);
    sea.answers("find", &json!([listed(12, "open", "example")]));
    let seen = read(None).unwrap().unwrap();
    let pull = seen.pull.unwrap();
    assert_eq!((pull.number, seen.glance.branch.as_str()), (12, "tide-fix"));
    // A known open one needs only one question.
    let before = sea.asked().lines().count();
    read(Some(("tide-fix", &pull))).unwrap();
    assert_eq!(sea.asked().lines().count(), before + 1);
    sea.does(
        "view",
        "echo 'gh: API rate limit exceeded for user ID 1. (HTTP 403)' >&2; exit 1",
    );
    assert_eq!(read(Some(("tide-fix", &pull))), Err(Trouble::Limited));
    sea.does("view", "echo 'gh: Bad credentials (HTTP 401)' >&2; exit 1");
    assert_eq!(
        read(Some(("tide-fix", &pull))),
        Err(Trouble::SignedOut(HOST.into()))
    );
    // Another repository needs the person's click again.
    sea.work.git(&[
        "remote",
        "set-url",
        "origin",
        "git@github.example:deep/other.git",
    ]);
    let before = sea.asked();
    assert_eq!(read(Some(("tide-fix", &pull))), Ok(None));
    assert_eq!(sea.asked(), before);
}

#[test]
fn a_repeated_read_asks_nobody_new_after_a_change_of_branch() {
    let sea = Sea::new();
    let git = |args: &[&str]| sea.work.git(args);
    git(&["config", "branch.tide-fix.remote", "origin"]);
    let other = "git@github.example:deep/other.git";
    git(&["remote", "add", "south", other]);
    let place = sea.look().unwrap().place;
    let chosen = ("tide-fix".to_owned(), "origin".to_owned());
    let quiet = |why: &str, chosen| {
        let before = sea.asked();
        let stop = Stop::default();
        let read = read(&sea.tools, &sea.work.0, &place, chosen, None, &stop);
        assert_eq!(read, Ok(None), "{why}");
        assert_eq!(sea.asked(), before, "{why}");
    };
    git(&["checkout", "-q", "-b", "ebb"]);
    git(&["config", "branch.ebb.pushRemote", "south"]);
    quiet("its own setting", Some(&chosen));
    git(&["config", "--unset", "branch.ebb.pushRemote"]);
    git(&["config", "remote.pushDefault", "south"]);
    quiet("the setting for all", Some(&chosen));
    git(&["config", "--unset", "remote.pushDefault"]);
    git(&["config", "branch.ebb.remote", "south"]);
    quiet("where it came from", Some(&chosen));
    git(&["config", "--unset", "branch.ebb.remote"]);
    git(&["remote", "rename", "origin", "north"]);
    quiet("nothing says where", Some(&chosen));
    // A stopped read asks nobody either.
    git(&["remote", "remove", "south"]);
    let before = sea.asked();
    let stop = Stop::default();
    stop.now();
    let read = read(&sea.tools, &sea.work.0, &place, None, None, &stop);
    assert_eq!(read, Err(Trouble::Stopped));
    assert_eq!(sea.asked(), before);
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
    let looked = look(&sea.tools, &sea.work.0, None, &stop, &|| None);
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
fn neither_program_gets_axios_own_variables_or_a_terminal() {
    // The test's own environment stands for Axio's.
    let sea = Sea::new();
    sea.does("status", "echo 'Logged in to github.example account ebb'; (: < /dev/tty) 2>/dev/null && touch \"$here/terminal\"; true");
    sea.carry_out(&sea.plan(), Some(&words())).unwrap();
    assert!(!sea.file("terminal").exists());
    for (name, own) in [
        (
            "env-gh",
            &[
                "GH_PROMPT_DISABLED=1",
                "GH_NO_UPDATE_NOTIFIER=1",
                "NO_COLOR=1",
                "GH_PAGER=cat",
            ][..],
        ),
        (
            "env-ssh",
            &[
                "GIT_TERMINAL_PROMPT=0",
                "SSH_ASKPASS_REQUIRE=never",
                "GCM_INTERACTIVE=never",
            ],
        ),
    ] {
        let env = fs::read_to_string(sea.file(name)).unwrap();
        for line in own {
            assert!(env.lines().any(|l| l == *line), "{name} lacks {line}");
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
}

#[test]
fn words_are_checked_before_they_are_sent() {
    let with = |title: &str, text: &str| {
        check_words(&Words {
            title: title.into(),
            text: text.into(),
            draft: false,
        })
    };
    assert_eq!(check_words(&words()), Ok(()));
    assert_eq!(with("tide", ""), Ok(()));
    assert_eq!(with(" ", ""), Err(NO_TITLE));
    assert_eq!(with("a\nb", ""), Err(NO_TITLE));
    assert_eq!(with(&"x".repeat(257), ""), Err(NO_TITLE));
    assert_eq!(with("tide", &"x ".repeat(30_001)), Err(LONG));
    assert_eq!(with("tide", "left\u{202e}right"), Err(HIDDEN));
    assert_eq!(with("tide", "password=synthetic"), Err(SECRET));
}

#[test]
fn files_of_axio_itself_are_not_counted_among_what_stays() {
    let sea = Sea::new();
    sea.work.write("new.txt", "new\n");
    sea.work.write("state/history.txt", "one\n");
    let left = |data: Option<PathBuf>| {
        let stop = Stop::default();
        let looked = look(&sea.tools, &sea.work.0, None, &stop, &|| data.clone());
        looked.unwrap().plan.unwrap().left
    };
    assert_eq!(left(None), (2, false));
    assert_eq!(left(Some(sea.work.0.join("state"))), (1, false));
}
