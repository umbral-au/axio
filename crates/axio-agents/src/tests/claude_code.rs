//! Whole turns of Claude Code from made-up lines.

use serde_json::{Value, json};

use super::{FRESH, Script, came, done, failed, no, prompt, setup};
use crate::{Delivery::*, *};

fn open(access: Access) -> Script {
    Script::new(Agent::ClaudeCode, setup(access))
}

/// In the middle of a turn, with all of the start taken.
fn working(access: Access) -> Script {
    let mut script = open(access);
    script.send("go", access);
    script.hear(init(FRESH, access));
    script.hear(about(begins("m0"), &["id of go"]));
    script.take();
    script.sent();
    script
}

fn resuming(conversation: &str) -> Script {
    let mut setup = setup(Access::Review);
    setup.resume = Some(conversation.into());
    Script::new(Agent::ClaudeCode, setup)
}

fn init(conversation: &str, access: Access) -> Value {
    let mode = match access {
        Access::Read => "plan",
        _ => "default",
    };
    json!({ "type": "system", "subtype": "init", "session_id": conversation,
        "permissionMode": mode, "tools": ["Read", "Grep"],
        "capabilities": ["interrupt_receipt_v1", "interrupt_cancel_queued_v1"] })
}

fn stream(event: Value) -> Value {
    json!({ "type": "stream_event", "event": event, "parent_tool_use_id": null })
}

fn begins(message: &str) -> Value {
    stream(json!({ "type": "message_start", "message": { "id": message } }))
}

/// A message begins or goes on, with what it used up to there.
fn uses_tokens(message: &str, usage: Value) -> Value {
    stream(json!({ "type": "message_start", "message": { "id": message, "usage": usage } }))
}

fn used_tokens(usage: Value) -> Value {
    stream(json!({ "type": "message_delta", "delta": {}, "usage": usage }))
}

fn delta(kind: &str, text: &str) -> Value {
    let field = if kind == "text_delta" {
        "text"
    } else {
        "thinking"
    };
    stream(json!({ "type": "content_block_delta", "index": 0,
        "delta": { "type": kind, field: text } }))
}

fn says(message: &str, block: Value) -> Value {
    json!({ "type": "assistant", "parent_tool_use_id": null,
        "message": { "id": message, "content": [block] } })
}

fn uses(id: &str, name: &str, input: Value) -> Value {
    says(
        "m",
        json!({ "type": "tool_use", "id": id, "name": name, "input": input }),
    )
}

fn result_of(id: &str, content: Value, failed: bool) -> Value {
    json!({ "type": "user", "parent_tool_use_id": null, "message": { "content": [
        { "type": "tool_result", "tool_use_id": id, "content": content, "is_error": failed }] } })
}

fn asks(id: &str, name: &str, input: Value) -> Value {
    json!({ "type": "control_request", "request_id": id, "request": {
        "subtype": "can_use_tool", "tool_name": name, "input": input,
        "permission_suggestions": [{ "type": "addRules", "destination": "localSettings" }] } })
}

fn ends() -> Value {
    json!({ "type": "result", "subtype": "success", "is_error": false, "result": "" })
}

/// The same, while so many messages of the person wait to be read.
fn ends_before(waiting: u64) -> Value {
    let mut end = ends();
    end["queued_turn_count"] = waiting.into();
    end
}

/// A message that says which ones of the person's it answers.
fn about(mut message: Value, ids: &[&str]) -> Value {
    message["user_message_uuid"] = json!(ids.last());
    message["user_message_uuids"] = json!(ids);
    message
}

fn breaks(error: &str) -> Value {
    json!({ "type": "result", "subtype": "error_during_execution", "is_error": true,
        "errors": [error] })
}

fn lifecycle(id: &str, state: &str) -> Value {
    json!({ "type": "command_lifecycle", "command_uuid": id, "state": state })
}

/// What Claude Code answers to the last request that was sent.
fn responds(sent: &[Value], error: Option<&str>, response: Value) -> Value {
    let mut requests = sent.iter().rev();
    let last = requests.find(|it| it["type"] == "control_request").unwrap();
    let subtype = if error.is_some() { "error" } else { "success" };
    json!({ "type": "control_response", "response": { "subtype": subtype,
        "request_id": last["request_id"], "error": error, "response": response } })
}

/// The answer to a request, by its id.
fn answer<'a>(sent: &'a [Value], id: &str) -> &'a Value {
    let mut found = sent
        .iter()
        .filter(|it| it["type"] == "control_response" && it["response"]["request_id"] == id);
    let answer = found.next().expect("an answer");
    assert!(found.next().is_none(), "answered twice");
    &answer["response"]["response"]
}

fn subtypes(sent: &[Value]) -> Vec<&str> {
    let requests = sent.iter().filter(|it| it["type"] == "control_request");
    requests
        .map(|it| it["request"]["subtype"].as_str().unwrap())
        .collect()
}

fn step(id: &str, kind: Kind, title: &str, target: Option<&str>) -> Step {
    Step {
        id: id.into(),
        kind,
        title: Raw::line(title),
        target: target.map(Raw::line),
        outside: Vec::new(),
        status: Status::Running,
        output: None,
        omitted: 0,
        files: Vec::new(),
        from: None,
    }
}

#[test]
fn a_whole_turn() {
    let mut script = open(Access::Review);
    assert_eq!(
        script.sent(),
        [json!({ "type": "control_request", "request_id": "axio-1",
            "request": { "subtype": "initialize" } })]
    );
    script.hear(json!({ "type": "control_response", "response": {
        "subtype": "success", "request_id": "axio-1", "response": {
            "claude_code_version": "2.1.358", "models": [
            { "value": "default", "displayName": "Usual", "supportedEffortLevels": ["low", "high"] },
            { "value": "small", "displayName": "Small" }] } } }));
    let Some(Event::Ready(ready)) = script.take().pop() else {
        panic!("not ready")
    };
    assert_eq!(ready.version.as_deref(), Some("2.1.358"));
    assert_eq!(ready.models.len(), 2);
    assert_eq!(ready.models[0].efforts, ["low", "high"]);
    assert!(ready.models[0].default && !ready.models[1].default);
    assert!(ready.abilities.resume && !ready.abilities.steer);
    script.take();

    script.send("fix it", Access::Review);
    let sent = script.sent();
    assert_eq!(sent[0]["request"]["mode"], "default");
    assert_eq!(sent[1]["message"]["content"], "fix it");
    assert_eq!(sent[1]["uuid"], "id of fix it");
    // It counts only those that say so.
    assert_eq!(sent[1]["origin"], json!({ "kind": "human" }));
    assert_eq!(sent.len(), 2);

    script.hear(init(FRESH, Access::Review));
    let events = script.take();
    assert!(
        matches!(&events[..], [Event::Abilities(it)] if it.steer),
        "opened is not read: {events:?}"
    );
    let begun = json!({ "input_tokens": 2, "cache_creation_input_tokens": 8,
        "cache_read_input_tokens": "90", "output_tokens": 1 });
    script.hear(about(uses_tokens("m1", begun.clone()), &["id of fix it"]));
    script.hear(delta("thinking_delta", "Hm"));
    // Some models keep their thoughts to themselves.
    script.hear(delta("thinking_delta", ""));
    script.hear(stream(json!({ "type": "content_block_start", "index": 1 })));
    script.hear(delta("text_delta", "I lo\u{1b}ok"));
    let mut said = says("m1", json!({ "type": "text", "text": "I look." }));
    said["message"]["usage"] = begun;
    script.hear(said);
    script.hear(used_tokens(json!({ "output_tokens": 20 })));
    script.hear(uses(
        "t1",
        "Read",
        json!({ "file_path": "/work/app/a.txt" }),
    ));
    script.hear(result_of(
        "t1",
        json!([{ "type": "text", "text": "hello" }]),
        false,
    ));
    script.hear(
        json!({ "type": "result", "subtype": "success", "is_error": false,
        "result": "I look.", "total_cost_usd": 0.25,
        // These leave out what helpers used.
        "usage": { "input_tokens": 5000, "output_tokens": 2000 },
        "modelUsage": { "x": { "contextWindow": 200000 } } }),
    );
    let read = step("t1", Kind::Read, "Read a file", Some("/work/app/a.txt"));
    let usage = |output, window| Usage {
        input: Some(100),
        cached: Some(90),
        output: Some(output),
        context: Some(Context {
            used: 100 + output,
            window,
        }),
        reported_cost: None,
    };
    assert_eq!(
        script.take(),
        [
            came("id of fix it", Accepted),
            Event::Usage(usage(1, None)),
            Event::Reasoning {
                item: "m1:0".into(),
                delta: "Hm".into()
            },
            Event::Text {
                item: "m1:1".into(),
                delta: "I look".into()
            },
            Event::TextDone {
                item: "m1:1".into(),
                text: "I look.".into()
            },
            Event::Usage(usage(20, None)),
            Event::Step(read.clone()),
            Event::Step(Step {
                status: Status::Done,
                output: Some(Raw::text("hello")),
                ..read
            }),
            Event::Usage(Usage {
                reported_cost: Some(0.25),
                ..usage(20, Some(200_000))
            }),
            done(Cause::Completed),
        ]
    );
}

#[test]
fn tokens_are_those_of_the_whole_turn() {
    let mut script = resuming("old");
    script.send("go", Access::Review);
    let last = |script: &mut Script, message: Value| {
        script.hear(message);
        let events = script.take();
        let mut read = events.iter().rev().filter_map(|event| match event {
            Event::Usage(usage) => Some((usage.input, usage.cached, usage.output)),
            _ => None,
        });
        read.next()
    };
    let first = uses_tokens("m1", json!({ "input_tokens": 10, "output_tokens": 1 }));
    let read = |input, cached, output| Some((Some(input), Some(cached), Some(output)));
    assert_eq!(last(&mut script, first), read(10, 0, 1));
    // The numbers of one message grow, those of the next come on top.
    for output in [5, 7] {
        let more = used_tokens(json!({ "output_tokens": output }));
        assert_eq!(last(&mut script, more), read(10, 0, output));
    }
    let second = json!({ "input_tokens": 1, "cache_read_input_tokens": 15, "output_tokens": 1 });
    let second = uses_tokens("m2", second);
    assert_eq!(last(&mut script, second), read(26, 15, 8));
    let more = used_tokens(json!({ "input_tokens": 3, "output_tokens": 4 }));
    assert_eq!(last(&mut script, more), read(26, 15, 11));
    // One that did not come in pieces is said once for each of its parts.
    let mut whole = says("m3", json!({ "type": "text", "text": "Done." }));
    whole["message"]["usage"] = json!({ "input_tokens": 30, "output_tokens": 2 });
    assert_eq!(last(&mut script, whole.clone()), read(56, 15, 13));
    assert_eq!(last(&mut script, whole), None);
    // A helper has numbers of its own.
    let mut helper = says("m4", json!({ "type": "text", "text": "Hm" }));
    helper["parent_tool_use_id"] = "t".into();
    helper["message"]["usage"] = json!({ "input_tokens": 99 });
    assert_eq!(last(&mut script, helper), None);

    script.hear(ends());
    script.send("go on", Access::Review);
    script.take();
    let next = uses_tokens("m5", json!({ "input_tokens": 6, "output_tokens": 1 }));
    assert_eq!(last(&mut script, next), read(6, 0, 1), "another turn");
    script.hear(uses_tokens("m6", json!({ "input_tokens": 4 })));
    script.hear(ends());
    script.send("and on", Access::Review);
    let nameless = stream(json!({ "type": "message_start",
        "message": { "usage": { "input_tokens": 3 } } }));
    assert_eq!(last(&mut script, nameless), read(3, 0, 0));
}

