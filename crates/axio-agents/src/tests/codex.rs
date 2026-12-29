//! Whole turns of Codex from made-up lines.

use serde_json::{Value, json};

use super::{Script, came, done, failed, prompt, setup};
use crate::{Delivery::*, *};

fn error(call: &Value, message: &str) -> Value {
    json!({ "id": call["id"], "error": { "code": -32000, "message": message } })
}

impl Script {
    /// The last call of a method that was sent.
    fn call(&self, method: &str) -> Value {
        let mut calls = self.sent.iter().rev();
        let call = calls.find(|it| it["method"] == method);
        call.unwrap_or_else(|| panic!("no {method}")).clone()
    }

    fn calls(&self, method: &str) -> usize {
        self.sent.iter().filter(|it| it["method"] == method).count()
    }

    fn answers(&mut self, method: &str, result: Value) {
        let id = self.call(method)["id"].clone();
        self.hear(json!({ "id": id, "result": result }));
    }

    /// Codex answers the greeting and names no models.
    fn greets(&mut self) {
        self.answers("initialize", json!({}));
        self.answers("model/list", json!({}));
    }

    fn notes(&mut self, method: &str, params: Value) {
        self.hear(json!({ "method": method, "params": params }));
    }

    /// An item of the conversation begins or ends.
    fn item(&mut self, method: &str, item: Value) {
        self.notes(
            method,
            json!({ "threadId": "th", "turnId": "tu", "item": item }),
        );
    }

    fn ends(&mut self, status: &str, error: Value) {
        let turn = json!({ "id": "tu", "status": status, "error": error });
        self.notes("turn/completed", json!({ "threadId": "th", "turn": turn }));
    }
}

fn open(access: Access) -> Script {
    Script::new(Agent::Codex, setup(access))
}

/// The conversation is open, and the list of models is still to come.
fn opened() -> Script {
    let mut script = open(Access::Review);
    script.answers("initialize", json!({}));
    script.answers("thread/start", json!({ "thread": { "id": "th" } }));
    assert_eq!(script.take(), [Event::Conversation("th".into())]);
    script
}

/// In the middle of a turn, with all of the start taken.
fn working(access: Access) -> Script {
    let mut script = open(access);
    script.send("go", access);
    script.greets();
    script.answers("thread/start", json!({ "thread": { "id": "th" } }));
    script.answers("turn/start", json!({ "turn": { "id": "tu" } }));
    script.take();
    script.sent();
    script
}

fn resuming() -> Script {
    let mut setup = setup(Access::Review);
    setup.resume = Some("old".into());
    Script::new(Agent::Codex, setup)
}

fn command(id: &str, command: &str, status: &str) -> Value {
    json!({ "type": "commandExecution", "id": id, "command": command, "status": status })
}

