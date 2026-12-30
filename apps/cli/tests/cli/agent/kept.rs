//! What the chat's log holds and when, how the next turn goes on from it,
//! and what came of each message.

use std::slice;

use super::super::super::runs::{UNNOTICED, put_private};
use super::*;

const WORD: &str = "5d2f0b7e-3c1a-4e8b-8a44-9be0c1d2e3f4";

/// The next turn of the chat of `events`.
fn next(w: &Workspace, program: &str, id: &str, events: &[Value], more: Value) -> Turn {
    let mut about = about(w, program, "review");
    about["session"] = events[0]["session"].clone();
    about["prompt"] = format!("Prompt of {id}").into();
    for (name, value) in more.as_object().unwrap() {
        about["agent"][name] = value.clone();
    }
    fs::remove_file(w.0.join("agent/heard")).unwrap();
    begin(w, id, &about, &[])
}

fn kinds(records: &[Value]) -> Vec<&str> {
    let kinds = records.iter().map(|it| it["kind"].as_str().unwrap());
    kinds.collect()
}

fn bodies(records: &[Value], kind: &str) -> Vec<Value> {
    let found = records.iter().filter(|it| it["kind"] == kind);
    found.map(|it| it["body"].clone()).collect()
}

/// What the agent got as the prompt.
fn prompted(w: &Workspace) -> String {
    let heard = heard(w);
    let prompt = heard.iter().find(|it| it["type"] == "user").unwrap();
    prompt["message"]["content"].as_str().unwrap().to_owned()
}

fn steer(dir: &Path, number: u64, text: &str) {
    let line = json!({"steer": number, "message": WORD, "text": text});
    put_private(&dir.join(format!("steer-{number}")), &format!("{line}\n"));
}

#[test]
fn the_log_is_on_disk_before_anything_goes_to_the_agent() {
    let w = Workspace::new();
    let run = json!({"command": "make tidy"});
    let mut script = claude::greet();
    script.extend([
        claude::prompt(),
        json!({"mark": "prompted"}),
        json!({"await": "on"}),
        claude::init("default", "$arguments/--session-id"),
        claude::tool("t", "Bash", run.clone()),
        claude::ask("q", "t", "Bash", run.clone()),
        claude::answer("q"),
        json!({"mark": "allowed"}),
        json!({"await": "done"}),
        claude::output("t", "tidy", false),
        // Nobody told of a step for this one.
        claude::ask("q2", "t2", "Bash", json!({"command": "make clean"})),
        claude::answer("q2"),
        claude::text("m", "Done."),
        claude::done(),
    ]);
    let mut turn = launch(&w, "claude", "review", &script);
    marked(&w, "prompted");
    let log = records(&w);
    assert_eq!(
        kinds(&log),
        ["session", "agent", "commit", "prompt", "delivery", "commit"]
    );
    assert_eq!(log[0]["body"]["format"], 2);
    assert_eq!(
        log[0]["body"]["agent"],
        json!({"id": "claude", "kind": "claude", "name": "Claude Code"})
    );
    let conversation = log[1]["body"]["session"].as_str().unwrap();
    assert!(
        w.get("agent/arguments")
            .ends_with(&format!("--session-id\n{conversation}\n"))
    );
    assert_eq!(log[1]["body"]["version"], "9.8.7");
    assert_eq!(log[3]["body"]["text"], "Tidy up");
    assert_eq!(
        log[4]["body"],
        json!({"message": MESSAGE, "state": "sending"})
    );

    go(&w, "on");
    yes_to(&turn, 1);
    marked(&w, "allowed");
    let log = records(&w);
    let after = &log[6..];
    assert_eq!(kinds(after), ["delivery", "item", "commit"], "{after:?}");
    assert_eq!(after[0]["body"]["state"], "arrived");
    let call = &after[1]["body"];
    assert_eq!(
        (&call["call_id"], &call["name"]),
        (&json!("turn-1/1"), &json!("run"))
    );
    assert!(call["arguments"].as_str().unwrap().contains("make tidy"));

    go(&w, "done");
    yes_to(&turn, 2);
    let events = turn.end();
    assert_eq!(result(&events)["outcome"], "completed");
    let log = records(&w);
    let items: Vec<Value> = bodies(&log, "item");
    let of_item = |at: usize| (items[at]["type"].clone(), items[at]["call_id"].clone());
    assert_eq!(of_item(1), (json!("tool_result"), json!("turn-1/1")));
    assert_eq!(of_item(2), (json!("tool_call"), json!("turn-1/2")));
    assert_eq!(items[3]["text"], "Done.");
    // Its outcome was never told, so the log says just that.
    assert_eq!(of_item(4), (json!("tool_result"), json!("turn-1/2")));
    assert_eq!(items[4]["status"], "interrupted");
    let end = &log[log.len() - 2];
    assert_eq!(
        end["body"],
        json!({"run": "turn-1", "outcome": "completed", "cleanup": "complete"})
    );
    assert_eq!(log[log.len() - 1]["kind"], "commit");
}