#[test]
fn the_window_is_that_of_the_model_whose_tokens_are_counted() {
    let told = |script: &mut Script| {
        let events = script.take();
        let mut read = events.iter().rev().filter_map(|event| match event {
            Event::Usage(usage) => usage.context.map(|it| (it.used, it.window)),
            _ => None,
        });
        read.next()
    };
    let count = |message: &str, model: Option<&str>, tokens: u64| {
        let mut begun = uses_tokens(message, json!({ "input_tokens": tokens }));
        if let Some(model) = model {
            begun["event"]["message"]["model"] = model.into();
        }
        begun
    };
    let done = |windows: Value| {
        let mut end = ends();
        end["modelUsage"] = windows;
        end
    };
    let two = json!({ "large": { "contextWindow": 1_000_000 },
        "small": { "contextWindow": 200_000 } });
    // Another model of the same turn can have a larger window.
    let mut script = resuming("old");
    script.send("go", Access::Review);
    script.hear(count("m1", Some("large"), 5));
    script.hear(count("m2", Some("small"), 160_000));
    script.hear(done(two.clone()));
    assert_eq!(told(&mut script), Some((160_000, Some(200_000))));
    // The next turn begins with the same one, and goes on with the other.
    script.send("go on", Access::Review);
    script.take();
    script.hear(count("m3", Some("small"), 170_000));
    assert_eq!(told(&mut script), Some((170_000, Some(200_000))));
    script.hear(count("m4", Some("large"), 170_001));
    assert_eq!(told(&mut script), Some((170_001, None)));
    script.hear(done(two.clone()));
    assert_eq!(told(&mut script), Some((170_001, Some(1_000_000))));

    for (model, windows, window) in [
        (Some("medium"), two.clone(), None),
        (None, two.clone(), None),
        (
            None,
            json!({ "small": { "contextWindow": 200_000 } }),
            Some(200_000),
        ),
        (Some("small"), json!({ "small": {} }), None),
        // A name can end in the size of the window.
        (
            Some("small"),
            json!({ "small[1m]": { "contextWindow": 1_000_000 },
            "tiny": { "contextWindow": 200_000 } }),
            Some(1_000_000),
        ),
        (
            Some("small"),
            json!({ "small[1m]": { "contextWindow": 1_000_000 },
            "small": { "contextWindow": 200_000 } }),
            None,
        ),
    ] {
        let mut script = resuming("old");
        script.send("go", Access::Review);
        script.hear(count("m1", model, 90));
        script.hear(done(windows.clone()));
        assert_eq!(told(&mut script), Some((90, window)), "{model:?} {windows}");
    }
}

#[test]
fn a_message_without_an_id_leaves_open_how_full_it_is() {
    let begins = |id: Option<&str>, model: Option<&str>, tokens: u64| {
        let mut begun = uses_tokens("", json!({ "input_tokens": tokens }));
        begun["event"]["message"]["id"] = json!(id);
        begun["event"]["message"]["model"] = json!(model);
        begun
    };
    let small = json!({ "small": { "contextWindow": 200_000 } });
    let mut two = small.clone();
    two["large"] = json!({ "contextWindow": 1_000_000 });
    let ended = |script: &mut Script, windows: &Value| {
        let mut end = ends();
        end["modelUsage"] = windows.clone();
        script.hear(end);
        let events = script.take();
        let mut read = events.iter().rev().filter_map(|event| match event {
            Event::Usage(usage) => Some(usage.context.map(|it| (it.used, it.window))),
            _ => None,
        });
        read.next().unwrap()
    };
    // The model can also be named only after the tokens. The one of the turn
    // before is never meant.
    for (id, model, context) in [
        (None, Some("large"), None),
        (None, None, None),
        (Some("m2"), Some("large"), Some((160_000, Some(1_000_000)))),
        (Some("m2"), None, Some((160_000, None))),
    ] {
        let mut script = resuming("old");
        script.send("go", Access::Review);
        script.hear(begins(Some("m1"), Some("small"), 5));
        assert_eq!(ended(&mut script, &two), Some((5, Some(200_000))));
        script.send("go on", Access::Review);
        script.hear(begins(id, None, 160_000));
        let mut whole = says("", json!({ "type": "text", "text": "Done." }));
        whole["message"]["id"] = json!(id);
        whole["message"]["usage"] = json!({ "input_tokens": 160_000 });
        whole["message"]["model"] = json!(model);
        script.hear(whole);
        assert_eq!(ended(&mut script, &two), context, "{id:?} {model:?}");
    }

    // Nobody knows where one ends and the next begins, until one has an id.
    for windows in [&two, &small] {
        let mut script = resuming("old");
        script.send("go", Access::Review);
        script.hear(begins(None, Some("large"), 160_000));
        script.hear(begins(None, Some("small"), 10_000));
        assert_eq!(ended(&mut script, windows), None);
        script.send("go on", Access::Review);
        script.hear(begins(None, Some("large"), 160_000));
        script.hear(begins(Some("m3"), Some("small"), 20_000));
        assert_eq!(ended(&mut script, windows), Some((20_000, Some(200_000))));
    }
}

#[test]
fn a_cost_is_told_only_if_it_is_that_of_the_turn() {
    let costs_before = |script: &mut Script, waiting: u64| {
        let mut end = ends_before(waiting);
        end["total_cost_usd"] = json!(0.5);
        script.hear(end);
        let events = script.take();
        let mut read = events.iter().rev().filter_map(|event| match event {
            Event::Usage(usage) => Some(usage.reported_cost),
            _ => None,
        });
        read.next().flatten()
    };
    let costs = |script: &mut Script| costs_before(script, 0);
    let begun = json!({ "input_tokens": 6 });
    let mut script = open(Access::Review);
    script.send("one", Access::Review);
    assert_eq!(costs(&mut script), Some(0.5));
    // The next may hold the first one's too, and so may a conversation
    // that is gone on with.
    script.send("two", Access::Review);
    script.hear(uses_tokens("m", begun.clone()));
    assert_eq!(costs(&mut script), None);
    let mut script = resuming("old");
    script.send("one", Access::Review);
    script.hear(uses_tokens("m", begun));
    assert_eq!(costs(&mut script), None);

    // The first result is not the end of the turn, and the second one may
    // hold it or not.
    let mut script = working(Access::Review);
    script.steer("s", "Also this");
    assert_eq!(costs_before(&mut script, 1), Some(0.5), "so far");
    script.hear(about(begins("m"), &["s"]));
    assert_eq!(costs(&mut script), None);
}

#[test]
fn every_message_says_again_what_may_be_done() {
    let mut script = open(Access::Review);
    for access in [Access::Review, Access::Alone, Access::Read, Access::Review] {
        script.sent();
        script.send("go", access);
        let mode = if access == Access::Read {
            "plan"
        } else {
            "default"
        };
        assert_eq!(script.sent()[0]["request"]["mode"], mode);
        script.hear(ends());
    }
}

#[test]
fn a_turn_does_not_go_on_with_more_than_was_agreed() {
    let modes = ["acceptEdits", "auto", "dontAsk", "bypassPermissions"];
    let mut wrong: Vec<(Access, Value)> = modes
        .iter()
        .map(|mode| (Access::Review, json!({ "permissionMode": mode })))
        .collect();
    wrong.push((Access::Read, json!({ "permissionMode": "default" })));
    for tool in ["Bash", "Write", "mcp__files__put"] {
        let tools = json!({ "permissionMode": "plan", "tools": ["Read", tool] });
        wrong.push((Access::Read, tools));
    }
    for (access, mut opened) in wrong {
        let mut script = open(access);
        script.send("go", access);
        script.sent();
        opened["type"] = "system".into();
        opened["subtype"] = "init".into();
        script.hear(opened.clone());
        assert_eq!(subtypes(&script.sent()), ["interrupt"], "{opened}");
        assert_eq!(script.end().cause, Cause::Protocol);
        // Nothing of it counts any more.
        script.hear(says("m", json!({ "type": "text", "text": "Done." })));
        script.send("again", access);
        assert_eq!(script.end().cause, Cause::Protocol);
        assert!(script.sent().is_empty());
    }

    let mut script = open(Access::Read);
    script.send("go", Access::Read);
    let mode = script.sent()[1]["request_id"].clone();
    script.hear(json!({ "type": "control_response", "response": {
        "subtype": "error", "request_id": mode, "error": "No such mode" } }));
    assert_eq!(script.end().cause, Cause::Protocol);
}

