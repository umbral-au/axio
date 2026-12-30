//! How a turn ends when it does not simply end: stops, crashes, limits and
//! what is left running.

use std::time::{Duration, Instant};

use super::super::super::runs::{UNNOTICED, keep};
use super::*;

/// All that a stop may take, with the time to notice it.
const STOP: Duration = Duration::from_millis(5200);

/// Stops the turn and checks that all of it is over in time.
fn stop(w: &Workspace, turn: &mut Turn) -> Vec<Value> {
    stop_and_say(w, turn, "complete")
}

fn stop_and_say(w: &Workspace, turn: &mut Turn, cleanup: &str) -> Vec<Value> {
    let asked = Instant::now();
    turn.stop();
    let events = turn.end();
    assert!(asked.elapsed() < STOP, "{:?}", asked.elapsed());
    assert_eq!(turn.child.wait().unwrap().code(), Some(130));
    let result = result(&events);
    assert_eq!(result["outcome"], "interrupted", "{result}");
    assert_eq!(
        (&result["stop"], &result["cause"]),
        (&json!("cancelled"), &Value::Null)
    );
    assert_eq!(result["cleanup"], cleanup);
    gone(w);
    events
}

/// The result of a turn that failed for this reason.
fn failed<'a>(events: &'a [Value], cause: &str) -> &'a Value {
    let result = result(events);
    assert_eq!(result["cause"], cause, "{result}");
    assert_eq!(result["outcome"], "failed");
    assert_eq!(result["exit_code"], 1);
    assert!(!result["error"].as_str().unwrap().is_empty());
    result
}

fn delivered(events: &[Value]) -> Vec<&str> {
    let states = of(events, "agent.delivery").into_iter();
    states.map(|it| it["state"].as_str().unwrap()).collect()
}

fn working() -> Vec<Value> {
    let run = json!({"command": "make tidy"});
    let mut script = claude::open("default");
    script.extend([
        claude::begin("m1"),
        claude::piece("I tidy up, "),
        claude::tool("t", "Bash", run),
    ]);
    script
}

fn asking() -> Vec<Value> {
    let mut script = working();
    let run = json!({"command": "make tidy"});
    script.push(claude::ask("q", "t", "Bash", run));
    script
}

fn last_step(events: &[Value]) -> &Value {
    let mut steps = events.iter().rev();
    let step = steps.find(|it| it["item"]["type"] == "agent_step");
    &step.expect("a step")["item"]
}

#[test]
fn a_stop_while_a_question_is_open_allows_nothing() {
    let w = Workspace::new();
    let mut script = asking();
    script.extend([
        claude::interrupt(),
        claude::cancel("q"),
        claude::broke("interrupted"),
    ]);
    let mut turn = launch(&w, "claude", "review", &script);
    turn.asked(1);
    let events = stop(&w, &mut turn);
    assert_eq!(told(&w, "q"), [] as [Value; 0]);
    assert_eq!(of(&events, "request.withdrawn")[0]["request"], 1);
    assert_eq!(last_step(&events)["status"], "not_run");
    assert_eq!(notices(&events), [] as [&str; 0]);
    let text = events
        .iter()
        .rev()
        .find(|it| it["item"]["type"] == "message");
    let text = text.unwrap();
    assert_eq!(
        (&text["type"], &text["stop"]),
        (&json!("item.completed"), &json!("cancelled"))
    );
    assert_eq!(text["item"]["text"], "I tidy up, ");
}

/// Codex asks again about a step when its first try did not get through.
#[test]
fn a_step_that_had_a_yes_is_never_told_as_one_that_did_not_run() {
    let line = "make tidy";
    // What the agent does after its second question, and what is decided.
    let stopped = json!({"await": "never"});
    let ended = codex::command("c", line, "declined");
    for (then, declined) in [(&stopped, false), (&stopped, true), (&ended, true)] {
        let w = Workspace::new();
        let ask = |request| codex::ask(request, "c", line, "$own/folder");
        let mut script = codex::open();
        script.extend([
            codex::command("c", line, "inProgress"),
            ask(7),
            codex::answer(7),
            ask(8),
        ]);
        if declined {
            script.extend([codex::answer(8), json!({"mark": "told"})]);
        }
        script.push(then.clone());
        script.push(json!({"await": "never"}));
        let mut turn = launch(&w, "codex", "review", &script);
        turn.asked(1);
        yes(&turn.dir, 1);
        turn.asked(2);
        if declined {
            reply(&turn.dir, 2, &json!({"request": 2, "allow": false}));
            marked(&w, "told");
        }
        if *then == ended {
            event(&turn, &json!({"type": "item.completed"}));
        }
        let events = stop(&w, &mut turn);
        let case = format!("{declined} {then}");
        assert_eq!(last_step(&events)["status"], "interrupted", "{case}");
        let results = records(&w).into_iter().filter(|it| it["kind"] == "item");
        let results = results.map(|it| it["body"].clone());
        let results: Vec<_> = results.filter(|it| it["type"] == "tool_result").collect();
        assert!(!results.is_empty(), "{case}");
        let unsure = |it: &Value| it["status"] == "interrupted";
        assert!(results.iter().all(unsure), "{case}: {results:?}");
    }
}