fn yes_to(turn: &Turn, request: u64) {
    turn.asked(request);
    yes(&turn.dir, request);
}

#[test]
fn the_next_turn_goes_on_with_the_agents_own_conversation() {
    let w = Workspace::new();
    let mut script = claude::greet();
    // It opens it under an id of its own.
    script.extend([
        claude::prompt(),
        claude::init("default", "conversation-1"),
        claude::text("m", "One."),
        claude::done(),
    ]);
    let first = run(&w, "claude", "review", &script);
    let mut script = claude::reopen("default");
    script.extend([claude::text("m", "Two."), claude::done()]);
    install(&w, "claude", &script);
    let mut turn = next(&w, "claude", "turn-2", &first, json!({}));
    assert_eq!(
        result(&turn.end())["outcome"],
        "completed",
        "{}",
        turn.errors()
    );
    assert!(
        w.get("agent/arguments")
            .ends_with("--resume\nconversation-1\n")
    );
    assert_eq!(prompted(&w), "Prompt of turn-2");
    let log = records(&w);
    let last = bodies(&log, "agent").pop().unwrap();
    assert_eq!(last["session"], "conversation-1");
    assert_eq!(bodies(&log, "turn_ended").len(), 2);
}

#[test]
fn a_lost_conversation_starts_anew_only_when_asked_and_with_the_earlier_text() {
    let w = Workspace::new();
    let first = run(&w, "claude", "review", &claude::whole("One."));
    let mut script = claude::greet();
    script.extend([
        claude::prompt(),
        claude::broke("No conversation found with that ID"),
    ]);
    install(&w, "claude", &script);
    let mut turn = next(&w, "claude", "turn-2", &first, json!({}));
    let events = turn.end();
    let lost = result(&events);
    assert_eq!(lost["cause"], "conversation_lost");
    assert!(lost["next"].as_str().unwrap().contains("new conversation"));
    assert_eq!(of(&events, "agent.delivery")[0]["state"], "not_arrived");

    install(&w, "claude", &claude::whole("Three."));
    let mut turn = next(&w, "claude", "turn-3", &first, json!({"anew": true}));
    assert_eq!(
        result(&turn.end())["outcome"],
        "completed",
        "{}",
        turn.errors()
    );
    let arguments = w.get("agent/arguments");
    assert!(arguments.contains("--session-id") && !arguments.contains("--resume"));
    // The message that never arrived is not among what was said.
    let prompt = prompted(&w);
    assert!(
        prompt.ends_with("User:\nTidy up\n\nYou:\nOne.\n\nPrompt of turn-3"),
        "{prompt}"
    );
    let log = records(&w);
    let agents = bodies(&log, "agent");
    assert_eq!(agents.len(), 2);
    assert_ne!(agents[0]["session"], agents[1]["session"]);
}

