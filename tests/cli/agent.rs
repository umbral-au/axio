//! Chats that belong to another coding agent. The command lists, searches,
//! exports and deletes them and never goes on with one.

use std::process::Output;

use serde_json::{Value, json};

use super::sessions::{chat, here, message, ok, prompt, refused, run, session};
use super::{Workspace, ask, fixture};

#[cfg(unix)]
#[path = "agent/list.rs"]
mod list;
#[cfg(unix)]
#[path = "agent/program.rs"]
mod program;
#[cfg(unix)]
#[path = "agent/scripts.rs"]
mod scripts;
#[cfg(unix)]
#[path = "agent/turn.rs"]
mod turn;

const BELONGS: &str = "This chat belongs to Example agent. Go on with it in Axio Desktop.";

/// A finished chat of another agent, written `age` seconds ago.
fn theirs(workspace: &Workspace, id: &str, age: u64) -> String {
    chat(
        workspace,
        id,
        json!({"id": "example-1", "kind": "acp", "name": "Example agent"}),
        &[
            prompt("Tidy the tide tables"),
            (
                "agent",
                json!({"session": "conversation-1", "version": "1.2.3"}),
            ),
            ("commit", json!({})),
            message("Tidied all of them."),
            ("commit", json!({})),
        ],
        age,
    );
    log(workspace, id)
}

fn log(workspace: &Workspace, id: &str) -> String {
    workspace.get(&format!("data/sessions/{id}.jsonl"))
}

fn object(output: &Output) -> Value {
    serde_json::from_str(&ok(output)).unwrap()
}

#[test]
fn a_chat_of_another_agent_is_never_continued() {
    let w = Workspace::new();
    let before = theirs(&w, "theirs", 10);
    session(&w, "mine", &here(&w), &[prompt("Hello")], 60);
    let path = w.0.join("data/sessions/theirs.jsonl");
    for args in [
        ["--session", "theirs", "Go on"],
        ["--session", "the", "Go on"],
        ["--session", path.to_str().unwrap(), "Go on"],
        ["--json", "--continue", "Go on"],
    ] {
        let output = ask(&w, Some(&fixture("answer.json")), &args);
        refused(&output, 1, BELONGS);
        assert_eq!(log(&w, "theirs"), before, "{args:?}");
    }
    // Axio's own chat beside it goes on as ever.
    ok(&ask(
        &w,
        Some(&fixture("answer.json")),
        &["--session", "mine", "Go on"],
    ));
}

#[test]
fn a_chat_of_another_agent_is_listed_and_found() {
    let w = Workspace::new();
    theirs(&w, "theirs", 10);
    session(&w, "mine", &here(&w), &[prompt("Hello")], 60);
    let listed = ok(&run(&w, &["sessions"]));
    assert!(
        listed.contains("Example agent · Tidy the tide tables"),
        "{listed}"
    );
    let rows: Vec<Value> = ok(&run(&w, &["sessions", "--json"]))
        .lines()
        .map(|row| serde_json::from_str(row).unwrap())
        .collect();
    assert_eq!(rows[0]["state"], "ready");
    assert_eq!(
        rows[0]["agent"],
        json!({"id": "example-1", "kind": "acp", "name": "Example agent"})
    );
    // A row of Axio's own is as it was.
    assert_eq!(rows[1]["id"], "mine");
    assert!(rows[1].get("agent").is_none());

    let found = run(
        &w,
        &[
            "sessions",
            "--search",
            "all of them",
            "--search-in",
            "messages",
            "--json",
        ],
    );
    assert_eq!(object(&found)["match"]["excerpt"], "Tidied all of them.");
}

