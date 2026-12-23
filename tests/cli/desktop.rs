use super::*;
use serde_json::json;
use std::io::{BufRead, BufReader, Read};

fn run(
    w: &Workspace,
    calls: Value,
    options: &[&str],
    mut respond: impl FnMut(&Value) -> Option<Value>,
) -> Vec<Value> {
    run_raw(w, calls, options, |event| {
        respond(event).map(|answer| answer.to_string())
    })
}

/// Answers each review with the exact line `respond` returns.
fn run_raw(
    w: &Workspace,
    calls: Value,
    options: &[&str],
    mut respond: impl FnMut(&Value) -> Option<String>,
) -> Vec<Value> {
    w.put(
        "script.json",
        &json!({"replies":[calls,[{"text":"finished"}]]}).to_string(),
    );
    let mut child = start(
        axio_in(w, &["--print", "--json", "--strict", "--desktop-review"])
            .args(options)
            .env(SCRIPT, w.0.join("script.json"))
            .stdin(Stdio::piped()),
    );
    let mut input = child.stdin.take();
    writeln!(
        input.as_mut().unwrap(),
        "{}",
        json!("change\nthen verify\n{\"request\":1,\"allow\":true}")
    )
    .unwrap();
    let mut events = Vec::new();
    for line in BufReader::new(child.stdout.take().unwrap()).lines() {
        let event: Value = serde_json::from_str(&line.unwrap()).unwrap();
        if event["type"] == "desktop.review" {
            if let Some(answer) = respond(&event) {
                writeln!(input.as_mut().unwrap(), "{answer}").unwrap();
            } else {
                drop(input.take());
            }
        }
        events.push(event);
    }
    let mut errors = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut errors)
        .unwrap();
    child.wait().unwrap();
    assert!(!events.is_empty(), "{errors}");
    events
}
fn write() -> Value {
    json!({"tool_call":{"id":"file","name":"write_file","arguments":{"path":"task.txt","content":"green\n"}}})
}
#[test]
fn separate_reviews_for_each_write_and_test_even_with_allow_rules() {
    let w = Workspace::new();
    let path = w.work().join("task.txt");
    let command = if cfg!(windows) {
        "type task.txt"
    } else {
        "cat task.txt"
    };
    let mut count = 0;
    let events = run(
        &w,
        json!([write(),{"tool_call":{"id":"test","name":"shell","arguments":{"command":command}}}]),
        &["--allow", "write_file", "--allow", "shell"],
        |event| {
            count += 1;
            assert_eq!(event["request"], count);
            if count == 1 {
                assert!(!path.exists());
                assert_eq!(event["path"], "task.txt");
                assert!(event["preview"].as_str().unwrap().contains("+green"));
            } else {
                assert_eq!(fs::read_to_string(&path).unwrap(), "green\n");
                assert_eq!(event["preview"], command);
            }
            Some(json!({"request":count,"allow":true}))
        },
    );
    assert_eq!(count, 2);
    assert!(events.iter().any(|e| e["item"]["type"] == "tool_result"
        && e["item"]["call_id"] == "test"
        && e["item"]["output"].as_str().unwrap().contains("green")));
    assert_eq!(result(&events)["outcome"], "completed");
}
#[test]
fn closed_malformed_declined_or_stale_review_cannot_write() {
    for answer in [
        None,
        Some(json!({"request":1,"allow":false})),
        Some(json!({"request":2,"allow":true})),
        Some(json!({"request":1,"allow":"yes"})),
    ] {
        let w = Workspace::new();
        let events = run(&w, json!([write()]), &[], |_| answer.clone());
        assert!(events.iter().any(|e| e["type"] == "desktop.review"));
        assert!(!w.work().join("task.txt").exists());
    }
}
/// What the model reads as the result of a call.
fn output<'a>(events: &'a [Value], call_id: &str) -> &'a str {
    events
        .iter()
        .find(|e| {
            e["type"] == "item.completed"
                && e["item"]["type"] == "tool_result"
                && e["item"]["call_id"] == call_id
        })
        .and_then(|e| e["item"]["output"].as_str())
        .unwrap()
}