#[test]
fn codex_says_that_a_conversation_is_lost_before_it_gets_the_message() {
    let w = Workspace::new();
    let mut script = codex::open();
    script.push(codex::done("completed"));
    let first = run(&w, "codex", "review", &script);
    let mut script = codex::greet();
    script.extend([
        codex::call("thread/resume"),
        codex::refuse("thread/resume", "no rollout found for thread id thread-1"),
    ]);
    install(&w, "codex", &script);
    let mut turn = next(&w, "codex", "turn-2", &first, json!({}));
    let events = turn.end();
    assert_eq!(result(&events)["cause"], "conversation_lost");
    assert_eq!(of(&events, "agent.delivery")[0]["state"], "not_arrived");
    let heard = heard(&w);
    let resume = heard
        .iter()
        .find(|it| it["method"] == "thread/resume")
        .unwrap();
    assert_eq!(resume["params"]["threadId"], "thread-1");
    assert!(heard.iter().all(|it| it["method"] != "turn/start"));
}

#[test]
fn a_crash_between_sending_and_a_receipt_leaves_it_open() {
    let w = Workspace::new();
    let mut script = claude::greet();
    script.extend([
        claude::prompt(),
        json!({"mark": "up"}),
        json!({"await": "never"}),
    ]);
    let mut turn = launch(&w, "claude", "review", &script);
    marked(&w, "up");
    turn.child.kill().unwrap();
    let events = turn.end();
    gone(&w);
    assert!(of(&events, "agent.delivery").is_empty());
    let states = |log: &[Value]| -> Vec<Value> {
        let states = bodies(log, "delivery").into_iter();
        states.map(|it| it["state"].clone()).collect()
    };
    assert_eq!(states(&records(&w)), ["sending"]);
    // A later turn neither sends it again nor settles what nobody knows.
    let mut script = claude::reopen("default");
    script.push(claude::done());
    install(&w, "claude", &script);
    let mut turn = next(&w, "claude", "turn-2", &events, json!({}));
    assert_eq!(
        result(&turn.end())["outcome"],
        "completed",
        "{}",
        turn.errors()
    );
    assert_eq!(prompted(&w), "Prompt of turn-2");
    assert_eq!(states(&records(&w)), ["sending", "sending", "arrived"]);
}

#[test]
fn a_message_that_is_sent_again_is_another_turn_in_the_log() {
    let w = Workspace::new();
    let mut script = claude::greet();
    script.extend([
        claude::prompt(),
        json!({"mark": "up"}),
        json!({"await": "never"}),
    ]);
    let mut turn = launch(&w, "claude", "review", &script);
    marked(&w, "up");
    // The prompt's own record says it, so a crash before the first step
    // leaves no turn without its folder.
    let first = json!({"text": "Tidy up", "run": "turn-1"});
    assert_eq!(bodies(&records(&w), "prompt"), slice::from_ref(&first));
    turn.child.kill().unwrap();
    let events = turn.end();
    gone(&w);

    let mut script = claude::reopen("default");
    script.extend([claude::text("m", "Tidied."), claude::done()]);
    install(&w, "claude", &script);
    // The same message with the same id, in the folder of its second try.
    let mut again = about(&w, "claude", "review");
    again["session"] = events[0]["session"].clone();
    let mut turn = begin(&w, "turn-2", &again, &[]);
    assert_eq!(result(&turn.end())["outcome"], "completed");
    let log = records(&w);
    let second = json!({"text": "Tidy up", "run": "turn-2"});
    assert_eq!(bodies(&log, "prompt"), [first, second]);
    let sent = bodies(&log, "delivery").into_iter();
    let sent: Vec<Value> = sent.map(|it| it["message"].clone()).collect();
    assert_eq!(sent, [MESSAGE; 3]);

    let id = events[0]["session"].as_str().unwrap();
    let page = ["sessions", "export", id, "--json", "--page", "latest"];
    let page = object(&super::super::super::sessions::run(&w, &page));
    let parts = page["parts"].as_array().unwrap().iter();
    let turns: Vec<_> = parts.map(|it| (&it["kind"], &it["turn"])).collect();
    assert_eq!(
        json!(turns),
        json!([
            ["question", "turn-1"],
            ["question", "turn-2"],
            ["reply", "turn-2"],
        ])
    );
}