/// The first question can come after a try that the sandbox stopped.
#[test]
fn a_step_that_the_agent_has_tried_is_never_told_as_one_that_did_not_run() {
    for (tried, told) in [(true, "interrupted"), (false, "not_run")] {
        let w = Workspace::new();
        let mut ask = codex::ask(7, "c", "make tidy", "$own/folder");
        if tried {
            ask["say"]["params"]["approvalId"] = "sandbox-retry:1".into();
        }
        let mut script = codex::open();
        script.extend([
            codex::command("c", "make tidy", "inProgress"),
            ask,
            json!({"await": "never"}),
        ]);
        let mut turn = launch(&w, "codex", "review", &script);
        let mut asked = turn.asked(1);
        // Desktop's tests read the same line.
        let golden = include_str!("../../fixtures/agent-retry.json");
        let mut golden: Value = serde_json::from_str(golden).unwrap();
        if !tried {
            golden.as_object_mut().unwrap().remove("tried");
        }
        asked["folder"] = "FOLDER".into();
        assert_eq!(asked, golden, "{asked}");
        let events = stop(&w, &mut turn);
        assert_eq!(last_step(&events)["status"], told);
    }
}

/// Whether the agent was told that it may run what it asked for.
fn allowed(w: &Workspace) -> bool {
    told(w, "q").iter().any(|it| it["behavior"] == "allow")
}

/// Checks that a turn that was stopped gave the agent no yes until all of it
/// had ended. A no can come too late for the agent to hear it.
fn passed_on_nothing(w: &Workspace, turn: &mut Turn) {
    wait_for("the stop or a yes", || {
        (w.0.join("agent/stopped").exists() || allowed(w)).then_some(())
    });
    assert!(!allowed(w));
    let events = stop(w, turn);
    assert!(!allowed(w));
    assert_eq!(last_step(&events)["status"], "not_run");
}

#[test]
fn a_yes_that_comes_with_the_stop_is_not_passed_on() {
    let w = Workspace::new();
    let mut script = asking();
    // It hears all that comes after that, too.
    script.extend([claude::interrupt(), json!({"mark": "stopped"})]);
    let mut turn = launch(&w, "claude", "review", &script);
    turn.asked(1);
    turn.stop();
    marked(&w, "stopped");
    yes(&turn.dir, 1);
    passed_on_nothing(&w, &mut turn);
}

#[test]
fn a_yes_after_a_stop_that_nothing_noticed_yet_is_not_passed_on() {
    let w = Workspace::new();
    let mut script = asking();
    script.extend(interrupted());
    install(&w, "claude", &script);
    let about = about(&w, "claude", "review");
    let mut turn = begin(&w, "turn-1", &about, &[UNNOTICED]);
    turn.asked(1);
    turn.stop();
    yes(&turn.dir, 1);
    passed_on_nothing(&w, &mut turn);
}

/// The agent ends its turn when it is told to.
fn interrupted() -> [Value; 3] {
    [
        claude::interrupt(),
        json!({"mark": "stopped"}),
        claude::broke("interrupted"),
    ]
}

#[test]
fn a_turn_that_decides_alone_passes_on_no_yes_once_it_is_stopped() {
    let w = Workspace::new();
    let mut script = claude::open("default");
    let run = json!({"command": "make tidy"});
    script.extend([
        json!({"mark": "up"}),
        json!({"await": "stop"}),
        claude::tool("t", "Bash", run.clone()),
        claude::ask("q", "t", "Bash", run),
    ]);
    script.extend(interrupted());
    install(&w, "claude", &script);
    let dir = prepare(&w, "turn-1", &about(&w, "claude", "alone"));
    keep(&dir, 0);
    let mut turn = follow(&w, "turn-1", dir, &[UNNOTICED]);
    marked(&w, "up");
    turn.stop();
    go(&w, "stop");
    passed_on_nothing(&w, &mut turn);
    // Nothing says that it was allowed.
    assert!(!turn.dir.join("answer-1").exists());
}

