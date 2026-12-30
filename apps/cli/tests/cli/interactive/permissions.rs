//! Approving a command for the session, and `/permissions`: what `s`
//! covers, that a session rule lasts only as long as its session and
//! never beats a deny rule, and that the listing names where each rule
//! comes from without reaching the model.

use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};

use super::super::Workspace;
use super::{AFTER_GUARD, Session, session_log};

/// The approval's hint when it offers the session choice.
const SESSION_HINT: &str = "y once · s session · n no";

/// A script of these replies, one per request.
fn script(workspace: &Workspace, name: &str, replies: &[Value]) -> PathBuf {
    workspace.put(name, &json!({ "replies": replies }).to_string());
    workspace.0.join(name)
}

/// A reply that runs one command line.
fn run(id: &str, command: &str) -> Value {
    json!([{"tool_call": {"id": id, "name": "shell", "arguments": {"command": command}}}])
}

/// A reply that ends the turn.
fn say(text: &str) -> Value {
    json!([{ "text": format!("{text}\n") }])
}

/// How many times `count.sh` has run.
fn runs(workspace: &Workspace) -> usize {
    fs::read_to_string(workspace.work().join("count.txt"))
        .map(|text| text.lines().count())
        .unwrap_or(0)
}

#[test]
fn a_command_approved_for_the_session_runs_again_without_asking() {
    let workspace = Workspace::new();
    workspace.put("work/count.sh", "echo run >> count.txt\n");
    workspace.put("work/notes.txt", "keep\n");
    workspace.put(
        "data/user-settings.json",
        r#"{"permissions": {"deny": ["shell:rm *"]}}"#,
    );
    // Two turns: the first approves the command for the session, and
    // later calls run it again, chain it with a denied command and change
    // its arguments; the second runs it again.
    let first = script(
        &workspace,
        "session.json",
        &[
            run("first", "sh count.sh"),
            run("same", "sh count.sh"),
            run("chained", "sh count.sh && rm notes.txt"),
            run("other", "sh count.sh --twice"),
            say("Done."),
            run("later", "sh count.sh"),
            say("Again."),
        ],
    );
    let mut session = Session::start(&workspace, Some(&first));
    session.type_until(b"Count\r", "Run sh count.sh");
    // Before any choice, the approval shows what `s` covers.
    session.shows("for the rest of this session, exactly as written");
    session.shows("Yes for this session");
    session.shows(SESSION_HINT);
    let contents = session.contents();
    assert!(contents.contains("  sh count.sh"), "{contents}");
    assert_eq!(runs(&workspace), 0);
    std::thread::sleep(AFTER_GUARD);
    session.send(b"s");

    // The same command runs without asking; the chain with a denied
    // command is refused; other arguments ask.
    session.shows("Run sh count.sh --twice");
    assert_eq!(runs(&workspace), 2);
    session.shows("Refused: run sh count.sh && rm notes.txt");
    assert_eq!(workspace.get("work/notes.txt"), "keep\n");
    std::thread::sleep(AFTER_GUARD);
    session.type_until(b"n", "Done.");
    session.idle();
    assert_eq!(runs(&workspace), 2);

    // The rule lasts for the rest of the session.
    session.type_until(b"Count again\r", "Again.");
    assert_eq!(runs(&workspace), 3);
    session.send(b"\x04");
    assert!(session.exit().success());
    // Nothing about the rule is written: the session log holds no rule,
    // and no settings file appears.
    let log = serde_json::to_string(&session_log(&workspace)).unwrap();
    assert!(!log.contains("exactly"), "{log}");
    assert!(!workspace.work().join(".axio").exists());
    assert_eq!(
        workspace.get("data/user-settings.json"),
        r#"{"permissions": {"deny": ["shell:rm *"]}}"#
    );

    // A resumed session starts with no session rules, and so does a new
    // one: each asks again.
    for args in [&["--continue"][..], &[]] {
        let script = script(
            &workspace,
            "ask.json",
            &[run("again", "sh count.sh"), say("Asked.")],
        );
        let mut session = Session::launch(&workspace, Some(&script), args, &[]);
        session.type_until(b"Count\r", SESSION_HINT);
        std::thread::sleep(AFTER_GUARD);
        session.type_until(b"n", "Asked.");
        session.send(b"\x04");
        assert!(session.exit().success());
    }
    assert_eq!(runs(&workspace), 3);
}