#[test]
fn a_call_that_a_crash_cut_off_is_never_taken_for_done() {
    let w = Workspace::new();
    let run = json!({"command": "make tidy"});
    let mut script = claude::open("default");
    script.extend([
        claude::tool("t", "Bash", run.clone()),
        claude::ask("q", "t", "Bash", run),
        claude::answer("q"),
        json!({"mark": "allowed"}),
        json!({"await": "never"}),
    ]);
    let mut turn = launch(&w, "claude", "review", &script);
    yes_to(&turn, 1);
    marked(&w, "allowed");
    turn.child.kill().unwrap();
    let events = turn.end();
    gone(&w);
    let mut script = claude::reopen("default");
    script.push(claude::done());
    install(&w, "claude", &script);
    let mut turn = next(&w, "claude", "turn-2", &events, json!({}));
    assert_eq!(
        result(&turn.end())["outcome"],
        "completed",
        "{}",
        turn.errors()
    );
    let items = bodies(&records(&w), "item");
    assert_eq!(items[1]["call_id"], "turn-1/1");
    assert_eq!(items[1]["status"], "interrupted");
    assert!(
        heard(&w)
            .iter()
            .all(|it| !it.to_string().contains("make tidy"))
    );
}

#[test]
fn two_turns_that_both_have_a_step_1_export_their_own_outputs() {
    let w = Workspace::new();
    let turn = |mode: Vec<Value>, output: &str| {
        let mut script = mode;
        script.extend([
            claude::tool("t", "Bash", json!({"command": format!("echo {output}")})),
            claude::output("t", output, false),
            claude::done(),
        ]);
        script
    };
    let first = run(
        &w,
        "claude",
        "review",
        &turn(claude::open("default"), "tide"),
    );
    install(&w, "claude", &turn(claude::reopen("default"), "moon"));
    next(&w, "claude", "turn-2", &first, json!({})).end();
    let session = first[0]["session"].as_str().unwrap();
    let shown = ok(&super::super::run(
        &w,
        &["sessions", "export", session, "--full"],
    ));
    for (command, output) in [("echo tide", "\ntide\n"), ("echo moon", "\nmoon\n")] {
        let (_, after) = shown
            .split_once(&format!("- `run` `{command}` · done"))
            .unwrap_or_else(|| panic!("{shown}"));
        let own = after.split("\n- ").next().unwrap();
        assert!(own.contains(output), "{shown}");
    }
}