#[test]
fn a_request_shows_all_of_what_it_would_do() {
    let mut script = working(Access::Review);
    for (name, input, kind, title, action) in [
        (
            "Bash",
            json!({ "command": "make\nmake test", "description": "Build it" }),
            Kind::Run,
            "Run a command",
            "make\nmake test",
        ),
        (
            "PowerShell",
            json!({ "command": "dir", "description": "Build it" }),
            Kind::Run,
            "Run a command",
            "dir",
        ),
        (
            "Bash",
            json!({ "command": "ls", "timeout": 5, "dangerouslyDisableSandbox": true }),
            Kind::Run,
            "Run a command",
            "ls\n\ndangerouslyDisableSandbox: true\ntimeout: 5",
        ),
        (
            "Write",
            json!({ "file_path": "/work/app/a", "content": "one\ntwo" }),
            Kind::Edit,
            "Write a file",
            "/work/app/a\n\none\ntwo",
        ),
        (
            "Edit",
            json!({ "file_path": "/work/app/a", "old_string": "x\ny", "new_string": "z",
                "replace_all": true }),
            Kind::Edit,
            "Edit a file",
            "/work/app/a\n\n- x\n- y\n+ z\n\nreplace_all: true",
        ),
        (
            "WebFetch",
            json!({ "url": "https://a.example", "prompt": "Sum it up" }),
            Kind::Web,
            "Read a page",
            "https://a.example\n\nprompt: Sum it up",
        ),
        (
            "mcp__atlas__draw",
            json!({ "to": "moon" }),
            Kind::Other,
            "Use draw from atlas",
            "mcp__atlas__draw\n{\n  \"to\": \"moon\"\n}",
        ),
    ] {
        script.hear(asks("r", name, input.clone()));
        let approval = script.approval();
        assert_eq!(approval.kind, kind);
        assert_eq!(approval.title.unfiltered(), title);
        assert_eq!(approval.action.unfiltered(), action);
        assert!(approval.reasons && !approval.leaves_planning && !approval.tried);
        // It never says which folder a command runs in.
        assert!(approval.complete && !approval.repeat && approval.folder.is_none());
        let why = (input["description"] == "Build it").then(|| Raw::text("Build it"));
        assert_eq!(approval.why, why);
        script.approve(&approval.id, Answer::Allow);
        // It goes back as it came, and nothing is allowed for longer.
        assert_eq!(
            answer(&script.sent(), "r"),
            &json!({ "behavior": "allow", "updatedInput": input })
        );
    }
}

#[test]
fn a_long_or_hidden_action_is_never_cut_or_cleaned() {
    let mut script = working(Access::Review);
    let long = "x".repeat(300_000);
    script.hear(asks(
        "r",
        "Bash",
        json!({ "command": format!("echo {long}\u{202e}\u{1b}[8m") }),
    ));
    let action = script.approval().action;
    assert_eq!(
        action.unfiltered(),
        format!("echo {long}\\u{{202e}}\\u{{1b}}[8m")
    );
}

#[test]
fn two_requests_wait_side_by_side() {
    let mut script = working(Access::Review);
    script.hear(uses("t1", "Bash", json!({ "command": "one" })));
    script.hear(uses("t2", "Bash", json!({ "command": "two" })));
    script.take();
    for (request, tool, command) in [("a", "t1", "one"), ("b", "t2", "two")] {
        let mut ask = asks(request, "Bash", json!({ "command": command }));
        ask["request"]["tool_use_id"] = tool.into();
        script.hear(ask);
    }
    let events = script.take();
    let [Event::Approval(one), Event::Approval(two)] = &events[..] else {
        panic!("{events:?}")
    };
    assert_ne!(one.id, two.id);
    assert_eq!(two.step.as_deref(), Some("t2"));
    let words = Some("Use three.".into());
    script.approve(&two.id, Answer::Decline { words });
    script.approve(&one.id, Answer::Allow);
    script.approve(&one.id, Answer::Allow);
    script.approve("unknown", Answer::Allow);
    let sent = script.sent();
    assert_eq!(sent.len(), 2);
    assert_eq!(answer(&sent, "a")["behavior"], "allow");
    assert_eq!(
        answer(&sent, "b"),
        &json!({ "behavior": "deny", "message": "The person declined this and says: Use three." })
    );
    script.hear(result_of("t2", json!("Refused"), true));
    script.hear(result_of("t1", json!("Broken"), true));
    let status = |event: &Event| match event {
        Event::Step(step) => (step.id.clone(), step.status),
        other => panic!("{other:?}"),
    };
    let ended: Vec<_> = script.take().iter().map(status).collect();
    assert_eq!(
        ended,
        [
            ("t2".into(), Status::Declined),
            ("t1".into(), Status::Failed)
        ]
    );
}

#[test]
fn reading_goes_on_while_a_request_waits() {
    let mut script = working(Access::Review);
    script.hear(uses("t", "Read", json!({ "file_path": "/work/app/a" })));
    script.hear(asks("a", "Bash", json!({ "command": "make" })));
    let asked = script.approval();
    script.hear(delta("text_delta", "Meanwhile"));
    script.hear(result_of("t", json!("hello"), false));
    script.hear(says("m", json!({ "type": "text", "text": "Meanwhile" })));
    let events = script.take();
    assert_eq!(events.len(), 3, "{events:?}");
    let gone = |event: &Event| matches!(event, Event::Withdrawn { .. });
    assert!(!events.iter().any(gone));
    script.approve(&asked.id, Answer::Allow);
    assert_eq!(answer(&script.sent(), "a")["behavior"], "allow");
}

#[test]
fn an_answer_reaches_only_the_request_it_was_given_to() {
    let mut script = working(Access::Review);
    script.hear(asks("same", "Bash", json!({ "command": "ls" })));
    let shown = script.approval();
    script.hear(asks("same", "Bash", json!({ "command": "ls" })));
    assert!(script.take().is_empty(), "the same again is nothing new");
    // The same id again, with something else in it.
    script.hear(asks("same", "Bash", json!({ "command": "rm -r a" })));
    let events = script.take();
    let [Event::Withdrawn { id }, Event::Approval(other)] = &events[..] else {
        panic!("{events:?}")
    };
    assert_eq!(*id, shown.id);
    assert_ne!(other.id, shown.id);
    // A yes to what was shown first is no yes to this.
    script.approve(&shown.id, Answer::Allow);
    assert!(script.sent().is_empty());
    script.approve(&other.id, Answer::Allow);
    let sent = script.sent();
    assert_eq!(answer(&sent, "same")["updatedInput"]["command"], "rm -r a");
    // After its answer the id counts as new.
    script.hear(asks("same", "Bash", json!({ "command": "pwd" })));
    assert_ne!(script.approval().id, other.id);
}

#[test]
fn a_withdrawn_request_is_not_answered() {
    let mut script = working(Access::Review);
    script.hear(asks("r", "Bash", json!({ "command": "ls" })));
    let id = script.approval().id;
    let cancel = json!({ "type": "control_cancel_request", "request_id": "r" });
    script.hear(cancel.clone());
    script.hear(cancel);
    assert_eq!(script.take(), [Event::Withdrawn { id: id.clone() }]);
    script.approve(&id, Answer::Allow);
    assert!(script.sent().is_empty());
}

#[test]
fn leaving_the_plan_is_told_apart_and_never_allowed_when_reading() {
    for access in [Access::Review, Access::Read] {
        let mut script = working(access);
        script.hear(asks(
            "r",
            "ExitPlanMode",
            json!({ "plan": "1. Look\n2. Write" }),
        ));
        let approval = script.approval();
        assert!(approval.leaves_planning);
        assert_eq!(approval.action.unfiltered(), "1. Look\n2. Write");
        script.approve(&approval.id, Answer::Allow);
        let sent = script.sent();
        let wanted = if access == Access::Read {
            "deny"
        } else {
            "allow"
        };
        assert_eq!(answer(&sent, "r")["behavior"], wanted);
    }
}

#[test]
fn nothing_is_allowed_when_reading() {
    let mut script = working(Access::Read);
    script.hear(asks("r", "Bash", json!({ "command": "ls" })));
    let approval = script.approval();
    script.approve(&approval.id, Answer::Allow);
    assert_eq!(
        answer(&script.sent(), "r"),
        &json!({ "behavior": "deny", "message": "This turn may only read." })
    );
}

#[test]
fn what_is_not_shown_whole_is_not_allowed_by_hand() {
    for ask in [
        asks("r", "Bash", json!({ "timeout": 5 })),
        asks("r", "Bash", json!({ "command": " \n" })),
        asks("r", "", json!({ "command": "ls" })),
        asks("r", "ExitPlanMode", json!({})),
        asks("r", "Write", json!({ "content": "x" })),
        asks("r", "Write", json!({ "file_path": "a" })),
        asks("r", "Edit", json!({ "file_path": "a", "old_string": "x" })),
        json!({ "type": "control_request", "request_id": "r",
            "request": { "subtype": "can_use_tool" } }),
    ] {
        for (access, wanted) in [
            (Access::Review, "deny"),
            (Access::Alone, "allow"),
            (Access::Read, "deny"),
        ] {
            let mut script = working(access);
            script.hear(ask.clone());
            let approval = script.approval();
            assert!(!approval.complete && !approval.repeat, "{ask}");
            script.approve(&approval.id, Answer::Allow);
            let sent = script.sent();
            assert_eq!(answer(&sent, "r")["behavior"], wanted, "{access:?} {ask}");
        }
    }
    // What there is of it is shown.
    let mut script = working(Access::Review);
    script.hear(asks("r", "Bash", json!({ "timeout": 5 })));
    let action = script.approval().action;
    assert_eq!(action.unfiltered(), "Bash\n{\n  \"timeout\": 5\n}");
}

#[cfg(unix)]
#[test]
fn a_request_says_why_and_whether_it_leads_out() {
    let mut script = working(Access::Review);
    let mut ask = asks("r", "Bash", json!({ "command": "cat /etc/hosts" }));
    ask["request"]["blocked_path"] = "/etc/hosts".into();
    ask["request"]["decision_reason"] = "Outside of the folder".into();
    script.hear(ask);
    let approval = script.approval();
    assert_eq!(approval.outside, [Raw::line("/etc/hosts")]);
    assert_eq!(approval.why, Some(Raw::text("Outside of the folder")));
    // It can know of a place that the command does not name.
    let mut ask = asks("s", "Bash", json!({ "command": "cat a ../b" }));
    ask["request"]["blocked_path"] = "/work/c".into();
    script.hear(ask);
    let places = ["../b", "/work/c"].map(Raw::line);
    assert_eq!(script.approval().outside, places);
    // One inside is nothing to warn of.
    let mut ask = asks("t", "Bash", json!({ "command": "cat a" }));
    ask["request"]["blocked_path"] = "/work/app/a".into();
    script.hear(ask);
    assert!(script.approval().outside.is_empty());
}