#[test]
fn a_stop_ends_an_agent_that_does_not_answer_yet() {
    // Whether Claude Code has the message by then nobody knows. For Codex
    // it still waits here.
    for (program, last, state) in [
        ("claude", claude::prompt(), "unknown"),
        ("codex", codex::call("initialize"), "not_arrived"),
    ] {
        let w = Workspace::new();
        // Before it has heard that, it may not have been told anything.
        let script = [last, json!({"mark": "up"}), json!({"await": "never"})];
        let mut turn = launch(&w, program, "review", &script);
        marked(&w, "up");
        let events = stop(&w, &mut turn);
        assert_eq!(delivered(&events), [state], "{program}");
        assert_eq!(of(&events, "agent.ready"), [] as [&Value; 0]);
    }
}

#[test]
fn a_stop_ends_an_agent_that_reads_nothing_while_the_pipe_is_full() {
    let w = Workspace::new();
    let file = png(640, &[7; 1_400_000]);
    let mut script = claude::greet();
    script.extend([json!({"mark": "deaf"}), json!({"await": "never"})]);
    install(&w, "claude", &script);
    let mut about = about(&w, "claude", "review");
    about["pictures"] = json!([{"sha256": sum(&file), "width": 640, "height": 9}]);
    let dir = prepare(&w, "turn-1", &about);
    put(&dir, 1, &file);
    let mut turn = follow(&w, "turn-1", dir, &[]);
    marked(&w, "deaf");
    let events = stop(&w, &mut turn);
    assert_eq!(delivered(&events), ["unknown"]);
}

#[test]
fn an_agent_that_never_stops_talking_can_be_stopped() {
    let w = Workspace::new();
    let mut script = claude::open("default");
    let piece = claude::piece("and on and on ")["say"].clone();
    script.extend([claude::begin("m1"), json!({ "endless": piece })]);
    let mut turn = launch(&w, "claude", "review", &script);
    event(&turn, &json!({"type": "item.delta"}));
    let events = stop(&w, &mut turn);
    assert!(
        result(&events)["text"]
            .as_str()
            .unwrap()
            .starts_with("and on and on ")
    );
}

/// Windows has no request to stop that a program could ignore.
#[cfg(unix)]
#[test]
fn an_agent_that_ignores_everything_is_ended_by_force_with_all_it_started() {
    let w = Workspace::new();
    let mut script = working();
    script.extend([
        json!({"stubborn": true}),
        json!({"child": "stubborn"}),
        json!({"mark": "up"}),
        json!({"await": "never"}),
    ]);
    let mut turn = launch(&w, "claude", "review", &script);
    marked(&w, "up");
    let events = stop(&w, &mut turn);
    assert_eq!(
        notices(&events),
        ["Claude Code did not leave by itself and was ended by force."]
    );
    // It ran, and nobody knows how far it got.
    assert_eq!(last_step(&events)["status"], "interrupted");
}

#[test]
fn work_in_the_background_belongs_to_the_turn() {
    let w = Workspace::new();
    let mut script = claude::open("default");
    script.extend([
        claude::background(&["make watch", "Check the tests"]),
        claude::text("m1", "They still run."),
        claude::done(),
        json!({"await": "one"}),
        claude::background(&["make watch"]),
        json!({"await": "two"}),
        claude::background(&[]),
        json!({"mark": "over"}),
    ]);
    let mut turn = launch(&w, "claude", "review", &script);
    let both = json!([{"title": "make watch"}, {"title": "Check the tests"}]);
    event(&turn, &json!({"type": "agent.waiting", "for": both}));
    std::thread::sleep(Duration::from_millis(300));
    assert!(of(&turn.events(), "turn.ended").is_empty());
    go(&w, "one");
    event(
        &turn,
        &json!({"type": "agent.waiting", "for": [{"title": "make watch"}]}),
    );
    go(&w, "two");
    let events = turn.end();
    assert_eq!(result(&events)["outcome"], "completed");
    assert_eq!(result(&events)["text"], "They still run.");
    assert_eq!(notices(&events), [] as [&str; 0]);
    gone(&w);
}

#[test]
fn a_stop_after_the_answer_ends_what_still_runs_and_names_it() {
    let w = Workspace::new();
    let mut script = claude::open("default");
    script.extend([
        json!({"child": "plain"}),
        claude::background(&["make watch"]),
        claude::text("m1", "It still runs."),
        claude::done(),
    ]);
    let mut turn = launch(&w, "claude", "review", &script);
    event(&turn, &json!({"type": "agent.waiting"}));
    turn.stop();
    let events = turn.end();
    // The agent was done, which a later stop does not change.
    assert_eq!(result(&events)["outcome"], "completed");
    assert_eq!(notices(&events), ["Still running, and ended: make watch."]);
    assert_eq!(of(&events, "agent.notice")[0]["axio"], true);
    gone(&w);
}

