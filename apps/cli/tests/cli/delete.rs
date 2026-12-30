//! `axio sessions delete`: it shows what goes, deletes only what it showed,
//! and a deletion that was cut off is finished by the next command.

use std::fs;
use std::path::PathBuf;
use std::process::Output;

use serde_json::{Value, json};

use super::sessions::{here, message, ok, prompt, refused, run, session};
use super::{Workspace, ask, fixture};

const ONLY: &str = "1111111111111111111111111111111111111111111111111111111111111111";
const BOTH: &str = "2222222222222222222222222222222222222222222222222222222222222222";

fn picture(key: &str) -> Value {
    json!({"sha256": key, "type": "image/png", "width": 64, "height": 9})
}

/// `bay` and `reef` share a picture. `bay` also changed a file, which is
/// still there with the change.
fn two(workspace: &Workspace) {
    let here = here(workspace);
    let shown = |text: &str, keys: &[&str]| {
        let pictures: Vec<_> = keys.iter().map(|key| picture(key)).collect();
        ("prompt", json!({"text": text, "pictures": pictures}))
    };
    let tide = fs::canonicalize(workspace.work()).unwrap().join("tide.rs");
    session(
        workspace,
        "bay",
        &here,
        &[
            shown("Which bay\u{1b}[2J is this?", &[ONLY, BOTH]),
            message("A wide one."),
            (
                "file_change",
                json!({"call_id":"c","path":tide,"before":null,"after":ONLY}),
            ),
            prompt("And the tide?"),
            ("commit", json!({})),
        ],
        60,
    );
    session(
        workspace,
        "reef",
        &here,
        &[shown("And this?", &[BOTH]), ("commit", json!({}))],
        30,
    );
    workspace.put("data/sessions/bay.outputs/out-1", "built");
    for key in [ONLY, BOTH] {
        workspace.put(&format!("data/blobs/{key}"), "a picture");
    }
    fs::write(tide, "let high = 1;\n").unwrap();
}

fn delete(workspace: &Workspace, args: &[&str]) -> Output {
    let args: Vec<_> = ["sessions", "delete"].iter().chain(args).copied().collect();
    run(workspace, &args)
}

fn object(output: &Output) -> Value {
    serde_json::from_str(&ok(output)).unwrap()
}

/// What the data folder holds, by name and without the lock files.
fn kept(workspace: &Workspace) -> Vec<String> {
    let mut names = Vec::new();
    for folder in ["data/sessions", "data/blobs"] {
        for entry in fs::read_dir(workspace.0.join(folder)).unwrap() {
            names.push(entry.unwrap().file_name().into_string().unwrap());
        }
    }
    names.retain(|name| !name.ends_with(".lock"));
    names.sort();
    names
}

fn log(workspace: &Workspace, id: &str) -> PathBuf {
    workspace.0.join(format!("data/sessions/{id}.jsonl"))
}

#[test]
fn delete_shows_what_goes_and_then_takes_only_that() {
    let w = Workspace::new();
    two(&w);
    let before = kept(&w);
    let shown = ok(&delete(&w, &["bay"]));
    assert!(
        shown.starts_with("bay · 2 turns · Which bay<U+001B>[2J is this?\n"),
        "{shown}"
    );
    for part in [
        "2 pictures",
        "saved command output",
        "can't undo its changes",
        "  tide.rs\n",
        "Nothing is deleted yet",
    ] {
        assert!(shown.contains(part), "{part}: {shown}");
    }
    assert_eq!(kept(&w), before);

    // Its last line is the command that goes ahead.
    let command = shown.lines().last().unwrap().trim();
    let args: Vec<_> = command.split(' ').skip(3).collect();
    assert_eq!((args[0], args[1]), ("bay", "--snapshot"));
    let done = ok(&delete(&w, &args));
    assert_eq!(done, "Deleted bay.\n");
    assert_eq!(kept(&w), [BOTH, "reef.jsonl"]);
    let tide = fs::read_to_string(w.work().join("tide.rs")).unwrap();
    assert_eq!(tide, "let high = 1;\n");
    refused(&delete(&w, &args), 2, "No session bay in this folder");
}

