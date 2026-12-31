//! What somebody meets in the first minutes: a place to put the settings,
//! every provider they could use, errors that name the wrong word and an
//! answer that ends its line. Every key is made up and none may be shown.

use std::io::{Read, pipe};
use std::process::Output;

use serde_json::json;

use super::{Workspace, ask, ask_command, axio_in, events, fixture, spawning, start, text};

const SECRET: &str = "sk-synthetic-first-steps-0123456789";

fn run(workspace: &Workspace, args: &[&str]) -> Output {
    let output = start(&mut axio_in(workspace, args))
        .wait_with_output()
        .unwrap();
    for stream in [&output.stdout, &output.stderr] {
        assert!(!text(stream).contains(SECRET), "{args:?} repeats a key");
    }
    output
}

/// The one line that `args` fails with, as a usage error.
fn refused(workspace: &Workspace, args: &[&str]) -> String {
    let output = run(workspace, args);
    assert_eq!(output.status.code(), Some(2), "{args:?}");
    assert!(output.stdout.is_empty(), "{args:?}");
    let error = text(&output.stderr);
    assert_eq!(error.lines().count(), 1, "{args:?}: {error}");
    error
}

/// What `axio ask` writes when both of its streams go to one place, as with
/// `2>&1` or in a log.
fn together(workspace: &Workspace, script: serde_json::Value, args: &[&str]) -> String {
    workspace.put("script.json", &script.to_string());
    let (mut reader, writer) = pipe().unwrap();
    let mut command = ask_command(workspace, Some(&workspace.0.join("script.json")), args);
    let mut child = {
        let _spawning = spawning();
        command
            .stdout(writer.try_clone().unwrap())
            .stderr(writer)
            .spawn()
            .unwrap()
    };
    // The command holds copies of the pipe's writing end.
    drop(command);
    let mut shown = String::new();
    reader.read_to_string(&mut shown).unwrap();
    child.wait().unwrap();
    shown
}

fn edit() -> serde_json::Value {
    json!({ "tool_call": { "id": "edit-1", "name": "edit_file", "arguments": {
        "path": "notes.txt", "old_text": "draft", "new_text": "final"
    } } })
}

#[test]
fn an_answer_ends_its_line_before_anything_else_is_said() {
    let workspace = Workspace::new();
    workspace.put("work/notes.txt", "a draft\n");
    let script =
        json!({ "replies": [[{ "text": "Changing it." }, edit()], [{ "text": "Done." }]] });
    let shown = together(&workspace, script, &["--strict", "Finish the notes"]);
    let lines: Vec<&str> = shown.lines().collect();
    assert_eq!(lines[0], "Changing it.", "{shown}");
    assert!(lines[1].starts_with("Refused edit_file: "), "{shown}");
    assert_eq!(lines[2], "Done.", "{shown}");
    assert!(lines[3].starts_with("Strict mode: "), "{shown}");
    assert_eq!(lines.len(), 4, "{shown}");
}

#[test]
fn a_redirected_answer_gets_one_line_end_and_only_if_it_has_none() {
    let workspace = Workspace::new();
    for (answer, expected) in [
        ("Done.", "Done.\n"),
        ("Done.\n", "Done.\n"),
        ("Done.\n\n", "Done.\n\n"),
        ("Done.\r\n", "Done.\r\n"),
    ] {
        let script = json!({ "replies": [[{ "text": answer }]] });
        workspace.put("script.json", &script.to_string());
        let path = workspace.0.join("script.json");
        let plain = ask(&workspace, Some(&path), &["Go"]);
        assert_eq!(plain.status.code(), Some(0), "{}", text(&plain.stderr));
        assert_eq!(text(&plain.stdout), expected);
        let json = events(&ask(&workspace, Some(&path), &["--json", "Go"]));
        assert_eq!(json.last().unwrap()["text"], answer);
    }
    // No answer, no line.
    let script = json!({ "replies": [[]] });
    workspace.put("script.json", &script.to_string());
    let none = ask(&workspace, Some(&workspace.0.join("script.json")), &["Go"]);
    assert_eq!(text(&none.stdout), "");
}