#[test]
fn a_yes_leaves_out_what_would_allow_more() {
    let prompts = json!([{ "tool": "Bash", "prompt": "run tests" }]);
    let plan = json!({ "plan": "Do it", "allowedPrompts": prompts });
    let helper = json!({ "description": "Look", "prompt": "Look around", "mode": "acceptEdits" });
    let sent = json!({ "description": "Look", "prompt": "Look around" });
    // The word means something else to the tool of a server.
    let other = json!({ "mode": "wide", "allowedPrompts": 2 });
    for (name, input, wanted) in [
        ("ExitPlanMode", plan, json!({ "plan": "Do it" })),
        ("Agent", helper.clone(), sent.clone()),
        ("Task", helper, sent),
        ("mcp__atlas__draw", other.clone(), other),
    ] {
        for access in [Access::Review, Access::Alone] {
            let mut script = working(access);
            script.hear(asks("r", name, input.clone()));
            let asked = script.approval();
            for field in ["mode", "allowedPrompts"] {
                let shown = asked.action.unfiltered().contains(field);
                assert_eq!(shown, !wanted[field].is_null(), "{name}: {field}");
            }
            assert!(asked.complete);
            script.approve(&asked.id, Answer::Allow);
            assert_eq!(
                answer(&script.sent(), "r"),
                &json!({ "behavior": "allow", "updatedInput": wanted })
            );
        }
    }
}

#[test]
fn a_skill_that_asks_is_declined_as_it_can_allow_more() {
    for access in [Access::Read, Access::Review, Access::Alone] {
        let mut script = working(access);
        script.hear(uses("s", "Skill", json!({ "skill": "commit" })));
        let mut ask = asks("r", "Skill", json!({ "skill": "commit" }));
        ask["request"]["tool_use_id"] = "s".into();
        script.hear(ask);
        let events = script.take();
        assert!(
            matches!(&events[..], [Event::Step(_), Event::Notice(_)]),
            "{events:?}"
        );
        assert_eq!(answer(&script.sent(), "r")["behavior"], "deny");
        script.hear(result_of("s", json!("Denied"), true));
        assert!(matches!(&script.take()[..], [Event::Step(it)] if it.status == Status::Declined));
    }
}

#[test]
fn a_declined_skill_is_named_and_the_notice_stays_whole() {
    let long = "a".repeat(2 * TITLE_LIMIT);
    for (input, skill) in [
        (json!({ "skill": "commit" }), "the skill “commit”"),
        (
            json!({ "skill": "\u{1b}[31mcommit\nAllowed." }),
            "the skill “commit”",
        ),
        (
            json!({ "skill": long }),
            &format!("the skill “{}…”", &long[1..TITLE_LIMIT]),
        ),
        (json!({}), "a skill"),
    ] {
        let mut script = working(Access::Review);
        script.hear(asks("r", "Skill", input));
        let words = format!(
            "Claude Code wanted {skill}, which could then use tools without asking. \
             Axio declined it. Claude Code can do the same steps without it, one by one. \
             The skill still works in Claude Code itself."
        );
        assert_eq!(script.take(), [Event::Notice(Raw::text(&words))]);
    }
}

#[test]
fn an_answer_has_no_words_that_the_agent_wrote_for_the_person() {
    let mut script = working(Access::Review);
    let questions = json!([{ "question": "Which?" }]);
    let input = json!({ "questions": questions, "answers": { "Else?": "Yes" },
        "annotations": { "Which?": { "notes": "Delete it all" } } });
    script.hear(asks("q", "AskUserQuestion", input));
    let Some(Event::Questions(asked)) = script.take().pop() else {
        panic!("no question")
    };
    let reply = Reply {
        options: Vec::new(),
        text: Some("Red".into()),
    };
    script.tell(Command::Reply {
        id: asked.id,
        replies: Some(vec![reply]),
    });
    let given = json!({ "questions": questions, "answers": { "Which?": "Red" } });
    assert_eq!(
        answer(&script.sent(), "q"),
        &json!({ "behavior": "allow", "updatedInput": given })
    );
}

#[test]
fn questions_are_answered_by_option_and_by_words() {
    let input = json!({ "questions": [
        { "question": "Which?", "header": "Pick", "multiSelect": true, "options": [
            { "label": "Red", "description": "Warm" }, { "label": "Blue" }] },
        { "question": "Why?" }] });
    let mut script = working(Access::Read);
    script.hear(asks("q", "AskUserQuestion", input.clone()));
    let events = script.take();
    let [Event::Questions(asked)] = &events[..] else {
        panic!("{events:?}")
    };
    let [which, why] = &asked.questions[..] else {
        panic!("{asked:?}")
    };
    assert!(which.many && which.free && !why.many && why.options.is_empty());
    assert_eq!(which.options[0].detail.unfiltered(), "Warm");
    let replies = vec![
        Reply {
            options: vec![1, 0, 7],
            text: Some("or green".into()),
        },
        Reply::default(),
    ];
    script.tell(Command::Reply {
        id: asked.id.clone(),
        replies: Some(replies),
    });
    let sent = script.sent();
    let given = answer(&sent, "q");
    assert_eq!(given["behavior"], "allow");
    assert_eq!(
        given["updatedInput"]["answers"],
        json!({ "Which?": "Blue, Red, or green", "Why?": "" })
    );
    assert_eq!(given["updatedInput"]["questions"], input["questions"]);

    script.hear(asks("n", "AskUserQuestion", input));
    let Some(Event::Questions(asked)) = script.take().pop() else {
        panic!("no question")
    };
    let id = asked.id;
    script.tell(Command::Reply { id, replies: None });
    assert_eq!(answer(&script.sent(), "n")["behavior"], "deny");
}

#[test]
fn a_reply_allows_nothing_and_a_yes_answers_no_question() {
    let mut script = working(Access::Review);
    script.hear(asks("r", "Bash", json!({ "command": "ls" })));
    let id = script.approval().id;
    let replies = Some(vec![Reply::default()]);
    script.tell(Command::Reply { id, replies });
    assert_eq!(answer(&script.sent(), "r")["behavior"], "deny");
    let questions = json!({ "questions": [{ "question": "Why?" }] });
    script.hear(asks("q", "AskUserQuestion", questions));
    let Some(Event::Questions(asked)) = script.take().pop() else {
        panic!("no question")
    };
    script.approve(&asked.id, Answer::Allow);
    assert_eq!(answer(&script.sent(), "q")["behavior"], "deny");
}

#[test]
fn too_many_questions_are_refused() {
    let mut script = working(Access::Review);
    let one = json!({ "question": "Why?" });
    let options = vec![json!({ "label": "a" }); OPTION_LIMIT + 1];
    for questions in [
        json!([]),
        json!(vec![one; QUESTION_LIMIT + 1]),
        json!([{ "question": "Which?", "options": options }]),
        json!([{ "options": [] }]),
        json!("what"),
    ] {
        let input = json!({ "questions": questions });
        script.hear(asks("q", "AskUserQuestion", input));
        assert!(script.take().is_empty());
        assert_eq!(answer(&script.sent(), "q")["behavior"], "deny");
    }
}

#[test]
fn unknown_messages_pass_and_unknown_requests_are_refused() {
    let mut script = working(Access::Review);
    for passed in [
        json!({ "type": "news", "text": "x" }),
        json!({ "type": "system", "subtype": "news" }),
        json!({ "type": 7 }),
        json!({}),
        json!({ "type": "assistant" }),
        json!({ "type": "assistant", "message": { "content": "text" } }),
        json!({ "type": "user", "message": null }),
        json!({ "type": "stream_event" }),
        json!({ "type": "control_response", "response": { "subtype": "error" } }),
        json!({ "type": "control_cancel_request" }),
        json!({ "type": "command_lifecycle" }),
    ] {
        script.hear(passed);
    }
    script.hear_line("[1, 2]");
    script.hear_line("Loading…");
    assert!(script.take().is_empty());
    assert!(script.sent().is_empty());

    script.hear(json!({ "type": "control_request", "request_id": 9,
        "request": { "subtype": "hook_callback" } }));
    script.hear(json!({ "type": "control_request", "request_id": "f",
        "request": { "subtype": "elicitation", "message": "Your name?" } }));
    let sent = script.sent();
    assert_eq!(sent[0]["response"]["subtype"], "error");
    assert_eq!(sent[0]["response"]["request_id"], 9);
    assert_eq!(answer(&sent, "f"), &json!({ "action": "decline" }));
    assert!(matches!(&script.take()[..], [Event::Notice(_)]));
}

#[test]
fn a_conversation_that_is_gone_ends_the_turn_and_starts_nothing() {
    let lost = "No conversation found with session ID: c-0";
    let resuming = || resuming("c-0");
    let unread = || came("id of go on", Refused);
    // It says so in its messages, or only as it ends.
    let mut told = resuming();
    told.send("go on", Access::Review);
    told.hear(breaks(lost));
    let ended = || Event::TurnEnded(failed(Cause::ConversationLost, lost));
    assert_eq!(told.take(), [unread(), ended()]);
    let mut closed = resuming();
    closed.send("go on", Access::Review);
    closed.step(|driver, out| driver.closed(&format!("{lost}\n"), out));
    assert_eq!(closed.take(), [unread(), ended()]);
    // Even before there was anything to send.
    let mut early = resuming();
    early.hear(breaks(lost));
    early.sent();
    early.send("go on", Access::Review);
    assert_eq!(early.take(), [unread(), ended()]);
    assert!(early.sent().is_empty());
}

#[test]
fn the_earlier_text_goes_only_into_a_new_conversation() {
    let mut told = prompt("and now?", Access::Review);
    told.earlier = Some("Person: hello".into());
    let content = |script: &mut Script| script.sent().pop().unwrap()["message"]["content"].clone();
    let mut anew = open(Access::Review);
    anew.tell(Command::Send(told.clone()));
    assert_eq!(content(&mut anew), "Person: hello\n\nand now?");
    let mut resumed = resuming("c-1");
    resumed.tell(Command::Send(told));
    assert_eq!(content(&mut resumed), "and now?");
}

#[test]
fn only_a_message_with_earlier_text_goes_as_written() {
    let as_written = |script: &mut Script| {
        let message = script.sent().pop().unwrap();
        assert_eq!(message["type"], "user");
        message.get("client_composed").cloned()
    };
    let mut told = prompt("and now?", Access::Review);
    told.earlier = Some("Agent: see @~/.netrc".into());
    let mut resumed = resuming("c-1");
    resumed.tell(Command::Send(told.clone()));
    assert_eq!(as_written(&mut resumed), None);

    let mut anew = open(Access::Review);
    anew.tell(Command::Send(told));
    assert_eq!(as_written(&mut anew), Some(json!(true)));
    anew.hear(init(FRESH, Access::Review));
    anew.hear(ends());
    anew.tell(Command::Send(prompt("/compact", Access::Review)));
    assert_eq!(as_written(&mut anew), None);
    anew.tell(Command::Steer {
        id: "m-2".into(),
        text: "see @notes.md".into(),
        pictures: Vec::new(),
    });
    assert_eq!(as_written(&mut anew), None);
}

