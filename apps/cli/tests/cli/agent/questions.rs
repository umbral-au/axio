//! What the agent asks, who answers, and that nothing is ever allowed
//! because nobody did.

use super::super::super::runs::{A_WHILE, keep, working};
use super::*;

fn run_line(line: &str) -> Value {
    json!({ "command": line })
}

/// A turn that asks for each of these commands at once, hears all answers
/// and is done.
fn asks(lines: &[&str]) -> Vec<Value> {
    let mut script = claude::open("default");
    for (at, line) in lines.iter().enumerate() {
        let (id, request) = (format!("t{at}"), format!("q{at}"));
        script.push(claude::tool(&id, "Bash", run_line(line)));
        script.push(claude::ask(&request, &id, "Bash", run_line(line)));
    }
    script.extend((0..lines.len()).map(|at| claude::answer(&format!("q{at}"))));
    script.extend([claude::text("m9", "Done."), claude::done()]);
    script
}

#[test]
fn two_questions_at_once_are_asked_one_after_the_other() {
    let w = Workspace::new();
    let mut turn = launch(&w, "claude", "review", &asks(&["make one", "make two"]));
    assert_eq!(turn.asked(1)["action"], "make one");
    std::thread::sleep(A_WHILE);
    assert_eq!(of(&turn.events(), "desktop.review").len(), 1);
    // Silence is no answer.
    assert_eq!((told(&w, "q0"), told(&w, "q1")), (vec![], vec![]));
    yes(&turn.dir, 1);
    let second = turn.asked(2);
    assert_eq!(second["action"], "make two");
    assert_eq!(told(&w, "q1"), [] as [Value; 0]);
    reply(
        &turn.dir,
        2,
        &json!({"request": 2, "allow": false, "note": "Use make tidy."}),
    );
    let events = turn.end();
    assert_eq!(result(&events)["outcome"], "completed");
    // Exactly what it asked for, this one time and nothing for later.
    assert_eq!(
        told(&w, "q0"),
        [json!({"behavior": "allow", "updatedInput": {"command": "make one"}})]
    );
    assert_eq!(
        told(&w, "q1"),
        [json!({"behavior": "deny",
            "message": "The person declined this and says: Use make tidy."})]
    );
}

#[test]
fn a_question_shows_exactly_what_would_be_allowed() {
    let w = Workspace::new();
    let hidden = "echo a\u{202e}b \u{200b}c\necho d";
    let secret = "deploy --token ghp_0123456789abcdefghijABCDEFGHIJ";
    let long = format!("echo {}", "x".repeat(1024 * 1024));
    let mut turn = launch(&w, "claude", "review", &asks(&[hidden, secret, &long]));
    let first = turn.asked(1);
    assert_eq!(first["action"], "echo a\\u{202e}b \\u{200b}c\necho d");
    assert!(first.get("omitted").is_none());
    reply(&turn.dir, 1, &json!({"request": 1, "allow": false}));

    // What was filtered or is too long to show whole nobody can allow, and
    // an answer that tries is none. The same is asked again.
    let second = turn.asked(2);
    assert_eq!(second["part"], "deploy --token [redacted]");
    assert!(second.get("action").is_none() && second["omitted"] == 1);
    yes(&turn.dir, 2);
    assert_eq!(turn.asked(3)["part"], second["part"]);
    assert_eq!(told(&w, "q1"), [] as [Value; 0]);
    reply(&turn.dir, 3, &json!({"request": 3, "allow": false}));
    let fourth = turn.asked(4);
    assert_eq!(fourth["part"].as_str().unwrap().len(), 1024 * 1024);
    assert_eq!(fourth["omitted"], 1);
    reply(&turn.dir, 4, &json!({"request": 4, "allow": false}));

    let events = turn.end();
    assert_eq!(result(&events)["outcome"], "completed");
    assert_eq!(of(&events, "request.withdrawn")[0]["request"], 2);
    assert_eq!(notices(&events).len(), 1);
    for request in ["q0", "q1", "q2"] {
        assert_eq!(told(&w, request)[0]["behavior"], "deny", "{request}");
    }
    let record = fs::read_to_string(turn.dir.join("record")).unwrap();
    assert!(!record.contains("ghp_0123456789"));
}