#[test]
fn what_nobody_announced_is_ended_and_told() {
    // One in the agent's own group and one that has a group of its own.
    for child in ["plain", "writing"] {
        let w = Workspace::new();
        let mut script = vec![json!({ "child": child })];
        script.extend(claude::whole("Done."));
        let mut turn = launch(&w, "claude", "review", &script);
        let events = turn.end();
        assert_eq!(result(&events)["outcome"], "completed", "{}", turn.errors());
        assert_eq!(result(&events)["cleanup"], "complete");
        assert_eq!(
            notices(&events),
            ["Claude Code left something running, which was ended."],
            "{child}"
        );
        gone(&w);
    }
}

/// An agent has two seconds after a stop, in which it can still start
/// something.
#[test]
fn what_an_agent_starts_after_a_stop_is_ended_too() {
    let w = Workspace::new();
    let mut script = codex::open();
    script.extend([
        json!({"mark": "up"}),
        codex::call("turn/interrupt"),
        json!({"child": "leaving"}),
        json!({"await": "never"}),
    ]);
    let mut turn = launch(&w, "codex", "review", &script);
    marked(&w, "up");
    turn.stop();
    let events = turn.end();
    assert_eq!(result(&events)["outcome"], "interrupted");
    assert_eq!(result(&events)["cleanup"], "complete");
    gone(&w);
}

#[test]
fn a_crash_of_the_agent_is_told_and_its_secrets_are_not() {
    let w = Workspace::new();
    let mut script = asking();
    script.extend([
        claude::answer("q"),
        json!({"errors": "Panic with ghp_0123456789abcdefghijABCDEFGHIJ\n\u{1b}[31mat line 7\n"}),
        json!({"child": "plain"}),
        json!({"die": true}),
    ]);
    let mut turn = launch(&w, "claude", "review", &script);
    turn.asked(1);
    yes(&turn.dir, 1);
    let events = turn.end();
    let result = failed(&events, "crashed");
    assert_eq!(
        result["error"],
        "Claude Code ended in the middle of the turn."
    );
    assert!(result["next"].as_str().unwrap().contains("`claude`"));
    assert_eq!(last_step(&events)["status"], "interrupted");
    let errors = turn.errors();
    assert!(errors.contains("Panic with [redacted]\n"), "{errors}");
    assert!(errors.contains("at line 7") && !errors.contains('\u{1b}'));
    gone(&w);
}

/// On Windows the shell in front of the made-up agent keeps the output open.
#[cfg(unix)]
#[test]
fn an_agent_that_closes_its_output_is_ended_at_once() {
    let w = Workspace::new();
    let mut script = working();
    script.extend([json!({"close": true}), json!({"await": "never"})]);
    let begun = Instant::now();
    let events = run(&w, "claude", "review", &script);
    failed(&events, "crashed");
    assert!(begun.elapsed() < Duration::from_secs(5));
    gone(&w);
}

#[test]
fn what_cannot_be_understood_ends_the_turn_and_a_long_output_does_not() {
    let long = |line: &str| json!({ "long": line });
    let reply =
        r#"{"type":"assistant","message":{"id":"m","content":[{"type":"text","text":"LONG"}]}}"#;
    let output = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t","content":"LONG"}]}}"#;
    for broken in [json!({"raw": "{\"type\": \"assist\n"}), long(reply)] {
        let w = Workspace::new();
        let mut script = working();
        script.push(broken);
        let events = run(&w, "claude", "review", &script);
        let result = failed(&events, "protocol");
        assert!(result["next"].as_str().unwrap().contains("claude update"));
        gone(&w);
    }
    let w = Workspace::new();
    let mut script = working();
    script.extend([
        // Notes among the messages mean nothing.
        json!({"raw": "a note\n\n"}),
        long(output),
        claude::text("m2", "Done."),
        claude::done(),
    ]);
    let events = run(&w, "claude", "review", &script);
    assert_eq!(result(&events)["outcome"], "completed");
    assert_eq!(notices(&events).len(), 1);
}

