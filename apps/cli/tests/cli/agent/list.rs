//! `axio agents --json`, with made-up programs on a search path of the
//! test's own.

use std::fs;
use std::os::unix::fs::PermissionsExt;

use super::super::axio_in;
use super::*;

/// Puts a program on the search path that runs `version` or `account`.
fn program(w: &Workspace, name: &str, version: &str, account: &str) {
    let place = w.0.display();
    let text = format!(
        "#!/bin/sh\ncd '{place}'\necho \"{name} $*\" >> asked\n/usr/bin/env >> environment-{name}\n\
         case \"$1\" in\n--version) {version};;\n*) {account};;\nesac\n"
    );
    w.put(&format!("bin/{name}"), &text);
    let path = w.0.join("bin").join(name);
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

fn agents(w: &Workspace) -> Vec<Value> {
    let mut command = axio_in(w, &["agents", "--json"]);
    // Nothing of the machine that runs the tests, least of all its agents.
    command
        .env_clear()
        .env("AXIO_DIR", w.data())
        .env("AXIO_DEV_AGENT_START_MS", "2000")
        .env("CLAUDECODE", "1")
        .env("MADE_UP", "stays")
        .envs(w.home())
        .env("PATH", w.0.join("bin"));
    let output = command.output().unwrap();
    assert!(output.stderr.is_empty(), "{output:?}");
    ok(&output)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

const IN: &str = r#"echo '{"loggedIn": true, "authMethod": "claude.ai", "email": "a@example.invalid", "subscriptionType": "max"}'"#;

#[test]
fn both_agents_are_listed_with_what_they_need_next() {
    let w = Workspace::new();
    let none = agents(&w);
    assert_eq!(none.len(), 2);
    assert_eq!(
        none[1],
        json!({"id": "codex", "kind": "codex", "name": "Codex", "program": null,
            "version": null, "lowest": "0.180.0", "state": "not_installed",
            "account": null, "plan": null, "sign_in": "codex login",
            "next": "Install Codex so that `codex` runs in a terminal.",
            "modes": ["review", "alone"],
            "can": {"resume": true, "steer": true, "pictures": true, "plan": true,
                "effort": true, "reasons": false, "usage": true, "read_only": false}})
    );

    program(&w, "claude", "echo '9.8.7 (Claude Code)'", IN);
    program(
        &w,
        "codex",
        "echo codex-cli 9.8.7",
        "echo 'Not logged in' >&2; exit 1",
    );
    let found = agents(&w);
    let claude = &found[0];
    assert_eq!(claude["id"], "claude");
    assert_eq!(claude["program"], json!(w.0.join("bin/claude")));
    assert_eq!(claude["version"], "9.8.7");
    assert_eq!(claude["state"], "ready");
    assert_eq!(claude["account"], "subscription");
    assert_eq!(claude["plan"], "max");
    assert_eq!(claude["next"], Value::Null);
    assert_eq!(claude["can"]["read_only"], false);
    assert_eq!(claude["modes"], json!(["read", "review", "alone"]));
    assert!(!claude.to_string().contains("example.invalid"));
    assert_eq!(found[1]["state"], "not_signed_in");
    assert_eq!(found[1]["next"], "Run `codex login` in a terminal.");

    // Only these were asked, and none of what is Axio's reached them.
    let mut asked: Vec<String> = w.get("asked").lines().map(str::to_owned).collect();
    asked.sort();
    assert_eq!(
        asked,
        [
            "claude --version",
            "claude auth status",
            "codex --version",
            "codex login status"
        ]
    );
    for name in ["claude", "codex"] {
        let environment = w.get(&format!("environment-{name}"));
        assert!(environment.contains("MADE_UP=stays"));
        assert!(!environment.contains("AXIO_"));
    }
    assert!(!w.get("environment-claude").contains("CLAUDECODE"));
}

#[test]
fn an_old_or_silent_program_is_not_ready() {
    let w = Workspace::new();
    program(&w, "claude", "echo '2.1.9 (Claude Code)'", IN);
    // One command never ends.
    program(
        &w,
        "codex",
        "echo codex-cli 9.8.7",
        "while :; do /bin/sleep 1; done",
    );
    let found = agents(&w);
    assert_eq!(found[0]["state"], "too_old");
    assert_eq!(
        found[0]["next"],
        "Run `claude update` in a terminal. Axio needs 2.1.314 or later."
    );
    assert_eq!(found[1]["state"], "unknown");
    assert_eq!(found[1]["version"], "9.8.7");
    assert_eq!(
        found[1]["next"],
        "Run `codex` in a terminal to see whether it works."
    );
}

#[test]
fn a_program_cannot_put_a_key_or_a_control_into_the_list() {
    let w = Workspace::new();
    let key = "ghp_0123456789abcdefghijABCDEFGHIJ";
    let account = format!(
        r#"echo '{{"loggedIn": true, "authMethod": "claude.ai", "subscriptionType": "{key}"}}'"#
    );
    program(&w, "claude", &format!("echo 9.{key}"), &account);
    let found = agents(&w);
    assert_eq!(found[0]["state"], "unknown");
    assert_eq!(found[0]["version"], Value::Null);
    assert_eq!(found[0]["plan"], "[redacted]");
}

#[test]
fn all_is_asked_side_by_side() {
    let w = Workspace::new();
    // Each waits until all four run.
    let wait = |name: &str, print: &str| {
        format!(
            "echo > up-{name}; until [ -e up-1 -a -e up-2 -a -e up-3 -a -e up-4 ]; \
             do /bin/sleep 0.01; done; {print}"
        )
    };
    let codex = "echo Logged in using ChatGPT";
    program(
        &w,
        "claude",
        &wait("1", "echo '9.8.7 (Claude Code)'"),
        &wait("2", IN),
    );
    program(
        &w,
        "codex",
        &wait("3", "echo codex-cli 9.8.7"),
        &wait("4", codex),
    );
    let states: Vec<Value> = agents(&w).iter().map(|it| it["state"].clone()).collect();
    assert_eq!(states, ["ready", "ready"]);
}

#[test]
fn only_the_form_for_desktop_is_there() {
    let w = Workspace::new();
    for args in [&["agents"][..], &["agents", "--json", "x"]] {
        let refusal = "Axio Desktop uses this command to find other coding agents.";
        refused(&run(&w, args), 2, refusal);
    }
}

#[test]
fn a_program_whose_version_check_failed_is_not_ready() {
    let w = Workspace::new();
    program(&w, "claude", "echo '9.8.7 (Claude Code)'; exit 1", IN);
    let found = agents(&w);
    assert_eq!(found[0]["state"], "unknown");
    assert_eq!(found[0]["version"], Value::Null);
}

#[test]
fn a_version_comes_from_the_agents_own_line_on_standard_output() {
    let w = Workspace::new();
    program(&w, "claude", "echo '9.8.7 (Claude Code)' >&2", IN);
    program(
        &w,
        "codex",
        "echo '9.8.7 (Claude Code)'",
        "echo Logged in using ChatGPT",
    );
    for row in agents(&w) {
        assert_eq!(row["state"], "unknown", "{row}");
        assert_eq!(row["version"], Value::Null);
    }

    program(
        &w,
        "claude",
        "echo 'made with 22.4.1' >&2; echo '0.9.0 (Claude Code)'",
        IN,
    );
    program(
        &w,
        "codex",
        "echo 'built with 22.4.1'; echo codex-cli 0.1.0",
        "echo Logged in using ChatGPT",
    );
    let rows = agents(&w);
    assert_eq!(rows[0]["version"], "0.9.0");
    assert_eq!(rows[1]["version"], "0.1.0");
    assert!(rows.iter().all(|row| row["state"] == "too_old"));
}

#[test]
fn a_silent_version_check_says_what_timed_out() {
    let w = Workspace::new();
    program(&w, "claude", "exec /bin/sleep 10", IN);
    let row = &agents(&w)[0];
    assert_eq!(row["state"], "unknown");
    assert!(row["next"].as_str().unwrap().contains("version in time"));
}