#[test]
fn what_lies_outside_is_told_with_its_place_and_never_allowed_again_by_itself() {
    let w = Workspace::new();
    let line = "cat /made/up/notes";
    let mut script = claude::open("default");
    script.extend([
        claude::tool("f", "Read", json!({"file_path": "$own/file"})),
        claude::tool("r", "Read", json!({"file_path": "/made/up/table"})),
        claude::output("r", "tide", false),
        claude::tool("t", "Bash", json!({"command": line})),
        claude::ask("q", "t", "Bash", json!({"command": line})),
        claude::answer("q"),
        claude::done(),
    ]);
    let mut turn = launch(&w, "claude", "review", &script);
    let asked = turn.asked(1);
    assert_eq!(
        (&asked["outside"], &asked["repeat"]),
        (&json!(true), &json!(false))
    );
    assert_eq!(asked["places"], json!(["/made/up/notes"]));
    yes(&turn.dir, 1);
    let events = turn.end();
    let steps = of(&events, "item.started").into_iter();
    let steps = steps.filter(|it| it["item"]["type"] == "agent_step");
    let places: Vec<_> = steps
        .map(|it| (it["item"]["outside"].clone(), it["item"]["places"].clone()))
        .collect();
    let place = |place: &str| (json!(true), json!([place]));
    assert_eq!(
        places,
        [
            (json!(false), Value::Null),
            place("/made/up/table"),
            place("/made/up/notes")
        ]
    );
}

#[test]
fn an_answer_that_is_early_or_damaged_grants_nothing() {
    let w = Workspace::new();
    install(&w, "claude", &asks(&["make one"]));
    let dir = prepare(&w, "turn-1", &about(&w, "claude", "review"));
    // There before the question.
    yes(&dir, 1);
    let mut turn = follow(&w, "turn-1", dir, &[]);
    assert_eq!(turn.asked(1)["action"], "make one");
    let mut number = 2;
    for damaged in [
        "{\"request\":2,\"allow\":true}",
        "{\"request\":2,\"allow\":true}\n",
        "{\"request\":4,\"allow\":true,\"allow\":true}\n",
        "{\"request\":5,\"allow\":true,\"note\":\"yes\"}\n",
        "{\"request\":6,\"answers\":[]}\n",
        "yes\n",
        "",
    ] {
        turn.asked(number);
        answer(&turn.dir, number, damaged);
        number += 1;
    }
    let last = turn.asked(number);
    assert_eq!(last["action"], "make one");
    assert_eq!(told(&w, "q0"), [] as [Value; 0]);
    yes(&turn.dir, number);
    let events = turn.end();
    assert_eq!(result(&events)["outcome"], "completed", "{}", turn.errors());
    assert_eq!(told(&w, "q0").len(), 1);
    // Each is said out loud and taken back, and every number is new.
    assert_eq!(notices(&events).len() as u64, number - 1);
    let asked: Vec<u64> = of(&events, "desktop.review")
        .iter()
        .map(|it| it["request"].as_u64().unwrap())
        .collect();
    assert_eq!(asked, (1..=number).collect::<Vec<_>>());
    let withdrawn = of(&events, "request.withdrawn").len() as u64;
    assert_eq!(withdrawn, number - 1);
}

#[test]
fn an_answer_that_comes_with_a_withdrawal_reaches_no_other_request() {
    let w = Workspace::new();
    let mut script = claude::open("default");
    for (at, line) in ["make one", "make two", "make three"].iter().enumerate() {
        let (id, request) = (format!("t{at}"), format!("q{at}"));
        script.push(claude::tool(&id, "Bash", run_line(line)));
        script.push(claude::ask(&request, &id, "Bash", run_line(line)));
    }
    script.extend([
        json!({"await": "answered"}),
        // One that was never shown, and the one that is.
        claude::cancel("q1"),
        claude::cancel("q0"),
        claude::answer("q2"),
        claude::text("m9", "Done."),
        claude::done(),
    ]);
    let mut turn = launch(&w, "claude", "review", &script);
    turn.asked(1);
    go(&w, "answered");
    yes(&turn.dir, 1);
    // The next one leaves no gap for the one that nobody saw.
    let next = turn.asked(2);
    assert_eq!(next["action"], "make three");
    std::thread::sleep(A_WHILE);
    assert_eq!(
        told(&w, "q2"),
        [] as [Value; 0],
        "a yes went to another request"
    );
    reply(&turn.dir, 2, &json!({"request": 2, "allow": false}));
    let events = turn.end();
    assert_eq!(result(&events)["outcome"], "completed");
    assert_eq!(told(&w, "q1"), [] as [Value; 0]);
}