#[test]
fn an_agent_that_begins_too_much_at_once_is_ended() {
    let w = Workspace::new();
    let mut script = claude::open("default");
    let steps = (0..4200).map(|at| {
        let step = claude::tool(&format!("t{at}"), "Bash", json!({"command": "make"}));
        format!("{}\n", step["say"]).replace("$prompt/uuid", MESSAGE)
    });
    script.extend([json!({"raw": steps.collect::<String>()}), claude::done()]);
    let events = run(&w, "claude", "review", &script);
    let result = failed(&events, "agent_error");
    let much = "It has more open at once than Axio can keep track of.";
    assert_eq!(result["error"], much);
    gone(&w);
}

#[test]
fn an_agent_that_never_answers_runs_out_of_time() {
    let w = Workspace::new();
    let script = [json!({"await": "never"})];
    install(&w, "codex", &script);
    let quick = [("AXIO_DEV_AGENT_START_MS", "700")];
    let mut turn = begin(&w, "turn-1", &about(&w, "codex", "review"), &quick);
    let events = turn.end();
    let result = failed(&events, "start_timeout");
    assert!(
        result["error"]
            .as_str()
            .unwrap()
            .starts_with("Codex did not answer in time")
    );
    assert_eq!(delivered(&events), ["not_arrived"]);
    gone(&w);
}

#[test]
fn a_result_that_cannot_be_written_shows_in_the_exit_code() {
    use std::io::{BufRead, BufReader};
    let w = Workspace::new();
    let mut script = claude::open("default");
    // It stays for a moment after its turn.
    script.extend([claude::done(), json!({"await": "leave"})]);
    install(&w, "claude", &script);
    prepare(&w, "turn-1", &about(&w, "claude", "review"));
    let mut command = quiet(&w, &["agent", "--desktop-run", "turn-1"]);
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = start(&mut command);
    let mut record = BufReader::new(child.stdout.take().unwrap()).lines();
    // Nobody can take the last line any more.
    let ended = record.find(|line| line.as_ref().unwrap().contains("turn.ended"));
    assert!(ended.is_some());
    drop(record);
    go(&w, "leave");
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    let errors = String::from_utf8(output.stderr).unwrap();
    assert_eq!(errors, "Axio could not write the turn's record.\n");
}

/// The most bytes that a file of a cramped turn may have.
#[cfg(unix)]
const TINY: usize = 16 * 1024;

/// Starts a turn on a disk that is as good as full: its file `name` has
/// room for just `room` more bytes.
#[cfg(unix)]
fn cramped(w: &Workspace, name: &str, room: usize) -> Turn {
    use std::io::{Seek, SeekFrom};
    let dir = prepare(w, "turn-1", &about(w, "claude", "review"));
    let mut fill = json!({"type": "fill", "text": ""}).to_string();
    let text = "x".repeat(TINY - room - fill.len() - 1);
    fill.insert_str(fill.len() - 2, &text);
    fs::write(dir.join(name), format!("{fill}\n")).unwrap();
    // macOS has no limit for a file that is only added to.
    let mut full = OpenOptions::new().write(true).open(dir.join(name)).unwrap();
    full.seek(SeekFrom::End(0)).unwrap();
    let mut command = desktop(w, "turn-1", &dir);
    match name {
        "record" => command.stdout(full),
        _ => command.stderr(full),
    };
    limit_files(&mut command, TINY as u64);
    let child = start(&mut command);
    Turn { dir, child }
}

/// Windows has no limit for the size of a file.
#[cfg(unix)]
#[test]
fn a_turn_that_cannot_be_recorded_starts_no_agent() {
    // There is room for nothing, or only for the first of its lines.
    for room in [0, 120] {
        let w = Workspace::new();
        install(&w, "claude", &claude::whole("Never."));
        let mut turn = cramped(&w, "record", room);
        let code = wait_for("the turn to end", || turn.child.try_wait().unwrap());
        assert_eq!(code.code(), Some(1), "{room}: {}", turn.errors());
        assert!(!w.0.join("agent/processes").exists(), "{room}: it started");
        let record = fs::read_to_string(turn.dir.join("record")).unwrap();
        assert_eq!(record.contains("turn.started"), room != 0, "{record}");
    }
}

/// Windows has no limit for the size of a file.
#[cfg(unix)]
#[test]
fn error_output_that_cannot_be_kept_changes_nothing() {
    let w = Workspace::new();
    let mut script = vec![json!({"errors": "A word of warning.\n"})];
    script.extend(claude::whole("Done."));
    install(&w, "claude", &script);
    let mut turn = cramped(&w, "errors", 0);
    let events = turn.end();
    assert_eq!(result(&events)["outcome"], "completed");
    assert_eq!(turn.child.wait().unwrap().code(), Some(0));
}