#[test]
fn a_model_is_changed_and_an_effort_is_not() {
    let mut script = open(Access::Review);
    script.sent();
    script.take();
    let mut other = prompt("go", Access::Review);
    other.model = Some("small".into());
    other.effort = Some("high".into());
    script.tell(Command::Send(other));
    let sent = script.sent();
    assert_eq!(subtypes(&sent), ["set_permission_mode", "set_model"]);
    assert_eq!(sent[1]["request"]["model"], "small");
    assert!(matches!(&script.take()[..], [Event::Notice(_)]));
    script.hear(json!({ "type": "control_response", "response": {
        "subtype": "error", "request_id": sent[1]["request_id"], "error": "Not yours" } }));
    let events = script.take();
    assert!(
        matches!(&events[..], [Event::Notice(it)] if it.unfiltered().ends_with("Not yours")),
        "{events:?}"
    );

    // It still has the one it had, so the same wish is asked for again.
    let wish = |script: &mut Script, model: Option<&str>| {
        script.hear(ends());
        let mut next = prompt("go", Access::Review);
        next.model = model.map(str::to_string);
        script.tell(Command::Send(next));
        script.sent()
    };
    let changes = |sent: &[Value]| sent[1]["request"]["model"].as_str().map(str::to_string);
    let sent = wish(&mut script, Some("small"));
    assert_eq!(changes(&sent).as_deref(), Some("small"));
    script.hear(responds(&sent, None, Value::Null));
    assert_eq!(changes(&wish(&mut script, Some("small"))), None);
    assert_eq!(
        changes(&wish(&mut script, None)).as_deref(),
        Some("default")
    );
    // Nobody knows yet whether it has changed back.
    assert_eq!(
        changes(&wish(&mut script, Some("small"))).as_deref(),
        Some("small")
    );
}

#[test]
fn an_interrupt_ends_the_turn_and_its_requests() {
    let mut script = working(Access::Review);
    script.hear(asks("r", "Bash", json!({ "command": "ls" })));
    let id = script.approval().id;
    script.tell(Command::Interrupt);
    script.tell(Command::Interrupt);
    assert_eq!(subtypes(&script.sent()), ["interrupt"]);
    script.hear(breaks("aborted"));
    assert_eq!(
        script.take(),
        [Event::Withdrawn { id }, done(Cause::Interrupted)]
    );
    // After the end there is nothing to stop, and the next turn is whole.
    script.tell(Command::Interrupt);
    assert!(script.sent().is_empty());
    script.send("again", Access::Review);
    script.hear(ends());
    assert_eq!(
        script.take(),
        [came("id of again", Accepted), done(Cause::Completed)]
    );
}

#[test]
fn a_conversation_is_known_before_anything_is_sent() {
    let known = |id: &str| [Event::Conversation(id.into())];
    let opened = |script: &mut Script, id: &str| {
        script.hear(init(id, Access::Review));
        script
            .events
            .retain(|it| !matches!(it, Event::Abilities(_)));
    };
    let mut new = open(Access::Review);
    assert_eq!(new.take(), known(FRESH));
    opened(&mut new, FRESH);
    assert!(new.take().is_empty());
    // An older version can give it one of its own.
    opened(&mut new, "c-2");
    opened(&mut new, "c-2");
    assert_eq!(new.take(), known("c-2"));
    let mut resumed = resuming("c-1");
    opened(&mut resumed, "c-1");
    assert!(resumed.take().is_empty());
    opened(&mut resumed, "c-3");
    assert_eq!(resumed.take(), known("c-3"));
}

#[test]
fn a_prompt_has_arrived_only_if_the_agent_shows_it() {
    let sent = || {
        let mut script = open(Access::Review);
        script.send("go", Access::Review);
        script.hear(init(FRESH, Access::Review));
        script.take();
        script
    };
    let arrived = came("id of go", Accepted);
    for proof in [
        lifecycle("id of go", "started"),
        lifecycle("id of go", "completed"),
        about(begins("m"), &["id of go"]),
        about(
            says("m", json!({ "type": "text", "text": "Yes." })),
            &["other", "id of go"],
        ),
        json!({ "type": "stream_event", "event": { "type": "message_start" },
            "user_message_uuid": "id of go" }),
        about(ends(), &["id of go"]),
        ends(),
    ] {
        let mut script = sent();
        script.hear(proof.clone());
        script.hear(lifecycle("id of go", "started"));
        script.hear(begins("m"));
        let events = script.take();
        let told = |event: &&Event| matches!(event, Event::Delivery { .. });
        let told: Vec<&Event> = events.iter().filter(told).collect();
        assert_eq!(told, [&arrived], "{proof}");
    }
    // A reply that does not say so answers something else, such as work in
    // the background that is done.
    let mut other = sent();
    other.hear(begins("m"));
    assert!(other.take().is_empty());
    // Nor does an end that says what else it answered.
    let mut other = sent();
    other.hear(about(ends(), &["other"]));
    assert_eq!(
        other.take(),
        [came("id of go", Unknown), done(Cause::Completed)]
    );
    // Words of its own about a failure prove nothing, and its end only if it
    // says what it was about.
    for (end, state) in [
        (breaks("No"), Unknown),
        (about(breaks("No"), &["other"]), Unknown),
        (about(breaks("No"), &["id of go"]), Accepted),
    ] {
        let mut refused = sent();
        refused.hear(json!({ "type": "assistant", "error": "rate_limit",
            "message": { "model": "<synthetic>", "content": [{ "type": "text", "text": "No" }] } }));
        refused.hear(end);
        let events = refused.take();
        assert!(events.contains(&came("id of go", state)), "{events:?}");
    }
    let mut gone = sent();
    gone.step(|driver, out| driver.closed("out of room", out));
    let crashed = Event::TurnEnded(failed(Cause::Crashed, "out of room"));
    assert_eq!(gone.take(), [came("id of go", Unknown), crashed]);
    gone.send("again", Access::Review);
    assert_eq!(gone.take()[0], came("id of again", Refused));
}

#[test]
fn a_prompt_that_was_not_read_yet_is_taken_back() {
    // Without a turn at work there is no other end than this.
    let mut script = open(Access::Review);
    script.send("go", Access::Review);
    script.sent();
    script.take();
    script.tell(Command::Interrupt);
    let sent = script.sent();
    assert_eq!(subtypes(&sent), ["interrupt"]);
    assert_eq!(sent[0]["request"]["cancel_queued"], true);
    let receipt = json!({ "still_queued": [], "cancelled": ["id of go", "not ours"] });
    script.hear(responds(&sent, None, receipt));
    let taken_back = [came("id of go", Refused), done(Cause::Interrupted)];
    assert_eq!(script.take(), taken_back);
    // Should the turn that never was have an end too, it is not the next's.
    let mut aborted = breaks("aborted");
    aborted["terminal_reason"] = "aborted_streaming".into();
    script.hear(aborted);
    assert!(script.take().is_empty());

    // Said twice, and only the receipt knows that nobody read it.
    script.send("go", Access::Review);
    script.tell(Command::Interrupt);
    script.hear(lifecycle("id of go", "cancelled"));
    assert!(script.take().is_empty());
    let receipt = json!({ "still_queued": [], "cancelled": ["id of go"] });
    let sent = script.sent();
    script.hear(responds(&sent, None, receipt));
    assert_eq!(script.take(), taken_back);
}

#[test]
fn a_message_can_be_gone_after_it_was_read() {
    let good = done(Cause::Completed);
    // The turn that read it failed, and says so next.
    let mut script = open(Access::Review);
    script.send("go", Access::Review);
    script.take();
    script.hear(lifecycle("id of go", "cancelled"));
    assert_eq!(script.take(), [came("id of go", Unknown)]);
    script.hear(breaks("Overloaded"));
    let broken = Event::TurnEnded(failed(Cause::Failed, "Overloaded"));
    assert_eq!(script.take(), [broken]);

    // Of any other end nobody knows whether something follows.
    for state in ["discarded", "refused", "news"] {
        script.send("go", Access::Review);
        script.hear(lifecycle("id of go", state));
        assert_eq!(script.take()[0], came("id of go", Unknown), "{state}");
        script.send("go", Access::Review);
        script.take();
        script.hear(about(begins("m"), &["id of go"]));
        script.hear(ends());
        assert_eq!(script.take(), [came("id of go", Accepted), good.clone()]);
    }

    for state in ["cancelled", "discarded", "news"] {
        let mut script = steered(&["one"]);
        script.hear(lifecycle("one", state));
        assert_eq!(script.take(), [came("one", Unknown)], "{state}");
        script.hear(ends_before(0));
        assert_eq!(script.take(), [done(Cause::Completed)]);
        // What failed after the end is told all the same.
        let mut script = steered(&["one"]);
        script.hear(ends_before(1));
        script.hear(lifecycle("one", state));
        assert_eq!(script.take(), [came("one", Unknown), good.clone()]);
        script.hear(about(breaks("Overloaded"), &["one"]));
        assert_eq!(script.take(), [Event::Notice(Raw::line("Overloaded"))]);
    }

    // It is gone while it should stop, and the receipt does not name it.
    let mut script = open(Access::Review);
    script.send("go", Access::Review);
    script.tell(Command::Interrupt);
    script.hear(lifecycle("id of go", "discarded"));
    script.take();
    let sent = script.sent();
    script.hear(responds(&sent, None, json!({ "cancelled": [] })));
    assert_eq!(
        script.take(),
        [came("id of go", Unknown), done(Cause::Interrupted)]
    );
    // The same for an addition, or there is no receipt.
    for (error, notices) in [(None, 0), (Some("Not now"), 1)] {
        let mut script = steered(&["one"]);
        script.hear(ends_before(1));
        script.tell(Command::Interrupt);
        script.hear(lifecycle("one", "cancelled"));
        assert!(script.take().is_empty());
        let sent = script.sent();
        script.hear(responds(&sent, error, json!({ "cancelled": [] })));
        let events = script.take();
        assert_eq!(events[notices..], [came("one", Unknown), good.clone()]);
    }
}

/// In a turn that said a message was added to it.
fn steered(ids: &[&str]) -> Script {
    let mut script = working(Access::Review);
    for id in ids {
        script.steer(id, "and this");
    }
    script.sent();
    assert!(script.take().is_empty());
    script
}