#[test]
fn a_request_that_changes_is_asked_again_under_a_new_number() {
    let w = Workspace::new();
    let mut script = claude::open("default");
    script.extend([
        claude::tool("t", "Bash", run_line("make one")),
        claude::ask("q", "t", "Bash", run_line("make one")),
        json!({"await": "seen"}),
        claude::ask("q", "t", "Bash", run_line("make all")),
        claude::answer("q"),
        claude::done(),
    ]);
    let mut turn = launch(&w, "claude", "review", &script);
    assert_eq!(turn.asked(1)["action"], "make one");
    go(&w, "seen");
    assert_eq!(turn.asked(2)["action"], "make all");
    yes(&turn.dir, 1);
    std::thread::sleep(A_WHILE);
    assert_eq!(told(&w, "q"), [] as [Value; 0]);
    yes(&turn.dir, 2);
    let events = turn.end();
    assert_eq!(of(&events, "request.withdrawn")[0]["request"], 1);
    assert_eq!(told(&w, "q")[0]["updatedInput"]["command"], "make all");
}

#[test]
fn a_question_in_words_waits_for_a_person_in_every_turn() {
    for mode in ["read", "review", "alone"] {
        let w = Workspace::new();
        let questions = json!({"questions": [
            {"question": "Which table?", "header": "Table", "multiSelect": false,
                "options": [{"label": "Tide", "description": "High and low"}, {"label": "Moon"}]},
            {"question": "What else?", "multiSelect": true,
                "options": [{"label": "Dates"}, {"label": "Names"}]}]});
        let own = if mode == "read" { "plan" } else { "default" };
        let mut script = claude::open(own);
        script.extend([
            claude::ask("q", "t", "AskUserQuestion", questions),
            claude::answer("q"),
            claude::done(),
        ]);
        install(&w, "claude", &script);
        let dir = prepare(&w, "turn-1", &about(&w, "claude", mode));
        // The user has gone and lets the turn work on.
        keep(&dir, 0);
        let mut turn = follow(&w, "turn-1", dir, &[]);
        let asked = event(&turn, &json!({"type": "desktop.question"}));
        assert_eq!(
            asked,
            json!({"type": "desktop.question", "request": 1, "questions": [
                {"text": "Which table?", "many": false, "free": true, "options": [
                    {"label": "Tide", "detail": "High and low"}, {"label": "Moon", "detail": ""}]},
                {"text": "What else?", "many": true, "free": true, "options": [
                    {"label": "Dates", "detail": ""}, {"label": "Names", "detail": ""}]}]})
        );
        std::thread::sleep(A_WHILE);
        assert_eq!(told(&w, "q"), [] as [Value; 0], "{mode}");
        // A yes is no answer to it.
        yes(&turn.dir, 1);
        event(&turn, &json!({"type": "desktop.question", "request": 2}));
        reply(
            &turn.dir,
            2,
            &json!({"request": 2, "answers": [
                {"options": [0], "text": ""}, {"options": [1, 0], "text": "and the harbour"}]}),
        );
        assert_eq!(result(&turn.end())["outcome"], "completed");
        assert_eq!(
            told(&w, "q")[0]["updatedInput"]["answers"],
            json!({"Which table?": "Tide", "What else?": "Names, Dates, and the harbour"})
        );
    }
}

