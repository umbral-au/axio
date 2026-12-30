//! A made-up `gh` answers for GitHub, and a made-up `ssh` leads to a bare
//! repository beside the project. Nothing here reaches a network.
use super::{Done, Looked, Plan, Pull, Stop, Tools, Trouble, Words, carry_out, look};
use crate::changes::tests::Repo;
use crate::changes::write::Own;
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

pub(super) const HOST: &str = "github.example";

pub(super) struct Sea {
    pub(super) work: Repo,
    // Holds the programs, what they were asked and the bare repository.
    pub(super) out: Repo,
    pub(super) tools: Tools,
}

pub(super) fn script(path: &Path, text: &str) {
    fs::write(path, format!("#!/bin/sh\n{text}")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

impl Sea {
    /// A project whose branch tide-fix is one commit past a pushed main.
    pub(super) fn new() -> Sea {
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
    pub(super) fn does(&self, kind: &str, text: &str) {
        fs::write(self.out.0.join("bin").join(kind), text).unwrap();
    }
    pub(super) fn answers(&self, kind: &str, value: &Value) {
        fs::write(self.file(&format!("answer-{kind}")), value.to_string()).unwrap();
        self.does(kind, &format!("cat \"$here/answer-{kind}\""));
    }
    pub(super) fn asked(&self) -> String {
        fs::read_to_string(self.out.0.join("bin/asked")).unwrap_or_default()
    }
    pub(super) fn file(&self, name: &str) -> PathBuf {
        self.out.0.join("bin").join(name)
    }
    /// What the bare repository has for a branch.
    pub(super) fn there(&self, branch: &str) -> Option<String> {
        let name = format!("refs/heads/{branch}");
        let args = ["for-each-ref", "--format=%(objectname)", &name];
        let bare = self.out.0.join("remote.git").display().to_string();
        let found = self.out.git(&[&["--git-dir", &bare][..], &args].concat());
        (!found.is_empty()).then_some(found)
    }
    /// Puts a branch on the remote as another program would.
    pub(super) fn publish(&self, branch: &str) {
        let bare = self.out.0.join("remote.git").display().to_string();
        self.work.git(&["push", "-q", &bare, branch]);
        let to = format!("refs/remotes/origin/{branch}");
        self.work.git(&["update-ref", &to, branch]);
    }
    pub(super) fn commit(&self, subject: &str, body: &str) {
        self.work
            .git(&["commit", "-q", "--allow-empty", "-m", subject, "-m", body]);
    }
    pub(super) fn head(&self) -> String {
        self.work.git(&["rev-parse", "HEAD"])
    }
    pub(super) fn look(&self) -> Result<Looked, Trouble> {
        look(&self.tools, &self.work.0, None, &Stop::default(), &|| None)
    }
    pub(super) fn plan(&self) -> Plan {
        self.look().unwrap().plan.unwrap()
    }
    pub(super) fn carry_out(&self, plan: &Plan, words: Option<&Words>) -> Result<Done, Trouble> {
        carry_out(&self.tools, plan, words, &Stop::default(), &|_| {
            Own::default()
        })
    }
}

pub(super) fn home(parent: Option<&str>) -> Value {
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

pub(super) fn listed(number: u64, state: &str, owner: &str) -> Value {
    json!({"number": number, "title": "feat: follow the tide", "state": state, "draft": false,
        "html_url": format!("https://{HOST}/example/project/pull/{number}"),
        "head": {"ref": "tide-fix", "sha": "a".repeat(40), "user": {"login": owner}},
        "base": {"ref": "main"}})
}

pub(super) fn view(number: u64) -> Value {
    json!({"number": number, "title": "feat: follow the tide", "state": "OPEN", "isDraft": false,
        "url": format!("https://{HOST}/example/project/pull/{number}"), "mergeable": "MERGEABLE",
        "reviewDecision": "REVIEW_REQUIRED", "baseRefName": "main", "headRefOid": "a".repeat(40),
        "statusCheckRollup": [
            {"__typename": "CheckRun", "name": "check", "workflowName": "ci", "status": "COMPLETED",
             "conclusion": "SUCCESS", "startedAt": "2026-12-30T01:00:00Z"}]})
}

pub(super) fn all(done: Done) -> (Pull, String) {
    match done {
        Done::All { pull, say } => (*pull, say),
        Done::Pushed { say, .. } => panic!("not opened: {say}"),
    }
}

pub(super) fn words() -> Words {
    Words {
        title: "Follow the \"tide\" & $(moon)".into(),
        text: "It moves twice a day.\n\n- once\n- again ⚠️".into(),
        draft: true,
    }
}