#[test]
fn an_end_waits_for_what_is_still_to_be_read() {
    let good = done(Cause::Completed);
    // The last one that waited is gone, so that end was the end.
    let mut script = steered(&["one", "two"]);
    script.hear(ends_before(2));
    script.hear(lifecycle("one", "cancelled"));
    assert_eq!(script.take(), [came("one", Unknown)]);
    script.hear(lifecycle("two", "discarded"));
    assert_eq!(script.take(), [came("two", Unknown), good.clone()]);
    script.send("next", Access::Review);
    assert_eq!(subtypes(&script.sent()), ["set_permission_mode"]);
    assert!(script.take().is_empty());

    // It is read, which nothing but the reply needs to say.
    let mut script = steered(&["one"]);
    script.hear(ends_before(1));
    assert!(script.take().is_empty());
    script.hear(about(begins("m1"), &["one"]));
    assert_eq!(script.take(), [came("one", Accepted)]);
    script.hear(lifecycle("one", "cancelled"));
    script.hear(about(ends_before(0), &["one"]));
    assert_eq!(script.take(), [done(Cause::Completed)]);

    // A failure is told either way.
    let mut broken = breaks("Overloaded");
    broken["queued_turn_count"] = 1.into();
    let mut script = steered(&["one"]);
    script.hear(broken.clone());
    script.hear(lifecycle("one", "cancelled"));
    let ended = Event::TurnEnded(failed(Cause::Failed, "Overloaded"));
    assert_eq!(script.take(), [came("one", Unknown), ended]);
    let mut script = steered(&["one"]);
    script.hear(broken);
    script.hear(lifecycle("one", "started"));
    script.hear(ends_before(0));
    assert_eq!(
        script.take(),
        [
            came("one", Accepted),
            Event::Notice(Raw::line("Overloaded")),
            good.clone()
        ]
    );

    // The program ends while it waits.
    let mut script = steered(&["one"]);
    script.hear(ends_before(1));
    script.step(|driver, out| driver.closed("gone", out));
    assert_eq!(script.take(), [came("one", Unknown), good]);
    script.send("next", Access::Review);
    let crashed = Event::TurnEnded(failed(Cause::Crashed, "gone"));
    assert_eq!(
        script.take(),
        [came("id of next", Refused), crashed.clone()]
    );
    // The same in the middle of the reply to what waited.
    let mut script = steered(&["one"]);
    script.hear(ends_before(1));
    script.hear(about(begins("m1"), &["one"]));
    script.step(|driver, out| driver.closed("gone", out));
    assert_eq!(script.take(), [came("one", Accepted), crashed]);
}

#[test]
fn an_end_does_not_wait_for_what_nobody_has() {
    // A hook can drop an addition without a word. One that was on its way
    // is answered in a turn of its own.
    for end in [ends_before(0), ends()] {
        let mut script = steered(&["one", "two"]);
        script.hear(about(end, &["id of go", "one"]));
        assert_eq!(
            script.take(),
            [
                came("one", Accepted),
                came("two", Unknown),
                done(Cause::Completed)
            ]
        );
        script.hear(about(begins("m1"), &["two"]));
        script.hear(ends_before(0));
        assert_eq!(script.take(), [Event::TurnStarted, done(Cause::Completed)]);
    }
}

#[test]
fn a_prompt_waits_for_a_turn_that_nobody_asked_for() {
    let mut script = working(Access::Review);
    script.hear(ends());
    script.send("next", Access::Review);
    script.take();
    script.hear(begins("m1"));
    script.hear(ends_before(1));
    assert!(script.take().is_empty());
    script.hear(about(begins("m2"), &["id of next"]));
    script.hear(ends_before(0));
    assert_eq!(
        script.take(),
        [came("id of next", Accepted), done(Cause::Completed)]
    );
}

#[test]
fn an_interrupt_says_what_was_taken_back() {
    let interrupted = |ids: &[&str]| {
        let mut script = steered(ids);
        script.tell(Command::Interrupt);
        let sent = script.sent();
        (script, sent)
    };
    let (mut script, sent) = interrupted(&["one", "two"]);
    let receipt = json!({ "still_queued": [], "cancelled": ["one"] });
    script.hear(responds(&sent, None, receipt.clone()));
    assert_eq!(script.take(), [came("one", Refused)]);
    // Of the other it says nothing, so nobody knows.
    let mut aborted = breaks("aborted");
    aborted["terminal_reason"] = "aborted_streaming".into();
    script.hear(aborted.clone());
    assert_eq!(
        script.take(),
        [came("two", Unknown), done(Cause::Interrupted)]
    );

    // It was done before the wish to stop it arrived.
    let mut whole = ends_before(1);
    whole["terminal_reason"] = "completed".into();
    let (mut script, sent) = interrupted(&["one"]);
    script.hear(whole.clone());
    assert!(script.take().is_empty());
    script.hear(responds(&sent, None, receipt));
    assert_eq!(
        script.take(),
        [came("one", Refused), done(Cause::Completed)]
    );
    // An older version says nothing at all.
    let (mut script, sent) = interrupted(&["one"]);
    script.hear(whole);
    script.hear(responds(&sent, None, Value::Null));
    assert_eq!(
        script.take(),
        [came("one", Unknown), done(Cause::Completed)]
    );
    // One that takes nothing back reads it, and that turn is whole too.
    let (mut script, sent) = interrupted(&["one"]);
    script.hear(ends_before(1));
    let receipt = json!({ "still_queued": ["one"] });
    script.hear(responds(&sent, None, receipt));
    assert!(script.take().is_empty());
    script.hear(about(begins("m1"), &["one"]));
    let mut whole = ends_before(0);
    whole["terminal_reason"] = "completed".into();
    script.hear(whole);
    assert_eq!(
        script.take(),
        [came("one", Accepted), done(Cause::Completed)]
    );
    // Somebody else stopped it.
    let mut script = working(Access::Review);
    script.hear(aborted);
    assert_eq!(script.take(), [done(Cause::Interrupted)]);
}

#[test]
fn an_interrupt_that_is_refused_changes_nothing() {
    let mut script = working(Access::Review);
    script.tell(Command::Interrupt);
    let sent = script.sent();
    script.hear(responds(&sent, Some("Not now"), Value::Null));
    assert_eq!(
        script.take(),
        [Event::Notice(Raw::line(
            "Claude Code did not stop. Not now"
        ))]
    );
    script.steer("one", "then do this");
    assert_eq!(script.sent().len(), 1);
    script.tell(Command::Interrupt);
    let sent = script.sent();
    assert_eq!(subtypes(&sent), ["interrupt"]);
    script.hear(responds(&sent, Some("Not now"), Value::Null));
    script.take();
    script.hear(about(ends_before(0), &["id of go", "one"]));
    assert_eq!(
        script.take(),
        [came("one", Accepted), done(Cause::Completed)]
    );
}

#[test]
fn parts_of_a_message_do_not_replace_each_other() {
    let mut script = working(Access::Review);
    let text = |words: &str| json!({ "type": "text", "text": words });
    let items = |script: &mut Script| -> Vec<(String, String)> {
        let events = script.take().into_iter();
        let done = events.filter_map(|event| match event {
            Event::TextDone { item, text } => Some((item, text)),
            _ => None,
        });
        done.collect()
    };
    let wanted = |list: &[(&str, &str)]| -> Vec<(String, String)> {
        let list = list.iter();
        list.map(|(item, text)| (item.to_string(), text.to_string()))
            .collect()
    };
    // One that did not come in pieces, in one message or in two.
    script.hear(says("a", text("One")));
    script.hear(says("a", text("Two")));
    let mut both = says("b", text("Three"));
    both["message"]["content"] = json!([text("Three"), text("Four")]);
    script.hear(both);
    assert_eq!(
        items(&mut script),
        wanted(&[
            ("a:0", "One"),
            ("a:1", "Two"),
            ("b:0", "Three"),
            ("b:1", "Four")
        ])
    );
    // One that did, with a thought and a tool between its texts.
    let part = |index: u64| stream(json!({ "type": "content_block_start", "index": index }));
    script.hear(begins("c"));
    for (index, words) in [(1, "Five"), (3, "Six")] {
        script.hear(part(index));
        script.hear(delta("text_delta", "…"));
        script.hear(says("c", text(words)));
    }
    let events = script.events.iter();
    let pieces = events.filter_map(|event| match event {
        Event::Text { item, .. } => Some(item.as_str()),
        _ => None,
    });
    assert_eq!(pieces.collect::<Vec<_>>(), ["c:1", "c:3"]);
    assert_eq!(
        items(&mut script),
        wanted(&[("c:1", "Five"), ("c:3", "Six")])
    );
    // Without an id they are still apart.
    let mut nameless = says("", text("Seven"));
    nameless["message"]["id"] = Value::Null;
    script.hear(nameless.clone());
    script.hear(nameless);
    let [one, two] = &items(&mut script)[..] else {
        panic!("not two")
    };
    assert_ne!(one.0, two.0);
}

#[test]
fn an_addition_is_read_or_refused() {
    let mut script = open(Access::Review);
    script.send("go", Access::Review);
    script.take();
    // Nobody knows yet whether this version says what it read.
    script.steer("early", "wait");
    assert_eq!(script.take(), [came("early", Refused)]);
    let mut older = init(FRESH, Access::Review);
    older["capabilities"] = json!(["interrupt_receipt_v1"]);
    script.hear(older);
    assert!(script.take().is_empty());
    script.hear(init(FRESH, Access::Review));
    script.hear(init(FRESH, Access::Review));
    let events = script.take();
    assert!(matches!(&events[..], [Event::Abilities(it)] if it.steer));
    script.sent();
    script.steer("one", "also this");
    script.steer("two", "and that");
    let sent = script.sent();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0]["origin"]["kind"], "human");
    script.hear(lifecycle("one", "queued"));
    assert!(script.take().is_empty());
    script.hear(lifecycle("one", "started"));
    assert_eq!(script.take(), [came("one", Accepted)]);
    // The reply says it as well.
    let more = says("m1", json!({ "type": "tool_use" }));
    script.hear(about(more, &["id of go", "one", "two"]));
    assert_eq!(
        script.take(),
        [came("id of go", Accepted), came("two", Accepted)]
    );
    script.hear(ends_before(0));
    assert_eq!(script.take(), [done(Cause::Completed)]);
    script.steer("late", "too late");
    assert_eq!(script.take(), [came("late", Refused)]);
}

#[test]
fn a_second_prompt_does_not_go_into_a_turn_at_work() {
    let mut script = working(Access::Review);
    script.send("another", Access::Alone);
    assert!(script.sent().is_empty());
    let id = "id of another".into();
    let state = Delivery::Refused;
    assert_eq!(script.take(), [Event::Delivery { id, state }]);
}