#[test]
fn a_decline_note_reaches_the_model_and_approves_nothing() {
    let mut again = write();
    again["tool_call"]["id"] = json!("again");
    for note in [
        r#"Write "notes.txt" instead; C:\tmp is off limits"#.to_owned(),
        "caf\u{e9} 山".into(),
        // The longest note, in the characters that take the most room.
        "\"".repeat(1024),
    ] {
        let w = Workspace::new();
        let mut count = 0;
        let events = run(&w, json!([write(), again]), &[], |event| {
            count += 1;
            assert_eq!(event["request"], count);
            Some(match count {
                1 => json!({"request":1,"allow":false,"note":note}),
                _ => json!({"request":2,"allow":false}),
            })
        });
        assert_eq!(count, 2, "the same action needs its own review");
        assert!(!w.work().join("task.txt").exists());
        assert_eq!(
            output(&events, "file"),
            format!(
                "Refused: Declined in Desktop. The user gave this instruction with the decline, \
                 which approves no action: {}. Do not try the same call again.",
                json!(note)
            )
        );
        assert_eq!(
            output(&events, "again"),
            "Refused: Declined in Desktop. Do not try the same call again."
        );
        let result = result(&events);
        assert_eq!(result["turn_outcome"], "completed");
        assert_eq!(result["refusals"][0]["reason"], "Declined in Desktop");
        assert!(
            events
                .iter()
                .filter(|e| e["type"] == "tool.refused")
                .all(|e| e["reason"] == "Declined in Desktop")
        );
        assert_eq!(result["refusals"][1]["reason"], "Declined in Desktop");
        assert!(!result["error"].as_str().unwrap().contains(&note));
    }
}

#[test]
fn an_inexact_answer_stops_the_run_before_the_action() {
    let noted = |note: Value| json!({"request":1,"allow":false,"note":note}).to_string();
    let mut answers: Vec<String> = [
        r#"{"request":1,"allow":true,"note":"go ahead"}"#,
        r#"{"request":2,"allow":false,"note":"other request"}"#,
        r#"{"request":1,"note":"no decision"}"#,
        r#"{"request":1,"allow":false,"note":"one","extra":1}"#,
        r#"{"request":1,"allow":false,"reason":"one"}"#,
        r#"{"request":1,"allow":false,"note":"one","note":"two"}"#,
        r#"{"request":1,"allow":true,"allow":false,"note":"one"}"#,
        r#"{"request":1,"allow":false,"allow":true}"#,
        r#"{"request":2,"request":1,"allow":true}"#,
        r#"{"request":1,"allow":false,"n\u006fte":"one"}"#,
        r#"{"request":1,"allow":false,"note":"one"} {"request":2,"allow":true}"#,
        r#"[1,false,"one"]"#,
        r#"{"request":1,"allow":false,"note":"one""#,
    ]
    .map(String::from)
    .into();
    answers.extend(
        [
            json!(null),
            json!(1),
            json!(["one"]),
            json!(""),
            json!(" "),
            json!(" one"),
            json!("one "),
            json!("one\ntwo"),
            json!("one\ttwo"),
            json!("one\u{1b}[2J"),
            json!("one\u{200b}two"),
            json!("one\u{202e}two"),
            json!("one\u{2028}two"),
            json!("one\u{e0041}"),
            json!("x".repeat(1025)),
            json!("山".repeat(342)),
            json!(format!("use ghp_{}", "a1".repeat(18))),
        ]
        .map(noted),
    );
    for answer in answers {
        let w = Workspace::new();
        let events = run_raw(&w, json!([write()]), &[], |_| Some(answer.clone()));
        assert_eq!(result(&events)["stop"], "input", "{answer}");
        assert!(events.iter().all(|e| e["type"] != "tool.refused"));
        assert!(!w.work().join("task.txt").exists(), "{answer}");
    }
}

