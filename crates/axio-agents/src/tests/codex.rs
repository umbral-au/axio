//! Whole turns of Codex from made-up lines.

use serde_json::{Value, json};

use super::{Script, came, done, failed, no, prompt, setup};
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
pub(super) fn working(access: Access) -> Script {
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

fn command(id: &str, command: &str, status: &str) -> Value {
    json!({ "type": "commandExecution", "id": id, "command": command, "status": status })
}

fn asks_to_run(id: Value, params: Value) -> Value {
    let mut params = params;
    params["threadId"] = params.get("threadId").cloned().unwrap_or(json!("th"));
    json!({ "id": id, "method": "item/commandExecution/requestApproval", "params": params })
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

    let ls = step("c", Kind::Run, "Run a command", Some("ls -a"));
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
            Event::Step(ls.clone()),
            Event::StepOutput {
                id: "c".into(),
                delta: Raw::text("a.txt\n")
            },
            Event::Step(Step {
                status: Status::Done,
                output: Some(Raw::text("a.txt\n")),
                ..ls
            }),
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
fn a_command_is_asked_about_as_it_stands() {
    let mut script = working(Access::Review);
    for (params, title, action) in [
        (
            json!({ "command": "/bin/sh -lc 'make\ntest'", "reason": "To check", "itemId": "c",
                "turnId": "tu", "kind": "command", "cwd": "/work/app/sub", "commandActions": [] }),
            "Run a command",
            "/bin/sh -lc 'make\ntest'",
        ),
        (
            // What this does not know is shown and not passed over.
            json!({ "command": "ls", "cwd": "/work/app", "extraRights": { "write": ["/"] },
                "proposedExecpolicyAmendment": ["ls"], "nothing": null }),
            "Run a command",
            "ls\nextraRights: {\"write\":[\"/\"]}",
        ),
        (
            json!({ "command": "ls", "cwd": "/work/app", "environmentId": "far" }),
            "Run a command",
            "ls\nenvironmentId: far",
        ),
        (
            json!({ "command": "ls", "cwd": "/work/app", "environmentId": "local" }),
            "Run a command",
            "ls",
        ),
        (
            json!({ "networkApprovalContext": { "host": "a.example", "protocol": "https" } }),
            "Reach a.example",
            "\nnetworkApprovalContext: {\"host\":\"a.example\",\"protocol\":\"https\"}",
        ),
    ] {
        script.hear(asks_to_run(json!(7), params.clone()));
        let approval = script.approval();
        assert_eq!(approval.kind, Kind::Run);
        assert_eq!(approval.title.unfiltered(), title);
        assert_eq!(approval.action.unfiltered(), action);
        let given = |field: &str| params[field].as_str().map(Raw::text);
        assert_eq!(
            (approval.folder, approval.why),
            (given("cwd"), given("reason"))
        );
        assert!(!approval.reasons && approval.outside.is_empty() && approval.complete);
        script.approve(&approval.id, Answer::Allow);
        assert_eq!(
            script.sent(),
            [json!({ "id": 7, "result": { "decision": "accept" } })]
        );
    }
}

#[test]
fn a_second_question_says_that_it_was_tried() {
    let run = "item/commandExecution/requestApproval";
    let edit = "item/fileChange/requestApproval";
    for (method, more, tried) in [
        (run, json!({}), false),
        (
            run,
            json!({ "approvalId": null, "reason": "To check" }),
            false,
        ),
        // A command that only a person may allow has an id of its own.
        (run, json!({ "approvalId": "0b5a9c1e" }), false),
        (run, json!({ "approvalId": "sandbox-retry:0b5a9c1e" }), true),
        (
            run,
            json!({ "approvalId": "call-1", "kind": "writeStdin" }),
            false,
        ),
        (edit, json!({}), false),
        (edit, json!({ "reason": null }), false),
        (edit, json!({ "reason": "command failed; retry?" }), true),
    ] {
        let mut params = json!({ "threadId": "th", "turnId": "tu", "itemId": "i",
            "command": "ls", "cwd": "/work/app" });
        let fields = more.as_object().unwrap().clone();
        params.as_object_mut().unwrap().extend(fields);
        let mut script = working(Access::Alone);
        script.hear(json!({ "id": 7, "method": method, "params": params }));
        assert_eq!(script.approval().tried, tried, "{method} {more}");
    }
}

#[test]
fn a_change_of_files_is_asked_about_with_all_of_it() {
    let mut script = working(Access::Review);
    let item = json!({ "type": "fileChange", "id": "f", "status": "inProgress", "changes": [
        { "path": "/work/app/a", "kind": { "type": "add" }, "diff": "+one\n" },
        { "path": "/work/app/b", "kind": { "type": "update", "move_path": "/work/app/c" },
            "diff": "-x\n+y" }] });
    script.item("item/started", item.clone());
    let mut edits = step(
        "f",
        Kind::Edit,
        "Edit files",
        Some("/work/app/a, /work/app/b"),
    );
    assert_eq!(script.take(), [Event::Step(edits.clone())]);
    let ask = json!({ "id": "x", "method": "item/fileChange/requestApproval",
        "params": { "threadId": "th", "turnId": "tu", "itemId": "f", "extra": 1 } });
    script.hear(ask);
    let approval = script.approval();
    assert_eq!(
        (approval.kind, approval.step.as_deref()),
        (Kind::Edit, Some("f"))
    );
    assert_eq!(
        approval.action.unfiltered(),
        "add /work/app/a\n+one\n\n\nupdate, move_path: /work/app/c /work/app/b\n-x\n+y\n\
         extra: 1"
    );
    script.approve(&approval.id, no());
    assert_eq!(
        script.sent(),
        [json!({ "id": "x", "result": { "decision": "decline" } })]
    );
    // Codex reports that as declined or as failed.
    let mut over = item;
    over["status"] = "failed".into();
    script.item("item/completed", over.clone());
    edits.status = Status::Declined;
    assert_eq!(script.take(), [Event::Step(edits.clone())]);
    over["status"] = "completed".into();
    script.item("item/completed", over);
    let Some(Event::Step(changed)) = script.take().pop() else {
        panic!("no step")
    };
    let paths: Vec<&str> = changed
        .files
        .iter()
        .map(|it| it.path.unfiltered())
        .collect();
    assert_eq!(
        (changed.status, paths),
        (
            Status::Done,
            vec!["/work/app/a", "/work/app/b", "/work/app/c"]
        )
    );
}

#[test]
fn what_is_not_shown_whole_is_not_allowed_by_hand() {
    let tool = json!({ "codex_approval_kind": "mcp_tool_call", "tool_name": "draw" });
    for (ask, field, yes) in [
        (
            asks_to_run(json!(1), json!({ "reason": "Trust me" })),
            "decision",
            "accept",
        ),
        (
            // It does not say into which command.
            asks_to_run(json!(1), json!({ "command": "y\n", "kind": "writeStdin" })),
            "decision",
            "accept",
        ),
        (
            json!({ "id": 1, "method": "item/fileChange/requestApproval",
                "params": { "threadId": "th", "itemId": "unknown", "reason": "Trust me" } }),
            "decision",
            "accept",
        ),
        (
            json!({ "id": 1, "method": "item/fileChange/requestApproval" }),
            "decision",
            "accept",
        ),
        (
            json!({ "id": 1, "method": "mcpServer/elicitation/request",
                "params": { "threadId": "th", "serverName": "atlas", "_meta": tool } }),
            "action",
            "accept",
        ),
    ] {
        for (access, wanted) in [
            (Access::Review, "decline"),
            (Access::Alone, yes),
            (Access::Read, "decline"),
        ] {
            let mut script = working(access);
            script.hear(ask.clone());
            let approval = script.approval();
            assert!(!approval.complete && !approval.repeat, "{ask}");
            script.approve(&approval.id, Answer::Allow);
            assert_eq!(
                script.sent()[0]["result"][field],
                wanted,
                "{access:?} {ask}"
            );
        }
    }
}

#[test]
fn what_lasts_longer_than_one_action_is_declined_and_said() {
    let about = |more: Value| {
        let mut params = json!({ "threadId": "th", "turnId": "tu", "itemId": "f",
            "command": "ls", "cwd": "/work/app" });
        for (name, value) in more.as_object().unwrap() {
            params[name] = value.clone();
        }
        params
    };
    let decline = json!({ "decision": "decline" });
    let for_good = json!({ "acceptWithExecpolicyAmendment": { "execpolicy_amendment": ["ls"] } });
    for (method, params, wanted) in [
        (
            "item/fileChange/requestApproval",
            about(json!({ "grantRoot": "/work/app" })),
            decline.clone(),
        ),
        (
            "item/commandExecution/requestApproval",
            about(json!({ "availableDecisions": ["acceptForSession", for_good, "decline"] })),
            decline.clone(),
        ),
        (
            // Codex takes this no also where it offers only the one that
            // stops the turn.
            "item/commandExecution/requestApproval",
            about(json!({ "availableDecisions": ["acceptForSession", "cancel"] })),
            decline.clone(),
        ),
        (
            "item/permissions/requestApproval",
            about(json!({ "permissions": { "network": { "enabled": true } } })),
            json!({ "permissions": {}, "scope": "turn" }),
        ),
    ] {
        // Not even when nobody is asked.
        for access in [Access::Review, Access::Alone] {
            let mut script = working(access);
            script.hear(json!({ "id": 4, "method": method, "params": params }));
            assert!(matches!(&script.take()[..], [Event::Notice(_)]), "{method}");
            assert_eq!(script.sent(), [json!({ "id": 4, "result": wanted })]);
        }
    }
    // A plain yes among others is taken, and the turn goes on after a no.
    let mut script = working(Access::Review);
    let decisions = json!({ "command": "ls",
        "availableDecisions": ["accept", "acceptForSession", "cancel"] });
    for (answer, wanted) in [(Answer::Allow, "accept"), (no(), "decline")] {
        script.hear(asks_to_run(json!(4), decisions.clone()));
        let id = script.approval().id;
        script.approve(&id, answer);
        assert_eq!(script.sent()[0]["result"]["decision"], wanted);
    }
}

#[cfg(unix)]
#[test]
fn a_yes_is_remembered_only_for_a_whole_command_inside() {
    let mut script = working(Access::Alone);
    let mut repeats = |params: Value| {
        script.hear(asks_to_run(json!(4), params));
        let approval = script.approval();
        script.approve(&approval.id, no());
        assert!(!approval.repeat || approval.outside.is_empty());
        approval.repeat
    };
    for command in [
        "make test",
        "/bin/zsh -lc 'make test | tail -1'",
        "/bin/bash -c 'make test'",
    ] {
        let whole = json!({ "command": command, "cwd": "/work/app/sub", "kind": "command",
            "reason": "To check" });
        assert!(repeats(whole), "{command}");
    }
    for part in [
        json!({ "command": "make" }),
        json!({ "command": "make", "cwd": "/work" }),
        json!({ "command": "", "cwd": "/work/app" }),
        json!({ "command": "cat /etc/hosts", "cwd": "/work/app" }),
        json!({ "command": "/bin/zsh -lc 'cat ../a'", "cwd": "/work/app" }),
        json!({ "command": "make", "cwd": "/work/app", "extraRights": "all" }),
        json!({ "command": "make", "cwd": "/work/app", "environmentId": "far" }),
        json!({ "command": "make", "cwd": "/work/app",
            "networkApprovalContext": { "host": "a.example" } }),
        json!({ "command": "y", "cwd": "/work/app", "kind": "writeStdin" }),
        // Nobody said who this is.
        json!({ "command": "make", "cwd": "/work/app", "threadId": "stranger" }),
    ] {
        assert!(!repeats(part.clone()), "{part}");
    }
}

#[test]
fn a_yes_is_remembered_only_for_what_reads_as_it_is() {
    let mut script = working(Access::Review);
    for (id, (command, folder, repeat)) in [
        ("ls", "/work/app/a", true),
        ("ls", "/work/app/a\u{200b}", false),
        ("ls", "/work/app/a\\u{200b}", false),
        ("ls \u{200b}a", "/work/app", false),
        ("ls a", "/work/app", true),
        ("ls\u{a0}a", "/work/app", false),
        ("\tls a", "/work/app", false),
        ("ls a", "/work/app/a\u{a0}b", false),
        ("ls a", "/work/app/a\nb", false),
    ]
    .into_iter()
    .enumerate()
    {
        let params = json!({ "command": command, "cwd": folder });
        script.hear(asks_to_run(json!(id), params));
        let asked = script.approval();
        assert_eq!((asked.complete, asked.repeat), (true, repeat), "{folder}");
    }
}

#[test]
fn a_change_that_changes_is_asked_about_again() {
    let mut script = working(Access::Review);
    let item = |diff: &str| {
        json!({ "type": "fileChange", "id": "f", "status": "inProgress", "changes": [
            { "path": "/work/app/a", "kind": { "type": "update" }, "diff": diff }] })
    };
    script.item("item/started", item("+one"));
    script.take();
    script.hear(
        json!({ "id": "x", "method": "item/fileChange/requestApproval",
        "params": { "threadId": "th", "turnId": "tu", "itemId": "f" } }),
    );
    let first = script.approval();
    let update = |diff: &str| {
        json!({ "threadId": "th", "turnId": "tu", "itemId": "f",
            "changes": item(diff)["changes"] })
    };
    script.notes("item/fileChange/patchUpdated", update("+one"));
    assert!(script.take().is_empty(), "it is the same");
    script.notes("item/fileChange/patchUpdated", update("+two"));
    let events = script.take();
    let [Event::Withdrawn { id }, Event::Approval(second)] = &events[..] else {
        panic!("{events:?}")
    };
    assert_eq!(*id, first.id);
    assert_eq!(second.action.unfiltered(), "update /work/app/a\n+two");
    script.approve(&first.id, Answer::Allow);
    assert!(script.sent().is_empty());
    script.approve(&second.id, Answer::Allow);
    assert_eq!(
        script.sent(),
        [json!({ "id": "x", "result": { "decision": "accept" } })]
    );
}

#[test]
fn a_change_shows_its_paths_as_one_line_each() {
    let mut script = working(Access::Review);
    let kind = json!({ "type": "update", "move_path": "/work/app/b\nc" });
    let changes = json!([
        { "path": "/work/app/a\n+x", "kind": kind, "diff": "@@\n-\tone\n+\ttwo\tthree" },
        { "path": "/work/app/d", "kind": { "type": "delete" }, "diff": "" }]);
    script.item(
        "item/started",
        json!({ "type": "fileChange", "id": "f", "changes": changes }),
    );
    script.take();
    script.hear(
        json!({ "id": 1, "method": "item/fileChange/requestApproval",
        "params": { "threadId": "th", "itemId": "f", "news": "x\ty" } }),
    );
    assert_eq!(
        script.approval().action.unfiltered(),
        "update, move_path: /work/app/b\\u{a}c /work/app/a\\u{a}+x\n\
         @@\n-\tone\n+\ttwo\\u{9}three\n\n\
         delete /work/app/d\n\nnews: x\\u{9}y"
    );
}

#[cfg(unix)]
#[test]
fn a_change_ends_with_the_files_it_changed() {
    let mut script = working(Access::Review);
    let change = |path: &str| json!([{ "path": path, "kind": { "type": "update" }, "diff": "" }]);
    let item = |path: &str, status: &str| json!({ "type": "fileChange", "id": "f", "changes": change(path), "status": status });
    script.item("item/started", item("/work/app/a", "inProgress"));
    script.notes(
        "item/fileChange/patchUpdated",
        json!({ "threadId": "th", "itemId": "f", "changes": change("/work/b") }),
    );
    script.take();
    script.item("item/completed", item("/work/b", "completed"));
    let changed = Step {
        outside: vec![Raw::line("/work/b")],
        status: Status::Done,
        files: vec![File {
            path: Raw::line("/work/b"),
            outside: true,
        }],
        ..step("f", Kind::Edit, "Edit files", Some("/work/b"))
    };
    assert_eq!(script.take(), [Event::Step(changed)]);
}

#[test]
fn a_file_that_moves_out_of_the_folder_is_marked() {
    let mut script = working(Access::Review);
    let changes = json!([{ "path": "/work/app/a", "diff": "",
        "kind": { "type": "update", "move_path": "/work/b" } }]);
    script.item(
        "item/started",
        json!({ "type": "fileChange", "id": "f", "changes": changes }),
    );
    let place = [Raw::line("/work/b")];
    assert!(matches!(&script.take()[..], [Event::Step(it)] if it.outside == place));
    script.hear(
        json!({ "id": 1, "method": "item/fileChange/requestApproval",
        "params": { "threadId": "th", "itemId": "f" } }),
    );
    assert_eq!(script.approval().outside, place);
    script.item(
        "item/completed",
        json!({ "type": "fileChange", "id": "f", "status": "completed", "changes": changes }),
    );
    let Some(Event::Step(moved)) = script.take().pop() else {
        panic!("no step")
    };
    // Both names changed, and each has its own mark.
    let files = [("/work/app/a", false), ("/work/b", true)].map(|(path, outside)| File {
        path: Raw::line(path),
        outside,
    });
    assert_eq!(moved.files, files);
}

#[cfg(unix)]
#[test]
fn a_command_that_leads_out_says_where() {
    let mut script = working(Access::Review);
    for (text, folder, wanted) in [
        ("make", "/work/app/sub", &[][..]),
        ("make", "/work", &["/work"]),
        (
            "/bin/zsh -lc 'cat ../a /etc/hosts'",
            "/work/app",
            &["../a", "/etc/hosts"],
        ),
        ("curl https://a.example/b", "/work/app", &[]),
        // The shell is not what the command is about.
        ("/bin/bash -c 'cat a'", "/work/app", &[]),
    ] {
        let wanted: Vec<Raw> = wanted.iter().map(|it| Raw::line(it)).collect();
        let mut ran = command("c", text, "inProgress");
        ran["cwd"] = folder.into();
        script.item("item/started", ran.clone());
        assert!(matches!(&script.take()[..], [Event::Step(it)] if it.outside == wanted));
        script.hear(asks_to_run(
            json!(1),
            json!({ "command": text, "cwd": folder, "itemId": "c" }),
        ));
        let approval = script.approval();
        assert_eq!(approval.outside, wanted, "{text}");
        script.approve(&approval.id, no());
        script.item("item/completed", ran);
        script.take();
    }
}

#[test]
fn a_tool_of_a_server_is_allowed_once_or_not() {
    let mut script = working(Access::Review);
    let ask = |id: u64| {
        json!({ "id": id, "method": "mcpServer/elicitation/request", "params": {
            "threadId": "th", "serverName": "atlas", "message": "Allow draw?",
            "_meta": { "codex_approval_kind": "mcp_tool_call", "tool_name": "draw",
                "tool_params": { "to": "moon" }, "persist": ["session", "always"] } } })
    };
    for (id, answer, action) in [(1, Answer::Allow, "accept"), (2, no(), "decline")] {
        script.hear(ask(id));
        let approval = script.approval();
        assert_eq!(approval.title.unfiltered(), "Use draw from atlas");
        assert!(approval.complete && !approval.repeat);
        assert_eq!(
            approval.action.unfiltered(),
            "atlas: draw\n{\n  \"to\": \"moon\"\n}\n\nAllow draw?"
        );
        script.approve(&approval.id, answer);
        assert_eq!(
            script.sent(),
            [json!({ "id": id, "result": { "action": action } })]
        );
    }
    // A form is something else.
    let mut form = ask(3);
    form["params"]["_meta"] = Value::Null;
    script.hear(form);
    assert!(matches!(&script.take()[..], [Event::Notice(_)]));
    assert_eq!(
        script.sent(),
        [json!({ "id": 3, "result": { "action": "decline" } })]
    );
}

#[test]
fn two_requests_wait_and_one_is_withdrawn() {
    let mut script = working(Access::Review);
    // The same number and text are two ids.
    script.hear(asks_to_run(json!(7), json!({ "command": "one" })));
    let one = script.approval();
    script.hear(asks_to_run(json!("7"), json!({ "command": "two" })));
    let two = script.approval();
    script.hear(asks_to_run(json!(7), json!({ "command": "one" })));
    assert!(script.take().is_empty(), "the same again is nothing new");
    script.hear(asks_to_run(json!(7), json!({ "command": "rm -r a" })));
    let events = script.take();
    let [Event::Withdrawn { id }, Event::Approval(changed)] = &events[..] else {
        panic!("{events:?}")
    };
    assert_eq!(*id, one.id);
    script.approve(&one.id, Answer::Allow);
    assert!(script.sent().is_empty());
    script.approve(&two.id, Answer::Allow);
    assert_eq!(
        script.sent(),
        [json!({ "id": "7", "result": { "decision": "accept" } })]
    );
    script.notes(
        "serverRequest/resolved",
        json!({ "threadId": "th", "requestId": 7 }),
    );
    let id = changed.id.clone();
    assert_eq!(script.take(), [Event::Withdrawn { id }]);
    script.approve(&changed.id, Answer::Allow);
    script.approve(&two.id, Answer::Allow);
    assert!(script.sent().is_empty());
}

#[test]
fn reading_goes_on_while_a_request_waits() {
    let mut script = working(Access::Review);
    script.hear(asks_to_run(json!(7), json!({ "command": "make" })));
    let asked = script.approval();
    let place = json!({ "threadId": "th", "itemId": "a", "delta": "Meanwhile" });
    script.notes("item/agentMessage/delta", place);
    script.item("item/started", command("c", "ls", "inProgress"));
    script.item("item/completed", command("c", "ls", "completed"));
    let events = script.take();
    assert_eq!(events.len(), 3, "{events:?}");
    let gone = |event: &Event| matches!(event, Event::Withdrawn { .. });
    assert!(!events.iter().any(gone));
    script.approve(&asked.id, Answer::Allow);
    assert_eq!(
        script.sent(),
        [json!({ "id": 7, "result": { "decision": "accept" } })]
    );
}

#[test]
fn nothing_is_allowed_when_reading() {
    let mut script = working(Access::Read);
    script.hear(asks_to_run(json!(7), json!({ "command": "ls" })));
    let id = script.approval().id;
    script.approve(&id, Answer::Allow);
    assert_eq!(
        script.sent(),
        [json!({ "id": 7, "result": { "decision": "decline" } })]
    );
}

#[test]
fn questions_are_answered_by_option_and_by_words() {
    let mut script = working(Access::Review);
    let ask = |questions: Value| {
        json!({ "id": 5, "method": "item/tool/requestUserInput",
            "params": { "threadId": "th", "questions": questions } })
    };
    let questions = json!([
        { "id": "q1", "header": "Pick", "question": "Which?", "options": [
            { "label": "Red", "description": "Warm" }, { "label": "Blue", "description": "" }] },
        { "id": "q2", "question": "Why?", "options": null }]);
    let mut open = questions.clone();
    open[0]["isOther"] = true.into();
    let asked = |script: &mut Script| match script.take().pop() {
        Some(Event::Questions(asked)) => asked,
        other => panic!("{other:?}"),
    };
    script.hear(ask(questions.clone()));
    let first = asked(&mut script);
    assert_eq!(first.questions[0].options[1].label.unfiltered(), "Blue");
    // Its own words only where Codex takes them.
    let free =
        |asked: &Questions| -> Vec<bool> { asked.questions.iter().map(|it| it.free).collect() };
    assert_eq!(free(&first), [false, true]);
    let words = |options: &[usize], text: Option<&str>| Reply {
        options: options.into(),
        text: text.map(Into::into),
    };
    script.tell(Command::Reply {
        id: first.id,
        replies: Some(vec![words(&[1], None), words(&[9], Some("Because"))]),
    });
    let answers = json!({ "q1": { "answers": ["Blue"] }, "q2": { "answers": ["Because"] } });
    assert_eq!(
        script.sent(),
        [json!({ "id": 5, "result": { "answers": answers } })]
    );

    let nothing = [json!({ "id": 5, "result": { "answers": {} } })];
    script.hear(ask(open));
    let wide = asked(&mut script);
    assert_eq!(free(&wide), [true, true]);
    let id = wide.id;
    script.tell(Command::Reply { id, replies: None });
    assert_eq!(script.sent(), nothing);
    script.hear(ask(questions));
    let id = asked(&mut script).id;
    script.approve(&id, Answer::Allow);
    assert_eq!(script.sent(), nothing);
    for wrong in [
        json!([]),
        json!(null),
        json!([{ "id": "q" }]),
        json!(vec![
            json!({ "id": "q", "question": "Why?" });
            QUESTION_LIMIT + 1
        ]),
        // A secret would be stored with the chat.
        json!([{ "id": "q", "question": "Your key?", "isSecret": true }]),
    ] {
        script.hear(ask(wrong));
        assert!(matches!(&script.take()[..], [Event::Notice(_)]));
        assert_eq!(script.sent(), nothing);
    }
}

#[test]
fn a_reply_allows_nothing() {
    let mut script = working(Access::Review);
    script.hear(asks_to_run(json!(7), json!({ "command": "ls" })));
    let id = script.approval().id;
    let replies = Some(vec![Reply::default()]);
    script.tell(Command::Reply { id, replies });
    assert_eq!(
        script.sent(),
        [json!({ "id": 7, "result": { "decision": "decline" } })]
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
    script.item("item/started", command("c", "make", "inProgress"));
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
            "item/started",
            json!({ "item": command("d", "ls", "inProgress") }),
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
    // Nobody is there any more to say yes for it.
    let late = json!({ "command": "ls", "turnId": "tu" });
    script.sent();
    script.hear(asks_to_run(json!(7), late));
    assert!(matches!(&script.take()[..], [Event::Notice(_)]));
    assert_eq!(script.sent()[0]["result"]["decision"], "decline");
    // A step it began still ends.
    script.item("item/completed", command("c", "make", "completed"));
    assert!(matches!(&script.take()[..], [Event::Step(it)] if it.status == Status::Done));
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

fn hook(id: &str, status: &str, entries: Value) -> Value {
    json!({ "id": id, "eventName": "preToolUse", "handlerType": "command",
        "sourcePath": "/work/app/hooks.json", "startedAt": 100, "status": status,
        "entries": entries })
}

#[test]
fn a_hook_is_a_step_of_its_own_every_time() {
    let mut script = working(Access::Review);
    let about = |thread: &str, turn: Value, run: Value| json!({ "threadId": thread, "turnId": turn, "run": run });
    let run = |status: &str, entries: Value| about("th", json!("tu"), hook("h", status, entries));
    let steps = |script: &mut Script| -> Vec<Step> {
        let events = script.take().into_iter();
        let steps = events.map(|event| match event {
            Event::Step(step) => step,
            other => panic!("{other:?}"),
        });
        steps.collect()
    };
    // Two of the same run at once, and their ids are the same too.
    script.notes("hook/started", run("running", json!([])));
    script.notes("hook/started", run("running", json!([])));
    let begun = steps(&mut script);
    let target = Some("preToolUse, /work/app/hooks.json");
    for one in &begun {
        assert_eq!(*one, step(&one.id, Kind::Run, "Run a hook", target));
    }
    assert_ne!(begun[0].id, begun[1].id);
    script.notes("hook/completed", run("completed", json!([])));
    let no = json!([{ "kind": "error", "text": "No" }, { "kind": "stop", "text": "Stop" }]);
    script.notes("hook/completed", run("failed", no));
    let ended = steps(&mut script);
    assert_eq!(
        (&ended[0].id, ended[0].status),
        (&begun[0].id, Status::Done)
    );
    assert_eq!(
        (&ended[1].id, ended[1].status),
        (&begun[1].id, Status::Failed)
    );
    assert_eq!(ended[1].output, Some(Raw::text("No\nStop")));

    // One whose beginning was missed still shows.
    script.notes("hook/completed", run("completed", json!([])));
    let alone = steps(&mut script);
    assert_eq!(alone.len(), 2);
    assert_eq!(alone[1].status, Status::Done);
    assert_ne!(alone[0].id, begun[1].id);

    // It runs outside of any turn too, for a helper, and past its turn.
    let mut other = hook("s", "running", json!([]));
    other["handlerType"] = "prompt".into();
    script.notes("hook/started", about("h", Value::Null, other));
    let helped = steps(&mut script).remove(0);
    assert_eq!(helped.kind, Kind::Other);
    assert_eq!(helped.from.unwrap().id, "h");
    script.notes("hook/started", run("running", json!([])));
    script.take();
    script.ends("completed", Value::Null);
    script.take();
    script.notes("hook/completed", run("completed", json!([])));
    assert_eq!(steps(&mut script).len(), 1);
}

#[test]
fn runs_of_one_hook_end_in_any_order() {
    // The announced starts, and which of them each start of an end means.
    for (starts, ends) in [
        (vec![100, 105], vec![(105, 1), (100, 0)]),
        (vec![100, 105], vec![(100, 0), (105, 1)]),
        // Codex takes the time again when the hook really starts.
        (vec![100, 105], vec![(106, 1), (101, 0)]),
        (vec![100, 100, 105], vec![(100, 0), (106, 2), (100, 1)]),
        // An end that fits none of them still ends one.
        (vec![100, 105], vec![(90, 0), (90, 1)]),
    ] {
        let mut script = working(Access::Review);
        let mut tell = |method: &str, state: &str, at: u64| {
            let mut run = hook("h", state, json!([]));
            run["startedAt"] = at.into();
            script.notes(method, json!({ "threadId": "th", "run": run }));
            match &script.take()[..] {
                [Event::Step(step)] => step.id.clone(),
                other => panic!("{other:?}"),
            }
        };
        let mut ids = Vec::new();
        for at in &starts {
            ids.push(tell("hook/started", "running", *at));
        }
        for (at, which) in ends {
            let ended = tell("hook/completed", "completed", at);
            assert_eq!(ended, ids[which], "{at} of {starts:?}");
        }
    }
}

#[test]
fn a_helper_runs_a_hook_of_its_own() {
    let mut script = working(Access::Review);
    let mut tell = |method: &str, thread: &str, state: &str| {
        let run = hook("h", state, json!([]));
        script.notes(method, json!({ "threadId": thread, "run": run }));
        match &script.take()[..] {
            [Event::Step(step)] => step.id.clone(),
            other => panic!("{other:?}"),
        }
    };
    let own = tell("hook/started", "th", "running");
    let helped = tell("hook/started", "helper", "running");
    assert_eq!(tell("hook/completed", "helper", "completed"), helped);
    assert_eq!(tell("hook/completed", "th", "completed"), own);
}

#[test]
fn a_hook_says_what_it_decided() {
    let mut script = working(Access::Review);
    let target = Some("preToolUse, /work/app/hooks.json");
    let why = json!([{ "kind": "feedback", "text": "Not here" }]);
    for (state, entries, status, title) in [
        ("completed", why.clone(), Status::Done, "Run a hook"),
        ("failed", why.clone(), Status::Failed, "Run a hook"),
        (
            "blocked",
            why.clone(),
            Status::Declined,
            "Blocked by a hook",
        ),
        ("stopped", why, Status::Declined, "Stopped by a hook"),
        // It need not give a reason.
        ("blocked", json!([]), Status::Declined, "Blocked by a hook"),
        // Nobody knows that this one went well.
        ("news", json!([]), Status::Failed, "Run a hook"),
    ] {
        let output = entries[0]["text"].as_str().map(Raw::text);
        for (method, state) in [("hook/started", "running"), ("hook/completed", state)] {
            let run = hook("h", state, entries.clone());
            script.notes(method, json!({ "threadId": "th", "run": run }));
        }
        let events = script.take();
        let [Event::Step(began), Event::Step(ended)] = &events[..] else {
            panic!("{events:?}")
        };
        assert_eq!(*began, step(&began.id, Kind::Run, "Run a hook", target));
        let wanted = Step {
            status,
            output,
            ..step(&began.id, Kind::Run, title, target)
        };
        assert_eq!(*ended, wanted, "{state}");
    }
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
fn helpers_work_and_ask_beside_the_reply() {
    let mut script = working(Access::Review);
    let work = |title: &str, running| {
        Event::Background(Work {
            id: "h".into(),
            title: Raw::line(title),
            running,
        })
    };
    let turn =
        |id: &str, status: &str| json!({ "threadId": "h", "turn": { "id": id, "status": status } });
    // It can be at work before it was said what for.
    script.notes("turn/started", turn("ht", "inProgress"));
    assert_eq!(script.take(), [work("Work without a name", true)]);
    script.item(
        "item/completed",
        json!({ "type": "collabAgentToolCall", "id": "s",
        "tool": "spawnAgent", "status": "completed", "receiverThreadIds": ["h"],
        "prompt": "Look around\nquickly" }),
    );
    let sent = step("s", Kind::Other, "Send a helper", Some("Look around"));
    assert_eq!(
        script.take(),
        [
            work("Look around", true),
            Event::Step(sent.clone()),
            Event::Step(Step {
                status: Status::Done,
                ..sent
            })
        ]
    );
    let helper = Helper {
        id: "h".into(),
        parent: None,
        name: Some(Raw::line("Look around")),
    };
    for (method, params) in [
        (
            "item/agentMessage/delta",
            json!({ "itemId": "x", "delta": "inner" }),
        ),
        (
            "item/reasoning/summaryTextDelta",
            json!({ "itemId": "x", "delta": "inner" }),
        ),
        (
            "item/completed",
            json!({ "item": { "type": "agentMessage", "id": "x", "text": "inner" } }),
        ),
        (
            "turn/plan/updated",
            json!({ "plan": [{ "step": "inner" }] }),
        ),
        (
            "thread/tokenUsage/updated",
            json!({ "tokenUsage": { "last": { "totalTokens": 5 } } }),
        ),
        (
            "error",
            json!({ "error": { "message": "inner" }, "willRetry": true }),
        ),
    ] {
        let mut params = params;
        params["threadId"] = "h".into();
        script.notes(method, params);
        assert!(script.take().is_empty(), "{method}");
    }
    let ran = command("hc", "ls", "inProgress");
    script.notes("item/started", json!({ "threadId": "h", "item": ran }));
    let mut ls = step("h:hc", Kind::Run, "Run a command", Some("ls"));
    ls.from = Some(helper.clone());
    assert_eq!(script.take(), [Event::Step(ls)]);

    script.hear(asks_to_run(
        json!(7),
        json!({ "threadId": "h", "command": "ls" }),
    ));
    let approval = script.approval();
    assert_eq!(approval.from, Some(helper));
    // One that a helper sent says whom it works for.
    let deeper = json!({ "type": "collabAgentToolCall", "id": "s2", "tool": "spawnAgent",
        "status": "completed", "senderThreadId": "h", "receiverThreadIds": ["h2"],
        "prompt": "Look closer" });
    script.notes("item/completed", json!({ "threadId": "h", "item": deeper }));
    let ran = command("h2c", "ls", "inProgress");
    script.notes("item/started", json!({ "threadId": "h2", "item": ran }));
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
    // It goes on after the turn, and so does its request.
    script.ends("completed", Value::Null);
    assert_eq!(script.take(), [done(Cause::Completed)]);
    script.approve(&approval.id, Answer::Allow);
    assert_eq!(script.sent()[0]["result"]["decision"], "accept");
    script.notes("turn/completed", turn("ht", "completed"));
    script.notes("thread/closed", json!({ "threadId": "h" }));
    assert_eq!(script.take(), [work("Look around", false)]);
    // The agent goes on by itself with what it was told.
    for method in ["turn/started", "turn/completed"] {
        let turn = json!({ "id": "t2", "status": "completed" });
        script.notes(method, json!({ "threadId": "th", "turn": turn }));
    }
    assert_eq!(script.take(), [Event::TurnStarted, done(Cause::Completed)]);
}

#[test]
fn a_question_goes_with_the_helper_that_asked() {
    for method in ["turn/completed", "thread/closed"] {
        let mut script = working(Access::Review);
        let mut ids = Vec::new();
        for (id, thread) in [(7, "h"), (8, "k")] {
            script.hear(asks_to_run(
                json!(id),
                json!({ "threadId": thread, "command": "ls" }),
            ));
            ids.push(script.approval().id);
        }
        let turn = json!({ "id": "ht", "status": "interrupted" });
        script.notes(method, json!({ "threadId": "h", "turn": turn }));
        let gone = Event::Withdrawn { id: ids[0].clone() };
        assert_eq!(script.take(), [gone], "{method}");
        script.approve(&ids[0], Answer::Allow);
        assert!(script.sent().is_empty());
        // The other helper still waits for its answer.
        script.approve(&ids[1], Answer::Allow);
        assert_eq!(script.sent()[0]["id"], 8);
    }
}

#[test]
fn two_helpers_can_use_the_same_id_for_an_item() {
    let mut script = working(Access::Review);
    let about = |thread: &str, path: &str, status: &str| {
        let changes = json!([{ "path": path, "kind": "update", "diff": "+one" }]);
        json!({ "threadId": thread, "item": { "type": "fileChange", "id": "f",
            "status": status, "changes": changes } })
    };
    let mut asked = Vec::new();
    for (id, thread, path) in [(1, "h", "/work/app/a"), (2, "k", "/work/app/b")] {
        script.notes("item/started", about(thread, path, "inProgress"));
        let events = script.take();
        let [Event::Step(step)] = &events[..] else {
            panic!("{events:?}")
        };
        let params = json!({ "threadId": thread, "itemId": "f" });
        script.hear(
            json!({ "id": id, "method": "item/fileChange/requestApproval", "params": params }),
        );
        let approval = script.approval();
        assert_eq!(approval.action.unfiltered(), format!("update {path}\n+one"));
        assert_eq!(approval.step.as_ref(), Some(&step.id));
        asked.push((approval.id, step.id.clone()));
    }
    assert_ne!(asked[0].1, asked[1].1);
    // A no to one is none to the other, and each step has its own end.
    script.approve(&asked[1].0, no());
    script.approve(&asked[0].0, Answer::Allow);
    let decided = |id: u64, how: &str| json!({ "id": id, "result": { "decision": how } });
    assert_eq!(script.sent(), [decided(2, "decline"), decided(1, "accept")]);
    for (at, thread, status, wanted) in [
        (0, "h", "completed", Status::Done),
        (1, "k", "failed", Status::Declined),
    ] {
        script.notes("item/completed", about(thread, "/work/app/c", status));
        let events = script.take();
        let [Event::Step(step)] = &events[..] else {
            panic!("{events:?}")
        };
        assert_eq!((&step.id, step.status), (&asked[at].1, wanted));
    }
}

#[test]
fn the_turns_of_a_helper_are_told_apart() {
    let mut script = working(Access::Review);
    let turn = |id: &str| json!({ "threadId": "h", "turn": { "id": id } });
    let ask = |id: u64, turn: &str| {
        let params = json!({ "threadId": "h", "turnId": turn, "command": "ls" });
        asks_to_run(json!(id), params)
    };
    let decided = |id: u64, how: &str| json!({ "id": id, "result": { "decision": how } });
    script.notes("turn/started", turn("t1"));
    script.hear(ask(1, "t1"));
    let first = script.approval();
    // The end of a turn can come after the start of the next one.
    script.notes("turn/started", turn("t2"));
    assert_eq!(script.take(), [Event::Withdrawn { id: first.id }]);
    script.hear(ask(2, "t2"));
    let second = script.approval();
    script.notes("turn/completed", turn("t1"));
    assert!(script.take().is_empty());
    // So can a request of it.
    script.hear(ask(3, "t1"));
    assert!(matches!(&script.take()[..], [Event::Notice(_)]));
    script.approve(&second.id, Answer::Allow);
    assert_eq!(script.sent(), [decided(3, "decline"), decided(2, "accept")]);
    script.notes("turn/completed", turn("t2"));
    script.take();
    script.hear(ask(4, "t2"));
    assert!(matches!(&script.take()[..], [Event::Notice(_)]));
    assert_eq!(script.sent(), [decided(4, "decline")]);
    // It can still go on.
    script.notes("turn/started", turn("t3"));
    script.hear(ask(5, "t3"));
    let last = script.approval();
    script.approve(&last.id, Answer::Allow);
    assert_eq!(script.sent(), [decided(5, "accept")]);
}

#[test]
fn a_request_that_is_refused_at_once_ends_the_one_with_its_id() {
    let nothing = json!({ "threadId": "th", "questions": [] });
    for (method, params) in [
        ("item/tool/requestUserInput", nothing),
        (
            "item/permissions/requestApproval",
            json!({ "threadId": "th" }),
        ),
        ("item/news/requestApproval", json!({ "threadId": "th" })),
    ] {
        let mut script = working(Access::Review);
        script.hear(asks_to_run(json!(7), json!({ "command": "ls" })));
        let old = script.approval().id;
        script.hear(json!({ "id": 7, "method": method, "params": params }));
        let gone = Event::Withdrawn { id: old.clone() };
        assert_eq!(script.take()[0], gone, "{method}");
        assert_eq!(script.sent().len(), 1);
        script.approve(&old, Answer::Allow);
        assert!(script.sent().is_empty(), "{method}");
    }
}

#[test]
fn newer_helpers_have_names() {
    let mut script = working(Access::Review);
    let item = json!({ "type": "subAgentActivity", "id": "s", "kind": "started",
        "agentThreadId": "h", "agentPath": "/root/scout" });
    script.item("item/started", item.clone());
    let sent = step("s", Kind::Other, "Send a helper", Some("scout"));
    assert_eq!(script.take(), [Event::Step(sent.clone())]);
    script.notes(
        "turn/started",
        json!({ "threadId": "h", "turn": { "id": "ht" } }),
    );
    let events = script.take();
    assert!(matches!(&events[..], [Event::Background(it)] if it.title.unfiltered() == "scout"));
    let mut over = item;
    over["kind"] = "completed".into();
    script.item("item/completed", over);
    let sent = Step {
        status: Status::Done,
        ..sent
    };
    assert_eq!(script.take(), [Event::Step(sent)]);
    script.step(|driver, out| driver.closed("gone", out));
    assert_eq!(
        script.take(),
        [
            Event::Background(Work {
                id: "h".into(),
                title: Raw::line("scout"),
                running: false
            }),
            Event::TurnEnded(failed(Cause::Crashed, "gone"))
        ]
    );
}

#[test]
fn every_step_with_a_helper_ends() {
    let mut script = working(Access::Review);
    let activity = |id: &str, kind: &str| {
        json!({ "type": "subAgentActivity", "id": id, "kind": kind,
            "agentThreadId": "h", "agentPath": "/root/scout" })
    };
    // Each is told of twice, and all but the end of the helper is a step.
    for (kind, title) in [
        ("started", "Send a helper"),
        ("interacted", "Work with helpers"),
        ("interrupted", "Stop a helper"),
    ] {
        script.item("item/started", activity(kind, kind));
        script.item("item/completed", activity(kind, kind));
        let begun = step(kind, Kind::Other, title, Some("scout"));
        let ended = Step {
            status: Status::Done,
            ..begun.clone()
        };
        assert_eq!(script.take(), [Event::Step(begun), Event::Step(ended)]);
    }
    // It ends by itself, which its own turn says.
    let turn = json!({ "threadId": "h", "turn": { "id": "ht", "status": "completed" } });
    script.notes("turn/started", turn.clone());
    script.take();
    script.notes("turn/completed", turn);
    script.item("item/started", activity("end", "completed"));
    script.item("item/completed", activity("end", "completed"));
    let events = script.take();
    assert!(
        matches!(&events[..], [Event::Background(it)] if !it.running),
        "{events:?}"
    );
}

#[test]
fn steps_are_told_by_what_they_do() {
    let mut script = working(Access::Review);
    let ran = |command: &str, actions: Value| {
        json!({ "type": "commandExecution", "id": "x", "command": command, "status": "completed",
            "commandActions": actions })
    };
    let read = json!({ "type": "read" });
    let look = json!({ "type": "listFiles" });
    let other = json!({ "type": "unknown" });
    for (item, kind, target) in [
        (ran("cat a", json!([read])), Kind::Read, Some("cat a")),
        (
            ran("ls && cat a", json!([look, read])),
            Kind::Search,
            Some("ls && cat a"),
        ),
        // One part that is not known makes it more than reading.
        (
            ran("cat a && rm a", json!([read, other])),
            Kind::Run,
            Some("cat a && rm a"),
        ),
        (ran("x", json!([])), Kind::Run, Some("x")),
        (
            ran("/bin/bash -lc \"echo 'a'\"", Value::Null),
            Kind::Run,
            Some("echo 'a'"),
        ),
        (
            ran("run me -lc 'x'", Value::Null),
            Kind::Run,
            Some("run me -lc 'x'"),
        ),
        (ran("sh -lc '", Value::Null), Kind::Run, Some("'")),
        (
            json!({ "type": "webSearch", "id": "x", "query": "tides" }),
            Kind::Web,
            Some("tides"),
        ),
        (
            json!({ "type": "mcpToolCall", "id": "x", "server": "atlas", "tool": "draw",
            "result": { "content": [{ "text": "a map" }] } }),
            Kind::Other,
            None,
        ),
        (
            json!({ "type": "imageView", "id": "x", "path": "/work/app/a.png" }),
            Kind::Read,
            Some("/work/app/a.png"),
        ),
        (
            json!({ "type": "imageGeneration", "id": "x", "status": "completed",
                "savedPath": "/work/app/b.png" }),
            Kind::Other,
            Some("/work/app/b.png"),
        ),
    ] {
        script.item("item/completed", item.clone());
        let events = script.take();
        let [Event::Step(began), Event::Step(ended)] = &events[..] else {
            panic!("{events:?}")
        };
        assert_eq!(
            (began.status, ended.status),
            (Status::Running, Status::Done)
        );
        assert_eq!(
            (ended.kind, ended.target.as_ref().map(Raw::unfiltered)),
            (kind, target),
            "{item}"
        );
    }
}

#[test]
fn endless_output_is_cut_as_it_comes_and_at_the_end() {
    let mut script = working(Access::Review);
    script.item("item/started", command("c", "yes", "inProgress"));
    let line = "y".repeat(999) + "\n";
    for _ in 0..200 {
        script.notes(
            "item/commandExecution/outputDelta",
            json!({ "threadId": "th", "itemId": "c", "delta": line }),
        );
    }
    let events = script.take();
    let passed: usize = events
        .iter()
        .map(|event| match event {
            Event::StepOutput { delta, .. } => delta.unfiltered().len(),
            _ => 0,
        })
        .sum();
    assert!(
        passed <= OUTPUT_LIMIT && passed > OUTPUT_LIMIT - 1000,
        "{passed}"
    );
    let mut over = command("c", "yes", "completed");
    over["aggregatedOutput"] = line.repeat(200).into();
    script.item("item/completed", over);
    let Some(Event::Step(ended)) = script.take().pop() else {
        panic!("no step")
    };
    assert!(ended.output.unwrap().unfiltered().len() <= OUTPUT_LIMIT);
    assert!(ended.omitted > 200_000 - OUTPUT_LIMIT - 2000);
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
fn the_end_declines_what_is_open_and_closes() {
    let mut script = working(Access::Review);
    script.hear(asks_to_run(json!(7), json!({ "command": "ls" })));
    script.tell(Command::End);
    assert_eq!(
        script.sent[0],
        json!({ "id": 7, "result": { "decision": "decline" } })
    );
    assert_eq!(script.calls("turn/interrupt"), 1);
    assert!(script.closing);
    script.take();
    script.step(|driver, out| driver.closed("", out));
    assert_eq!(script.end().cause, Cause::Interrupted);
}
