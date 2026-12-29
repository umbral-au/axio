//! Chats that another agent answers: logs in format 2, which an Axio from
//! before them lists and shows and never continues.

use std::fs;

use axio_core::{Item, Status, Stop};
use serde::Deserialize;

use super::super::{
    AGENT_FORMAT, Agent, Body, Cleanup, Conversation, Delivery, Ended, Ending, Error, FORMAT,
    Store, TurnEnd,
};
use super::{Scratch, call, header, line, log_path, result};
use crate::files;

fn other() -> Agent {
    Agent {
        id: "example-1".into(),
        kind: "acp".into(),
        name: "Example agent".into(),
    }
}

fn link(session: &str) -> Conversation {
    Conversation {
        session: session.into(),
        version: Some("1.2.3".into()),
    }
}

/// A chat with one finished turn.
fn chat(store: &Store, id: &str) {
    let mut writer = store.create_for_agent(Some(id), "/w", &other()).unwrap();
    writer.prompt("Tidy the notes").unwrap();
    writer.conversation(&link("theirs-1")).unwrap();
    writer.commit().unwrap();
    writer
        .item(&call("1", "edit", r#"{"title":"Edit notes.md"}"#))
        .unwrap();
    writer.item(&result("1", Status::Done, "ok")).unwrap();
    writer
        .item(&Item::Message {
            text: "Tidied.".into(),
        })
        .unwrap();
    writer.commit().unwrap();
}

/// What an Axio from before format 2 does with a log, as it was released:
/// the header it knows, the numbers it compares and the records it names.
mod earlier {
    use super::*;

    #[derive(Debug, Deserialize)]
    pub struct Header {
        pub format: u32,
        pub id: String,
        #[serde(rename = "created")]
        pub _created: u64,
        pub workspace: String,
        #[serde(default)]
        pub environment: Option<String>,
    }

    const KINDS: [&str; 12] = [
        "session",
        "prompt",
        "item",
        "interrupted",
        "instructions",
        "compaction",
        "reasoning",
        "usage",
        "file_change",
        "command_changes",
        "undo",
        "commit",
    ];

    pub struct Log {
        pub header: Header,
        pub prompts: Vec<String>,
        pub messages: Vec<String>,
        pub unknown: Vec<String>,
    }

    /// `Store::read`, which lists and shows. A line it cannot decode is
    /// damage; a kind it does not know is a placeholder.
    pub fn read(text: &str) -> Log {
        let mut lines = text.lines().map(|line| {
            let split = line.len() - 18;
            let crc = format!("{:08x}", super::super::crc32c(&line.as_bytes()[..split]));
            assert_eq!(line[split..], format!(",\"crc\":\"{crc}\"}}"));
            serde_json::from_str::<serde_json::Value>(line).unwrap()
        });
        let first = lines.next().unwrap();
        assert_eq!(first["kind"], "session");
        let mut log = Log {
            header: serde_json::from_value(first["body"].clone()).unwrap(),
            prompts: Vec::new(),
            messages: Vec::new(),
            unknown: Vec::new(),
        };
        for record in lines {
            let kind = record["kind"].as_str().unwrap();
            let text = || record["body"]["text"].as_str().unwrap().to_owned();
            match kind {
                "prompt" => log.prompts.push(text()),
                "item" if record["body"]["type"] == "message" => log.messages.push(text()),
                kind if !KINDS.contains(&kind) => log.unknown.push(kind.into()),
                _ => {}
            }
        }
        log
    }

    /// `Store::open`, before it changes anything.
    pub fn continues(log: &Log) -> bool {
        log.header.format <= 1
    }
}

#[test]
fn an_earlier_axio_shows_such_a_chat_and_never_continues_it() {
    let scratch = Scratch::new();
    let store = scratch.store();
    chat(&store, "theirs");
    let text = fs::read_to_string(log_path(&store, "theirs")).unwrap();
    let log = earlier::read(&text);
    assert_eq!(log.header.id, "theirs");
    assert_eq!(log.header.workspace, "/w");
    assert_eq!(log.header.environment, None);
    assert_eq!(log.prompts, ["Tidy the notes"]);
    assert_eq!(log.messages, ["Tidied."]);
    assert_eq!(log.unknown, ["agent"]);
    assert!(!earlier::continues(&log));

    let mut own = store.create_named("own", "/w").unwrap();
    own.prompt("Mine").unwrap();
    own.commit().unwrap();
    drop(own);
    let text = fs::read_to_string(log_path(&store, "own")).unwrap();
    assert!(earlier::continues(&earlier::read(&text)));
}

#[test]
fn axios_own_logs_stay_in_format_1_without_an_agent() {
    let scratch = Scratch::new();
    let store = scratch.store();
    let writer = store.create_named("own", "/w").unwrap();
    drop(writer);
    let text = fs::read_to_string(log_path(&store, "own")).unwrap();
    let created = store.read("own").unwrap().header.created;
    assert_eq!(
        text,
        line(
            0,
            None,
            "session",
            &format!(r#"{{"format":1,"id":"own","created":{created},"workspace":"/w"}}"#),
        )
    );
}

#[test]
fn the_header_names_the_agent_and_the_log_reads_back_whole() {
    let scratch = Scratch::new();
    let store = scratch.store();
    chat(&store, "theirs");
    let text = fs::read_to_string(log_path(&store, "theirs")).unwrap();
    let first: serde_json::Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
    assert_eq!(first["body"]["format"], 2);
    assert_eq!(
        first["body"]["agent"],
        serde_json::json!({"id":"example-1","kind":"acp","name":"Example agent"})
    );
    let log = store.read("theirs").unwrap();
    assert_eq!(log.header.agent, Some(other()));
    assert_eq!(log.committed, log.records.len());
    let branch = log.branch();
    assert_eq!(branch.unknown, 0);
    assert_eq!(branch.conversation, Some(link("theirs-1")));
    // Nothing of it can be undone, since Axio changed no file.
    assert!(branch.changes.is_empty());
    assert!(matches!(store.snapshot("theirs"), Err(Error::NoRecord)));
}

#[test]
fn only_the_agent_it_belongs_to_goes_on_with_a_chat() {
    let scratch = Scratch::new();
    let store = scratch.store();
    chat(&store, "theirs");
    store.create_named("own", "/w").unwrap();
    let before = fs::read(log_path(&store, "theirs")).unwrap();

    match store.open("theirs") {
        Err(Error::OtherAgent(Some(name))) => assert_eq!(name, "Example agent"),
        other => panic!("{other:?}"),
    }
    for agent in [
        Agent {
            kind: "claude".into(),
            ..other()
        },
        Agent {
            id: "example-2".into(),
            ..other()
        },
    ] {
        let opened = store.open_for_agent("theirs", &agent);
        assert!(matches!(opened, Err(Error::OtherAgent(Some(_)))));
    }
    assert!(matches!(
        store.open_for_agent("own", &other()),
        Err(Error::OtherAgent(None))
    ));
    assert_eq!(fs::read(log_path(&store, "theirs")).unwrap(), before);

    let (log, mut writer) = store.open_for_agent("theirs", &other()).unwrap();
    assert_eq!(log.branch().conversation, Some(link("theirs-1")));
    writer.prompt("And the index").unwrap();
    writer.conversation(&link("theirs-2")).unwrap();
    writer.interrupted(Stop::Cancelled).unwrap();
    writer.commit().unwrap();
    drop(writer);
    let branch = store.read("theirs").unwrap().branch();
    assert_eq!(branch.prompts.len(), 2);
    assert_eq!(branch.conversation, Some(link("theirs-2")));
}

/// The user can call an agent something else, and two can have one name.
#[test]
fn a_chat_belongs_to_the_id_of_its_agent_and_not_to_its_name() {
    let scratch = Scratch::new();
    let store = scratch.store();
    chat(&store, "theirs");
    let renamed = Agent {
        name: "Another name".into(),
        ..other()
    };
    assert!(store.open_for_agent("theirs", &renamed).is_ok());
}

/// A refused log is not even repaired, since nobody here knows what its
/// last record was to be.
#[test]
fn a_torn_chat_of_another_agent_stays_as_it_is() {
    let scratch = Scratch::new();
    let store = scratch.store();
    chat(&store, "theirs");
    let path = log_path(&store, "theirs");
    let mut torn = fs::read(&path).unwrap();
    torn.extend(b"{\"seq\":");
    fs::write(&path, &torn).unwrap();
    assert!(matches!(store.open("theirs"), Err(Error::OtherAgent(_))));
    assert_eq!(fs::read(&path).unwrap(), torn);
    assert!(store.open_for_agent("theirs", &other()).is_ok());
    assert!(fs::read(&path).unwrap().len() < torn.len());
}

#[test]
fn a_log_that_needs_something_unknown_can_only_be_read() {
    let scratch = Scratch::new();
    let store = scratch.store();
    chat(&store, "theirs");
    drop(store.create_named("own", "/w").unwrap());
    for id in ["theirs", "own"] {
        let path = log_path(&store, id);
        let text = fs::read_to_string(&path).unwrap();
        let (first, rest) = text.split_once('\n').unwrap();
        let first: serde_json::Value = serde_json::from_str(first).unwrap();
        let mut body = first["body"].clone();
        body["needs"] = serde_json::json!(["something-new"]);
        let text = line(0, None, "session", &body.to_string()) + rest;
        fs::write(&path, &text).unwrap();
        for opened in [store.open(id), store.open_for_agent(id, &other())] {
            assert!(matches!(opened, Err(Error::ReadOnly { .. })), "{opened:?}");
        }
        assert!(store.contents(id).is_err());
        assert!(matches!(store.snapshot(id), Err(Error::NoRecord)));
        assert_eq!(store.read(id).unwrap().header.needs, ["something-new"]);
        let listing = store.sessions("/w", 10).unwrap();
        let summary = listing.sessions.iter().find(|row| row.id == id).unwrap();
        assert!(summary.newer());
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
    }
}

#[test]
fn what_became_of_each_message_and_each_turn_reads_back() {
    let scratch = Scratch::new();
    let store = scratch.store();
    let mut writer = store
        .create_for_agent(Some("sent"), "/w", &other())
        .unwrap();
    let message = "0b8f7a52-3c1d-4e6f-8a90-1b2c3d4e5f60";
    let ended = |ending, cleanup| TurnEnd {
        run: "run-1".into(),
        outcome: ending,
        cause: None,
        cleanup,
    };
    writer.prompt("Tidy the notes").unwrap();
    writer.delivery(message, Delivery::Sending).unwrap();
    writer.commit().unwrap();
    let state = |store: &Store| store.read("sent").unwrap().branch();
    let sent = |state| Body::Delivery(message.into(), state);
    let records = store.read("sent").unwrap().records;
    assert_eq!(records[1].body, sent(Delivery::Sending));
    writer.delivery(message, Delivery::Arrived).unwrap();
    writer
        .item(&Item::Message {
            text: "On it.".into(),
        })
        .unwrap();
    writer.commit().unwrap();
    // Without its end nobody knows whether that was all.
    assert_eq!(state(&store).ending, Ending::Unfinished);
    let records = store.read("sent").unwrap().records;
    assert_eq!(records[3].body, sent(Delivery::Arrived));

    writer
        .turn_ended(&ended(Ended::Completed, Cleanup::Complete))
        .unwrap();
    writer.commit().unwrap();
    assert_eq!(state(&store).ending, Ending::Finished);
    let last = store.read("sent").unwrap().records;
    let last = &last[last.len() - 2].body;
    assert_eq!(
        *last,
        Body::TurnEnded(ended(Ended::Completed, Cleanup::Complete))
    );

    writer.prompt("And the index").unwrap();
    writer
        .turn_ended(&TurnEnd {
            cause: Some("crashed".into()),
            ..ended(Ended::Failed, Cleanup::Unknown)
        })
        .unwrap();
    writer.commit().unwrap();
    assert_eq!(state(&store).ending, Ending::Stopped(Stop::Provider));
    assert_eq!(state(&store).unknown, 0);
}

#[test]
fn a_header_with_a_format_that_does_not_fit_its_agent_opens_read_only() {
    let scratch = Scratch::new();
    let store = scratch.store();
    fs::create_dir(store.dir()).unwrap();
    let agent = r#""agent":{"id":"example-1","kind":"acp","name":"Example agent"}"#;
    let odd = |format: u32, id: &str, agent: &str| {
        line(
            0,
            None,
            "session",
            &format!(r#"{{"format":{format},"id":"{id}","created":0,"workspace":"/w"{agent}}}"#),
        )
    };
    for (id, text) in [
        ("without", header(AGENT_FORMAT, "without")),
        ("with", odd(FORMAT, "with", &format!(",{agent}"))),
        (
            "newer",
            odd(AGENT_FORMAT + 1, "newer", &format!(",{agent}")),
        ),
    ] {
        fs::write(log_path(&store, id), &text).unwrap();
        assert!(
            matches!(store.open(id), Err(Error::ReadOnly { .. })),
            "{id}"
        );
        let opened = store.open_for_agent(id, &other());
        assert!(matches!(opened, Err(Error::ReadOnly { .. })), "{id}");
        assert!(store.contents(id).is_err(), "{id}");
        assert!(store.read(id).is_ok(), "{id}");
        assert_eq!(fs::read_to_string(log_path(&store, id)).unwrap(), text);
    }
}

#[test]
fn such_a_chat_is_listed_with_its_agent_and_can_be_deleted() {
    let scratch = Scratch::new();
    let store = scratch.store();
    chat(&store, "theirs");
    let listing = store.sessions("/w", 10).unwrap();
    assert_eq!(listing.sessions.len(), 1);
    let summary = &listing.sessions[0];
    assert_eq!(summary.agent, Some(other()));
    assert_eq!(summary.first.as_deref(), Some("Tidy the notes"));
    assert!(!summary.newer() && !summary.damaged && !summary.locked);
    assert_eq!(store.latest("/w").unwrap().as_deref(), Some("theirs"));

    let contents = store.contents("theirs").unwrap();
    assert_eq!(contents.turns, 1);
    let version = files::digest(&fs::read(log_path(&store, "theirs")).unwrap());
    assert_eq!(contents.version, version);
    store.delete("theirs", version).unwrap();
    assert!(!log_path(&store, "theirs").exists());
}

#[test]
fn the_last_link_on_the_branch_counts_and_a_malformed_one_is_damage() {
    let scratch = Scratch::new();
    let store = scratch.store();
    let mut writer = store
        .create_for_agent(Some("forked"), "/w", &other())
        .unwrap();
    writer.prompt("One").unwrap();
    let kept = writer.conversation(&link("first")).unwrap();
    writer.prompt("Two").unwrap();
    writer.conversation(&link("second")).unwrap();
    writer.branch(kept).unwrap();
    writer.prompt("Two, but shorter").unwrap();
    writer.commit().unwrap();
    drop(writer);
    let log = store.read("forked").unwrap();
    assert_eq!(log.branch().conversation, Some(link("first")));
    let plain = Body::Agent(Conversation {
        session: "s".into(),
        version: None,
    });
    let base = line(
        0,
        None,
        "session",
        r#"{"format":2,"id":"bad","created":0,"workspace":"/w","agent":{"id":"a","kind":"acp","name":"A"}}"#,
    );
    let with = |body: &str| base.clone() + &line(1, Some(0), "agent", body);
    fs::write(log_path(&store, "bad"), with(r#"{"session":"s"}"#)).unwrap();
    assert_eq!(store.read("bad").unwrap().records[0].body, plain);
    fs::write(log_path(&store, "bad"), with(r#"{"version":"1"}"#)).unwrap();
    assert!(store.read("bad").unwrap().damage.is_some());
}
