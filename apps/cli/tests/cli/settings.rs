//! Settings files in layers, and trust before a project's files apply, as
//! `axio ask` sees them. Every test keeps its files in a private
//! workspace, with the user's folders inside it.

use std::fs;
use std::process::{Command, Output};

use axio_runtime::places::Places;
use axio_settings::settings::{Found, Trust};
use serde_json::{Value, json};

use super::server::{Reply, Server};
use super::{
    MODEL, TEXT, Workspace, ask, ask_command, axio_in, events, fixture, request_parts,
    responses_command, result, start, text,
};

/// Records a decision for the workspace's folder and its current shared
/// settings, as the interactive session does when the user answers.
pub(super) fn decide(workspace: &Workspace, trusted: bool) {
    let folder = fs::canonicalize(workspace.work()).unwrap();
    let places = Places {
        home: Some(workspace.0.clone()),
        config: Some(workspace.data()),
        data: Some(workspace.data()),
    };
    let digest = Found::find(&folder, &places).digest();
    Trust::new(&workspace.data())
        .set(&folder, trusted, &digest)
        .unwrap();
}

/// Records a decision as an earlier version did, without the settings it
/// covered.
fn decide_without_digest(workspace: &Workspace, trusted: bool) {
    let folder = fs::canonicalize(workspace.work()).unwrap();
    let record = json!({
        "format": 1,
        "folders": { folder.to_str().unwrap(): { "trusted": trusted } },
    });
    workspace.put("data/trusted-folders.json", &record.to_string());
}

fn run(command: &mut std::process::Command) -> Output {
    start(command).wait_with_output().unwrap()
}

/// The `settings` event of a run, which comes right after `turn.started`.
fn settings_event(events: &[Value]) -> &Value {
    assert_eq!(events[0]["type"], "turn.started");
    assert_eq!(events[1]["type"], "settings", "{}", events[1]);
    &events[1]
}

#[test]
fn help_and_version_read_no_settings_files() {
    let workspace = Workspace::new();
    let commands: [&[&str]; 5] = [
        &[],
        &["--help"],
        &["-V"],
        &["ask", "--help"],
        &["ask", "-h"],
    ];
    let before: Vec<Output> = commands
        .iter()
        .map(|args| run(&mut axio_in(&workspace, args)))
        .collect();
    // Files that any reader would report.
    workspace.put("data/user-settings.json", "{ not json");
    workspace.put("work/.axio/project-settings.json", "{ not json");
    workspace.put("work/.axio/settings.json", "{}");
    for (args, before) in commands.iter().zip(&before) {
        let output = run(&mut axio_in(&workspace, args));
        assert!(output.status.success(), "{args:?}");
        assert!(
            output.stderr.is_empty(),
            "{args:?}: {}",
            text(&output.stderr)
        );
        assert_eq!(output.stdout, before.stdout, "{args:?}");
    }
    // A task reads them, and reports each.
    let output = ask(&workspace, Some(&fixture("answer.json")), &["Say hello"]);
    assert_eq!(output.status.code(), Some(0));
    let error = text(&output.stderr);
    assert_eq!(error.lines().count(), 3, "{error}");
    assert!(error.contains("~/data/user-settings.json"), "{error}");
    assert!(error.contains(".axio/project-settings.json"), "{error}");
    assert!(error.contains(".axio/settings.json"), "{error}");
}