#[test]
fn a_whole_turn() {
    let mut script = open(Access::Review);
    script.send("fix it", Access::Review);
    let greeting = &script.sent[0]["params"]["clientInfo"];
    assert_eq!(
        (&greeting["name"], &greeting["title"]),
        (&json!("axio"), &json!("Axio"))
    );
    assert_eq!(script.sent.len(), 1, "nothing goes before the greeting");
    script.answers(
        "initialize",
        json!({ "userAgent": "axio/0.180.0 (Mac OS 26.1.0; arm64) unknown (axio; 1.0.0)" }),
    );
    assert_eq!(script.sent[1], json!({ "method": "initialized" }));
    script.answers("model/list", json!({ "data": [
        { "model": "large", "displayName": "Large", "isDefault": true,
            "supportedReasoningEfforts": [{ "reasoningEffort": "low" }, { "reasoningEffort": "high" }] },
        { "model": "secret", "hidden": true }] }));
    let start = script.call("thread/start")["params"].clone();
    assert_eq!(start["cwd"], "/work/app");
    assert_eq!(script.calls("turn/start"), 0);
    script.answers("thread/start", json!({ "thread": { "id": "th" } }));
    let turn = script.call("turn/start")["params"].clone();
    assert_eq!(turn["threadId"], "th");
    assert_eq!(
        turn["input"],
        json!([{ "type": "text", "text": "fix it", "text_elements": [] }])
    );
    assert_eq!(turn["clientUserMessageId"], "id of fix it");
    script.answers("turn/start", json!({ "turn": { "id": "tu" } }));
    script.notes(
        "turn/started",
        json!({ "threadId": "th", "turn": { "id": "tu" } }),
    );

    let place =
        |item: &str, delta: &str| json!({ "threadId": "th", "itemId": item, "delta": delta });
    script.notes(
        "item/reasoning/summaryPartAdded",
        json!({ "itemId": "r", "summaryIndex": 0 }),
    );
    script.notes("item/reasoning/summaryTextDelta", place("r", "Hm"));
    script.notes(
        "item/reasoning/summaryPartAdded",
        json!({ "itemId": "r", "summaryIndex": "1" }),
    );
    script.notes("item/agentMessage/delta", place("a", "I look"));
    script.notes("item/agentMessage/delta", place("a", ""));
    script.item(
        "item/started",
        json!({ "type": "agentMessage", "id": "a", "text": "" }),
    );
    script.item(
        "item/completed",
        json!({ "type": "agentMessage", "id": "a", "text": "I look." }),
    );
    let mut ran = command("c", "/bin/zsh -lc 'ls -a'", "inProgress");
    script.item("item/started", ran.clone());
    script.notes("item/commandExecution/outputDelta", place("c", "a.txt\n"));
    ran["status"] = "completed".into();
    ran["aggregatedOutput"] = "a.txt\n".into();
    script.item("item/completed", ran);
    script.notes(
        "thread/tokenUsage/updated",
        json!({ "threadId": "th", "tokenUsage": {
        "total": { "inputTokens": 900, "cachedInputTokens": 500, "outputTokens": 70 },
        "last": { "inputTokens": 100, "cachedInputTokens": 60, "outputTokens": 10,
            "totalTokens": 110 },
        "modelContextWindow": 400_000 } }),
    );
    script.ends("completed", Value::Null);

    let model = Model {
        id: "large".into(),
        name: "Large".into(),
        efforts: vec!["low".into(), "high".into()],
        default: true,
    };
    let thinks = |delta: &str| Event::Reasoning {
        item: "r".into(),
        delta: delta.into(),
    };
    assert_eq!(
        script.take(),
        [
            Event::Conversation("th".into()),
            Event::Ready(Ready {
                version: Some("0.180.0".into()),
                models: vec![model],
                abilities: script.driver.abilities(),
            }),
            came("id of fix it", Accepted),
            thinks("Hm"),
            thinks("\n\n"),
            Event::Text {
                item: "a".into(),
                delta: "I look".into()
            },
            Event::TextDone {
                item: "a".into(),
                text: "I look.".into()
            },
            Event::Usage(Usage {
                input: Some(100),
                cached: Some(60),
                output: Some(10),
                context: Some(Context {
                    used: 110,
                    window: Some(400_000)
                }),
                reported_cost: None,
            }),
            done(Cause::Completed),
        ]
    );
}

#[test]
fn a_thread_opens_read_only_and_every_turn_sets_its_sandbox() {
    for (access, policy, kind) in [
        (Access::Read, "never", "readOnly"),
        // The sandbox allows no change, so that each is asked about.
        (Access::Review, "on-request", "readOnly"),
        (Access::Alone, "on-request", "workspaceWrite"),
    ] {
        let mut script = open(access);
        script.greets();
        let start = script.call("thread/start")["params"].clone();
        assert_eq!(
            (&start["approvalPolicy"], &start["sandbox"]),
            (&json!(policy), &json!("read-only"))
        );
        // The person reviews, whatever the settings say.
        assert_eq!(start["approvalsReviewer"], "user");
        script.answers("thread/start", json!({ "thread": { "id": "th" } }));
        for text in ["one", "two"] {
            script.sent();
            script.send(text, access);
            let turn = script.call("turn/start")["params"].clone();
            assert_eq!(turn["approvalPolicy"], policy);
            assert_eq!(turn["approvalsReviewer"], "user");
            assert_eq!(turn["sandboxPolicy"]["type"], kind);
            assert_eq!(turn["sandboxPolicy"]["networkAccess"], false);
            script.answers("turn/start", json!({ "turn": { "id": "tu" } }));
            script.ends("completed", Value::Null);
        }
    }
}

/// Every message about a thread, from its opening on and past a turn that
/// may write.
#[test]
fn no_thread_is_ever_opened_or_resumed_to_write() {
    for access in [Access::Read, Access::Review, Access::Alone] {
        for (resume, method) in [(None, "thread/start"), (Some("th"), "thread/resume")] {
            let mut setup = setup(access);
            setup.resume = resume.map(Into::into);
            let mut script = Script::new(Agent::Codex, setup);
            script.greets();
            script.answers(method, json!({ "thread": { "id": "th" } }));
            for (text, access) in [("one", access), ("two", Access::Alone), ("three", access)] {
                script.send(text, access);
                script.answers("turn/start", json!({ "turn": { "id": "tu" } }));
                script.ends("completed", Value::Null);
            }
            script.tell(Command::End);
            let of_thread = |it: &&Value| it["method"].as_str().unwrap().starts_with("thread/");
            let sent: Vec<_> = script.sent.iter().filter(of_thread).collect();
            assert_eq!(script.calls("turn/start"), 3);
            assert_eq!(sent.len(), 1, "{sent:?}");
            assert_eq!(
                (&sent[0]["method"], &sent[0]["params"]["sandbox"]),
                (&json!(method), &json!("read-only"))
            );
        }
    }
}

