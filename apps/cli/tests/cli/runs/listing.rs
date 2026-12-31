//! `axio runs`: what Desktop's turns are doing, and stopping one.
use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

fn runs(w: &Workspace, args: &[&str]) -> Output {
    let args = [&["runs"], args].concat();
    start(
        axio_in(w, &args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    )
    .wait_with_output()
    .unwrap()
}

fn listed(w: &Workspace) -> String {
    let output = runs(w, &[]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    text(&output.stdout)
}

fn rows(w: &Workspace) -> Vec<Value> {
    let output = runs(w, &["--json"]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    let out = text(&output.stdout);
    out.lines()
        .map(|line| serde_json::from_str(line).expect(line))
        .collect()
}

fn ago(age: Duration) -> u64 {
    let time = SystemTime::now() - age;
    time.duration_since(UNIX_EPOCH).unwrap().as_millis() as u64
}

/// What Desktop writes, for a turn it sent `age` ago.
fn sent(w: &Workspace, mode: &str, age: Duration) -> Value {
    let mut about = about(mode);
    about["project"] = w.work().to_str().unwrap().into();
    about["started"] = ago(age).into();
    about
}

fn launch(w: &Workspace, id: &str, about: &Value, calls: Value) -> Turn {
    launch_in(w, &w.work(), id, about, calls)
}

fn launch_in(w: &Workspace, folder: &Path, id: &str, about: &Value, calls: Value) -> Turn {
    let replies = json!([calls, [{"text":"finished"}]]);
    w.put("script.json", &json!({ "replies": replies }).to_string());
    let dir = prepare(w, id, about);
    keep(&dir, 0);
    Turn {
        child: start(engine(w, id, &dir).current_dir(folder)),
        dir,
    }
}

/// Makes the last line of the record as old as if it was written `age` ago.
fn quiet(turn: &Turn, age: Duration) {
    let record = OpenOptions::new()
        .append(true)
        .open(turn.dir.join("record"))
        .unwrap();
    record.set_modified(SystemTime::now() - age).unwrap();
}

fn minutes(count: u64) -> Duration {
    Duration::from_secs(count * 60)
}

#[test]
fn a_question_is_listed_until_it_is_answered_without_what_it_is_about() {
    let w = Workspace::new();
    let about = sent(&w, "review", minutes(125));
    let mut turn = launch(&w, "asks", &about, json!([write()]));
    turn.asked(1);
    quiet(&turn, minutes(12));

    let output = runs(&w, &[]);
    let (out, note) = (text(&output.stdout), text(&output.stderr));
    let work = w.work();
    assert_eq!(
        out,
        format!(
            "asks  waiting 12 min  asks to write a file  {}\n",
            work.display()
        )
    );
    assert!(note.contains("Axio Desktop"), "{note}");
    let rows = rows(&w);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["id"], "asks");
    assert_eq!(rows[0]["state"], "waiting");
    assert_eq!(rows[0]["tool"], "write_file");
    assert_eq!(rows[0]["project"], work.to_str().unwrap());
    // Neither the prompt nor what the file would hold, nor its name.
    for secret in ["verify", "green", "task.txt"] {
        assert!(!format!("{out}{note}{rows:?}").contains(secret), "{secret}");
    }

    answer(&turn.dir, 1, "{\"request\":1,\"allow\":false}\n");
    turn.end();
    let output = runs(&w, &[]);
    assert_eq!(text(&output.stdout), "");
    assert_eq!(text(&output.stderr), "No turns are working.\n");
}

#[test]
#[cfg(unix)]
fn a_working_turn_is_listed_with_its_tool_until_it_dies() {
    let w = Workspace::new();
    let about = sent(&w, "alone", minutes(125));
    let mut turn = launch(&w, "works", &about, json!([shell("long", LONG)]));
    busy(&w);
    // Its question was answered, by itself, so it no longer waits.
    let row = format!(
        "works  working 2 h 5 min  running a command  {}\n",
        w.work().display()
    );
    wait_for("the command to be listed", || {
        (listed(&w) == row).then_some(())
    });
    let rows = rows(&w);
    assert_eq!(rows[0]["state"], "working");
    assert_eq!(rows[0]["tool"], "shell");
    assert!(!format!("{rows:?}").contains("sleep"), "{rows:?}");

    turn.child.kill().unwrap();
    turn.end();
    // Its record still ends with a running command.
    assert_eq!(listed(&w), "");
}

#[test]
fn a_turn_of_another_agent_is_listed_by_what_its_record_says() {
    let w = Workspace::new();
    let mut about = sent(&w, "review", minutes(2));
    about["format"] = 2.into();
    about["message"] = "0b8f7a52-3c1d-4e6f-8a90-1b2c3d4e5f60".into();
    about["agent"] = json!({"id":"example-1","kind":"acp","name":"Example agent",
        "program":w.0.join("example"),"command":["example"]});
    let dir = prepare(&w, "other", &about);
    // Stands for the process that runs the turn.
    put_private(&dir.join("lock"), "held\n");
    let held = File::open(dir.join("lock")).unwrap();
    held.try_lock().unwrap();
    let mut record = OpenOptions::new()
        .append(true)
        .open(dir.join("record"))
        .unwrap();
    let step = |kind: &str| json!({"type":kind,"id":1,"item":{"type":"agent_step","kind":"search","title":"Look for the tide"}});
    for (event, doing, tool, says) in [
        (json!({"type":"agent.starting"}), "start", None, "starting"),
        (json!({"type":"agent.ready"}), "model", None, "thinking"),
        (
            step("item.started"),
            "tool",
            Some("search"),
            "searching files",
        ),
        (
            json!({"type":"desktop.review","request":1,"tool":"agent","kind":"run","action":"make tide"}),
            "question",
            Some("run"),
            "asks to run a command",
        ),
        (
            json!({"type":"request.withdrawn","request":1}),
            "tool",
            Some("search"),
            "searching files",
        ),
        (step("item.completed"), "model", None, "thinking"),
        (
            json!({"type":"desktop.question","request":2,"questions":[{"text":"Which tide?"}]}),
            "question",
            None,
            "asks you a question",
        ),
        (
            json!({"type":"request.withdrawn","request":2}),
            "model",
            None,
            "thinking",
        ),
        (
            json!({"type":"agent.waiting","for":[{"title":"Watch the tide"}]}),
            "background",
            None,
            "waiting for its work in the background",
        ),
    ] {
        writeln!(record, "{event}").unwrap();
        let row = rows(&w).remove(0);
        assert_eq!(row["agent"], "Example agent", "{event}");
        assert_eq!(
            (&row["doing"], &row["tool"]),
            (&json!(doing), &json!(tool)),
            "{event}"
        );
        let state = if doing == "question" {
            "waiting"
        } else {
            "working"
        };
        assert_eq!(row["state"], state, "{event}");
        assert_eq!(
            row["waiting_since"].is_string(),
            doing == "question",
            "{event}"
        );
        let line = listed(&w);
        assert!(
            line.contains(&format!("  Example agent: {says}  ")),
            "{line}"
        );
        assert!(!format!("{row}{line}").contains("tide"), "{row} {line}");
    }
    held.unlock().unwrap();
    assert_eq!(listed(&w), "");
}

#[test]
fn a_turn_that_died_with_an_open_question_no_longer_waits() {
    let w = Workspace::new();
    let about = sent(&w, "review", minutes(1));
    let mut turn = launch(&w, "asks", &about, json!([write()]));
    turn.asked(1);
    assert!(listed(&w).contains("waiting"));
    turn.child.kill().unwrap();
    turn.end();
    assert_eq!(listed(&w), "");
    let output = runs(&w, &["stop", "asks"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(text(&output.stderr), "That turn has already ended.\n");
    assert!(!turn.dir.join("stop").exists());
}

#[test]
fn a_turn_that_has_yet_to_start_is_listed_for_as_long_as_that_can_take() {
    let w = Workspace::new();
    prepare(&w, "new", &sent(&w, "read", Duration::from_secs(2)));
    prepare(&w, "never", &sent(&w, "read", minutes(5)));
    let rows = rows(&w);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0]["id"], "new");
    assert_eq!(rows[0]["state"], "starting");
}

#[test]
fn stopping_ends_one_turn_and_approves_nothing() {
    let w = Workspace::new();
    let about = sent(&w, "review", minutes(1));
    let mut one = launch(&w, "turn-one", &about, json!([write()]));
    one.asked(1);
    // Two turns that may change files need a folder each.
    let folder = w.0.join("other");
    fs::create_dir(&folder).unwrap();
    let mut other = launch_in(&w, &folder, "turn-other", &about, json!([write()]));
    other.asked(1);

    // Never guesses which one was meant.
    for (id, message) in [
        (
            "turn-o",
            "Several turns start with that ID. Give more of it.",
        ),
        ("none", "No turn has that ID. Run axio runs to list them."),
    ] {
        let output = runs(&w, &["stop", id]);
        assert_eq!(output.status.code(), Some(1), "{id}");
        assert_eq!(text(&output.stderr), format!("{message}\n"));
    }
    assert!(working(&one.dir) && working(&other.dir));

    let output = runs(&w, &["stop", "turn-on"]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(text(&output.stdout), "Stopped turn-one.\n");
    assert!(!working(&one.dir), "said to have stopped while it works");
    let events = one.end();
    assert_eq!(result(&events)["turn_outcome"], "interrupted");
    assert!(!one.dir.join("answer-1").exists());
    assert!(!w.work().join("task.txt").exists());

    assert!(working(&other.dir));
    // Every ID starts with nothing, and now only one turn is left.
    for id in ["", " ", "\t "] {
        let output = runs(&w, &["stop", id]);
        assert_eq!(output.status.code(), Some(2), "{id:?}");
        assert_eq!(
            text(&output.stderr),
            "Give the ID of the turn to stop. Run axio runs to list them.\n"
        );
    }
    assert!(!other.dir.join("stop").exists() && working(&other.dir));
    assert!(listed(&w).starts_with("turn-other  waiting"));
    other.stop();
    other.end();
}

#[test]
#[cfg(unix)]
fn stopping_ends_the_command_a_turn_runs() {
    let w = Workspace::new();
    let about = sent(&w, "alone", minutes(1));
    let mut turn = launch(&w, "works", &about, json!([shell("long", LONG)]));
    let pid = busy(&w);
    let output = runs(&w, &["stop", "works"]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert!(gone(pid), "a command outlived its turn");
    turn.end();
}

/// Holds a turn's lock, as an engine this version did not start.
fn held(dir: &Path) -> File {
    put_private(&dir.join("lock"), "held\n");
    let lock = File::open(dir.join("lock")).unwrap();
    lock.lock().unwrap();
    lock
}

#[test]
fn a_turn_this_version_cannot_read_is_listed_and_can_be_stopped() {
    let w = Workspace::new();
    let mut newer = sent(&w, "review", minutes(3));
    newer["format"] = 2.into();
    let newer = prepare(&w, "newer", &newer);
    // Its events may mean something else.
    put_private(
        &newer.join("record"),
        "{\"type\":\"desktop.review\",\"request\":1,\"tool\":\"shell\"}\n",
    );
    let damaged = prepare(&w, "other", &json!({}));
    put_private(&damaged.join("about"), "{");
    let locks = [held(&newer), held(&damaged)];

    let out = listed(&w);
    let lines: Vec<_> = out.lines().collect();
    assert_eq!(lines.len(), 2, "{out}");
    assert!(
        lines[0].starts_with("newer  working 3 min  from another version of Axio  "),
        "{out}"
    );
    let damaged_row: Vec<_> = lines[1].split_whitespace().collect();
    assert_eq!(damaged_row.join(" "), "other working its folder is damaged");
    let rows = rows(&w);
    assert_eq!(rows[0]["tool"], Value::Null);
    assert_eq!(rows[1]["project"], Value::Null);

    for (id, dir, lock) in [("newer", newer, 0), ("other", damaged, 1)] {
        let lock = locks[lock].try_clone().unwrap();
        let engine = std::thread::spawn(move || {
            wait_for("a request to stop", || {
                dir.join("stop").exists().then_some(())
            });
            lock.unlock().unwrap();
        });
        let output = runs(&w, &["stop", id]);
        engine.join().unwrap();
        assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    }
    assert_eq!(listed(&w), "");
}

#[test]
fn a_turn_that_does_not_stop_is_not_said_to_have_stopped() {
    let w = Workspace::new();
    let dir = prepare(&w, "stuck", &sent(&w, "read", minutes(1)));
    let _lock = held(&dir);
    let output = runs(&w, &["stop", "stuck"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(text(&output.stdout), "");
    let error = text(&output.stderr);
    assert!(error.contains("has not stopped yet"), "{error}");
    assert!(dir.join("stop").exists());
    assert!(listed(&w).starts_with("stuck  stopping"));
}

#[test]
fn a_turn_that_cannot_be_checked_is_listed_and_never_said_to_have_ended() {
    let w = Workspace::new();
    let dir = prepare(&w, "odd", &sent(&w, "review", minutes(3)));
    // It may have ended since, so this is no question that waits.
    put_private(
        &dir.join("record"),
        "{\"type\":\"desktop.review\",\"request\":1,\"tool\":\"shell\"}\n",
    );
    let lock = dir.join("lock");
    fs::create_dir(&lock).unwrap();
    let row = format!(
        "odd  unknown 3 min  may still be working  {}\n",
        w.work().display()
    );
    assert_eq!(listed(&w), row);
    let output = runs(&w, &["stop", "odd"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(text(&output.stdout), "");
    let error = text(&output.stderr);
    assert!(error.contains("cannot tell whether it has"), "{error}");
    assert!(dir.join("stop").exists());
    let rows = rows(&w);
    assert_eq!(rows[0]["state"], "unknown");
    for key in ["doing", "tool", "waiting_since"] {
        assert_eq!(rows[0][key], Value::Null, "{key}");
    }

    fs::remove_dir(&lock).unwrap();
    put_private(&lock, "held\n");
    assert_eq!(listed(&w), "");
}

#[test]
fn a_turn_whose_folder_desktop_deletes_as_it_ends_has_stopped() {
    let w = Workspace::new();
    let dir = prepare(&w, "young", &sent(&w, "read", Duration::from_secs(1)));
    let lock = held(&dir);
    let engine = std::thread::spawn(move || {
        wait_for("a request to stop", || {
            dir.join("stop").exists().then_some(())
        });
        // Windows keeps a folder while a file in it is open.
        drop(lock);
        fs::remove_dir_all(dir).unwrap();
    });
    let output = runs(&w, &["stop", "young"]);
    engine.join().unwrap();
    assert_eq!(text(&output.stdout), "Stopped young.\n");
}

#[test]
fn a_project_or_tool_cannot_write_to_the_terminal() {
    let w = Workspace::new();
    let mut about = sent(&w, "read", minutes(1));
    about["project"] = "/work/\u{1b}[2Jparser".into();
    let dir = prepare(&w, "one", &about);
    put_private(
        &dir.join("record"),
        "{\"type\":\"desktop.review\",\"request\":1,\"tool\":\"\\u001b[2J\"}\n",
    );
    let _lock = held(&dir);
    let out = listed(&w);
    assert!(!out.contains('\u{1b}'), "{out:?}");
    assert!(out.contains("asks to use a tool"), "{out:?}");

    // One character can start a sequence too, and others turn text around.
    let odd = "/work/\u{9b}2Jparser\u{7f}\u{85}/\u{202e}fdp\u{200f}x";
    about["project"] = odd.into();
    put_private(&dir.join("about"), &about.to_string());
    let output = runs(&w, &["--json"]);
    let shown = [listed(&w), text(&output.stdout)];
    for out in &shown {
        assert!(
            out.trim_end_matches('\n')
                .chars()
                .all(|c| matches!(c, ' '..='~')),
            "{out:?}"
        );
        assert_eq!(out.lines().count(), 1, "{out:?}");
    }
    assert_eq!(rows(&w)[0]["project"], odd, "the path changed");
}

#[test]
#[cfg(unix)]
fn folders_others_can_change_and_links_are_not_used() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let w = Workspace::new();
    let dir = prepare(&w, "one", &sent(&w, "read", minutes(1)));
    let _lock = held(&dir);
    symlink(&dir, w.data().join("runs/linked")).unwrap();
    assert_eq!(rows(&w).len(), 1);
    assert_eq!(runs(&w, &["stop", "linked"]).status.code(), Some(1));
    assert!(!dir.join("stop").exists());

    let all = w.data().join("runs");
    fs::set_permissions(&all, fs::Permissions::from_mode(0o755)).unwrap();
    for args in [&[][..], &["stop", "one"]] {
        let output = runs(&w, args);
        assert_eq!(output.status.code(), Some(1));
        let error = text(&output.stderr);
        assert!(error.contains("other users can open"), "{error}");
    }
    assert!(!dir.join("stop").exists());
}

#[test]
fn no_turns_and_wrong_arguments_say_so() {
    let w = Workspace::new();
    let output = runs(&w, &[]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(text(&output.stderr), "No turns are working.\n");
    let output = runs(&w, &["--json"]);
    assert_eq!(
        (text(&output.stdout), text(&output.stderr)),
        Default::default()
    );
    for args in [
        &["stop"][..],
        &["stop", "a", "b"],
        &["stop", "--json", "a"],
        &["--json", "--json"],
        &["answer", "a"],
        &["keep", "a"],
        &["--bogus-option=secret"],
    ] {
        let output = runs(&w, args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        let error = text(&output.stderr);
        assert!(error.contains("axio runs --help"), "{error}");
        assert!(!error.contains("secret"), "{error}");
    }
}