#[test]
fn a_stop_while_the_agent_tells_its_version_leaves_its_end_open() {
    let w = Workspace::new();
    install(&w, "claude", &claude::whole("Never."));
    keep_the_version(&w);
    let mut turn = begin(&w, "turn-1", &about(&w, "claude", "review"), &[]);
    marked(&w, "asked");
    // Nothing waits for that program once it is told to end.
    let events = stop_and_say(&w, &mut turn, "unknown");
    assert_eq!(delivered(&events), ["not_arrived"]);
    assert!(!w.0.join("agent/processes").exists());
}

#[test]
fn a_stop_after_launch_before_the_agent_reads_ends_its_children() {
    let w = Workspace::new();
    let script = hold_with_child(Vec::new());
    let mut turn = launch(&w, "codex", "review", &script);
    marked(&w, "up");
    let events = stop(&w, &mut turn);
    assert_eq!(delivered(&events), ["not_arrived"]);
    assert!(heard(&w).is_empty());
}

#[test]
fn a_reason_of_the_agent_is_passed_on() {
    let limit = json!({"type": "rate_limit_event", "rate_limit_info": {
        "status": "rejected", "rateLimitType": "five_hour", "utilization": 1.0,
        "resetsAt": 1_798_600_000}});
    let error = json!({"type": "assistant", "error": "rate_limit",
        "message": {"id": "m", "content": []}});
    let mut limited = claude::open("default");
    limited.extend([
        super::super::scripts::say(limit),
        super::super::scripts::say(error),
        claude::broke("You have reached your limit."),
    ]);
    let mut out = claude::open("default");
    out.push(claude::broke("Invalid API key. Please run /login"));
    let mut other = claude::open("default");
    other.push(claude::broke("The model is not there."));
    for (script, cause, error) in [
        (
            limited,
            "limit",
            "Claude Code has reached a usage limit. You have reached your limit.",
        ),
        (
            out,
            "not_signed_in",
            "Claude Code is not signed in. Invalid API key. Please run /login",
        ),
        (other, "agent_error", "The model is not there."),
    ] {
        let w = Workspace::new();
        let events = run(&w, "claude", "review", &script);
        assert_eq!(failed(&events, cause)["error"], error);
        let limits = of(&events, "agent.limit");
        assert_eq!(limits.len(), usize::from(cause == "limit"));
        assert!(limits.iter().all(|it| it["resets_at"] == 1_798_600_000));
    }
}

#[test]
fn nothing_is_started_when_it_must_not_be() {
    let w = Workspace::new();
    let whole = claude::whole("Never.");
    let refused = |about: &Value, cause: &str| {
        let mut turn = begin(&w, &format!("turn-{cause}"), about, &[]);
        let events = turn.end();
        let error = failed(&events, cause)["error"].clone();
        assert_eq!(types(&events)[0], "turn.started");
        assert!(of(&events, "agent.starting").is_empty());
        assert_eq!(delivered(&events), ["not_arrived"]);
        assert!(heard(&w).is_empty());
        error
    };
    refused(&about(&w, "claude", "review"), "not_installed");

    install(&w, "claude", &whole);
    let mut other = about(&w, "claude", "review");
    other["agent"]["program"] = json!(file(&w.0.join("other"), "claude"));
    refused(&other, "program_changed");

    let mut entered = about(&w, "claude", "read");
    entered["agent"] = json!({"id": "example-1", "kind": "acp", "name": "Example agent",
        "program": file(&w.0.join("bin"), "claude"), "command": ["claude"]});
    refused(&entered, "cannot_read_only");
    entered["mode"] = "review".into();
    refused(&entered, "agent_error");
}

#[test]
fn a_program_that_the_project_brings_along_is_none_to_run() {
    let w = Workspace::new();
    install(&w, "claude", &claude::whole("Done."));
    // The project's own stands first on the search path.
    let own = file(&w.work().join("bin"), "claude");
    put_script(&own, "#!/bin/sh\necho > ran\n", "@echo > ran\n");
    let known = file(&w.0.join("bin"), "claude");
    let both = [&own, &known].map(|it| it.parent().unwrap());
    let both = std::env::join_paths(both).unwrap();
    let both = both.to_str().unwrap();
    let mut turn = begin(
        &w,
        "turn-1",
        &about(&w, "claude", "review"),
        &[("PATH", both)],
    );
    assert_eq!(result(&turn.end())["outcome"], "completed");
    assert!(!w.work().join("ran").exists());

    // A home folder holds the person's own programs, also as a project.
    let mut at_home = about(&w, "claude", "review");
    fs::remove_file(&own).unwrap();
    fs::rename(known, &own).unwrap();
    at_home["agent"]["program"] = json!(own);
    let home = w.work().display().to_string();
    let more = [("PATH", both), ("HOME", &home), ("USERPROFILE", &home)];
    let mut turn = begin(&w, "turn-2", &at_home, &more);
    assert_eq!(
        result(&turn.end())["outcome"],
        "completed",
        "{}",
        turn.errors()
    );
}