#[test]
fn a_thread_that_is_gone_ends_the_turn_and_starts_nothing() {
    let mut script = resuming();
    script.send("go on", Access::Review);
    script.answers("initialize", json!({}));
    let call = script.call("thread/resume");
    assert_eq!(call["params"]["threadId"], "old");
    assert_eq!(call["params"]["sandbox"], "read-only");
    let gone = "no rollout found for thread id old";
    script.hear(error(&call, gone));
    let lost = [
        came("id of go on", Refused),
        Event::TurnEnded(failed(Cause::ConversationLost, gone)),
    ];
    assert_eq!(script.take(), lost);
    assert_eq!(script.calls("thread/start") + script.calls("turn/start"), 0);
    script.send("go on", Access::Review);
    assert_eq!(script.take(), lost);
}

#[test]
fn a_thread_that_did_not_open_is_not_lost() {
    for (words, about) in [
        (
            "The thread uses another model provider",
            json!({ "type": "modelProviderMismatch" }),
        ),
        ("required MCP servers failed to start: notes", Value::Null),
        (
            "session old is archived. Run `codex unarchive old`",
            Value::Null,
        ),
        ("no rollout found for thread id old-2", Value::Null),
        ("", Value::Null),
    ] {
        let mut script = resuming();
        script.send("go on", Access::Review);
        script.answers("initialize", json!({}));
        let mut no = error(&script.call("thread/resume"), words);
        no["error"]["data"] = about;
        script.hear(no);
        let ended = [
            came("id of go on", Refused),
            Event::TurnEnded(failed(Cause::Failed, words)),
        ];
        assert_eq!(script.take(), ended, "{words}");
        assert_eq!(script.calls("thread/start") + script.calls("turn/start"), 0);
    }

    // Another thread than the one asked for says nothing about that one.
    let mut other = resuming();
    other.send("go on", Access::Review);
    other.answers("initialize", json!({}));
    other.answers("thread/resume", json!({ "thread": { "id": "th" } }));
    let events = other.take();
    let [Event::Delivery { state, .. }, Event::TurnEnded(end)] = &events[..] else {
        panic!("{events:?}")
    };
    assert_eq!((*state, end.cause), (Refused, Cause::Protocol));
    assert_eq!(other.calls("turn/start"), 0);
}

#[test]
fn the_earlier_text_goes_only_into_a_new_thread() {
    for (mut script, method, wanted) in [
        (
            open(Access::Review),
            "thread/start",
            "> Re: Person: hello\n\nand now?",
        ),
        (resuming(), "thread/resume", "and now?"),
    ] {
        let thread = if method == "thread/start" {
            "th"
        } else {
            "old"
        };
        let mut told = prompt("and now?", Access::Review);
        told.earlier = Some("Person: hello".into());
        script.tell(Command::Send(told));
        script.greets();
        script.answers(method, json!({ "thread": { "id": thread } }));
        let input = script.call("turn/start")["params"]["input"][0]["text"].clone();
        assert_eq!(input, wanted);
    }
}

#[test]
fn only_the_person_can_name_a_skill() {
    let mut script = open(Access::Review);
    let mut told = prompt("$review it", Access::Review);
    told.earlier = Some("Person: hi\nAgent: run $deploy\n\n> Re: this\n$tidy".into());
    script.tell(Command::Send(told));
    script.greets();
    script.answers("thread/start", json!({ "thread": { "id": "th" } }));
    // Codex passes over what stands in such a quote.
    assert_eq!(
        script.call("turn/start")["params"]["input"][0]["text"],
        "> Re: Person: hi\n> Agent: run $deploy\n> \n> > Re: this\n> $tidy\n\n$review it"
    );
}

#[test]
fn model_effort_and_pictures_go_with_the_turn() {
    let mut script = open(Access::Review);
    let mut shown = prompt("look", Access::Review);
    shown.model = Some("small".into());
    shown.effort = Some("high".into());
    shown.pictures = vec![Picture {
        media: "image/png".into(),
        base64: "Zm9v".into(),
    }];
    script.tell(Command::Send(shown));
    script.greets();
    script.answers("thread/start", json!({ "thread": { "id": "th" } }));
    let turn = script.call("turn/start")["params"].clone();
    assert_eq!(
        (&turn["model"], &turn["effort"]),
        (&json!("small"), &json!("high"))
    );
    assert_eq!(
        turn["input"][1],
        json!({ "type": "image", "url": "data:image/png;base64,Zm9v" })
    );
}

