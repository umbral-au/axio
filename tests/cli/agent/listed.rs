//! What `axio agents` says about the program of another agent, and `axio
//! runs` about a turn of it.

use super::*;

/// The turn as `axio runs --json` has it, once `doing` fits.
fn doing(w: &Workspace, doing: &str) -> Value {
    wait_for(doing, || {
        let shown = ok(&super::super::run(w, &["runs", "--json"]));
        let row: Value = serde_json::from_str(shown.lines().next()?).unwrap();
        (row["doing"] == doing).then_some(row)
    })
}

fn says(w: &Workspace) -> String {
    let shown = ok(&super::super::run(w, &["runs"]));
    let columns: Vec<_> = shown.trim_end().split("  ").collect();
    columns[2].trim().to_owned()
}

#[test]
fn the_program_that_a_turn_would_run_is_listed_as_ready() {
    let w = Workspace::new();
    install(&w, "claude", &[]);
    let account = r#"{"loggedIn": true, "authMethod": "claude.ai", "subscriptionType": "max"}"#;
    w.put("agent/account", account);
    let shown = ok(&quiet(&w, &["agents", "--json"]).output().unwrap());
    let claude: Value = serde_json::from_str(shown.lines().next().unwrap()).unwrap();
    let program = about(&w, "claude", "review")["agent"]["program"].clone();
    assert_eq!(claude["program"], program);
    assert_eq!(claude["version"], "9.8.7");
    assert_eq!(claude["state"], "ready", "{claude}");
    assert_eq!(claude["plan"], "max");
}

#[test]
fn a_turn_of_another_agent_is_listed_with_its_name_and_what_it_does() {
    let w = Workspace::new();
    let line = json!({"command": "make tidy"});
    let mut script = vec![json!({"await": "begin"})];
    script.extend(claude::open("default"));
    script.extend([
        json!({"await": "ask"}),
        claude::tool("t", "Bash", line.clone()),
        claude::ask("q", "t", "Bash", line),
        json!({"await": "more"}),
        claude::text("m", "Meanwhile."),
        json!({"await": "withdraw"}),
        claude::cancel("q"),
        json!({"await": "end"}),
        claude::output("t", "tidy", false),
        claude::done(),
    ]);
    let mut turn = launch(&w, "claude", "review", &script);
    assert_eq!(doing(&w, "start")["agent"], "Claude Code");
    assert_eq!(says(&w), "Claude Code: starting");
    go(&w, "begin");
    doing(&w, "model");
    assert_eq!(says(&w), "Claude Code: thinking");

    go(&w, "ask");
    let row = doing(&w, "question");
    assert_eq!(
        (&row["state"], &row["tool"]),
        (&json!("waiting"), &json!("run"))
    );
    assert!(row["waiting_since"].is_string());
    assert_eq!(says(&w), "Claude Code: asks to run a command");
    // The agent goes on, and nobody knows any more when it asked.
    go(&w, "more");
    event(&turn, &json!({"type": "item.completed"}));
    let row = doing(&w, "question");
    assert_eq!(
        (&row["state"], &row["waiting_since"]),
        (&json!("waiting"), &Value::Null)
    );

    go(&w, "withdraw");
    let row = doing(&w, "tool");
    assert_eq!(
        (&row["state"], &row["tool"]),
        (&json!("working"), &json!("run"))
    );
    assert_eq!(says(&w), "Claude Code: running a command");
    go(&w, "end");
    assert_eq!(result(&turn.end())["outcome"], "completed");
}

#[test]
fn a_question_in_words_and_work_in_the_background_are_listed_as_such() {
    let w = Workspace::new();
    let words = json!({"questions": [{"question": "Which table?", "header": "Table",
        "multiSelect": false, "options": [{"label": "First", "description": ""},
            {"label": "Second", "description": ""}]}]});
    let mut script = claude::open("default");
    script.extend([
        claude::tool("t", "AskUserQuestion", words.clone()),
        claude::ask("q", "t", "AskUserQuestion", words),
        claude::answer("q"),
        claude::output("t", "First", false),
        claude::background(&["Watch the tide"]),
        claude::done(),
        json!({"await": "never"}),
    ]);
    let mut turn = launch(&w, "claude", "review", &script);
    let row = doing(&w, "question");
    assert_eq!(
        (&row["state"], &row["tool"]),
        (&json!("waiting"), &Value::Null)
    );
    assert_eq!(says(&w), "Claude Code: asks you a question");
    let first = json!({"request": 1, "answers": [{"options": [0]}]});
    reply(&turn.dir, 1, &first);
    doing(&w, "background");
    assert_eq!(
        says(&w),
        "Claude Code: waiting for its work in the background"
    );
    turn.stop();
    turn.end();
    gone(&w);
}
