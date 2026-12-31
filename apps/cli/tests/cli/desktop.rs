use super::*;
use serde_json::json;
use std::time::{Duration, Instant};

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
    let mut turn = super::runs::begin(w, "review", calls, options);
    let mut seen = 0;
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        // Looked at first, so the last events are read after it ended.
        let ended = turn.child.try_wait().unwrap().is_some();
        let events = turn.events();
        for event in &events[seen..] {
            if event["type"] == "desktop.review" {
                match respond(event) {
                    Some(answer) => {
                        let request = event["request"].as_u64().unwrap();
                        super::runs::answer(&turn.dir, request, &format!("{answer}\n"));
                    }
                    None => turn.stop(),
                }
            }
        }
        seen = events.len();
        if ended {
            assert!(!events.is_empty(), "{}", turn.errors());
            return events;
        }
        assert!(Instant::now() < end, "{}", turn.errors());
        std::thread::sleep(Duration::from_millis(5));
    }
}
/// The longest change that a person is asked about.
pub(super) const PREVIEW: usize = 1 << 20;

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
fn stopped_malformed_declined_or_stale_review_cannot_write() {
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

/// Desktop shows stderr as the turn's details.
#[test]
fn a_decline_has_its_line_on_stderr_and_never_the_note() {
    let w = Workspace::new();
    let mut again = write();
    again["tool_call"]["id"] = json!("again");
    let mut turn = super::runs::begin(&w, "review", json!([write(), again]), &[]);
    for (request, answer) in [
        (
            1,
            json!({"request":1,"allow":false,"note":"Use \"plan.txt\" instead"}),
        ),
        (2, json!({"request":2,"allow":false})),
    ] {
        turn.asked(request);
        super::runs::answer(&turn.dir, request, &format!("{answer}\n"));
    }
    turn.child.wait().unwrap();
    let errors = turn.errors();
    let lines: Vec<&str> = errors.lines().collect();
    assert_eq!(
        lines[..2],
        [
            "Refused write_file (file): Declined in Desktop.",
            "Refused write_file (again): Declined in Desktop."
        ],
        "{errors}"
    );
    assert!(!errors.contains("plan.txt"), "{errors}");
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

/// Calls that replace the one long line of `task.txt`, whose diff is `size`
/// bytes long. JSON escapes every byte of the line.
fn long_change(w: &Workspace, size: usize) -> (Value, String) {
    let rest = "--- a/task.txt\n+++ b/task.txt\n@@ -1 +1 @@\n-\n+green\n".len();
    let line = "\"\\".repeat(size / 2)[..size - rest].to_owned();
    w.put("work/task.txt", &format!("{line}\n"));
    let read =
        json!({"tool_call":{"id":"read","name":"read_file","arguments":{"path":"task.txt"}}});
    (json!([read, write()]), line)
}

#[test]
fn a_long_change_is_reviewed_whole_up_to_the_limit() {
    let w = Workspace::new();
    let (calls, line) = long_change(&w, PREVIEW);
    let mut asked = 0;
    let events = run(&w, calls, &[], |event| {
        asked += 1;
        let diff = event["preview"].as_str().expect("a whole preview");
        assert_eq!(diff.len(), PREVIEW);
        assert!(diff.ends_with(&format!("-{line}\n+green\n")));
        assert!(event["omitted"].is_null() && event["part"].is_null());
        Some(json!({"request":1,"allow":true}))
    });
    assert_eq!(asked, 1, "refused: {}", output(&events, "file"));
    assert_eq!(result(&events)["outcome"], "completed");
    assert_eq!(
        fs::read_to_string(w.work().join("task.txt")).unwrap(),
        "green\n"
    );
}

#[test]
fn a_refused_change_says_why_and_what_would_work() {
    let mut hidden = write();
    hidden["tool_call"]["arguments"]["content"] = json!("fine\n\u{2764}\u{fe0f}\n");
    for (long, why, next) in [
        (true, "too long", "in smaller parts"),
        (false, "characters that do not show", "without them"),
    ] {
        let w = Workspace::new();
        let calls = if long {
            long_change(&w, PREVIEW + 1).0
        } else {
            json!([hidden])
        };
        let events = run(&w, calls, &[], |_| {
            panic!("asked about what nobody can see in full")
        });
        let kept = fs::read_to_string(w.work().join("task.txt")).ok();
        assert_eq!(kept.is_some_and(|text| text.len() > PREVIEW / 2), long);
        let told = output(&events, "file");
        assert!(told.contains(why) && told.contains(next), "{told}");
        assert!(!told.contains("Do not try"), "{told}");
        let reason = result(&events)["refusals"][0]["reason"].clone();
        assert!(reason.as_str().unwrap().contains(why), "{reason}");
    }
}

fn turn_request(w: &Workspace, frame: Value) -> Output {
    let mut child = start(axio_in(w, &["--desktop-turn"]).stdin(Stdio::piped()));
    writeln!(child.stdin.take().unwrap(), "{frame}").unwrap();
    child.wait_with_output().unwrap()
}

fn written_turn(w: &Workspace) -> (String, String) {
    let events = run(w, json!([write()]), &[], |e| {
        Some(json!({"request":e["request"],"allow":true}))
    });
    let result = events.last().unwrap();
    assert_eq!(result["type"], "result");
    let receipt = result["desktop_turn"]
        .as_str()
        .expect("bind review to the recorded turn");
    assert_eq!(receipt.len(), 64);
    (result["session"].as_str().unwrap().into(), receipt.into())
}

#[test]
fn turn_review_and_confirmed_undo_touch_only_the_recorded_file() {
    let w = Workspace::new();
    w.put("work/other.txt", "my work");
    let (id, receipt) = written_turn(&w);
    let path = w.work().join("task.txt");
    let before = fs::read(w.data().join(format!("sessions/{id}.jsonl"))).unwrap();
    let query = json!(["review", id, receipt]);
    let review = turn_request(&w, query.clone());
    assert!(
        review.status.success(),
        "{}",
        String::from_utf8_lossy(&review.stderr)
    );
    let data: Value = serde_json::from_slice(&review.stdout).unwrap();
    assert_eq!(data["files"].as_array().unwrap().len(), 1);
    let file = &data["files"][0];
    assert_eq!(file["path"], "task.txt");
    assert_eq!(file["created"], true);
    assert_eq!(file["ready"], true);
    assert!(file["diff"].as_str().unwrap().contains("+green"));
    let confirm = data["confirm"].as_str().unwrap();
    assert_eq!(confirm.len(), 64);
    assert!(
        !turn_request(&w, json!(["restore", id, receipt, receipt]))
            .status
            .success()
    );
    assert_eq!(
        fs::read(w.data().join(format!("sessions/{id}.jsonl"))).unwrap(),
        before
    );
    assert_eq!(fs::read(&path).unwrap(), b"green\n");
    let apply = json!(["restore", id, receipt, confirm]);
    let restored = turn_request(&w, apply.clone());
    assert!(
        restored.status.success(),
        "{}",
        String::from_utf8_lossy(&restored.stderr)
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&restored.stdout).unwrap(),
        json!({"restored":1})
    );
    assert!(!path.exists());
    assert_eq!(fs::read(w.work().join("other.txt")).unwrap(), b"my work");
    w.put("work/task.txt", "green\n");
    assert!(!turn_request(&w, apply).status.success());
    assert!(!turn_request(&w, query).status.success());
    assert!(path.exists());
}

#[test]
fn turn_restore_refuses_later_edits_and_a_torn_log_without_repair() {
    let w = Workspace::new();
    let (id, receipt) = written_turn(&w);
    let query = json!(["review", id, receipt]);
    let review: Value = serde_json::from_slice(&turn_request(&w, query.clone()).stdout).unwrap();
    let apply = json!(["restore", id, receipt, review["confirm"].as_str().unwrap()]);
    w.put("work/task.txt", "later");
    let stale: Value = serde_json::from_slice(&turn_request(&w, query.clone()).stdout).unwrap();
    assert_eq!(stale["files"][0]["ready"], false);
    assert!(stale["confirm"].is_null());
    assert!(!turn_request(&w, apply.clone()).status.success());
    assert_eq!(fs::read(w.work().join("task.txt")).unwrap(), b"later");
    w.put("work/task.txt", "green\n");
    let log = w.data().join(format!("sessions/{id}.jsonl"));
    let mut bytes = fs::read(&log).unwrap();
    bytes.extend(b"{");
    fs::write(&log, &bytes).unwrap();
    assert!(!turn_request(&w, query).status.success());
    assert!(!turn_request(&w, apply).status.success());
    assert_eq!(fs::read(&log).unwrap(), bytes);
    assert!(w.work().join("task.txt").exists());
}

#[test]
fn turn_review_expires_after_a_no_edit_ask_and_rejects_another_folder() {
    let w = Workspace::new();
    let (id, receipt) = written_turn(&w);
    let query = json!(["review", id, receipt]);
    let mut child = start(
        axio_in(&w, &["--desktop-turn"])
            .current_dir(&w.0)
            .stdin(Stdio::piped()),
    );
    writeln!(child.stdin.take().unwrap(), "{query}").unwrap();
    assert!(!child.wait().unwrap().success());
    assert!(
        !turn_request(&w, json!(["review", &id[..id.len() - 1], receipt]))
            .status
            .success()
    );
    let events = run(
        &w,
        json!([{"text":"nothing to edit"}]),
        &["--session", &id],
        |_| panic!(),
    );
    let next = events.last().unwrap();
    assert_eq!(next["session"], id);
    assert!(next.get("desktop_turn").is_none());
    assert!(!turn_request(&w, query).status.success());
    assert!(w.work().join("task.txt").is_file());
}

#[test]
fn turn_restore_refuses_the_entire_group_on_conflict_and_preserves_endings() {
    let w = Workspace::new();
    w.put("work/existing.txt", "red\r\n");
    let events = run(
        &w,
        json!([
            {"tool_call":{"id":"read","name":"read_file","arguments":{"path":"existing.txt"}}},
            {"tool_call":{"id":"edit","name":"edit_file","arguments":{"path":"existing.txt","old_text":"red","new_text":"blue"}}},write()
        ]),
        &[],
        |e| Some(json!({"request":e["request"],"allow":true})),
    );
    let result = events.last().unwrap();
    let (id, receipt) = (&result["session"], &result["desktop_turn"]);
    let review: Value =
        serde_json::from_slice(&turn_request(&w, json!(["review", id, receipt])).stdout).unwrap();
    assert_eq!(review["files"].as_array().unwrap().len(), 2);
    assert!(
        review["files"][0]["diff"]
            .as_str()
            .unwrap()
            .contains("\\ CRLF")
    );
    let apply = json!(["restore", id, receipt, review["confirm"]]);
    w.put("work/task.txt", "mine");
    assert!(!turn_request(&w, apply.clone()).status.success());
    assert_eq!(
        fs::read(w.work().join("existing.txt")).unwrap(),
        b"blue\r\n"
    );
    w.put("work/task.txt", "green\n");
    assert!(turn_request(&w, apply).status.success());
    assert_eq!(fs::read(w.work().join("existing.txt")).unwrap(), b"red\r\n");
    assert!(!w.work().join("task.txt").exists());
}

#[test]
#[cfg(unix)]
fn turn_review_refuses_a_parent_replaced_by_a_link() {
    let w = Workspace::new();
    let nested = w.work().join("nested");
    fs::create_dir(&nested).unwrap();
    let events = run(
        &w,
        json!([{"tool_call":{"id":"write","name":"write_file","arguments":{"path":"nested/item","content":"x"}}}]),
        &[],
        |e| Some(json!({"request":e["request"],"allow":true})),
    );
    let result = events.last().unwrap();
    let (id, receipt) = (&result["session"], &result["desktop_turn"]);
    let query = json!(["review", id, receipt]);
    let review: Value = serde_json::from_slice(&turn_request(&w, query.clone()).stdout).unwrap();
    let moved = w.0.join("moved");
    fs::rename(&nested, &moved).unwrap();
    std::os::unix::fs::symlink(&moved, &nested).unwrap();
    assert!(!turn_request(&w, query).status.success());
    assert!(
        !turn_request(&w, json!(["restore", id, receipt, review["confirm"]]))
            .status
            .success()
    );
    assert_eq!(fs::read(moved.join("item")).unwrap(), b"x");
}

#[test]
fn turn_review_and_restore_refuse_a_busy_session_and_bad_frames() {
    let w = Workspace::new();
    let (id, receipt) = written_turn(&w);
    let query = json!(["review", id, receipt]);
    let review: Value = serde_json::from_slice(&turn_request(&w, query.clone()).stdout).unwrap();
    let apply = json!(["restore", id, receipt, review["confirm"]]);
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(w.data().join(format!("sessions/{id}.lock")))
        .unwrap();
    lock.try_lock().unwrap();
    for request in [query.clone(), apply] {
        let reply = turn_request(&w, request);
        assert!(!reply.status.success());
        assert!(reply.stdout.is_empty());
    }
    lock.unlock().unwrap();
    for frame in [
        json!(["review", id, receipt, "task.txt"]),
        json!(["restore", id, receipt]),
        json!(["restore", id, receipt, review["confirm"], "other.txt"]),
        json!(["review", id, "a".repeat(513)]),
    ] {
        assert!(!turn_request(&w, frame).status.success());
    }
    assert!(turn_request(&w, query).status.success());
    assert_eq!(fs::read(w.work().join("task.txt")).unwrap(), b"green\n");
}

#[test]
fn the_same_three_changes_with_and_without_a_person_to_answer() {
    let calls = json!(["allowed", "denied", "undecided"].map(|id| json!({
        "tool_call": {"id":id,"name":"write_file",
        "arguments":{"path":format!("{id}.txt"),"content":format!("{id}\n")}}
    })));
    let rules = [
        "--allow",
        "write_file:allowed.txt",
        "--deny",
        "write_file:denied.txt",
    ];
    let w = Workspace::new();
    w.put(
        "ask.json",
        &json!({"replies":[calls, [{"text":"done"}]]}).to_string(),
    );
    let args = [&rules[..], &["--json", "check"]].concat();
    let response = ask(&w, Some(&w.0.join("ask.json")), &args);
    assert!(response.status.success(), "{}", text(&response.stderr));
    let headless = events(&response);
    assert_eq!(w.get("work/allowed.txt"), "allowed\n");
    assert!(!w.work().join("denied.txt").exists());
    assert!(!w.work().join("undecided.txt").exists());
    assert!(!headless.iter().any(|e| e["type"] == "desktop.review"));
    assert_eq!(
        output(&headless, "undecided"),
        "Refused: changing files needs approval by default, and this run cannot ask the user. Do not try the same call again; continue without it, or say which approval the task needs."
    );

    let w = Workspace::new();
    let mut asked = vec![];
    let reviewed = run(&w, calls, &rules, |event| {
        assert!(!w.work().join("allowed.txt").exists());
        assert!(!w.work().join("denied.txt").exists());
        assert!(!w.work().join("undecided.txt").exists());
        let request = event["request"].as_u64().unwrap();
        asked.push((request, event["call_id"].as_str().unwrap().to_owned()));
        Some(json!({"request":request, "allow":request == 2}))
    });
    assert_eq!(asked, [(1, "allowed".into()), (2, "undecided".into())]);
    assert!(!w.work().join("allowed.txt").exists());
    assert!(!w.work().join("denied.txt").exists());
    assert_eq!(w.get("work/undecided.txt"), "undecided\n");
    assert_eq!(
        output(&reviewed, "allowed"),
        "Refused: Declined in Desktop. Do not try the same call again."
    );
    for (events, expected) in [
        (&headless, ["done", "not_run", "not_run"]),
        (&reviewed, ["not_run", "not_run", "done"]),
    ] {
        assert_eq!(
            output(events, "denied"),
            "Refused: the rule deny write_file:denied.txt forbids it. Do not try the same call again."
        );
        let outcomes: Vec<_> = events
            .iter()
            .filter(|e| e["type"] == "item.completed" && e["item"]["type"] == "tool_result")
            .map(|e| {
                (
                    e["item"]["call_id"].as_str().unwrap(),
                    e["item"]["status"].as_str().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            outcomes,
            [
                ("allowed", expected[0]),
                ("denied", expected[1]),
                ("undecided", expected[2])
            ]
        );
    }
}

#[test]
fn a_stop_after_the_first_yes_leaves_the_next_write_unstarted() {
    let w = Workspace::new();
    let calls = json!(["first", "next"].map(|id| json!({
        "tool_call":{"id":id,"name":"write_file",
        "arguments":{"path":format!("{id}.txt"),"content":format!("{id}\n")}}
    })));
    let mut turn = super::runs::begin(&w, "review", calls, &[]);
    assert_eq!(turn.asked(1)["call_id"], "first");
    super::runs::allow(&turn.dir, 1);
    assert_eq!(turn.asked(2)["call_id"], "next");
    assert_eq!(w.get("work/first.txt"), "first\n");
    turn.stop();
    super::runs::allow(&turn.dir, 2);
    let events = turn.end();
    assert_eq!(result(&events)["exit_code"], 130);
    assert_eq!(result(&events)["turn_outcome"], "interrupted");
    assert_eq!(w.get("work/first.txt"), "first\n");
    assert!(!w.work().join("next.txt").exists());
    let results: Vec<_> = events
        .iter()
        .filter(|e| e["type"] == "item.completed" && e["item"]["type"] == "tool_result")
        .map(|e| (&e["item"]["call_id"], &e["item"]["status"]))
        .collect();
    assert_eq!(
        results,
        [
            (&json!("first"), &json!("done")),
            (&json!("next"), &json!("not_run"))
        ]
    );
    assert_eq!(
        output(&events, "next"),
        "The turn was interrupted before this call ran."
    );
}