#[test]
fn the_model_comes_from_the_highest_layer_that_sets_it() {
    let workspace = Workspace::new();
    workspace.put("data/user-settings.json", r#"{"model": "user-model"}"#);
    workspace.put(
        "work/.axio/project-settings.json",
        r#"{"model": "project-model"}"#,
    );
    workspace.put(
        "work/.axio/local-settings.json",
        r#"{"model": "local-model"}"#,
    );
    decide(&workspace, true);
    let model = |args: &[&str], variable: Option<&str>| {
        let server = Server::start(vec![Reply::stream(TEXT)]);
        let mut command = responses_command(&workspace, &server, args);
        if let Some(variable) = variable {
            command.env(MODEL, variable);
        }
        let output = run(&mut command);
        assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
        assert!(output.stderr.is_empty(), "{}", text(&output.stderr));
        let (_, body) = request_parts(&server.request());
        server.closed();
        let model = result(&events(&output))["model"].clone();
        assert_eq!(body["model"], model);
        model
    };
    let flag = ["--json", "--model", "flag-model", "Say hello"];
    assert_eq!(model(&flag, Some("env-model")), "flag-model");
    assert_eq!(
        model(&["--json", "Say hello"], Some("env-model")),
        "env-model"
    );
    assert_eq!(model(&["--json", "Say hello"], None), "local-model");
    // Removing a file changes what the decision covers, so the folder is
    // trusted again for what remains.
    fs::remove_file(workspace.work().join(".axio/local-settings.json")).unwrap();
    decide(&workspace, true);
    assert_eq!(model(&["--json", "Say hello"], None), "project-model");
    fs::remove_file(workspace.work().join(".axio/project-settings.json")).unwrap();
    assert_eq!(model(&["--json", "Say hello"], None), "user-model");
}

#[test]
fn an_undecided_folder_only_narrows_and_lists_the_settings_that_wait() {
    let workspace = Workspace::new();
    let shared = "work/.axio/project-settings.json";
    workspace.put("work/notes.txt", "a draft\n");
    workspace.put(
        shared,
        r#"{"model": "project-model", "permissions": {"allow": ["shell"], "deny": ["edit_file"]}}"#,
    );
    let task = |workspace: &Workspace| {
        let output = ask(
            workspace,
            Some(&fixture("task.json")),
            &["--json", "Finish the notes"],
        );
        assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
        assert_eq!(workspace.get("work/notes.txt"), "a draft\n");
        output
    };
    let decisions = |output: &Output| -> Vec<String> {
        result(&events(output))["refusals"]
            .as_array()
            .unwrap()
            .iter()
            .map(|refusal| format!("{} {}", refusal["tool"], refusal["decision"]))
            .collect()
    };

    // Undecided: the deny rule applies, since it can only narrow. The
    // model waits, listed on stderr and in the event.
    let output = task(&workspace);
    let error = text(&output.stderr);
    let notices: Vec<&str> = error
        .lines()
        .filter(|line| !line.starts_with("Refused"))
        .collect();
    assert_eq!(notices.len(), 2, "{error}");
    assert!(notices[0].contains("permissions.allow"), "{error}");
    assert!(
        notices[1].contains(".axio/project-settings.json")
            && notices[1].contains("Not applied: model from")
            && !notices[1].contains("permissions.deny")
            && notices[1].contains("not trusted"),
        "{error}"
    );
    assert_eq!(decisions(&output), DENIED);
    let listed = events(&output);
    let event = settings_event(&listed);
    assert_eq!(event["trusted"], false);
    assert_eq!(
        event["not_applied"],
        json!([{
            "file": ".axio/project-settings.json",
            "key": "model",
            "value": "project-model",
        }])
    );
    assert_eq!(event["notices"].as_array().unwrap().len(), 2);
    // A headless run never asks, and records no decision.
    assert!(!workspace.data().join("trusted-folders.json").exists());

    // Declined: nothing applies, the deny rule included.
    decide(&workspace, false);
    let output = task(&workspace);
    assert_eq!(decisions(&output), ASKED);
    let error = text(&output.stderr);
    assert!(
        error.contains("Not applied: model, permissions.deny from")
            && error.contains("chose not to trust"),
        "{error}"
    );
    let listed = events(&output);
    let not_applied = settings_event(&listed)["not_applied"].as_array().unwrap();
    assert_eq!(not_applied.len(), 2);

    // Trusted: the deny rule applies and the allow rule still does not.
    decide(&workspace, true);
    let output = task(&workspace);
    assert_eq!(decisions(&output), DENIED);
    let error = text(&output.stderr);
    assert!(!error.contains("not trusted"), "{error}");
    let listed = events(&output);
    let event = settings_event(&listed);
    assert_eq!(event["trusted"], true);
    assert_eq!(event["not_applied"], json!([]));
    // The repository gained nothing.
    let mut names: Vec<String> = fs::read_dir(workspace.work())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, [".axio", "notes.txt"]);

    // Declining covered other settings, so new ones are undecided.
    decide(&workspace, false);
    workspace.put(shared, r#"{"permissions": {"deny": ["shell"]}}"#);
    let output = task(&workspace);
    assert_eq!(
        decisions(&output),
        [r#""edit_file" "ask""#, r#""shell" "deny""#]
    );
}

#[test]
fn rules_alone_apply_before_trust_and_say_where_they_come_from() {
    let workspace = Workspace::new();
    workspace.put(
        "work/.axio/project-settings.json",
        r#"{"permissions": {"deny": ["edit_file"], "ask": ["read_file"]}}"#,
    );
    let (output, decisions) = denied(&workspace, &mut task(&workspace));
    // The read runs without a rule, so the ask rule applies too.
    let read = r#""read_file" "ask""#;
    assert_eq!(decisions, [&[read][..], &DENIED].concat());
    assert_eq!(
        notices(&output),
        [
            "Only the ask and deny rules in .axio/project-settings.json apply, because this \
             folder is not trusted yet. Run axio here to review them and decide."
        ]
    );
    let listed = events(&output);
    let refusals = result(&listed)["refusals"].as_array().unwrap();
    let reasons: Vec<_> = refusals.iter().map(|refusal| &refusal["reason"]).collect();
    assert_eq!(
        reasons[..2],
        [
            "the rule ask read_file in .axio/project-settings.json asks for approval",
            "the rule deny edit_file in .axio/project-settings.json forbids it",
        ]
    );
    let event = settings_event(&listed);
    assert_eq!(event["trusted"], false);
    assert_eq!(event["not_applied"], json!([]));
}

#[test]
fn a_projects_rule_beats_what_the_user_allows_before_trust() {
    let workspace = Workspace::new();
    workspace.put(
        "data/user-settings.json",
        r#"{"permissions": {"allow": ["edit_file", "shell"]}}"#,
    );
    let shared = "work/.axio/project-settings.json";
    let run = |rules: &str| {
        workspace.put(shared, rules);
        denied(&workspace, &mut task(&workspace)).1
    };
    // The user's rules let both calls run.
    assert!(run("{}").is_empty());
    assert_eq!(
        run(r#"{"permissions": {"deny": ["edit_file"], "ask": ["shell"]}}"#),
        DENIED
    );
}

#[test]
fn the_home_folder_is_never_a_project() {
    let workspace = Workspace::new();
    workspace.put("notes.txt", "a draft\n");
    workspace.put(
        ".axio/project-settings.json",
        r#"{"permissions": {"deny": ["edit_file"]}}"#,
    );
    workspace.put(".axio/settings.json", "{}");
    let output = run(ask_command(
        &workspace,
        Some(&fixture("task.json")),
        &["--json", "Finish the notes"],
    )
    .current_dir(&workspace.0));
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    let error = text(&output.stderr);
    assert!(
        error.lines().all(|line| line.starts_with("Refused")),
        "{error}"
    );
    let events = events(&output);
    assert!(events.iter().all(|event| event["type"] != "settings"));
    let refusals = &result(&events)["refusals"];
    assert_eq!(refusals[0]["decision"], "ask");
}

#[test]
fn an_untrusted_project_cannot_write_control_characters_to_the_terminal() {
    let workspace = Workspace::new();
    workspace.put(
        "work/.axio/project-settings.json",
        r#"{"\u001b]0;title\u0007\u001b[2JTrusted": 1}"#,
    );
    let output = ask(&workspace, Some(&fixture("answer.json")), &["Say hello"]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    let error = text(&output.stderr);
    assert!(
        !error.chars().any(|c| c.is_control() && c != '\n'),
        "{error:?}"
    );
    assert!(error.contains(r"\u{1b}[2JTrusted"), "{error:?}");
}

#[test]
fn instruction_limits_come_from_settings() {
    let workspace = Workspace::new();
    workspace.put("work/AGENTS.md", "Indent with tabs, always.\n");
    workspace.put(
        "data/user-settings.json",
        r#"{"instructions": {"max_file_bytes": 10}}"#,
    );
    let output = ask(
        &workspace,
        Some(&fixture("answer.json")),
        &["--json", "Say hello"],
    );
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stderr),
        "Cut AGENTS.md at 10 of its 26 bytes, the limit for one instruction file.\n"
    );
    let events = events(&output);
    let listed = events
        .iter()
        .find(|event| event["type"] == "instructions")
        .unwrap();
    assert_eq!(listed["files"][0]["bytes"], 10);
    assert_eq!(listed["files"][0]["truncated"], true);
}

#[test]
fn a_mistake_in_a_settings_file_is_reported_and_the_run_goes_on() {
    let workspace = Workspace::new();
    workspace.put(
        "data/user-settings.json",
        "{\n  \"modle\": \"user-model\",\n  \"permissions\": {\"deny\": [\"browser\"]}\n}\n",
    );
    let output = ask(&workspace, Some(&fixture("answer.json")), &["Say hello"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(text(&output.stdout), "Hello from the script.\n");
    let error = text(&output.stderr);
    let lines: Vec<&str> = error.lines().collect();
    assert_eq!(lines.len(), 2, "{error}");
    assert!(
        lines[0].contains("modle in ~/data/user-settings.json, line 2")
            && lines[0].ends_with("the closest is model."),
        "{error}"
    );
    assert!(
        lines[1].contains("line 3") && lines[1].contains("the tool must be"),
        "{error}"
    );

    // The event repeats the notices, and with no project settings there
    // is no trust to report.
    let output = ask(
        &workspace,
        Some(&fixture("answer.json")),
        &["--json", "Say hello"],
    );
    assert_eq!(output.status.code(), Some(0));
    let events = events(&output);
    let settings = settings_event(&events);
    assert_eq!(settings["notices"], json!(lines));
    assert_eq!(settings["trusted"], Value::Null);
    assert_eq!(settings["not_applied"], json!([]));
}

/// A task in the workspace whose edit and command a project's rules can
/// deny, and how each was decided.
fn denied(workspace: &Workspace, command: &mut std::process::Command) -> (Output, Vec<String>) {
    workspace.put("work/notes.txt", "a draft\n");
    let output = run(command);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    let decisions = result(&events(&output))["refusals"]
        .as_array()
        .unwrap()
        .iter()
        .map(|refusal| format!("{} {}", refusal["tool"], refusal["decision"]))
        .collect();
    (output, decisions)
}

fn task(workspace: &Workspace) -> std::process::Command {
    ask_command(
        workspace,
        Some(&fixture("task.json")),
        &["--json", "Finish the notes"],
    )
}

const ASKED: [&str; 2] = [r#""edit_file" "ask""#, r#""shell" "ask""#];
const DENIED: [&str; 2] = [r#""edit_file" "deny""#, r#""shell" "ask""#];

/// The notices of a run on stderr, without its refusals.
fn notices(output: &Output) -> Vec<String> {
    text(&output.stderr)
        .lines()
        .filter(|line| !line.starts_with("Refused"))
        .map(str::to_owned)
        .collect()
}

#[test]
fn changed_shared_settings_only_narrow_until_the_folder_is_trusted_again() {
    let workspace = Workspace::new();
    let shared = "work/.axio/project-settings.json";
    workspace.put(
        shared,
        r#"{"model": "project-model", "permissions": {"deny": ["edit_file"]}}"#,
    );
    decide(&workspace, true);
    let (output, decisions) = denied(&workspace, &mut task(&workspace));
    assert_eq!(decisions, DENIED);
    assert!(notices(&output).is_empty(), "{:?}", notices(&output));
    let record = workspace.get("data/trusted-folders.json");

    // A pull changes what the shared file would apply. Its new rule
    // applies at once and its model waits.
    workspace.put(
        shared,
        r#"{"model": "project-model", "permissions": {"deny": ["shell"]}}"#,
    );
    let (output, decisions) = denied(&workspace, &mut task(&workspace));
    assert_eq!(decisions, [r#""edit_file" "ask""#, r#""shell" "deny""#]);
    let notices = notices(&output);
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert!(
        notices[0].contains("Not applied: model from .axio/project-settings.json")
            && notices[0].contains("changed since")
            && notices[0].contains("Run axio here to review them"),
        "{notices:?}"
    );
    let listed = events(&output);
    let event = settings_event(&listed);
    assert_eq!(event["trusted"], false);
    assert_eq!(event["not_applied"].as_array().unwrap().len(), 1);
    assert_eq!(event["not_applied"][0]["value"], "project-model");
    // A headless run changes no decision.
    assert_eq!(workspace.get("data/trusted-folders.json"), record);

    // Trusted again for the new content, it applies.
    decide(&workspace, true);
    let (_, decisions) = denied(&workspace, &mut task(&workspace));
    assert_eq!(decisions, [r#""edit_file" "ask""#, r#""shell" "deny""#]);
    // A local overrides file lives in the repository too, so adding one
    // changes what the decision covers. Both files' rules still apply.
    workspace.put(
        "work/.axio/local-settings.json",
        r#"{"permissions": {"deny": ["edit_file"]}}"#,
    );
    let (output, decisions) = denied(&workspace, &mut task(&workspace));
    assert_eq!(decisions, [r#""edit_file" "deny""#, r#""shell" "deny""#]);
    let shown = text(&output.stderr);
    assert!(shown.contains("changed since"), "{shown}");
    assert_eq!(settings_event(&events(&output))["trusted"], false);
}

#[test]
fn a_decision_recorded_without_its_settings_is_not_honoured() {
    let workspace = Workspace::new();
    workspace.put(
        "work/.axio/project-settings.json",
        r#"{"model": "project-model", "permissions": {"deny": ["edit_file"]}}"#,
    );
    for trusted in [true, false] {
        decide_without_digest(&workspace, trusted);
        let record = workspace.get("data/trusted-folders.json");
        let (output, decisions) = denied(&workspace, &mut task(&workspace));
        assert_eq!(decisions, DENIED);
        let notices = notices(&output);
        assert_eq!(notices.len(), 1, "{notices:?}");
        assert!(
            notices[0].contains("Not applied: model from .axio/project-settings.json")
                && notices[0].contains("Run axio here to review them"),
            "{notices:?}"
        );
        assert_eq!(workspace.get("data/trusted-folders.json"), record);
    }
}

#[test]
fn an_unusable_trust_record_leaves_the_folder_untrusted_with_a_notice() {
    let workspace = Workspace::new();
    workspace.put(
        "work/.axio/project-settings.json",
        r#"{"model": "project-model", "permissions": {"deny": ["edit_file"]}}"#,
    );
    for record in ["{\"folders\": ", "[]", "{\"folders\": 1}"] {
        workspace.put("data/trusted-folders.json", record);
        let (output, decisions) = denied(&workspace, &mut task(&workspace));
        assert_eq!(decisions, DENIED, "{record}");
        let notices = notices(&output);
        assert_eq!(notices.len(), 2, "{record}: {notices:?}");
        assert!(
            notices[0].contains("Could not use the trust decisions:")
                && notices[0].contains("trusted-folders.json")
                && notices[0].contains("counts as untrusted"),
            "{record}: {notices:?}"
        );
        assert!(notices[1].contains("Not applied: model"), "{notices:?}");
        // The record is reported, never replaced.
        assert_eq!(workspace.get("data/trusted-folders.json"), record);
    }
}

#[cfg(unix)]
#[test]
fn a_trust_record_others_can_write_is_not_honoured() {
    use std::os::unix::fs::PermissionsExt;
    let workspace = Workspace::new();
    workspace.put(
        "work/.axio/project-settings.json",
        r#"{"model": "project-model", "permissions": {"deny": ["edit_file"]}}"#,
    );
    decide(&workspace, true);
    let record = workspace.data().join("trusted-folders.json");
    let chmod = |path: &std::path::Path, mode: u32| {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap()
    };
    chmod(&record, 0o666);
    let (output, decisions) = denied(&workspace, &mut task(&workspace));
    assert_eq!(decisions, DENIED);
    let notices = notices(&output);
    assert!(
        notices[0].contains("writable by other users") && notices[0].contains("chmod"),
        "{notices:?}"
    );
    chmod(&record, 0o600);

    // A data folder others can write holds neither trust nor sessions.
    chmod(&workspace.data(), 0o777);
    workspace.put("work/notes.txt", "a draft\n");
    let output = run(&mut task(&workspace));
    chmod(&workspace.data(), 0o700);
    assert_eq!(output.status.code(), Some(1));
    let error = text(&output.stderr);
    let lines: Vec<&str> = error.lines().collect();
    assert_eq!(lines.len(), 3, "{error}");
    assert!(lines[0].contains("writable by other users"), "{error}");
    assert!(
        lines[2].contains("sessions") && lines[2].contains("writable by other users"),
        "{error}"
    );
    assert_eq!(workspace.get("work/notes.txt"), "a draft\n");
}

#[test]
fn without_a_home_folder_no_trust_is_honoured() {
    let workspace = Workspace::new();
    workspace.put(
        "work/.axio/project-settings.json",
        r#"{"model": "project-model", "permissions": {"deny": ["edit_file"]}}"#,
    );
    decide(&workspace, true);
    for empty in [false, true] {
        let mut command = task(&workspace);
        for name in ["HOME", "USERPROFILE"] {
            match empty {
                true => command.env(name, ""),
                false => command.env_remove(name),
            };
        }
        let (output, decisions) = denied(&workspace, &mut command);
        assert_eq!(decisions, DENIED);
        let notices = notices(&output);
        assert_eq!(notices.len(), 2, "{notices:?}");
        assert!(
            notices[0].contains("is not set") && notices[0].contains("home folder"),
            "{notices:?}"
        );
        assert!(notices[1].contains("Not applied: model"), "{notices:?}");
    }
}

/// Runs Git in the workspace's folder with a synthetic identity and none
/// of the machine's configuration.
pub(super) fn git(workspace: &Workspace, args: &[&str]) -> String {
    let empty = workspace.0.join("empty.gitconfig");
    if !empty.exists() {
        fs::write(&empty, "").unwrap();
    }
    let output = Command::new("git")
        .args([
            "-c",
            "user.name=Example Tester",
            "-c",
            "user.email=tester@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "init.defaultBranch=main",
            "-c",
            "core.autocrlf=false",
        ])
        .args(args)
        .current_dir(workspace.work())
        .envs(workspace.home())
        .env("GIT_CONFIG_GLOBAL", &empty)
        .env("GIT_CONFIG_SYSTEM", &empty)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_OBJECT_DIRECTORY")
        .env_remove("GIT_ALTERNATE_OBJECT_DIRECTORIES")
        .env_remove("GIT_CEILING_DIRECTORIES")
        .output()
        .expect("run git");
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        text(&output.stderr)
    );
    text(&output.stdout)
}

const LOCAL: &str = "work/.axio/local-settings.json";

/// Local overrides, in a Git repository, that `commit` commits or a
/// `.gitignore` keeps untracked: once the folder is trusted, layout and
/// key order keep both files on, and a changed value leaves only the
/// rules of both until the folder is trusted again.
fn local_overrides_in_git(commit: bool) {
    let workspace = Workspace::new();
    workspace.put(
        "work/.axio/project-settings.json",
        r#"{"model": "project-model", "permissions": {"deny": ["edit_file"]}}"#,
    );
    workspace.put(
        LOCAL,
        r#"{"model": "local-model", "permissions": {"deny": ["shell"], "ask": ["edit_file:other.txt"]}}"#,
    );
    workspace.put("work/notes.txt", "a draft\n");
    if !commit {
        workspace.put("work/.gitignore", ".axio/local-settings.json\n");
    }
    git(&workspace, &["init", "-q"]);
    git(&workspace, &["add", "-A"]);
    git(&workspace, &["commit", "-q", "-m", "Add settings"]);
    let tracked = git(&workspace, &["ls-files"]);
    assert_eq!(
        tracked
            .lines()
            .any(|line| line == ".axio/local-settings.json"),
        commit,
        "{tracked}"
    );
    if !commit {
        let ignored = git(&workspace, &["status", "--porcelain", "--ignored"]);
        assert!(
            ignored.contains("!! .axio/local-settings.json"),
            "{ignored}"
        );
    }
    let both = [r#""edit_file" "deny""#, r#""shell" "deny""#];
    decide(&workspace, true);
    let (output, decisions) = denied(&workspace, &mut task(&workspace));
    assert_eq!(decisions, both);
    assert!(notices(&output).is_empty(), "{:?}", notices(&output));

    // Layout and key order change nothing that applies.
    for text in [
        "{\n  \"model\": \"local-model\",\n  \"permissions\": {\n    \"deny\": [ \"shell\" ],\n    \"ask\": [ \"edit_file:other.txt\" ]\n  }\n}\n",
        r#"{"permissions": {"ask": ["edit_file:other.txt"], "deny": ["shell"]}, "model": "local-model"}"#,
    ] {
        workspace.put(LOCAL, text);
        if commit {
            git(&workspace, &["commit", "-q", "-am", "Reformat"]);
        }
        let (output, decisions) = denied(&workspace, &mut task(&workspace));
        assert_eq!(decisions, both, "{text}");
        assert!(
            notices(&output).is_empty(),
            "{text}: {:?}",
            notices(&output)
        );
    }

    // A changed value leaves both files' models off, without asking, and
    // both files' rules on.
    let record = workspace.get("data/trusted-folders.json");
    workspace.put(
        LOCAL,
        r#"{"model": "local-model", "permissions": {"deny": ["shell:never *"], "ask": ["edit_file:other.txt"]}}"#,
    );
    if commit {
        git(&workspace, &["commit", "-q", "-am", "Change a rule"]);
    }
    let (output, decisions) = denied(&workspace, &mut task(&workspace));
    assert_eq!(decisions, DENIED);
    let notices = notices(&output);
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert!(
        notices[0].contains("model from .axio/project-settings.json")
            && notices[0].contains("model from .axio/local-settings.json")
            && !notices[0].contains("permissions")
            && notices[0].contains("changed since")
            && notices[0].contains("Run axio here to review them and decide"),
        "{notices:?}"
    );
    let listed = events(&output);
    let event = settings_event(&listed);
    assert_eq!(event["trusted"], false);
    assert_eq!(event["not_applied"].as_array().unwrap().len(), 2);
    assert_eq!(workspace.get("data/trusted-folders.json"), record);
}

#[test]
fn committed_local_overrides_are_covered_by_the_trust_decision() {
    local_overrides_in_git(true);
}

#[test]
fn untracked_local_overrides_are_covered_by_the_trust_decision() {
    local_overrides_in_git(false);
}