#[test]
fn a_turn_that_may_only_read_declines_every_request_unseen() {
    let w = Workspace::new();
    let requests = [
        ("Bash", json!({"command": "make tidy"})),
        ("Write", json!({"file_path": "a.md", "content": "a"})),
        (
            "Edit",
            json!({"file_path": "a.md", "old_string": "a", "new_string": "b"}),
        ),
        ("NotebookEdit", json!({"notebook_path": "a.ipynb"})),
        ("Read", json!({"file_path": "/etc/hosts"})),
        ("WebFetch", json!({"url": "https://example.com"})),
        ("WebSearch", json!({"query": "tides"})),
        ("Agent", json!({"description": "Look around"})),
        ("mcp__tables__drop", json!({"name": "tides"})),
        ("ExitPlanMode", json!({"plan": "1. Tidy up\n2. Go home"})),
    ];
    let mut script = claude::open("plan");
    for (at, (name, input)) in requests.iter().enumerate() {
        let request = format!("q{at}");
        script.push(claude::ask(
            &request,
            &format!("t{at}"),
            name,
            input.clone(),
        ));
        script.push(claude::answer(&request));
    }
    script.push(claude::done());
    let mut turn = launch(&w, "claude", "read", &script);
    let events = turn.end();
    assert_eq!(result(&events)["outcome"], "completed", "{}", turn.errors());
    assert_eq!(of(&events, "desktop.review"), [] as [&Value; 0]);
    for (at, (name, _)) in requests.iter().enumerate() {
        assert_eq!(told(&w, &format!("q{at}"))[0]["behavior"], "deny", "{name}");
    }
    let notices = notices(&events);
    assert_eq!(notices.len(), requests.len());
    assert_eq!(
        notices[0],
        "Declined, as this turn may only read: Run a command."
    );
    // The plan itself is something to read.
    assert!(notices[requests.len() - 1].starts_with("This turn may only read."));
    let plan = json!({"type": "message", "text": "1. Tidy up\n2. Go home"});
    assert!(
        events
            .iter()
            .any(|it| it["type"] == "item.completed" && it["item"] == plan)
    );
    // On Windows a script hands them on, and each has to arrive as it was.
    let arguments = w.get("agent/arguments");
    assert!(
        arguments.contains(
            "--permission-mode\nplan\n--tools\nRead,Glob,Grep,TodoWrite,AskUserQuestion,ExitPlanMode\n--strict-mcp-config\n--settings\n{\"disableAllHooks\":true,\"disableSkillShellExecution\":true}\n--session-id\n"
        ),
        "{arguments}"
    );
}

#[test]
fn only_read_only_turns_override_the_git_instructions_setting() {
    for (mode, permission, expected) in [("read", "plan", "1"), ("review", "default", "0")] {
        let w = Workspace::new();
        let mut script = claude::open(permission);
        script.extend([claude::text("m1", "Done."), claude::done()]);
        install(&w, "claude", &script);
        let name = "CLAUDE_CODE_DISABLE_GIT_INSTRUCTIONS";
        let mut turn = begin(&w, "turn-1", &about(&w, "claude", mode), &[(name, "0")]);
        assert_eq!(
            result(&turn.end())["outcome"],
            "completed",
            "{}",
            turn.errors()
        );
        let environment = w.get("agent/environment");
        let values: Vec<_> = environment
            .lines()
            .filter_map(|line| line.split_once('='))
            .filter_map(|(key, value)| key.eq_ignore_ascii_case(name).then_some(value))
            .collect();
        assert_eq!(values, [expected], "{mode}");
    }
}

/// A command that a rule allows runs outside its sandbox, without a request.
#[test]
fn codex_gets_no_turn_that_may_only_read() {
    let w = Workspace::new();
    // It does not even look whether the folder is free.
    let mut script = claude::open("default");
    script.extend([
        json!({"mark": "up"}),
        json!({"await": "on"}),
        claude::done(),
    ]);
    let mut other = launch(&w, "claude", "review", &script);
    marked(&w, "up");
    install(&w, "codex", &codex::open());
    let mut turn = begin(&w, "turn-2", &about(&w, "codex", "read"), &[]);
    let events = turn.end();
    let refused = result(&events);
    assert_eq!(refused["cause"], "cannot_read_only", "{refused}");
    assert_eq!(
        (&refused["error"], &refused["next"]),
        (
            &json!("Codex cannot be kept from changing files."),
            &json!("Choose Review actions, or Axio's own agent for Read only.")
        )
    );
    assert_eq!(
        types(&events),
        ["turn.started", "agent.delivery", "turn.ended", "result"]
    );
    assert_eq!(events[1]["state"], "not_arrived");
    go(&w, "on");
    assert_eq!(result(&other.end())["outcome"], "completed");
    // Only the other agent ever ran.
    assert_eq!(w.get("agent/processes").lines().count(), 1);
}