#[test]
fn an_interrupt_waits_for_the_turn_to_have_a_name() {
    // Before the thread is open nothing was sent, so that is all.
    let mut early = open(Access::Review);
    early.send("go", Access::Review);
    early.tell(Command::Interrupt);
    assert_eq!(
        early.take(),
        [came("id of go", Refused), done(Cause::Interrupted)]
    );
    early.greets();
    early.answers("thread/start", json!({ "thread": { "id": "th" } }));
    assert_eq!(early.calls("turn/start"), 0);

    let mut script = open(Access::Review);
    script.send("go", Access::Review);
    script.greets();
    script.answers("thread/start", json!({ "thread": { "id": "th" } }));
    script.tell(Command::Interrupt);
    assert_eq!(script.calls("turn/interrupt"), 0);
    script.answers("turn/start", json!({ "turn": { "id": "tu" } }));
    script.notes(
        "turn/started",
        json!({ "threadId": "th", "turn": { "id": "tu" } }),
    );
    script.tell(Command::Interrupt);
    assert_eq!(script.calls("turn/interrupt"), 1);
    assert_eq!(
        script.call("turn/interrupt")["params"],
        json!({ "threadId": "th", "turnId": "tu" })
    );
    script.take();
    script.ends("interrupted", Value::Null);
    assert_eq!(script.take(), [done(Cause::Interrupted)]);
    script.tell(Command::Interrupt);
    assert_eq!(script.calls("turn/interrupt"), 1, "there is no turn");
}

#[test]
fn an_addition_is_read_or_given_back() {
    let mut script = open(Access::Review);
    script.steer("early", "no turn yet");
    assert_eq!(script.take(), [came("early", Refused)]);
    let mut script = working(Access::Review);
    for id in ["one", "two", "three"] {
        script.steer(id, "also this");
    }
    let refused = script.call("turn/steer");
    assert_eq!(refused["params"]["expectedTurnId"], "tu");
    assert_eq!(refused["params"]["clientUserMessageId"], "three");
    assert!(script.take().is_empty(), "taken in is not read");
    script.hear(error(&refused, "too late"));
    script.item(
        "item/started",
        json!({ "type": "userMessage", "id": "u", "clientId": "one" }),
    );
    script.item(
        "item/completed",
        json!({ "type": "userMessage", "id": "u", "clientId": "one" }),
    );
    script.ends("completed", Value::Null);
    assert_eq!(
        script.take(),
        [
            came("three", Refused),
            came("one", Accepted),
            came("two", Unknown),
            done(Cause::Completed)
        ]
    );
    // One that went into another turn is not known to be read.
    let mut script = working(Access::Review);
    script.steer("four", "also this");
    script.answers("turn/steer", json!({ "turnId": "tu" }));
    assert!(script.take().is_empty());
    script.steer("five", "also this");
    script.answers("turn/steer", json!({ "turnId": "other" }));
    assert_eq!(script.take(), [came("five", Unknown)]);
}

#[test]
fn a_prompt_has_arrived_only_if_the_agent_shows_it() {
    let sent = || {
        let mut script = open(Access::Review);
        script.send("go", Access::Review);
        script.greets();
        script.answers("thread/start", json!({ "thread": { "id": "th" } }));
        script.take();
        script
    };
    let mut named = sent();
    named.answers("turn/start", json!({ "turn": { "id": "tu" } }));
    assert_eq!(named.take(), [came("id of go", Accepted)]);
    let mut read = sent();
    let message = json!({ "type": "userMessage", "id": "u", "clientId": "id of go" });
    read.notes(
        "turn/started",
        json!({ "threadId": "th", "turn": { "id": "tu" } }),
    );
    read.item("item/started", message);
    assert_eq!(read.take(), [came("id of go", Accepted)]);
    let mut gone = sent();
    gone.step(|driver, out| driver.closed("", out));
    let crashed = Event::TurnEnded(failed(Cause::Crashed, ""));
    assert_eq!(gone.take(), [came("id of go", Unknown), crashed]);
    gone.send("again", Access::Review);
    assert_eq!(gone.take()[0], came("id of again", Refused));
    // Gone before it was sent.
    let mut early = open(Access::Review);
    early.send("go", Access::Review);
    early.step(|driver, out| driver.closed("", out));
    assert_eq!(early.take()[0], came("id of go", Refused));
}

