//! Whole turns of Claude Code from made-up lines.

use serde_json::{Value, json};

use super::{FRESH, Script, came, done, failed, prompt, setup};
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
fn every_request_is_declined_and_nothing_can_be_allowed() {
    for access in [Access::Read, Access::Review, Access::Alone] {
        let mut script = working(access);
        for (at, (name, input)) in [
            ("Bash", json!({ "command": "ls" })),
            ("Write", json!({ "file_path": "a", "content": "b" })),
            ("Skill", json!({ "skill": "commit" })),
            ("ExitPlanMode", json!({ "plan": "Go" })),
            (
                "AskUserQuestion",
                json!({ "questions": [{ "question": "Which?" }] }),
            ),
            ("", Value::Null),
        ]
        .into_iter()
        .enumerate()
        {
            script.hear(asks("r", name, input));
            assert_eq!(answer(&script.sent(), "r")["behavior"], "deny", "{name}");
            assert!(matches!(&script.take()[..], [Event::Notice(_)]), "{name}");
            // Nor does a yes that comes all the same.
            for id in ["r".to_string(), at.to_string()] {
                script.approve(&id, Answer::Allow);
                let replies = None;
                script.tell(Command::Reply { id, replies });
            }
            assert!(script.sent().is_empty() && script.take().is_empty());
        }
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
fn an_interrupt_ends_the_turn() {
    let mut script = working(Access::Review);
    script.tell(Command::Interrupt);
    script.tell(Command::Interrupt);
    assert_eq!(subtypes(&script.sent()), ["interrupt"]);
    script.hear(breaks("aborted"));
    assert_eq!(script.take(), [done(Cause::Interrupted)]);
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
    script.step(|driver, out| driver.closed("\u{1b}[31mout of room\u{1b}[0m\n", out));
    assert_eq!(
        script.take(),
        [Event::TurnEnded(failed(Cause::Crashed, "out of room"))]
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
fn the_end_stops_the_turn_and_closes() {
    let mut script = working(Access::Review);
    script.tell(Command::End);
    assert_eq!(subtypes(&script.sent()), ["interrupt"]);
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