#[test]
fn helpers_work_and_ask_beside_the_reply() {
    let mut script = working(Access::Review);
    script.hear(
        json!({ "type": "system", "subtype": "task_started", "task_id": "h",
        "tool_use_id": "t1", "description": "Look around", "task_type": "local_agent" }),
    );
    let beneath = |kind: &str, block: Value| {
        json!({ "type": kind, "parent_tool_use_id": "t1", "agent_id": "h",
            "message": { "id": "inner", "content": [block], "usage": { "input_tokens": 9 } } })
    };
    script.hear(beneath(
        "assistant",
        json!({ "type": "text", "text": "inner" }),
    ));
    script.hear(beneath("user", json!({ "type": "text", "text": "inner" })));
    let todos = json!({ "todos": [{ "content": "inner" }] });
    let plan = json!({ "type": "tool_use", "id": "p", "name": "TodoWrite", "input": todos });
    script.hear(beneath("assistant", plan));
    assert!(script.take().is_empty());

    let run = json!({ "type": "tool_use", "id": "t2", "name": "Bash",
        "input": { "command": "ls" } });
    script.hear(beneath("assistant", run));
    let helper = Helper {
        id: "h".into(),
        parent: None,
        name: Some(Raw::line("Look around")),
    };
    let mut ran = step("t2", Kind::Run, "Run a command", Some("ls"));
    ran.from = Some(helper.clone());
    assert_eq!(script.take(), [Event::Step(ran.clone())]);

    let mut ask = asks("r", "Bash", json!({ "command": "ls" }));
    ask["request"]["agent_id"] = "h".into();
    script.hear(ask.clone());
    let approval = script.approval();
    assert_eq!(approval.from, Some(helper));
    // Its request outlasts the turn, and the agent's own does not.
    script.hear(asks("own", "Bash", json!({ "command": "ls" })));
    let own = script.approval().id;
    script.hear(ends());
    assert_eq!(
        script.take(),
        [Event::Withdrawn { id: own }, done(Cause::Completed)]
    );
    script.approve(&approval.id, no());
    assert_eq!(answer(&script.sent(), "r")["behavior"], "deny");

    let result = json!({ "type": "tool_result", "tool_use_id": "t2", "content": "a.txt" });
    script.hear(beneath("user", result));
    let ended = Step {
        status: Status::Done,
        output: Some(Raw::text("a.txt")),
        ..ran
    };
    assert_eq!(script.take(), [Event::Step(ended)]);

    // A helper of the helper says whom it works for.
    let send = json!({ "type": "tool_use", "id": "t3", "name": "Agent",
        "input": { "description": "Look closer" } });
    script.hear(beneath("assistant", send));
    let mut inner = beneath(
        "assistant",
        json!({ "type": "tool_use", "id": "t4", "name": "Bash", "input": { "command": "ls" } }),
    );
    inner["agent_id"] = "h2".into();
    inner["parent_tool_use_id"] = "t3".into();
    script.take();
    script.hear(inner);
    let Some(Event::Step(Step {
        from: Some(from), ..
    })) = script.take().pop()
    else {
        panic!("no step")
    };
    assert_eq!(
        (from.id.as_str(), from.parent.as_deref()),
        ("h2", Some("h"))
    );

    // One that nobody announced still says that it is not the agent.
    ask["request"]["agent_id"] = "stranger".into();
    ask["request_id"] = "s".into();
    script.hear(ask);
    let from = script.approval().from.unwrap();
    assert_eq!((from.id.as_str(), from.name), ("stranger", None));
}

#[test]
fn work_in_the_background_is_told_until_it_ends() {
    let mut script = working(Access::Review);
    let tasks = |list: &[(&str, &str)]| {
        let tasks = list.iter().map(
            |(id, title)| json!({ "task_id": id, "task_type": "local_bash", "description": title }),
        );
        json!({ "type": "system", "subtype": "background_tasks_changed",
            "tasks": tasks.collect::<Vec<_>>() })
    };
    let work = |id: &str, title: &str, running| {
        Event::Background(Work {
            id: id.into(),
            title: Raw::line(title),
            running,
        })
    };
    script.hear(tasks(&[("b1", "Watch"), ("b2", "")]));
    assert_eq!(
        script.take(),
        [
            work("b1", "Watch", true),
            work("b2", "Work without a name", true)
        ]
    );
    script.hear(tasks(&[("b1", "Watch")]));
    script.hear(ends());
    assert_eq!(
        script.take(),
        [
            work("b2", "Work without a name", false),
            done(Cause::Completed)
        ]
    );
    // It ends, and the agent goes on by itself.
    script.hear(tasks(&[]));
    script.hear(begins("m2"));
    script.hear(ends());
    assert_eq!(
        script.take(),
        [
            work("b1", "Watch", false),
            Event::TurnStarted,
            done(Cause::Completed)
        ]
    );
    // What still ran when it was gone runs no more.
    script.hear(tasks(&[("b3", "Serve")]));
    script.take();
    script.step(|driver, out| driver.closed("", out));
    assert_eq!(script.take(), [work("b3", "Serve", false)]);
}

#[test]
fn a_question_goes_with_the_helper_that_asked() {
    let mut script = working(Access::Review);
    let works = |ids: &[&str]| {
        let tasks = ids
            .iter()
            .map(|id| json!({ "task_id": id, "description": id }));
        json!({ "type": "system", "subtype": "background_tasks_changed",
            "tasks": tasks.collect::<Vec<_>>() })
    };
    script.hear(works(&["h", "k"]));
    let mut ids = Vec::new();
    for (id, helper) in [("r", "h"), ("s", "k")] {
        let mut ask = asks(id, "Bash", json!({ "command": "ls" }));
        ask["request"]["agent_id"] = helper.into();
        script.hear(ask);
        ids.push(script.approval().id);
    }
    script.hear(ends());
    script.take();
    script.sent();
    script.hear(works(&["k"]));
    let gone = Event::Withdrawn { id: ids[0].clone() };
    assert!(script.take().contains(&gone));
    script.approve(&ids[0], Answer::Allow);
    assert!(script.sent().is_empty());
    // The other helper still waits for its answer.
    script.approve(&ids[1], Answer::Allow);
    assert_eq!(answer(&script.sent(), "s")["behavior"], "allow");
}

#[test]
fn a_helper_can_be_done_without_having_been_in_the_background() {
    let returns = |status: &str| {
        let mut result = result_of("call", json!("Done"), false);
        result["tool_use_result"] = json!({ "status": status, "agentId": "h" });
        result
    };
    let notice = |status: &str| {
        json!({ "type": "system", "subtype": "task_notification", "task_id": "h",
            "tool_use_id": "call", "status": status })
    };
    let works = json!({ "type": "system", "subtype": "background_tasks_changed",
        "tasks": [{ "task_id": "h", "description": "Look around" }] });
    let failed = result_of("call", json!("Stopped"), true);
    let unnamed = result_of("call", json!("Done"), false);
    for (messages, over) in [
        (vec![notice("completed")], true),
        (vec![notice("failed")], true),
        (vec![notice("stopped")], true),
        (vec![returns("completed")], true),
        (vec![failed], true),
        (vec![unnamed.clone()], true),
        // The tool returns, and the helper goes on.
        (vec![returns("async_launched")], false),
        (vec![returns("remote_launched")], false),
        (vec![works, unnamed], false),
        (vec![result_of("other", json!("Done"), false)], false),
    ] {
        let mut script = working(Access::Review);
        script.hear(uses(
            "call",
            "Agent",
            json!({ "description": "Look around" }),
        ));
        script.hear(
            json!({ "type": "system", "subtype": "task_started", "task_id": "h",
            "tool_use_id": "call", "description": "Look around" }),
        );
        // What it does need not say who it is.
        let mut reads = uses("read", "Read", json!({ "file_path": "a" }));
        reads["parent_tool_use_id"] = "call".into();
        script.hear(reads);
        let mut ask = asks("r", "Bash", json!({ "command": "ls" }));
        ask["request"]["agent_id"] = "h".into();
        script.hear(ask);
        let id = script.approval().id;
        for message in &messages {
            script.hear(message.clone());
        }
        let gone = script.take().contains(&Event::Withdrawn { id: id.clone() });
        assert_eq!(gone, over, "{messages:?}");
        script.approve(&id, Answer::Allow);
        assert_eq!(script.sent().is_empty(), over, "{messages:?}");
    }
}

#[test]
fn a_request_that_is_refused_at_once_ends_the_one_with_its_id() {
    let mut news = asks("r", "Bash", json!({ "command": "ls" }));
    news["request"]["subtype"] = "news".into();
    let mut form = news.clone();
    form["request"]["subtype"] = "elicitation".into();
    let nothing = asks("r", "AskUserQuestion", json!({ "questions": [] }));
    for refused in [nothing, news, form] {
        let mut script = working(Access::Review);
        script.hear(asks("r", "Bash", json!({ "command": "ls" })));
        let old = script.approval().id;
        script.hear(refused.clone());
        let gone = Event::Withdrawn { id: old.clone() };
        assert_eq!(script.take()[0], gone, "{refused}");
        assert_eq!(script.sent().len(), 1);
        script.approve(&old, Answer::Allow);
        assert!(script.sent().is_empty(), "{refused}");
    }
}

#[test]
fn a_hook_is_a_step() {
    let hook = |subtype: &str, id: &str, more: Value| {
        let mut hook = json!({ "type": "system", "subtype": subtype, "hook_id": id,
            "hook_name": "PreToolUse:Bash", "hook_event": "PreToolUse" });
        for (name, value) in more.as_object().unwrap() {
            hook[name] = value.clone();
        }
        hook
    };
    let run = |id: &str| step(id, Kind::Run, "Run a hook", Some("PreToolUse:Bash"));
    let mut script = working(Access::Review);
    script.hear(hook("hook_started", "a", json!({})));
    script.hear(hook("hook_progress", "a", json!({ "output": "chec" })));
    script.hear(hook("hook_started", "b", json!({})));
    let over = json!({ "output": "checked", "exit_code": 0, "outcome": "success" });
    script.hear(hook("hook_response", "a", over));
    script.hear(hook("hook_response", "b", json!({ "outcome": "error" })));
    assert_eq!(
        script.take(),
        [
            Event::Step(run("hook:a")),
            Event::Step(run("hook:b")),
            Event::Step(Step {
                status: Status::Done,
                output: Some(Raw::text("checked")),
                ..run("hook:a")
            }),
            Event::Step(Step {
                status: Status::Failed,
                ..run("hook:b")
            }),
        ]
    );
    // One in the background tells only of its end, also outside of a turn.
    script.hear(ends());
    script.take();
    script.hear(hook(
        "hook_response",
        "c",
        json!({ "outcome": "cancelled" }),
    ));
    let events = script.take();
    let ended = |event: &Event| matches!(event, Event::Step(it) if it.status == Status::Failed);
    assert_eq!(events.len(), 2);
    assert!(ended(&events[1]), "{events:?}");
}