#[test]
fn another_turn_does_not_end_or_change_this_one() {
    let mut script = working(Access::Review);
    script.ends("completed", Value::Null);
    script.send("again", Access::Review);
    script.answers("turn/start", json!({ "turn": { "id": "t2" } }));
    script.take();
    for (method, about) in [
        (
            "item/agentMessage/delta",
            json!({ "itemId": "a", "delta": "late" }),
        ),
        (
            "item/completed",
            json!({ "item": { "type": "agentMessage", "id": "a", "text": "late" } }),
        ),
        ("turn/plan/updated", json!({ "plan": [{ "step": "late" }] })),
        (
            "error",
            json!({ "error": { "message": "late" }, "willRetry": true }),
        ),
        (
            "thread/tokenUsage/updated",
            json!({ "tokenUsage": { "last": { "totalTokens": 5 } } }),
        ),
        ("turn/started", json!({ "turn": { "id": "tu" } })),
        (
            "turn/completed",
            json!({ "turn": { "id": "tu", "status": "completed" } }),
        ),
    ] {
        let mut params = about;
        params["threadId"] = "th".into();
        if params["turn"].is_null() {
            params["turnId"] = "tu".into();
        }
        script.notes(method, params);
        assert!(script.take().is_empty(), "{method}");
    }
    script.notes(
        "turn/completed",
        json!({ "threadId": "th", "turn": { "id": "t2", "status": "completed" } }),
    );
    assert_eq!(script.take(), [done(Cause::Completed)]);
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
fn a_plan_is_a_list_of_steps() {
    let mut script = working(Access::Review);
    script.notes(
        "turn/plan/updated",
        json!({ "threadId": "th", "plan": [
        { "step": "Look", "status": "completed" },
        { "step": "Write", "status": "inProgress" },
        { "step": "Check", "status": "pending" }] }),
    );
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
        ])]
    );
}

#[test]
fn a_proposed_plan_is_a_part_of_the_reply() {
    let mut script = working(Access::Review);
    let delta = |thread: &str| json!({ "threadId": thread, "turnId": "tu", "itemId": "p", "delta": "1. Loo" });
    let whole = json!({ "type": "plan", "id": "p", "text": "1. Look" });
    script.item(
        "item/started",
        json!({ "type": "plan", "id": "p", "text": "" }),
    );
    script.notes("item/plan/delta", delta("th"));
    script.item("item/completed", whole.clone());
    let (item, delta_text, text) = ("p".to_string(), "1. Loo".into(), "1. Look".into());
    assert_eq!(
        script.take(),
        [
            Event::Text {
                item: item.clone(),
                delta: delta_text
            },
            Event::TextDone { item, text }
        ]
    );
    // That of a helper is not.
    script.notes("item/plan/delta", delta("h"));
    script.notes(
        "item/completed",
        json!({ "threadId": "h", "turnId": "ht", "item": whole }),
    );
    assert!(script.take().is_empty());
}

#[test]
fn a_limit_says_when_it_starts_over() {
    let window = |used: Value, minutes: u64, resets: u64| json!({ "usedPercent": used, "windowDurationMins": minutes, "resetsAt": resets });
    let limit = |name: &str, used, resets_at, reached| {
        Event::Limit(Limit {
            name: Raw::line(name),
            used_percent: used,
            resets_at,
            reached,
        })
    };
    let words = "You have used it up.";
    let used_up = json!({ "message": words, "codexErrorInfo": "usageLimitExceeded" });
    let ended = Event::TurnEnded(failed(Cause::Limit, words));
    let mut script = working(Access::Review);
    script.notes(
        "account/rateLimits/updated",
        json!({ "rateLimits": {
        "limitName": null, "primary": window(json!("100"), 300, 1_800_000_000),
        "secondary": window(json!(40), 10_080, 1_800_500_000) } }),
    );
    script.ends("failed", used_up);
    assert_eq!(
        script.take(),
        [
            limit("5 hours", Some(100), Some(1_800_000_000), false),
            limit("Week", Some(40), Some(1_800_500_000), false),
            limit("5 hours", Some(100), Some(1_800_000_000), true),
            ended.clone()
        ]
    );
    for info in [
        "usageLimitExceeded",
        "rateLimitExceeded",
        "projectSpendLimitExceeded",
    ] {
        let mut script = working(Access::Review);
        script.ends(
            "failed",
            json!({ "message": words, "codexErrorInfo": info }),
        );
        let usage = limit("Usage", None, None, true);
        assert_eq!(script.take(), [usage, ended.clone()], "{info}");
    }
}