#[test]
fn an_agent_that_is_too_old_gets_no_message() {
    for (program, version) in [
        ("claude", "2.1.9 (Claude Code)"),
        ("codex", "codex-cli 0.1.0"),
    ] {
        let w = Workspace::new();
        w.put("agent/version", version);
        let events = run(&w, program, "review", &[]);
        let end = failed(&events, "too_old");
        assert!(
            end["error"].as_str().unwrap().contains(" or later."),
            "{end}"
        );
        assert!(
            end["next"]
                .as_str()
                .unwrap()
                .contains(&format!("`{program} update`"))
        );
        assert_eq!(delivered(&events), ["not_arrived"]);
        assert!(heard(&w).is_empty());
        gone(&w);
        assert!(!w.0.join("agent/processes").exists(), "{program}");
    }
}

#[test]
fn a_failed_version_command_cannot_start_a_dialogue() {
    let w = Workspace::new();
    put_script(
        &file(&w.0.join("bin"), "claude"),
        r#"#!/bin/sh
if [ "$1" = --version ]; then echo '9.8.7 (Claude Code)'; exit 1; fi
echo ran > launched
"#,
        r#"@echo off
if "%~1"=="--version" (
    echo 9.8.7 ^(Claude Code^)
    exit /b 1
)
echo ran > launched
"#,
    );
    let mut turn = begin(&w, "turn-1", &about(&w, "claude", "review"), &[]);
    let events = turn.end();
    let end = failed(&events, "protocol");
    assert_eq!(end["next"], LOOK);
    assert!(!w.work().join("launched").exists());
    assert_eq!(delivered(&events), ["not_arrived"]);
}

const LOOK: &str = "Run `claude` in a terminal to see what is wrong, then send the message again.";

#[test]
fn a_program_that_cannot_start_is_told_as_such() {
    let w = Workspace::new();
    let program = file(&w.0.join("bin"), "claude");
    put_script(&program, "#!/missing/interpreter\n", "");
    #[cfg(windows)]
    {
        fs::remove_file(&program).unwrap();
        fs::write(program.with_extension("exe"), "not a program").unwrap();
    }
    let mut about = about(&w, "claude", "review");
    if cfg!(windows) {
        about["agent"]["program"] = json!(program.with_extension("exe"));
    }
    let mut turn = begin(&w, "turn-1", &about, &[]);
    let events = turn.end();
    let end = failed(&events, "crashed");
    let error = end["error"].as_str().unwrap();
    assert!(
        error.starts_with("Claude Code could not be started: "),
        "{end}"
    );
    assert_eq!(end["next"], LOOK);
    assert_eq!(delivered(&events), ["not_arrived"]);
}

/// The lowest version is what the driver's promises rest on.
#[test]
fn an_agent_whose_version_nobody_can_read_gets_no_message() {
    for program in ["claude", "codex"] {
        let w = Workspace::new();
        w.put("agent/version", "tide");
        let script = if program == "claude" {
            claude::whole("Never.")
        } else {
            let mut steps = codex::open();
            steps.push(codex::done("completed"));
            steps
        };
        let events = run(&w, program, "review", &script);
        let end = failed(&events, "protocol");
        let error = end["error"].as_str().unwrap();
        assert!(error.contains("could not read the version"), "{end}");
        assert!(error.contains(" or later."), "{end}");
        assert_eq!(delivered(&events), ["not_arrived"]);
        assert!(heard(&w).is_empty());
        gone(&w);
        assert!(!w.0.join("agent/processes").exists(), "{program}");
    }
}

#[test]
fn a_turn_of_another_agent_has_the_folder_alone_even_to_read() {
    let w = Workspace::new();
    let mut script = claude::open("plan");
    script.extend([
        json!({"mark": "up"}),
        json!({"await": "on"}),
        claude::done(),
    ]);
    let mut first = launch(&w, "claude", "read", &script);
    marked(&w, "up");
    let mut second = begin(&w, "turn-2", &about(&w, "claude", "read"), &[]);
    let events = second.end();
    let busy = failed(&events, "folder_busy");
    assert_eq!(
        busy["error"],
        "Another turn is working in this folder. Wait until it is done or stop it, then try again."
    );
    assert_eq!(delivered(&events), ["not_arrived"]);
    go(&w, "on");
    assert_eq!(result(&first.end())["outcome"], "completed");
}

