//! The folder of the turn that a prompt began, which its record names.

use std::fs;

use serde::Deserialize;

use super::super::{Agent, Body, Store};
use super::{Scratch, header, line, log_path};

const FOLDER: &str = "0193f1c2a7b4-9f3c5d7e1a2b4c6d";

/// What each prompt of the chat names.
fn named(store: &Store, id: &str) -> Vec<Option<String>> {
    let log = store.read(id).unwrap();
    assert_eq!((log.torn, &log.damage), (0, &None));
    log.records
        .iter()
        .filter_map(|record| match &record.body {
            Body::Prompt { run, .. } => Some(run.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_prompt_names_the_folder_of_the_turn_it_began() {
    let scratch = Scratch::new();
    let store = scratch.store();
    let other = Agent {
        id: "example-1".into(),
        kind: "acp".into(),
        name: "Example agent".into(),
    };
    for agent in [None, Some(&other)] {
        let id = if agent.is_some() { "theirs" } else { "own" };
        let mut writer = match agent {
            Some(agent) => store.create_for_agent(Some(id), "/w", agent),
            None => store.create_named(id, "/w"),
        }
        .unwrap();
        writer.of_run(FOLDER);
        writer.prompt("Go on.").unwrap();
        // One folder is one turn, so the next prompt is not from it.
        writer.prompt("Go on.").unwrap();
        writer.commit().unwrap();
        drop(writer);

        assert_eq!(named(&store, id), [Some(FOLDER.into()), None]);
        let text = fs::read_to_string(log_path(&store, id)).unwrap();
        let lines: Vec<&str> = text.split_inclusive('\n').collect();
        let body = format!(r#"{{"text":"Go on.","run":"{FOLDER}"}}"#);
        assert_eq!(lines[1], line(1, Some(0), "prompt", &body));
        // Without a folder the record is what it always was.
        let body = r#"{"text":"Go on."}"#;
        assert_eq!(lines[2], line(2, Some(1), "prompt", body));
    }
}

#[test]
fn only_the_name_of_a_folder_is_written() {
    let scratch = Scratch::new();
    let store = scratch.store();
    let mut writer = store.create_named("own", "/w").unwrap();
    for wrong in ["", "../notes", "a b", "-a", "a/b", &"a".repeat(65)] {
        writer.of_run(wrong);
        writer.prompt("Go on.").unwrap();
    }
    writer.commit().unwrap();
    drop(writer);
    assert_eq!(named(&store, "own"), vec![None; 6]);
}

#[test]
fn a_name_that_no_folder_can_have_is_no_damage() {
    let scratch = Scratch::new();
    let store = scratch.store();
    fs::create_dir_all(store.dir()).unwrap();
    let long = format!(r#""{}""#, "a".repeat(65));
    for wrong in [
        r#""""#,
        r#""../notes""#,
        r#""a b""#,
        r#""-a""#,
        r#""a\n""#,
        &long,
        "7",
        "true",
        r#"["a"]"#,
        r#"{"a":1}"#,
    ] {
        let body = format!(r#"{{"text":"Go on.","run":{wrong}}}"#);
        let log = header(1, "own") + &line(1, Some(0), "prompt", &body);
        fs::write(log_path(&store, "own"), log).unwrap();
        assert_eq!(named(&store, "own"), [Some(String::new())], "{wrong}");
        // The chat still goes on.
        let (log, mut writer) = store.open("own").unwrap();
        assert_eq!(log.records.len(), 1, "{wrong}");
        writer.prompt("And now?").unwrap();
    }
}

/// The record of a prompt as the third alpha reads it.
#[derive(Deserialize)]
struct Earlier {
    text: String,
    model: Option<String>,
    #[serde(default)]
    attachments: String,
}

#[test]
fn an_earlier_axio_reads_a_prompt_that_names_a_folder() {
    let scratch = Scratch::new();
    let store = scratch.store();
    let mut writer = store.create_named("own", "/w").unwrap();
    writer.of_run(FOLDER);
    writer
        .prompt_with_model("Go on.", "\n\nNote.", &[], Some("openai:example"))
        .unwrap();
    writer.commit().unwrap();
    drop(writer);
    let text = fs::read_to_string(log_path(&store, "own")).unwrap();
    let record: serde_json::Value = serde_json::from_str(text.lines().nth(1).unwrap()).unwrap();
    let read: Earlier = serde_json::from_value(record["body"].clone()).unwrap();
    assert_eq!(read.text, "Go on.");
    assert_eq!(read.model.as_deref(), Some("openai:example"));
    assert_eq!(read.attachments, "\n\nNote.");
}