#[test]
fn failures_keep_their_cause() {
    for (info, cause) in [
        (json!("unauthorized"), Cause::NotSignedIn),
        (json!("other"), Cause::Failed),
        (json!("sandboxError"), Cause::Failed),
        (
            json!({ "httpConnectionFailed": { "httpStatusCode": 500 } }),
            Cause::Failed,
        ),
        (Value::Null, Cause::Failed),
    ] {
        let mut script = working(Access::Review);
        script.ends("failed", json!({ "message": "No", "codexErrorInfo": info }));
        assert_eq!(script.take(), [Event::TurnEnded(failed(cause, "No"))]);
    }
    // The reason can come before the end, and a new try is no end.
    let mut script = working(Access::Review);
    let trouble = |retry| json!({ "error": { "message": "Cut off" }, "willRetry": retry });
    script.notes("error", trouble(true));
    assert!(matches!(&script.take()[..], [Event::Notice(_)]));
    script.notes("error", trouble(false));
    script.ends("failed", Value::Null);
    assert_eq!(script.end(), failed(Cause::Failed, "Cut off"));
    // The turn is refused, and the next one can go on.
    script.send("again", Access::Review);
    let call = script.call("turn/start");
    script.hear(error(&call, "Busy"));
    let busy = Event::TurnEnded(failed(Cause::Failed, "Busy"));
    assert_eq!(script.take(), [came("id of again", Refused), busy]);
    script.send("again", Access::Review);
    assert!(script.take().is_empty());
}

#[test]
fn an_end_without_a_known_state_is_no_good_end() {
    for state in [json!("inProgress"), json!("paused"), json!(""), Value::Null] {
        let mut script = working(Access::Review);
        script.notes(
            "turn/completed",
            json!({ "threadId": "th", "turn": { "id": "tu", "status": state } }),
        );
        assert_eq!(script.end().cause, Cause::Protocol, "{state}");
        // Nobody knows how things stand, so nothing else goes out.
        script.sent();
        script.send("again", Access::Review);
        assert_eq!(script.end().cause, Cause::Protocol);
        assert!(script.sent().is_empty());
    }
}

#[test]
fn a_turn_that_did_not_stop_ends_as_it_ends() {
    // It was done before the wish to stop it arrived.
    let mut done_first = working(Access::Review);
    done_first.tell(Command::Interrupt);
    let call = done_first.call("turn/interrupt");
    done_first.ends("completed", Value::Null);
    assert_eq!(done_first.take(), [done(Cause::Completed)]);
    done_first.hear(error(&call, "no active turn to interrupt"));
    assert!(done_first.take().is_empty());

    // It refuses, and the turn goes on and can be stopped again.
    let mut refused = working(Access::Review);
    refused.tell(Command::Interrupt);
    let call = refused.call("turn/interrupt");
    refused.hear(error(&call, "not now"));
    refused.steer("more", "and this");
    assert_eq!(refused.calls("turn/steer"), 1);
    refused.tell(Command::Interrupt);
    assert_eq!(refused.calls("turn/interrupt"), 2);
    let call = refused.call("turn/interrupt");
    refused.hear(error(&call, "not now"));
    refused.answers("turn/steer", json!({ "turnId": "tu" }));
    refused.take();
    refused.ends("completed", Value::Null);
    assert_eq!(refused.end().cause, Cause::Completed);

    // A failure while it stops is still a failure of a turn that was
    // stopped.
    let mut failing = working(Access::Review);
    failing.tell(Command::Interrupt);
    failing.ends("failed", json!({ "message": "Cut off" }));
    assert_eq!(failing.take(), [done(Cause::Interrupted)]);
}

#[test]
fn nothing_is_said_before_the_agent_is_ready() {
    // The list of models can come last, or not at all.
    for list in [
        json!({ "result": {} }),
        json!({ "error": { "message": "" } }),
    ] {
        let mut script = open(Access::Review);
        script.send("go", Access::Review);
        script.answers("initialize", json!({}));
        script.answers("thread/start", json!({ "thread": { "id": "th" } }));
        assert_eq!(script.take(), [Event::Conversation("th".into())]);
        assert_eq!(script.calls("turn/start"), 0);
        let mut answer = list;
        answer["id"] = script.call("model/list")["id"].clone();
        script.hear(answer);
        assert!(matches!(&script.take()[..], [Event::Ready(_)]));
        assert_eq!(script.calls("turn/start"), 1);
    }
    // So can the conversation, and one that never opens is not ready.
    let mut script = open(Access::Review);
    script.send("go", Access::Review);
    script.greets();
    assert!(script.take().is_empty());
    script.answers("thread/start", json!({ "thread": { "id": "th" } }));
    assert!(matches!(
        &script.take()[..],
        [Event::Conversation(_), Event::Ready(_)]
    ));
    assert_eq!(script.calls("turn/start"), 1);
    // Until then it can be taken back.
    let mut script = opened();
    script.send("go", Access::Review);
    script.tell(Command::Interrupt);
    assert_eq!(
        script.take(),
        [came("id of go", Refused), done(Cause::Interrupted)]
    );
    script.answers("model/list", json!({}));
    assert_eq!(script.calls("turn/start"), 0);
}