#[test]
fn only_what_is_asked_after_the_window_left_is_allowed_without_it() {
    let w = Workspace::new();
    let mut script = claude::open("default");
    for at in 0..3 {
        let (id, request) = (format!("t{at}"), format!("q{at}"));
        let line = run_line(&format!("make {at}"));
        script.push(claude::tool(&id, "Bash", line.clone()));
        script.push(claude::ask(&request, &id, "Bash", line));
    }
    script.extend([
        claude::answer("q0"),
        claude::answer("q1"),
        claude::answer("q2"),
        claude::done(),
    ]);
    install(&w, "claude", &script);
    let dir = prepare(&w, "turn-1", &about(&w, "claude", "alone"));
    let window = open_window(&dir);
    let mut turn = follow(&w, "turn-1", dir, &[]);
    turn.asked(1);
    std::thread::sleep(A_WHILE);
    // The window answers for the user while it is there.
    assert_eq!(told(&w, "q0"), [] as [Value; 0]);
    // It had not read as far as the question when it left. The process
    // knows that it was open, so it still waits for a person.
    keep(&turn.dir, 0);
    drop(window);
    std::thread::sleep(A_WHILE);
    assert_eq!(told(&w, "q0"), [] as [Value; 0]);
    assert!(!turn.dir.join("answer-1").exists());
    yes(&turn.dir, 1);
    let events = turn.end();
    assert_eq!(result(&events)["outcome"], "completed", "{}", turn.errors());
    // What came later the turn allows itself, and leaves a note of it.
    for (request, number) in [("q1", 2), ("q2", 3)] {
        assert_eq!(told(&w, request)[0]["behavior"], "allow", "{request}");
        let note = fs::read_to_string(turn.dir.join(format!("answer-{number}"))).unwrap();
        assert_eq!(note, format!("{{\"request\":{number},\"allow\":true}}\n"));
    }
}

/// The sandbox stopped the first try before the agent asked at all.
#[test]
fn a_second_try_waits_for_a_person_after_the_window_left() {
    let w = Workspace::new();
    let mut second = codex::ask(7, "c", "make tidy", "$own/folder");
    second["say"]["params"]["approvalId"] = "sandbox-retry:1".into();
    let mut script = codex::open();
    script.extend([
        json!({"mark": "up"}),
        json!({"await": "left"}),
        codex::command("c", "make tidy", "inProgress"),
        second,
        codex::answer(7),
        codex::command("d", "make neat", "inProgress"),
        codex::ask(8, "d", "make neat", "$own/folder"),
        codex::answer(8),
        codex::done("completed"),
    ]);
    install(&w, "codex", &script);
    let dir = prepare(&w, "turn-1", &about(&w, "codex", "alone"));
    let window = open_window(&dir);
    let mut turn = follow(&w, "turn-1", dir, &[]);
    marked(&w, "up");
    keep(&turn.dir, 0);
    drop(window);
    go(&w, "left");
    assert_eq!(turn.asked(1)["tried"], true);
    std::thread::sleep(3 * A_WHILE);
    assert!(!turn.dir.join("answer-1").exists(), "nobody allowed this");
    assert!(working(&turn.dir), "{}", turn.errors());
    let said = |id: u64| heard(&w).into_iter().find(|it| it["id"] == id);
    assert_eq!(said(7), None);
    yes(&turn.dir, 1);
    // The turn allows the first try of the next command itself.
    let events = turn.end();
    assert_eq!(result(&events)["outcome"], "completed", "{}", turn.errors());
    for id in [7, 8] {
        assert_eq!(said(id).unwrap()["result"]["decision"], "accept", "{id}");
    }
    assert!(turn.dir.join("answer-2").exists());
}

/// The next window finds question 2, and only its yes counts.
fn waits_for_a_person(w: &Workspace, mut turn: Turn) {
    assert_eq!(turn.asked(2)["action"], "make one");
    std::thread::sleep(3 * A_WHILE);
    assert!(!turn.dir.join("answer-2").exists(), "nobody allowed this");
    assert_eq!(told(w, "q0"), [] as [Value; 0]);
    let _window = open_window(&turn.dir);
    yes(&turn.dir, 2);
    let events = turn.end();
    assert_eq!(result(&events)["outcome"], "completed", "{}", turn.errors());
    let told = told(w, "q0");
    assert_eq!(told.len(), 1);
    assert_eq!(told[0]["behavior"], "allow");
}

#[test]
fn what_a_person_saw_is_never_allowed_without_them_after_a_damaged_answer() {
    let w = Workspace::new();
    install(&w, "claude", &asks(&["make one"]));
    let dir = prepare(&w, "turn-1", &about(&w, "claude", "alone"));
    let window = open_window(&dir);
    let turn = follow(&w, "turn-1", dir, &[]);
    turn.asked(1);
    keep(&turn.dir, 1);
    drop(window);
    answer(&turn.dir, 1, "{\"request\":1,\"allow\":fal");
    waits_for_a_person(&w, turn);
}