#[test]
fn only_the_session_choice_keeps_a_rule_and_only_for_commands() {
    let workspace = Workspace::new();
    workspace.put("work/count.sh", "echo run >> count.txt\n");
    let script = script(
        &workspace,
        "arrows.json",
        &[
            run("first", "sh count.sh"),
            run("again", "sh count.sh"),
            run("same", "sh count.sh"),
            say("Done."),
        ],
    );
    let mut session = Session::start(&workspace, Some(&script));
    session.type_until(b"Count\r", SESSION_HINT);
    std::thread::sleep(AFTER_GUARD);
    // Yes, once keeps no rule: the same command asks again.
    session.send(b"y");
    session.until("the second approval", |contents| {
        contents.contains("Ran sh count.sh") && contents.contains(SESSION_HINT)
    });
    assert_eq!(runs(&workspace), 1);
    std::thread::sleep(AFTER_GUARD);
    // Yes, once is highlighted first; one step right is the session.
    session.send(b"\x1b[C");
    session.type_until(b"\r", "Done.");
    assert_eq!(runs(&workspace), 3);
    session.send(b"\x04");
    assert!(session.exit().success());

    // An edit offers no session choice: each change is approved as shown.
    let script = super::edit_script(&workspace);
    let mut session = Session::start(&workspace, Some(&script));
    session.type_until(b"Finish the notes\r", super::PROPOSAL);
    let contents = session.contents();
    assert!(!contents.contains("Yes for this session"), "{contents}");
    assert!(!contents.contains(SESSION_HINT), "{contents}");
    std::thread::sleep(AFTER_GUARD);
    // `s` does nothing here; `n` declines.
    session.send(b"s");
    session.type_until(b"n", "Done.");
    assert_eq!(workspace.get("work/notes.txt"), "a draft\n");
    session.send(b"\x04");
    assert!(session.exit().success());
}

#[test]
fn permissions_lists_each_rule_and_its_source_and_never_reaches_the_model() {
    let workspace = Workspace::new();
    workspace.put("work/count.sh", "echo run >> count.txt\n");
    workspace.put(
        "data/user-settings.json",
        r#"{"permissions": {"allow": ["shell:cargo test *"], "ask": ["shell:git push *"], "deny": ["shell:rm *"]}}"#,
    );
    workspace.put(
        "work/.axio/project-settings.json",
        r#"{"permissions": {"allow": ["shell"], "deny": ["edit_file:notes.txt"]}}"#,
    );
    let script = script(
        &workspace,
        "count.json",
        &[run("count", "sh count.sh"), say("Counted.")],
    );
    let mut session = Session::start(&workspace, Some(&script));
    session.shows("Trust the settings in this folder?");
    std::thread::sleep(AFTER_GUARD);
    session.type_until(b"n", "This folder's settings stay off.");

    session.type_until(b"/permissions\r", "Permissions");
    session.shows("deny shell:rm * · user settings ~/data/user-settings.json");
    session.shows("ask shell:git push * · user settings");
    session.shows("allow shell:cargo test * · user settings");
    // Project rules that do not apply, and why.
    session.shows("Not applied from .axio/project-settings.json");
    session.shows("permissions.allow · only your user settings may set it");
    session.shows("deny edit_file:notes.txt · you chose not to trust this folder");
    session.shows("Without a matching rule, reads inside the workspace run");
    assert!(!session.contents().contains("this session"));
    // Nothing went to the model: no session log was even started.
    assert!(!workspace.data().join("sessions").exists());

    session.type_until(b"Count\r", SESSION_HINT);
    std::thread::sleep(AFTER_GUARD);
    session.type_until(b"s", "Counted.");
    session.idle();
    session.type_until(
        b"/permissions\r",
        "allow shell:sh count.sh (exactly) · this session",
    );
    session.send(b"\x04");
    assert!(session.exit().success());
    // The log holds one prompt, and `/permissions` is not among them.
    let records = session_log(&workspace);
    let prompts: Vec<&Value> = records
        .iter()
        .filter(|record| record["kind"] == "prompt")
        .map(|record| &record["body"]["text"])
        .collect();
    assert_eq!(prompts, [&json!("Count")]);

    // Trusted, the project's deny rule applies and is listed as the
    // project's, and the new session has no session rules.
    fs::remove_file(workspace.data().join("trusted-folders.json")).unwrap();
    let mut session = Session::start(&workspace, Some(&script));
    session.shows("Trust the settings in this folder?");
    std::thread::sleep(AFTER_GUARD);
    session.type_until(b"y", "Trusted this folder.");
    session.type_until(b"/permissions\r", "Permissions");
    session.shows("deny edit_file:notes.txt · project settings");
    session.shows("permissions.allow · only your user settings may set it");
    let contents = session.contents();
    assert!(!contents.contains("this session"), "{contents}");
    assert!(!contents.contains("not to trust"), "{contents}");
    session.send(b"\x04");
    assert!(session.exit().success());
}