#[test]
fn plain_answers_keep_their_meaning_in_any_key_order_or_spacing() {
    for (answer, allowed) in [
        (r#"{"request":1,"allow":true}"#, true),
        (r#"{"allow":true,"request":1}"#, true),
        (r#" { "request" : 1, "allow" : true } "#, true),
        (r#"{"request":1,"allow":false}"#, false),
        (r#"{ "allow": false, "request": 1 }"#, false),
    ] {
        let w = Workspace::new();
        let events = run_raw(&w, json!([write()]), &[], |_| Some(answer.into()));
        assert_eq!(w.work().join("task.txt").exists(), allowed, "{answer}");
        let result = result(&events);
        assert_eq!(result["turn_outcome"], "completed", "{answer}");
        if !allowed {
            assert_eq!(result["refusals"][0]["reason"], "Declined in Desktop");
        }
    }
}

#[test]
fn approval_cannot_replace_a_file_created_while_reviewing() {
    let w = Workspace::new();
    let path = w.work().join("task.txt");
    run(&w, json!([write()]), &[], |_| {
        fs::write(&path, "external").unwrap();
        Some(json!({"request":1,"allow":true}))
    });
    assert_eq!(fs::read_to_string(path).unwrap(), "external");
}
#[test]
fn denies_and_outside_paths_do_not_even_offer_approval() {
    let w = Workspace::new();
    let mut outside = write();
    outside["tool_call"]["arguments"]["path"] = json!("../outside.txt");
    let calls = json!([outside,{"tool_call":{"id":"test","name":"shell","arguments":{"command":"echo hello"}}}]);
    let events = run(&w, calls, &["--deny", "shell"], |_| {
        panic!("forbidden review")
    });
    assert_eq!(
        events
            .iter()
            .filter(|e| e["type"] == "tool.refused")
            .count(),
        2
    );
    assert!(!w.0.join("outside.txt").exists());
}

#[test]
fn edit_after_read_shows_the_actual_diff_and_rechecks_the_base() {
    for concurrent in [false, true] {
        let w = Workspace::new();
        let path = w.work().join("existing.txt");
        fs::write(&path, "first\nred\n").unwrap();
        let mut questions = 0;
        let events = run(
            &w,
            json!([
                {"tool_call":{"id":"read","name":"read_file","arguments":{"path":"existing.txt"}}},
                {"tool_call":{"id":"edit","name":"edit_file","arguments":{"path":"existing.txt","old_text":"red","new_text":"green"}}}
            ]),
            &[],
            |event| {
                questions += 1;
                assert_eq!(event["tool"], "edit_file");
                let diff = event["preview"].as_str().unwrap();
                assert!(diff.contains("-red") && diff.contains("+green"));
                if concurrent {
                    fs::write(&path, "other edit").unwrap();
                }
                Some(json!({"request":1,"allow":true}))
            },
        );
        assert_eq!(questions, 1);
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            if concurrent {
                "other edit"
            } else {
                "first\ngreen\n"
            }
        );
        assert_eq!(
            events.iter().any(|e| e["type"] == "tool.refused"),
            concurrent
        );
    }
}

#[test]
fn unreviewable_changes_and_background_commands_are_refused() {
    for call in [
        json!({"id":"w","name":"write_file","arguments":{"path":".hidden","content":"no"}}),
        json!({"id":"w","name":"write_file","arguments":{"path":"task.txt","content":"x".repeat(32770)}}),
        json!({"id":"c","name":"shell","arguments":{"command":"echo hi","background":true}}),
        json!({"id":"c","name":"shell","arguments":{"command":"echo hi\necho bye"}}),
        json!({"id":"c","name":"shell","arguments":{"command":"echo \u{202e}hi"}}),
        json!({"id":"c","name":"shell","arguments":{"command":"echo x\u{180e}y"}}),
        json!({"id":"c","name":"shell","arguments":{"command":"echo x\u{e0041}y"}}),
        json!({"id":"w","name":"write_file","arguments":{"path":"task.txt","content":"x\u{034f}"}}),
        json!({"id":"w","name":"write_file","arguments":{"path":"x\u{3164}.txt","content":"x"}}),
    ] {
        let w = Workspace::new();
        let events = run(&w, json!([{"tool_call":call}]), &[], |_| {
            panic!("unsafe request")
        });
        assert!(events.iter().any(|e| e["type"] == "tool.refused"));
        assert!(!w.work().join("task.txt").exists() && !w.work().join(".hidden").exists());
    }
}

#[test]
fn review_shows_line_endings_and_all_changed_lines_or_refuses() {
    let w = Workspace::new();
    let mut request = write();
    request["tool_call"]["arguments"]["content"] = json!(format!("{}last", "line\r\n".repeat(90)));
    let events = run(&w, json!([request]), &[], |event| {
        let diff = event["preview"].as_str().unwrap();
        assert!(diff.contains("CRLF"));
        assert!(diff.contains("No newline at end of file"));
        assert_eq!(diff.matches("+line").count(), 90);
        assert!(diff.contains("+last"));
        Some(json!({"request":1,"allow":false}))
    });
    assert!(events.iter().any(|e| e["type"] == "desktop.review"));
    assert!(!w.work().join("task.txt").exists());
}