#[test]
fn a_word_to_the_agent_at_work_is_told_apart_by_what_came_of_it() {
    let w = Workspace::new();
    let mut opened = claude::init("default", "$arguments/--session-id");
    // It says that it takes words while it works.
    opened["say"]["capabilities"] = json!(["interrupt_cancel_queued_v1"]);
    let mut script = claude::greet();
    script.extend([
        claude::prompt(),
        opened,
        json!({"await": "steered"}),
        claude::read("prompt", "started"),
        hear_word("first"),
        claude::read("first", "started"),
        hear_word("second"),
        claude::text("m", "Done."),
        json!({"mark": "said"}),
        claude::interrupt(),
        json!({"mark": "stopped"}),
        json!({"await": "never"}),
    ]);
    install(&w, "claude", &script);
    let mut turn = begin(&w, "turn-1", &about(&w, "claude", "review"), &[UNNOTICED]);
    // It is there before the agent has even read the message.
    steer(&turn.dir, 1, "Only the first table.");
    std::thread::sleep(super::super::super::runs::A_WHILE);
    assert!(of(&turn.events(), "agent.delivery").is_empty());
    go(&w, "steered");
    event(
        &turn,
        &json!({"type": "agent.delivery", "steer": 1, "state": "arrived"}),
    );
    event(&turn, &json!({"type": "agent.can"}));
    steer(&turn.dir, 2, "And the second.");
    marked(&w, "said");
    put_private(&turn.dir.join("steer-3"), "not a word\n");
    event(
        &turn,
        &json!({"type": "agent.delivery", "steer": 3, "state": "not_arrived"}),
    );
    turn.stop();
    steer(&turn.dir, 4, "Too late.");
    let events = turn.end();
    let states: Vec<_> = of(&events, "agent.delivery")
        .iter()
        .map(|it| (it["steer"].as_u64(), it["state"].as_str().unwrap()))
        .collect();
    assert_eq!(
        states,
        [
            (None, "arrived"),
            (Some(1), "arrived"),
            (Some(3), "not_arrived"),
            (Some(2), "unknown"),
            (Some(4), "not_arrived")
        ]
    );
    gone(&w);
    let log = records(&w);
    let words: Vec<Value> = bodies(&log, "item")
        .into_iter()
        .filter(|it| it["type"] == "steer")
        .collect();
    // Both went out, and only of one is it known that it arrived.
    assert_eq!(words.len(), 2);
    assert_eq!(words[0]["text"], "Only the first table.");
    assert_eq!(words[1]["text"], "And the second.");
    let states: Vec<Value> = bodies(&log, "delivery")
        .into_iter()
        .filter(|it| it["message"] == WORD)
        .map(|it| it["state"].clone())
        .collect();
    assert_eq!(states, ["sending", "arrived", "sending"]);
}

fn hear_word(name: &str) -> Value {
    super::super::scripts::hear(json!({"type": "user"}), name)
}

#[test]
fn a_chat_that_is_not_this_agents_or_not_here_starts_nothing() {
    let w = Workspace::new();
    install(&w, "claude", &claude::whole("Never."));
    theirs(&w, "theirs", 10);
    super::super::super::sessions::session(&w, "mine", &here(&w), &[prompt("Hello")], 60);
    // A chat of this very agent, in another folder.
    let other = Workspace::new();
    chat(
        &other,
        "elsewhere",
        json!({"id": "claude", "kind": "claude", "name": "Claude Code"}),
        &[prompt("Hello")],
        60,
    );
    w.put("data/sessions/elsewhere.jsonl", &log(&other, "elsewhere"));
    for (id, session, needle) in [
        ("turn-1", "theirs", "This chat belongs to Example agent."),
        ("turn-2", "mine", "Could not open the chat"),
        ("turn-3", "missing", "Could not open the chat"),
        (
            "turn-4",
            "elsewhere",
            "This chat belongs to another folder.",
        ),
    ] {
        let before = fs::read(w.data().join(format!("sessions/{session}.jsonl"))).ok();
        let mut about = about(&w, "claude", "review");
        about["session"] = session.into();
        let mut turn = begin(&w, id, &about, &[]);
        assert_eq!(turn.end(), [] as [Value; 0], "{session}");
        assert_eq!(turn.child.wait().unwrap().code(), Some(1));
        assert!(turn.errors().contains(needle), "{}", turn.errors());
        assert_eq!(turn.errors().lines().count(), 1);
        let after = fs::read(w.data().join(format!("sessions/{session}.jsonl"))).ok();
        assert_eq!(after, before);
    }
    assert!(heard(&w).is_empty());
}