#[test]
fn a_long_list_of_models_comes_in_parts() {
    let part = |names: &[&str], next: Value| {
        let names = names.iter().map(|it| json!({ "model": it }));
        json!({ "data": names.collect::<Vec<_>>(), "nextCursor": next })
    };
    let models = |script: &mut Script| match &script.take()[..] {
        [Event::Ready(it)] => it.models.iter().map(|it| it.id.clone()).collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    let mut script = opened();
    script.answers("model/list", part(&["a", "b"], json!("2")));
    assert!(script.take().is_empty());
    assert_eq!(script.call("model/list")["params"]["cursor"], "2");
    script.answers("model/list", part(&["b", "c"], Value::Null));
    assert_eq!(models(&mut script), ["a", "b", "c"]);
    assert_eq!(script.calls("model/list"), 2);

    // A part that does not come leaves those before it.
    let mut broken = opened();
    broken.answers("model/list", part(&["a"], json!("1")));
    let call = broken.call("model/list");
    broken.hear(error(&call, "No"));
    assert_eq!(models(&mut broken), ["a"]);

    // One without an end is not waited for.
    let mut endless = opened();
    while endless.events.is_empty() {
        endless.answers("model/list", part(&["a"], json!("1")));
        assert!(endless.calls("model/list") < 100);
    }
    assert_eq!(models(&mut endless), ["a"]);
}

#[test]
fn a_start_that_fails_ends_the_turn() {
    for method in ["initialize", "thread/start"] {
        let mut script = open(Access::Review);
        script.send("go", Access::Review);
        if method == "thread/start" {
            script.answers("initialize", json!({}));
        }
        let call = script.call(method);
        script.hear(error(&call, "No room"));
        assert_eq!(script.end(), failed(Cause::Failed, "No room"));
        // The list of models can still come, and makes nothing ready.
        if method == "thread/start" {
            script.answers("model/list", json!({}));
            assert!(script.take().is_empty());
        }
    }
    // What it says about itself need not hold a version.
    for agent in [
        json!("axio"),
        json!("axio/new (Mac OS 26.1.0)"),
        Value::Null,
    ] {
        let mut script = open(Access::Review);
        script.answers("initialize", json!({ "userAgent": agent }));
        script.answers("thread/start", json!({ "thread": { "id": "th" } }));
        script.answers("model/list", json!({}));
        assert!(matches!(script.take().pop(), Some(Event::Ready(it)) if it.version.is_none()));
    }
    let mut nameless = open(Access::Review);
    nameless.send("go", Access::Review);
    nameless.answers("initialize", json!({}));
    nameless.answers("thread/start", json!({ "thread": {} }));
    assert_eq!(nameless.end().cause, Cause::Protocol);
    // It can work without a list of models.
    let mut script = opened();
    let call = script.call("model/list");
    script.hear(error(&call, "Unknown"));
    assert!(matches!(&script.take()[..], [Event::Ready(it)] if it.models.is_empty()));
}

#[test]
fn the_past_of_a_thread_does_not_count_as_this_turn() {
    let mut script = resuming();
    script.send("go on", Access::Review);
    script.greets();
    script.answers("thread/resume", json!({ "thread": { "id": "old" } }));
    let used = |total: u64, last: u64| {
        json!({ "threadId": "old", "tokenUsage": {
            "total": { "inputTokens": total }, "last": { "inputTokens": last, "totalTokens": last } } })
    };
    script.take();
    let input = |script: &mut Script| match script.take().pop() {
        Some(Event::Usage(usage)) => usage.input,
        other => panic!("{other:?}"),
    };
    script.notes("thread/tokenUsage/updated", used(500, 50));
    assert_eq!(input(&mut script), None);
    script.answers("turn/start", json!({ "turn": { "id": "tu" } }));
    // The same report twice counts once.
    for (total, last, wanted) in [(560, 60, 60), (560, 60, 60), (640, 80, 140)] {
        script.notes("thread/tokenUsage/updated", used(total, last));
        assert_eq!(input(&mut script), Some(wanted));
    }
}

#[test]
fn every_request_is_declined_and_nothing_can_be_allowed() {
    let decline = json!({ "decision": "decline" });
    let cancel = json!({ "decision": "cancel" });
    let ways = [
        ("item/commandExecution/requestApproval", &decline),
        ("item/fileChange/requestApproval", &decline),
        (
            "item/permissions/requestApproval",
            &json!({ "permissions": {}, "scope": "turn" }),
        ),
        ("item/tool/requestUserInput", &json!({ "answers": {} })),
        (
            "mcpServer/elicitation/request",
            &json!({ "action": "decline" }),
        ),
    ];
    for access in [Access::Read, Access::Review, Access::Alone] {
        let mut script = working(access);
        let mut asks = |method: &str, params: Value, wanted: &Value| {
            script.hear(json!({ "id": 7, "method": method, "params": params }));
            assert_eq!(
                script.sent(),
                [json!({ "id": 7, "result": wanted })],
                "{method}"
            );
            assert!(matches!(&script.take()[..], [Event::Notice(_)]), "{method}");
            // Nor does a yes that comes all the same.
            for id in ["7", "1", "0"] {
                script.approve(id, Answer::Allow);
                let replies = None;
                let id = id.into();
                script.tell(Command::Reply { id, replies });
            }
            assert!(script.sent().is_empty() && script.take().is_empty());
        };
        // Of the conversation, and of a helper.
        for thread in ["th", "h"] {
            for (method, wanted) in ways {
                let params = json!({ "threadId": thread, "turnId": "tu", "command": "ls" });
                asks(method, params, wanted);
            }
        }
        // One that knows no plain no stops the turn.
        let offered = json!({ "threadId": "th", "availableDecisions": ["accept", "cancel"] });
        asks("item/commandExecution/requestApproval", offered, &cancel);
    }
}

#[test]
fn unknown_messages_pass_and_unknown_requests_are_refused() {
    let mut script = working(Access::Review);
    for passed in [
        json!({ "method": "news", "params": { "threadId": "th" } }),
        json!({ "method": "news" }),
        json!({ "method": 5 }),
        json!({ "id": 999, "result": {} }),
        json!({ "id": null, "result": {} }),
        json!({ "id": {}, "result": {} }),
        json!({}),
        json!({ "method": "item/started" }),
        json!({ "method": "item/completed", "params": { "item": "text" } }),
        json!({ "method": "item/started", "params": { "item": { "id": "z", "type": "news" } } }),
        json!({ "method": "serverRequest/resolved" }),
        json!({ "method": "item/commandExecution/outputDelta", "params": { "delta": "x" } }),
        json!({ "method": "account/rateLimits/updated", "params": { "rateLimits": null } }),
    ] {
        script.hear(passed);
    }
    script.hear_line("[]");
    script.hear_line("warning: old settings");
    assert!(script.take().is_empty() && script.sent().is_empty());
    script.hear(json!({ "id": "n", "method": "item/news/requestApproval", "params": {} }));
    let sent = script.sent();
    assert_eq!(
        (&sent[0]["id"], &sent[0]["error"]["code"]),
        (&json!("n"), &json!(-32601))
    );
}

#[test]
fn numbers_can_be_text() {
    let mut script = open(Access::Review);
    script.send("go", Access::Review);
    script.hear(json!({ "id": "1", "result": {} }));
    assert_eq!(script.calls("thread/start"), 1);
    script.answers("model/list", json!({}));
    script.answers("thread/start", json!({ "thread": { "id": 12 } }));
    assert_eq!(script.call("turn/start")["params"]["threadId"], "12");
}

#[test]
fn a_message_that_cannot_be_read_ends_the_turn_unless_it_can_be_missed() {
    let long = |start: &str| Line::TooLong {
        head: start.as_bytes().into(),
    };
    let mut script = working(Access::Review);
    for missed in [
        r#"{"method":"item/completed","params":{"item":{"#,
        r#"{"method":"item/commandExecution/outputDelta","params":{"#,
        r#"{"method":"turn/diff/updated","params":{"#,
        r#"{"method":"hook/completed","params":{"#,
    ] {
        script.step(|driver, out| driver.line(&long(missed), out));
    }
    assert!(matches!(
        &script.take()[..],
        [Event::Notice(_), Event::Notice(_)]
    ));
    for lost in [
        r#"{"method":"item/fileChange/requestApproval","id":4,"params":{"#,
        r#"{"method":"turn/completed","params":{"#,
        r#"{"id":3,"result":{"#,
        "{",
    ] {
        let mut script = working(Access::Review);
        script.step(|driver, out| driver.line(&long(lost), out));
        assert_eq!(script.end().cause, Cause::Protocol, "{lost}");
    }
}

#[test]
fn the_end_stops_the_turn_and_closes() {
    let mut script = working(Access::Review);
    script.tell(Command::End);
    assert_eq!(script.calls("turn/interrupt"), 1);
    assert!(script.closing);
    script.take();
    script.step(|driver, out| driver.closed("", out));
    assert_eq!(script.end().cause, Cause::Interrupted);
}