#[test]
fn delete_tells_a_program_the_same_and_whether_it_is_done() {
    let w = Workspace::new();
    two(&w);
    let shown = object(&delete(&w, &["bay", "--json"]));
    let token = shown["snapshot"].as_str().unwrap().to_owned();
    assert_eq!(
        shown,
        json!({
            "id": "bay", "snapshot": token, "first": "Which bay\u{1b}[2J is this?", "turns": 2,
            "pictures": 2, "files": ["tide.rs"], "more": 0, "outputs": true, "damaged": false,
        })
    );
    let done = object(&delete(&w, &["bay", "--json", "--snapshot", &token]));
    assert_eq!(done, json!({"id": "bay", "deleted": true, "left": null}));
}

#[test]
fn delete_leaves_a_session_that_changed_or_is_in_use_or_elsewhere() {
    let w = Workspace::new();
    two(&w);
    session(&w, "away", "/another/folder", &[prompt("Hello")], 5);
    session(&w, "later", &here(&w), &[prompt("Hello")], 5);
    let newer = fs::read_to_string(log(&w, "later")).unwrap();
    let mut lines = newer.lines();
    let first = lines
        .next()
        .unwrap()
        .replace(r#""format":1"#, r#""format":9"#);
    let (content, _) = first.split_once(r#","crc""#).unwrap();
    let crc = super::resume::crc32c(content.as_bytes());
    fs::write(
        log(&w, "later"),
        format!("{content},\"crc\":\"{crc:08x}\"}}\n"),
    )
    .unwrap();

    let token = object(&delete(&w, &["bay", "--json"]))["snapshot"].clone();
    let token = token.as_str().unwrap();
    let before = kept(&w);
    let lock = fs::File::create(w.0.join("data/sessions/bay.lock")).unwrap();
    lock.lock().unwrap();
    refused(&delete(&w, &["bay", "--snapshot", token]), 1, "in use");
    drop(lock);
    let mut text = fs::read(log(&w, "bay")).unwrap();
    text.extend(b"{\"more\"");
    fs::write(log(&w, "bay"), text).unwrap();
    refused(&delete(&w, &["bay", "--snapshot", token]), 1, "changed");
    for (args, code, needle) in [
        (&["away"][..], 2, "No session away in this folder"),
        (&["later"], 1, "newer"),
        // Part of an id could mean another session.
        (&["ba"], 2, "No session ba in this folder"),
        (&["../bay"], 2, "No session ../bay in this folder"),
        (&[], 2, "Name the session"),
        (&["--latest"], 2, "Unsupported arguments"),
        (&["bay", "--full"], 2, "Unsupported arguments"),
        (&["bay", "--snapshot", "now"], 2, "snapshot token"),
    ] {
        refused(&delete(&w, args), code, needle);
    }
    assert_eq!(kept(&w), before);
}

#[test]
fn a_deletion_that_was_cut_off_is_finished_by_the_next_command() {
    let next: [fn(&Workspace) -> Output; 3] = [
        |w| run(w, &["sessions"]),
        |w| delete(w, &["reef"]),
        |w| ask(w, Some(&fixture("answer.json")), &["Hello?"]),
    ];
    for (at, next) in next.into_iter().enumerate() {
        let w = Workspace::new();
        two(&w);
        let gone = log(&w, "bay").with_extension("deleting");
        fs::rename(log(&w, "bay"), gone).unwrap();
        ok(&next(&w));
        let mut left = kept(&w);
        // The turn's own.
        left.retain(|name| !name.ends_with(".jsonl") || name.starts_with("reef"));
        assert_eq!(left, [BOTH, "reef.jsonl"], "{at}");
    }
}

#[cfg(unix)]
#[test]
fn delete_says_when_something_is_left() {
    let w = Workspace::new();
    two(&w);
    let project = w.work();
    let outputs = w.0.join("data/sessions/bay.outputs");
    fs::remove_dir_all(&outputs).unwrap();
    std::os::unix::fs::symlink(&project, &outputs).unwrap();
    let token = object(&delete(&w, &["bay", "--json"]))["snapshot"].clone();
    let output = delete(&w, &["bay", "--snapshot", token.as_str().unwrap()]);
    assert_eq!(output.status.code(), Some(1));
    let said = super::text(&output.stderr);
    assert!(
        said.contains("deleted") && said.contains("still there"),
        "{said}"
    );
    assert!(project.join("tide.rs").is_file());
    assert!(!ok(&run(&w, &["sessions"])).contains("bay"));
}