#[test]
fn a_turn_that_never_began_leaves_the_chat_as_it_was() {
    let w = Workspace::new();
    let first = run(&w, "claude", "review", &claude::whole("One."));
    let path = w.data().join(format!(
        "sessions/{}.jsonl",
        first[0]["session"].as_str().unwrap()
    ));
    let before = fs::read_to_string(&path).unwrap();

    // Another chat has the folder.
    let mut script = claude::open("default");
    script.extend([
        json!({"mark": "up"}),
        json!({"await": "on"}),
        claude::done(),
    ]);
    install(&w, "claude", &script);
    let mut other = begin(&w, "turn-2", &about(&w, "claude", "review"), &[]);
    marked(&w, "up");
    let mut busy = next(&w, "claude", "turn-3", &first, json!({}));
    assert_eq!(result(&busy.end())["cause"], "folder_busy");
    go(&w, "on");
    other.end();
    fs::remove_file(file(&w.0.join("bin"), "claude")).unwrap();
    fs::write(w.0.join("agent/heard"), "").unwrap();
    let mut gone = next(&w, "claude", "turn-4", &first, json!({}));
    assert_eq!(result(&gone.end())["cause"], "not_installed");
    assert_eq!(fs::read_to_string(&path).unwrap(), before);
}

#[test]
fn a_message_that_cannot_be_recorded_is_not_sent() {
    let w = Workspace::new();
    install(&w, "claude", &claude::whole("Never."));
    let bytes = png(640, &[7; 9]);
    let mut about = about(&w, "claude", "review");
    about["pictures"] = json!([{"sha256": sum(&bytes), "width": 640, "height": 9}]);
    let dir = prepare(&w, "turn-1", &about);
    put(&dir, 1, &bytes);
    // The chat's pictures have no place to go.
    fs::write(w.data().join("blobs"), "").unwrap();
    let mut turn = follow(&w, "turn-1", dir, &[]);
    let events = turn.end();
    let end = result(&events);
    assert_eq!(end["outcome"], "failed");
    assert!(
        end["error"]
            .as_str()
            .unwrap()
            .starts_with("Could not record the chat")
    );
    assert_eq!(of(&events, "agent.delivery")[0]["state"], "not_arrived");
    assert!(heard(&w).iter().all(|it| it["type"] != "user"));
    gone(&w);
}

#[test]
fn a_word_after_the_turn_goes_out_only_once_the_agent_works_again() {
    let w = Workspace::new();
    let mut opened = claude::init("default", "$arguments/--session-id");
    opened["say"]["capabilities"] = json!(["interrupt_cancel_queued_v1"]);
    let mut script = claude::greet();
    script.extend([
        claude::prompt(),
        opened,
        claude::background(&["make watch"]),
        claude::text("m1", "It still runs."),
        claude::done(),
        json!({"await": "again"}),
        claude::begin("m2"),
        claude::piece("It is "),
        hear_word("second"),
        claude::read("second", "started"),
        claude::background(&[]),
        claude::text("m2", "It is done."),
        claude::done(),
    ]);
    let mut turn = launch(&w, "claude", "review", &script);
    event(&turn, &json!({"type": "agent.waiting"}));
    steer(&turn.dir, 1, "Too late for this turn.");
    event(
        &turn,
        &json!({"type": "agent.delivery", "steer": 1, "state": "not_arrived"}),
    );
    go(&w, "again");
    event(&turn, &json!({"type": "item.started", "id": 2}));
    steer(&turn.dir, 2, "In time for the next.");
    event(
        &turn,
        &json!({"type": "agent.delivery", "steer": 2, "state": "arrived"}),
    );
    let events = turn.end();
    assert_eq!(result(&events)["outcome"], "completed", "{}", turn.errors());
    let words = heard(&w).into_iter().filter(|it| it["type"] == "user");
    assert_eq!(words.count(), 2);
}