/// Wherever the process is when it dies, all that it started ends, the
/// folder is not taken for one at work, and nobody is told a result.
#[test]
fn a_crash_of_the_turn_leaves_nothing_running() {
    let mut background = claude::open("default");
    background.extend([claude::background(&["make watch"]), claude::done()]);
    for script in [
        claude::greet()[..1].to_vec(),
        claude::greet(),
        working(),
        asking(),
        background,
    ] {
        crash_and_resume(true, &hold_with_child(script));
    }
}

#[test]
fn a_crash_during_the_version_check_leaves_no_dialogue_to_resume() {
    crash_and_resume(false, &hold_with_child(Vec::new()));
}

#[test]
fn a_crash_after_launch_before_the_first_read_still_frees_the_folder() {
    let w = Workspace::new();
    let mut turn = launch(&w, "codex", "review", &hold_with_child(Vec::new()));
    marked(&w, "up");
    turn.child.kill().unwrap();
    let events = turn.end();
    assert!(of(&events, "result").is_empty());
    gone(&w);
    assert!(heard(&w).is_empty());
    // Codex has not answered the greeting, so there is no thread to resume.
    let mut again = codex::open();
    again.push(codex::done("completed"));
    install(&w, "codex", &again);
    let mut about = about(&w, "codex", "review");
    about["session"] = events[0]["session"].clone();
    let mut next = begin(&w, "turn-2", &about, &[]);
    let events = next.end();
    assert_eq!(result(&events)["outcome"], "completed", "{}", next.errors());
}

fn crash_and_resume(greeted: bool, script: &[Value]) {
    let w = Workspace::new();
    install(&w, "claude", script);
    if !greeted {
        keep_the_version(&w);
    }
    let mut turn = begin(&w, "turn-1", &about(&w, "claude", "review"), &[]);
    if greeted {
        marked(&w, "up");
    } else {
        marked(&w, "asked");
    }
    turn.child.kill().unwrap();
    let events = turn.end();
    assert!(of(&events, "result").is_empty());
    gone(&w);
    if !greeted {
        assert!(!w.0.join("agent/processes").exists());
    }
    // The folder is free again, and the chat goes on from what is
    // known of it. An agent that was told nothing has no conversation.
    let mut again = if greeted {
        claude::reopen("default")
    } else {
        fs::remove_file(w.0.join("agent/silent")).unwrap();
        claude::open("default")
    };
    again.extend([claude::text("m1", "Here again."), claude::done()]);
    install(&w, "claude", &again);
    let mut about = about(&w, "claude", "review");
    about["session"] = events[0]["session"].clone();
    let mut next = begin(&w, "turn-2", &about, &[]);
    let events = next.end();
    assert_eq!(result(&events)["outcome"], "completed", "{}", next.errors());
}

#[test]
fn a_version_on_standard_error_cannot_start_a_turn() {
    let w = Workspace::new();
    put_script(
        &file(&w.0.join("bin"), "claude"),
        "#!/bin/sh\nif [ \"$1\" = --version ]; then echo '9.8.7 (Claude Code)' >&2; exit 0; fi\necho ran > launched\n",
        "@echo off\nif not \"%~1\"==\"--version\" goto launch\n1>&2 echo 9.8.7 (Claude Code)\nexit /b 0\n:launch\necho ran > launched\n",
    );
    let mut turn = begin(&w, "turn-1", &about(&w, "claude", "read"), &[]);
    let events = turn.end();
    assert!(!w.work().join("launched").exists());
    failed(&events, "protocol");
    assert_eq!(delivered(&events), ["not_arrived"]);
}

#[test]
fn a_silent_version_check_cannot_suggest_an_update() {
    let w = Workspace::new();
    install(&w, "claude", &[]);
    keep_the_version(&w);
    let mut turn = begin(
        &w,
        "turn-1",
        &about(&w, "claude", "read"),
        &[("AXIO_DEV_AGENT_START_MS", "700")],
    );
    let events = turn.end();
    let end = failed(&events, "start_timeout");
    assert!(
        end["error"].as_str().unwrap().contains("version in time"),
        "{end}"
    );
    assert!(!end["next"].as_str().unwrap().contains("update"));
    assert_eq!(delivered(&events), ["not_arrived"]);
    gone(&w);
}