#[test]
fn a_limit_says_when_it_starts_over() {
    let told = |status: &str, used: f64| {
        json!({ "type": "rate_limit_event", "rate_limit_info": {
            "status": status, "resetsAt": 1_800_000_000, "rateLimitType": "five_hour",
            "isUsingOverage": false, "unifiedWindows": {
                "five_hour": { "utilization": used, "resetsAt": "1800000000" },
                "seven_day": { "utilization": 0.4, "resetsAt": 1_800_500_000 } } } })
    };
    let limit = |name: &str, used, resets_at, reached| {
        Event::Limit(Limit {
            name: Raw::line(name),
            used_percent: used,
            resets_at,
            reached,
        })
    };
    let words = "You have reached your limit";
    let refusal = [
        json!({ "type": "assistant", "parent_tool_use_id": null, "error": "rate_limit",
            "message": { "id": "own", "model": "<synthetic>",
                "content": [{ "type": "text", "text": words }] } }),
        json!({ "type": "result", "subtype": "success", "is_error": true, "result": words }),
    ];
    let ended = Event::TurnEnded(failed(Cause::Limit, words));
    let week = limit("Week", Some(40), Some(1_800_500_000), false);

    let mut script = working(Access::Review);
    script.hear(told("allowed_warning", 0.86));
    script.hear(ends());
    let near = limit("5 hours", Some(86), Some(1_800_000_000), false);
    assert_eq!(script.take(), [near, week.clone(), done(Cause::Completed)]);

    let send = |script: &mut Script| {
        script.send("go", Access::Review);
        script.hear(about(begins("m"), &["id of go"]));
        script.take();
    };
    send(&mut script);
    script.hear(told("rejected", 1.));
    refusal.iter().for_each(|it| script.hear(it.clone()));
    let reached = limit("5 hours", Some(100), Some(1_800_000_000), true);
    assert_eq!(script.take(), [reached, week, ended.clone()]);

    // The public documents name no more than this.
    script.hear(json!({ "type": "rate_limit_event", "rate_limit_info": {
        "status": "allowed_warning", "resetsAt": 1_800_000_000, "utilization": 0.9 } }));
    let near = limit("Usage", Some(90), Some(1_800_000_000), false);
    assert_eq!(script.take(), [near]);

    // Without a word about which limit it was, it is one all the same.
    send(&mut script);
    refusal.iter().for_each(|it| script.hear(it.clone()));
    assert_eq!(script.take(), [limit("Usage", None, None, true), ended]);

    // The next failure has a cause of its own, and paying goes on.
    script.send("go", Access::Review);
    let mut paid = told("rejected", 1.);
    paid["rate_limit_info"]["isUsingOverage"] = true.into();
    script.hear(paid);
    script.hear(breaks("Broken"));
    assert_eq!(script.end(), failed(Cause::Failed, "Broken"));
}

#[test]
fn someone_who_is_not_signed_in_is_told_so() {
    let words = "Not logged in · Please run /login";
    let mut script = working(Access::Review);
    script.hear(
        json!({ "type": "result", "subtype": "success", "is_error": true,
        "result": words }),
    );
    assert_eq!(script.end(), failed(Cause::NotSignedIn, words));
    script.send("go", Access::Review);
    script.hear(lifecycle("id of go", "started"));
    script.take();
    script.hear(
        json!({ "type": "assistant", "error": "authentication_failed",
        "message": { "content": [{ "type": "text", "text": "401" }] } }),
    );
    script.hear(
        json!({ "type": "result", "subtype": "success", "is_error": true,
        "result": "401" }),
    );
    assert_eq!(
        script.take(),
        [Event::TurnEnded(failed(Cause::NotSignedIn, "401"))]
    );
}

#[test]
fn a_program_that_ends_ends_the_turn() {
    let mut script = working(Access::Review);
    script.hear(asks("r", "Bash", json!({ "command": "ls" })));
    let id = script.approval().id;
    script.step(|driver, out| driver.closed("\u{1b}[31mout of room\u{1b}[0m\n", out));
    assert_eq!(
        script.take(),
        [
            Event::Withdrawn { id },
            Event::TurnEnded(failed(Cause::Crashed, "out of room"))
        ]
    );
    // Without a turn there is nothing to say about it.
    let mut idle = working(Access::Review);
    idle.hear(ends());
    idle.take();
    idle.step(|driver, out| driver.closed("", out));
    idle.step(|driver, out| driver.closed("", out));
    assert!(idle.take().is_empty());
}

#[test]
fn the_end_declines_what_is_open_and_closes() {
    let mut script = working(Access::Review);
    script.hear(asks("r", "Bash", json!({ "command": "ls" })));
    script.tell(Command::End);
    let sent = script.sent();
    assert_eq!(answer(&sent, "r")["behavior"], "deny");
    assert_eq!(subtypes(&sent), ["interrupt"]);
    assert!(script.closing);
    script.take();
    script.step(|driver, out| driver.closed("", out));
    assert_eq!(script.end().cause, Cause::Interrupted);
}

#[test]
fn a_message_that_cannot_be_read_ends_the_turn_unless_it_can_be_missed() {
    let long = |start: &str| Line::TooLong {
        head: start.as_bytes().into(),
    };
    let mut script = working(Access::Review);
    for missed in [
        r#"{"type":"user","message":{"content":[{"type":"tool_result","#,
        r#"{"type":"stream_event","event":{"#,
        r#"{"type":"system","subtype":"hook_response","output":""#,
    ] {
        script.step(|driver, out| driver.line(&long(missed), out));
    }
    assert!(matches!(
        &script.take()[..],
        [Event::Notice(_), Event::Notice(_)]
    ));
    script.step(|driver, out| driver.line(&long(r#"{"type":"control_request","#), out));
    assert_eq!(script.end().cause, Cause::Protocol);

    for broken in [
        r#"{"type":"result","#,
        r#"{"type":"#,
        "{",
        "{\"type\":\"assistant\",\"message\":\"\u{0}\"}",
        &format!("{}{}", r#"{"a":"#.repeat(1000), "}".repeat(1000)),
    ] {
        let mut script = working(Access::Review);
        script.hear_line(broken);
        assert_eq!(script.end().cause, Cause::Protocol, "{broken}");
    }
}

#[test]
fn a_plan_is_a_list_of_steps() {
    let mut script = working(Access::Review);
    script.hear(uses(
        "p",
        "TodoWrite",
        json!({ "todos": [
            { "content": "Look", "status": "completed" },
            { "content": "Write\nit", "status": "in_progress" },
            { "content": "Check", "status": "pending" },
            {}] }),
    ));
    script.hear(result_of("p", json!("Saved"), false));
    let step = |text: &str, state| PlanStep {
        text: Raw::line(text),
        state,
    };
    assert_eq!(
        script.take(),
        [Event::Plan(vec![
            step("Look", State::Done),
            step("Write", State::Active),
            step("Check", State::Pending),
            step("", State::Pending),
        ])]
    );
}

#[test]
fn a_path_is_told_apart_from_what_is_written_there() {
    let mut script = working(Access::Review);
    let write = |path: &str, content: &str| {
        let input = json!({ "file_path": path, "content": content });
        ("Write", input)
    };
    let edit = json!({ "file_path": "a\tb", "old_string": "\tx", "new_string": "\tx\ty" });
    for ((tool, input), wanted) in [
        (write("a", "b\n\nc"), "a\n\nb\n\nc"),
        (write("a\n\nb", "c"), "a\\u{a}\\u{a}b\n\nc"),
        (write("a", "all:\n\tmake\tb"), "a\n\nall:\n\tmake\\u{9}b"),
        (("Edit", edit), "a\\u{9}b\n\n- \tx\n+ \tx\\u{9}y"),
    ] {
        script.hear(asks("r", tool, input));
        let asked = script.approval();
        assert_eq!(asked.action.unfiltered(), wanted);
        assert!(asked.complete && !asked.repeat);
        script.approve(&asked.id, no());
    }
}

#[cfg(unix)]
#[test]
fn a_changed_file_outside_the_folder_is_marked() {
    let mut script = working(Access::Review);
    let input = json!({ "file_path": "/etc/hosts", "content": "x" });
    script.hear(uses("t", "Write", input.clone()));
    script.hear(result_of("t", json!("Written"), false));
    let events = script.take();
    let [Event::Step(began), Event::Step(ended)] = &events[..] else {
        panic!("{events:?}")
    };
    let place = Raw::line("/etc/hosts");
    assert_eq!(began.outside, std::slice::from_ref(&place));
    assert!(began.files.is_empty());
    let file = File {
        path: place.clone(),
        outside: true,
    };
    assert_eq!(ended.files, [file]);
    script.hear(asks("r", "Write", input));
    assert_eq!(script.approval().outside, [place]);
}

#[test]
fn summing_up_and_its_own_commands_are_told() {
    let mut script = working(Access::Review);
    script.hear(json!({ "type": "system", "subtype": "compact_boundary",
        "compact_metadata": { "post_tokens": 40 } }));
    script.hear(json!({ "type": "result", "subtype": "success", "uuid": "u",
        "result": "Nothing to sum up." }));
    let events = script.take();
    assert!(matches!(events[0], Event::Usage(it) if it.context.unwrap().used == 40));
    assert!(matches!(events[1], Event::Notice(_)));
    let said = events
        .iter()
        .any(|event| matches!(event, Event::TextDone { text, .. } if text == "Nothing to sum up."));
    assert!(said, "{events:?}");
}

#[test]
fn pictures_go_before_the_words() {
    let picture = Picture {
        media: "image/png".into(),
        base64: "Zm9v".into(),
    };
    let block = json!({ "type": "image", "source": {
        "type": "base64", "media_type": "image/png", "data": "Zm9v" } });
    let mut script = open(Access::Review);
    for (words, wanted) in [
        ("look", json!([block, { "type": "text", "text": "look" }])),
        // An empty text would be refused.
        ("", json!([block])),
    ] {
        let mut shown = prompt(words, Access::Review);
        shown.pictures = vec![picture.clone()];
        script.tell(Command::Send(shown));
        assert_eq!(script.sent().pop().unwrap()["message"]["content"], wanted);
        script.hear(ends());
    }
    assert_eq!(format!("{picture:?}"), "Picture(image/png, 4 bytes)");
}