#[test]
fn words_go_out_one_at_a_time_and_stop_when_the_turn_ends() {
    let w = Workspace::new();
    let mut opened = claude::init("default", "$arguments/--session-id");
    opened["say"]["capabilities"] = json!(["interrupt_cancel_queued_v1"]);
    let mut script = claude::greet();
    script.extend([
        claude::prompt(),
        opened,
        json!({"mark": "open"}),
        json!({"await": "words"}),
        claude::read("prompt", "started"),
        hear_word("first"),
        claude::read("first", "started"),
        claude::text("m", "Done."),
        claude::done(),
    ]);
    let mut turn = launch(&w, "claude", "review", &script);
    marked(&w, "open");
    // So many that the agent is done long before the last one's turn.
    const LAST: u64 = 30;
    for number in 1..=LAST {
        steer(&turn.dir, number, "One more thing.");
    }
    go(&w, "words");
    let events = turn.end();
    assert_eq!(result(&events)["outcome"], "completed", "{}", turn.errors());
    let told = of(&events, "agent.delivery").into_iter();
    let states: Vec<_> = told
        .filter(|it| it.get("steer").is_some())
        .map(|it| (it["steer"].as_u64().unwrap(), it["state"].as_str().unwrap()))
        .collect();
    assert_eq!(states.len() as u64, LAST);
    assert!(states.contains(&(1, "arrived")), "{states:?}");
    assert!(states.contains(&(LAST, "not_arrived")), "{states:?}");
}