#[test]
fn a_session_yes_remembers_the_command_and_leaves_a_deny_in_force() {
    use super::super::resume::recorded_output;

    let w = Workspace::new();
    w.put(
        "data/user-settings.json",
        r#"{"permissions":{"deny":["shell:sh count.sh closed"]}}"#,
    );
    w.put("work/inlet/count.sh", "echo \"$1\" >> runs.txt\n");
    let first = "cd ./inlet && sh count.sh blue";
    let replies = script(
        &w,
        "calls.json",
        &[
            run("first", first),
            run("again", first),
            run("blocked", "cd ./inlet && sh count.sh closed"),
            run(
                "mixed",
                "cd ./inlet && sh count.sh blue && sh count.sh closed",
            ),
            run("changed", "cd ./inlet && sh count.sh green"),
            say("Finished."),
        ],
    );
    let mut terminal = Session::start(&w, Some(&replies));
    terminal.type_until(b"Check\r", SESSION_HINT);
    terminal.shows(first);
    assert!(!w.work().join("inlet/runs.txt").exists());
    std::thread::sleep(AFTER_GUARD);
    terminal.type_until(b"s", "Run cd ./inlet && sh count.sh green");
    assert_eq!(w.get("work/inlet/runs.txt"), "blue\nblue\n");
    std::thread::sleep(AFTER_GUARD);
    terminal.type_until(b"n", "Finished.");
    terminal.idle();
    terminal.type_until(
        b"/permissions\r",
        "allow shell:sh count.sh blue (exactly) · this session",
    );
    assert!(!terminal.contents().contains("allow shell:cd ./inlet"));
    terminal.send(b"\x04");
    assert!(terminal.exit().success());
    let history = session_log(&w);
    for id in ["blocked", "mixed"] {
        assert_eq!(
            recorded_output(&history, id),
            "Refused: the rule deny shell:sh count.sh closed forbids it. Do not try the same call again."
        );
    }
    assert_eq!(
        recorded_output(&history, "changed"),
        "Declined: the user said no to this call, so nothing ran. Do not try the same call again unless the user asks for it."
    );
    assert_eq!(w.get("work/inlet/runs.txt"), "blue\nblue\n");
    assert!(!w.work().join("runs.txt").exists());
}

#[test]
fn the_same_three_changes_in_the_terminal_ask_only_about_the_undecided_write() {
    use super::super::resume::recorded_output;
    let w = Workspace::new();
    w.put(
        "data/user-settings.json",
        r#"{"permissions":{"allow":["write_file:allowed.txt"],"deny":["write_file:denied.txt"]}}"#,
    );
    let calls = json!(["allowed", "denied", "undecided"].map(|id| json!({
        "tool_call":{"id":id,"name":"write_file",
        "arguments":{"path":format!("{id}.txt"),"content":format!("{id}\n")}}
    })));
    let replies = script(&w, "calls.json", &[calls, say("Finished.")]);
    let mut terminal = Session::start(&w, Some(&replies));
    terminal.type_until(b"Check\r", "Create undecided.txt");
    assert_eq!(w.get("work/allowed.txt"), "allowed\n");
    assert!(!w.work().join("denied.txt").exists());
    assert!(!w.work().join("undecided.txt").exists());
    std::thread::sleep(AFTER_GUARD);
    terminal.type_until(b"y", "Finished.");
    terminal.idle();
    terminal.send(b"\x04");
    assert!(terminal.exit().success());
    assert_eq!(w.get("work/allowed.txt"), "allowed\n");
    assert!(!w.work().join("denied.txt").exists());
    assert_eq!(w.get("work/undecided.txt"), "undecided\n");
    let history = session_log(&w);
    assert_eq!(
        recorded_output(&history, "denied"),
        "Refused: the rule deny write_file:denied.txt forbids it. Do not try the same call again."
    );
    let outcomes: Vec<_> = history
        .iter()
        .map(|row| &row["body"])
        .filter(|item| item["type"] == "tool_result")
        .map(|item| {
            (
                item["call_id"].as_str().unwrap(),
                item["status"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        outcomes,
        [
            ("allowed", "done"),
            ("denied", "not_run"),
            ("undecided", "done")
        ]
    );
}