#[test]
fn what_a_person_saw_is_theirs_too_when_the_agent_asks_for_it_again() {
    let w = Workspace::new();
    let mut script = claude::open("default");
    let ask = || claude::ask("q0", "t0", "Bash", run_line("make one"));
    script.extend([
        claude::tool("t0", "Bash", run_line("make one")),
        ask(),
        json!({"await": "left"}),
        claude::cancel("q0"),
        ask(),
        claude::answer("q0"),
        claude::done(),
    ]);
    install(&w, "claude", &script);
    let dir = prepare(&w, "turn-1", &about(&w, "claude", "alone"));
    let window = open_window(&dir);
    let turn = follow(&w, "turn-1", dir, &[]);
    turn.asked(1);
    keep(&turn.dir, 1);
    drop(window);
    go(&w, "left");
    waits_for_a_person(&w, turn);
}

#[test]
fn a_helpers_request_waits_beside_a_question_in_words() {
    let w = Workspace::new();
    let of_helper = |mut message: Value, id: &str| {
        message["say"]["parent_tool_use_id"] = id.into();
        message["say"]["agent_id"] = "h".into();
        message
    };
    let mut ask = claude::ask("q1", "t1", "Bash", run_line("make one"));
    ask["say"]["request"]["agent_id"] = "h".into();
    let words = json!({"questions": [{"question": "Which table?", "multiSelect": false,
        "options": [{"label": "Tide"}, {"label": "Moon"}]}]});
    let mut script = claude::open("default");
    script.extend([
        claude::tool("h1", "Agent", json!({"description": "Look around"})),
        super::super::scripts::say(json!({"type": "system", "subtype": "task_started",
            "task_id": "h", "tool_use_id": "h1", "description": "Look around",
            "task_type": "local_agent"})),
        of_helper(claude::tool("t1", "Bash", run_line("make one")), "h1"),
        ask,
        claude::ask("q2", "t2", "AskUserQuestion", words),
        claude::tool("t3", "Bash", run_line("make two")),
        claude::ask("q3", "t3", "Bash", run_line("make two")),
        // The one in the middle goes away while the first is open.
        json!({"await": "seen"}),
        claude::cancel("q2"),
        claude::ask(
            "q4",
            "t4",
            "AskUserQuestion",
            json!({"questions": [
            {"question": "And now?", "multiSelect": false,
                "options": [{"label": "Yes"}, {"label": "No"}]}]}),
        ),
        claude::answer("q1"),
        claude::answer("q3"),
        claude::answer("q4"),
        claude::done(),
    ]);
    let mut turn = launch(&w, "claude", "review", &script);
    let first = turn.asked(1);
    let helper = json!({"id": "turn-1/1", "parent": null, "name": "Look around"});
    assert_eq!(
        (&first["action"], &first["actor"]),
        (&json!("make one"), &helper)
    );
    go(&w, "seen");
    std::thread::sleep(A_WHILE);
    yes(&turn.dir, 1);
    let second = turn.asked(2);
    assert_eq!(second["action"], "make two");
    assert!(second.get("actor").is_none());
    reply(&turn.dir, 2, &json!({"request": 2, "allow": false}));
    let third = event(&turn, &json!({"type": "desktop.question"}));
    assert_eq!(
        (&third["request"], &third["questions"][0]["text"]),
        (&json!(3), &json!("And now?"))
    );
    reply(
        &turn.dir,
        3,
        &json!({"request": 3, "answers": [{"options": [1]}]}),
    );

    let events = turn.end();
    assert_eq!(result(&events)["outcome"], "completed");
    assert_eq!(told(&w, "q1")[0]["behavior"], "allow");
    assert_eq!(told(&w, "q3")[0]["behavior"], "deny");
    assert_eq!(
        told(&w, "q4")[0]["updatedInput"]["answers"],
        json!({"And now?": "No"})
    );
    assert_eq!(told(&w, "q2"), [] as [Value; 0]);
    let steps = of(&events, "item.started").into_iter();
    let by: Vec<_> = steps
        .filter(|it| {
            it["item"]["target"]
                .as_str()
                .is_some_and(|it| it.starts_with("make"))
        })
        .map(|it| it["item"]["actor"].clone())
        .collect();
    assert_eq!(by, [helper, Value::Null]);
}