/// Nobody could read the words or ask for a stop there any more, but the turn
/// still hears a signal and ends as it always does. Windows has neither.
#[cfg(unix)]
#[test]
fn a_turn_whose_folder_cannot_be_read_still_ends() {
    use std::os::unix::fs::PermissionsExt;
    for signal in [true, false] {
        let w = Workspace::new();
        let mut script = claude::open("default");
        script.extend([
            json!({"mark": "open"}),
            json!({"await": "on"}),
            claude::text("m", "Done."),
            claude::done(),
        ]);
        let mut turn = launch(&w, "claude", "review", &script);
        marked(&w, "open");
        let allow = |mode: u32| {
            fs::set_permissions(&turn.dir, fs::Permissions::from_mode(mode)).unwrap();
        };
        allow(0);
        std::thread::sleep(super::super::super::runs::A_WHILE);
        match signal {
            // SAFETY: the child is not reaped yet, so the id is still its own.
            true => unsafe {
                libc::kill(turn.child.id() as i32, libc::SIGTERM);
            },
            false => go(&w, "on"),
        }
        let start = std::time::Instant::now();
        let mut code = None;
        while code.is_none() && start.elapsed().as_secs() < 10 {
            code = turn.child.try_wait().unwrap();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        allow(0o700);
        let code = code.expect("the turn to end").code();
        assert_eq!(code, Some(if signal { 130 } else { 0 }));
        let events = turn.end();
        assert_eq!(result(&events)["cleanup"], "complete");
        // It says nothing of words that it could not even look for.
        let unread = notices(&events).into_iter();
        assert_eq!(unread.filter(|it| it.contains("could not read")).count(), 0);
        assert_eq!(of(&events, "agent.delivery").len(), 1);
        gone(&w);
    }
}

/// Windows has no limit for the size of a file.
#[cfg(unix)]
#[test]
fn a_word_that_cannot_be_recorded_is_not_sent() {
    let w = Workspace::new();
    let mut opened = claude::init("default", "$arguments/--session-id");
    opened["say"]["capabilities"] = json!(["interrupt_cancel_queued_v1"]);
    let mut script = claude::greet();
    script.extend([claude::prompt(), opened, claude::read("prompt", "started")]);
    script.push(json!({"await": "never"}));
    install(&w, "claude", &script);
    let dir = prepare(&w, "turn-1", &about(&w, "claude", "review"));
    let mut command = desktop(&w, "turn-1", &dir);
    limit_files(&mut command, 64 * 1024);
    let child = start(&mut command);
    let mut turn = Turn { dir, child };
    event(&turn, &json!({"type": "agent.can"}));
    // More than the chat's log has room for.
    steer(&turn.dir, 1, &"x".repeat(100 * 1024));
    let events = turn.end();
    let end = result(&events)["error"].as_str().unwrap();
    assert!(end.starts_with("Could not record the chat"), "{end}");
    let word = events.iter().find(|it| it["steer"] == 1).unwrap();
    assert_eq!(word["state"], "not_arrived");
    let heard = heard(&w).into_iter().filter(|it| it["type"] == "user");
    assert_eq!(heard.count(), 1);
    gone(&w);
}

#[test]
fn an_agent_that_works_before_it_answers_the_greeting_is_still_announced() {
    let w = Workspace::new();
    let mut script = claude::open("default");
    let greeting = script.remove(1);
    script.extend([
        claude::begin("m"),
        claude::piece("Done."),
        greeting,
        claude::text("m", "Done."),
        claude::done(),
    ]);
    let events = run(&w, "claude", "review", &script);
    assert_eq!(result(&events)["outcome"], "completed");
    assert_eq!(of(&events, "agent.delivery")[0]["state"], "arrived");
    assert_eq!(of(&events, "agent.ready").len(), 1);
}

#[test]
fn the_version_is_that_of_the_agent_that_answered() {
    let w = Workspace::new();
    // An update came between the question for the version and the start.
    let mut script = codex::open();
    script[1]["say"]["result"]["userAgent"] = "axio/9.9.0 (made up)".into();
    script.push(codex::done("completed"));
    let events = run(&w, "codex", "review", &script);
    assert_eq!(result(&events)["outcome"], "completed");
    assert_eq!(of(&events, "agent.ready")[0]["version"], "9.9.0");
    let last = bodies(&records(&w), "agent").pop().unwrap();
    assert_eq!(
        (&last["session"], &last["version"]),
        (&json!("thread-1"), &json!("9.9.0"))
    );
}

const KEY: &str = "ghp_0123456789abcdefghijABCDEFGHIJ";

#[test]
fn a_name_that_the_agent_gives_is_kept_only_if_it_is_one() {
    let w = Workspace::new();
    let mut script = codex::open();
    script[1]["say"]["result"]["userAgent"] = format!("axio/9.{KEY} (made up)").into();
    let models = script[3]["say"]["result"]["data"].as_array_mut().unwrap();
    models[0]["displayName"] = KEY.into();
    let efforts = models[0]["supportedReasoningEfforts"].as_array_mut();
    efforts.unwrap().push(json!({"reasoningEffort": KEY}));
    for id in [KEY, "a\u{202e}b", "-flag", &"x".repeat(101)] {
        models.push(json!({"model": id, "displayName": "Fits", "isDefault": false}));
    }
    script.push(codex::done("completed"));
    let mut turn = launch(&w, "codex", "review", &script);
    let events = turn.end();
    assert_eq!(result(&events)["outcome"], "completed", "{}", turn.errors());
    let ready = of(&events, "agent.ready")[0];
    // What the program said about itself before.
    assert_eq!(ready["version"], "9.8.7");
    assert_eq!(
        ready["models"],
        json!([{"id": "large", "name": "large", "efforts": ["low"]}])
    );
    let record = fs::read_to_string(turn.dir.join("record")).unwrap();
    assert!(!record.contains("ghp_"), "{record}");
}

#[test]
fn a_conversation_without_a_usable_name_ends_the_turn() {
    for id in [KEY, "a\u{1b}[31mb", "--continue", &"x".repeat(101)] {
        let w = Workspace::new();
        let mut script = codex::greet();
        script.extend([
            codex::call("thread/start"),
            codex::reply("thread/start", json!({"thread": {"id": id}})),
        ]);
        let events = run(&w, "codex", "review", &script);
        assert_eq!(result(&events)["cause"], "protocol", "{id}");
        assert_eq!(bodies(&records(&w), "agent"), [] as [Value; 0], "{id}");
        let heard = heard(&w).into_iter();
        assert_eq!(heard.filter(|it| it["method"] == "turn/start").count(), 0);
        gone(&w);
    }
}