#[test]
fn a_chat_of_another_agent_is_exported_under_its_name() {
    let w = Workspace::new();
    let before = theirs(&w, "theirs", 10);
    let markdown = ok(&run(&w, &["sessions", "export", "theirs"]));
    assert!(
        markdown.ends_with(
            "\n## You\n\nTidy the tide tables\n\n## Example agent\n\nTidied all of them.\n"
        ),
        "{markdown}"
    );
    let page = object(&run(
        &w,
        &["sessions", "export", "theirs", "--json", "--page", "latest"],
    ));
    assert_eq!(
        page["parts"],
        json!([
            {"kind": "question", "text": "Tidy the tide tables"},
            {"kind": "reply", "text": "Tidied all of them."},
        ])
    );
    assert_eq!(log(&w, "theirs"), before);
}

#[test]
fn an_export_says_which_messages_did_not_arrive() {
    let w = Workspace::new();
    let sent = |id: &str, state: &str| ("delivery", json!({"message": id, "state": state}));
    let id = |last: u8| format!("0e7c1a52-5b0e-4a1f-9a55-3f0d2c6b8e1{last}");
    let word = |text: &str| ("item", json!({"type": "steer", "text": text}));
    chat(
        &w,
        "theirs",
        json!({"id": "example-1", "kind": "acp", "name": "Example agent"}),
        &[
            prompt("One"),
            sent(&id(1), "sending"),
            sent(&id(1), "arrived"),
            word("Two"),
            sent(&id(2), "sending"),
            word("Three"),
            sent(&id(3), "sending"),
            sent(&id(2), "not_arrived"),
            message("Done."),
            prompt("Four"),
            sent(&id(4), "sending"),
            sent(&id(4), "not_arrived"),
            prompt("Four"),
            sent(&id(4), "sending"),
            ("commit", json!({})),
        ],
        10,
    );
    let shown = object(&run(
        &w,
        &[
            "sessions",
            "export",
            "theirs",
            "--json",
            "--page",
            "latest",
            "--with-recall",
        ],
    ));
    let missed = "\n\n(This message did not arrive.)";
    let unknown = "\n\n(Nobody knows whether this message arrived.)";
    assert_eq!(
        shown["parts"],
        json!([
            {"kind": "question", "text": "One"},
            {"kind": "question", "text": format!("Two{missed}")},
            {"kind": "question", "text": format!("Three{unknown}")},
            {"kind": "reply", "text": "Done."},
            {"kind": "question", "text": format!("Four{missed}")},
            {"kind": "question", "text": format!("Four{unknown}")},
        ])
    );
    // What was typed comes back without it.
    assert_eq!(shown["recall"], json!(["One", "Two", "Three", "Four"]));
    let markdown = ok(&run(&w, &["sessions", "export", "theirs"]));
    assert!(
        markdown.contains(&format!("## You\n\nTwo{missed}\n")),
        "{markdown}"
    );
}

#[test]
fn a_chat_of_another_agent_is_deleted_like_any_other() {
    let w = Workspace::new();
    theirs(&w, "theirs", 10);
    let shown = object(&run(&w, &["sessions", "delete", "theirs", "--json"]));
    let token = shown["snapshot"].as_str().unwrap();
    ok(&run(
        &w,
        &["sessions", "delete", "theirs", "--snapshot", token],
    ));
    assert!(!w.0.join("data/sessions/theirs.jsonl").exists());
}

#[test]
fn the_name_of_an_agent_is_shown_on_one_line_without_controls() {
    let w = Workspace::new();
    chat(
        &w,
        "odd",
        json!({"id": "odd", "kind": "acp", "name": "Odd\u{1b}[2J\nname"}),
        &[prompt("Hello"), message("Hi."), ("commit", json!({}))],
        10,
    );
    let output = ask(
        &w,
        Some(&fixture("answer.json")),
        &["--session", "odd", "Go on"],
    );
    refused(&output, 1, "This chat belongs to Odd");
    for args in [
        vec!["sessions"],
        vec!["sessions", "--json"],
        vec!["sessions", "export", "odd"],
    ] {
        let shown = ok(&run(&w, &args));
        assert!(!shown.contains('\u{1b}'), "{args:?}: {shown}");
        assert!(!shown.contains("\nname"), "{args:?}: {shown}");
    }
}
