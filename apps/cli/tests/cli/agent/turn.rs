//! Whole turns of a made-up agent, from the folder that Desktop makes to
//! the result.

use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::json;

use super::super::runs::pictures::{png, put, sum};
use super::super::runs::{Turn, answer, prepare, put_private, wait_for};
use super::super::{Workspace, axio_in, result, start};
use super::program::{again, file, gone, heard, install, keep_the_version, put_script};
use super::scripts::{claude, codex};
use super::*;

#[path = "alone.rs"]
mod alone;
#[path = "ends.rs"]
mod ends;
#[path = "kept.rs"]
mod kept;
#[path = "listed.rs"]
mod listed;
#[path = "questions.rs"]
mod questions;

const MESSAGE: &str = "0e7c1a52-5b0e-4a1f-9a55-3f0d2c6b8e11";

/// What Desktop writes for a turn of the made-up `program`.
fn about(w: &Workspace, program: &str, mode: &str) -> Value {
    let name = match program {
        "claude" => "Claude Code",
        _ => "Codex",
    };
    json!({"format": 2, "mode": mode, "prompt": "Tidy up", "message": MESSAGE,
        "agent": {"id": program, "kind": program, "name": name,
            "program": file(&w.0.join("bin"), program)}})
}

/// Starts turn `id`, which finds nothing but the made-up agents.
fn begin(w: &Workspace, id: &str, about: &Value, more: &[(&str, &str)]) -> Turn {
    follow(w, id, prepare(w, id, about), more)
}

/// Starts the process for the folder `dir`, as Desktop does.
fn follow(w: &Workspace, id: &str, dir: PathBuf, more: &[(&str, &str)]) -> Turn {
    let child = start(desktop(w, id, &dir).envs(more.iter().copied()));
    Turn { dir, child }
}

/// A window that follows the turn until it is dropped.
fn open_window(dir: &Path) -> File {
    put_private(&dir.join("desktop"), "");
    let window = File::open(dir.join("desktop")).unwrap();
    window.lock_shared().unwrap();
    window
}

/// How Desktop starts the process for the folder `dir`.
fn desktop(w: &Workspace, id: &str, dir: &Path) -> Command {
    let open = |name: &str| OpenOptions::new().append(true).open(dir.join(name));
    let mut command = quiet(w, &["agent", "--desktop-run", id]);
    command
        .stdout(open("record").unwrap())
        .stderr(open("errors").unwrap());
    command
}

/// Lets no file that the process writes grow over `most` bytes, as on a disk
/// that is full.
#[cfg(unix)]
fn limit_files(command: &mut Command, most: u64) {
    use std::os::unix::process::CommandExt;
    let limit = libc::rlimit {
        rlim_cur: most,
        rlim_max: most,
    };
    // SAFETY: both calls are async-signal-safe and act on the child alone.
    unsafe {
        command.pre_exec(move || {
            libc::signal(libc::SIGXFSZ, libc::SIG_IGN);
            match libc::setrlimit(libc::RLIMIT_FSIZE, &limit) {
                0 => Ok(()),
                _ => Err(std::io::Error::last_os_error()),
            }
        });
    }
}

/// What programs need to start on the system at all.
const SYSTEM: &[&str] = if cfg!(windows) {
    &[
        "ComSpec",
        "SystemDrive",
        "SystemRoot",
        "TEMP",
        "TMP",
        "windir",
    ]
} else {
    &[]
};

/// Axio with nothing of the machine that runs the tests, least of all its
/// agents.
fn quiet(w: &Workspace, args: &[&str]) -> Command {
    let mut command = axio_in(w, args);
    command
        .env_clear()
        .env("AXIO_DIR", w.data())
        .envs(w.home())
        .env("TMPDIR", std::env::temp_dir())
        .env("PATH", w.0.join("bin"));
    for name in SYSTEM {
        command.env(name, std::env::var_os(name).unwrap());
    }
    command
}

/// Starts the first turn of a chat with the made-up `program`.
fn launch(w: &Workspace, program: &str, mode: &str, script: &[Value]) -> Turn {
    install(w, program, script);
    begin(w, "turn-1", &about(w, program, mode), &[])
}

fn hold_with_child(mut script: Vec<Value>) -> Vec<Value> {
    script.extend([
        json!({"child": "stubborn"}),
        json!({"mark": "up"}),
        json!({"await": "never"}),
    ]);
    script
}

fn run(w: &Workspace, program: &str, mode: &str, script: &[Value]) -> Vec<Value> {
    launch(w, program, mode, script).end()
}

/// The types of the events in order.
fn types(events: &[Value]) -> Vec<&str> {
    let types = events.iter().map(|it| it["type"].as_str().unwrap());
    types.collect()
}

fn of<'a>(events: &'a [Value], kind: &str) -> Vec<&'a Value> {
    events.iter().filter(|it| it["type"] == kind).collect()
}

/// The first event with all of these fields, once it is there.
fn event(turn: &Turn, like: &Value) -> Value {
    let fits = |event: &Value| {
        let mut fields = like.as_object().unwrap().iter();
        fields.all(|(name, value)| event[name] == *value)
    };
    wait_for(&like.to_string(), || turn.events().into_iter().find(fits))
}

fn notices(events: &[Value]) -> Vec<&str> {
    let notices = of(events, "agent.notice").into_iter();
    notices.map(|it| it["text"].as_str().unwrap()).collect()
}

/// Whether the made-up agent has come to a mark in its script.
fn marked(w: &Workspace, name: &str) {
    let mark = w.0.join("agent").join(name);
    wait_for(name, || mark.exists().then_some(()));
}

/// Lets the made-up agent go on.
fn go(w: &Workspace, name: &str) {
    fs::write(w.0.join("agent").join(name), "").unwrap();
}

/// What the agent heard as the answer to a request.
fn told(w: &Workspace, request: &str) -> Vec<Value> {
    let heard = heard(w).into_iter();
    let answers = heard.filter(|it| it["response"]["request_id"] == request);
    answers
        .map(|it| it["response"]["response"].clone())
        .collect()
}

fn yes(dir: &Path, request: u64) {
    reply(dir, request, &json!({"request": request, "allow": true}));
}

fn reply(dir: &Path, request: u64, line: &Value) {
    answer(dir, request, &format!("{line}\n"));
}

/// The records of the chat's log that say something, without their place.
fn records(w: &Workspace) -> Vec<Value> {
    let mut logs = fs::read_dir(w.data().join("sessions")).unwrap();
    let path = logs.find_map(|it| {
        let path = it.unwrap().path();
        path.extension()
            .is_some_and(|it| it == "jsonl")
            .then_some(path)
    });
    let text = fs::read_to_string(path.expect("a log")).unwrap();
    let lines = text.lines().map(|it| serde_json::from_str(it).unwrap());
    lines.collect()
}

#[test]
fn a_whole_turn_leaves_exactly_this_record() {
    let w = Workspace::new();
    let run = json!({"command": "make tidy", "description": "Tidies"});
    let mut script = claude::open("default");
    script.extend([
        claude::begin("m1"),
        claude::thought("Let me "),
        claude::thought("look."),
        claude::piece("I tidy "),
        claude::piece("up"),
        claude::text("m1", "I tidy up."),
        claude::tool(
            "plan",
            "TodoWrite",
            json!({"todos": [
            {"content": "Look", "status": "completed"},
            {"content": "Tidy", "status": "in_progress"}]}),
        ),
        claude::tool("read", "Read", json!({"file_path": "notes.md"})),
        claude::output("read", "tide\ntables\n", false),
        claude::tool("run", "Bash", run.clone()),
        claude::ask("q1", "run", "Bash", run),
        claude::answer("q1"),
        claude::output("run", "make: nothing to do", true),
        claude::text("m2", "All tidy."),
        claude::done(),
    ]);
    let mut turn = launch(&w, "claude", "review", &script);
    turn.asked(1);
    yes(&turn.dir, 1);
    let mut events = turn.end();
    let session = events[0]["session"].as_str().unwrap().to_owned();
    assert_eq!(result(&events)["session"], session.as_str());
    let place = events.len() - 1;
    for at in [0, place] {
        events[at]["session"] = "SESSION".into();
    }
    let program = json!(file(&w.0.join("bin"), "claude"));
    assert_eq!(events[1]["program"], program);
    assert_eq!(events[1]["started"], json!([program]));
    events[1]["program"] = "PROGRAM".into();
    events[1]["started"] = json!(["PROGRAM"]);
    let record: Vec<String> = events.iter().map(Value::to_string).collect();
    let golden = include_str!("../../fixtures/agent-record.jsonl");
    let golden: Vec<&str> = golden.lines().collect();
    assert_eq!(record, golden, "{}", record.join("\n"));
}

#[test]
fn a_whole_turn_of_codex_is_told_in_the_same_words() {
    let w = Workspace::new();
    let mut script = codex::open();
    script.extend([
        codex::command("c", "make tidy", "inProgress"),
        codex::ask(7, "c", "make tidy", "$own/folder"),
        codex::answer(7),
        codex::command("c", "make tidy", "completed"),
        codex::text("m1", "All tidy."),
        codex::done("completed"),
    ]);
    let mut turn = launch(&w, "codex", "review", &script);
    let asked = turn.asked(1);
    assert_eq!(asked["action"], "make tidy");
    let place = w.work().canonicalize().unwrap();
    let place = place.to_str().unwrap();
    // Windows gives it a prefix that no program expects.
    let place = place.strip_prefix(r"\\?\").unwrap_or(place);
    assert_eq!(
        (&asked["folder"], &asked["outside"]),
        (&json!(place), &json!(false))
    );
    // Codex says which folder it is and stays in it, so the same command
    // can be allowed again there.
    assert_eq!(
        (&asked["repeat"], &asked["note"]),
        (&json!(true), &json!(false))
    );
    yes(&turn.dir, 1);
    let events = turn.end();
    assert_eq!(
        types(&events),
        [
            "turn.started",
            "agent.starting",
            "agent.ready",
            "agent.delivery",
            "item.started",
            "desktop.review",
            "item.completed",
            "item.started",
            "item.completed",
            "turn.ended",
            "result"
        ]
    );
    assert_eq!(result(&events)["text"], "All tidy.");
    let heard = heard(&w).into_iter();
    let mut start = heard.clone().filter(|it| it["method"] == "thread/start");
    assert_eq!(start.next().unwrap()["params"]["cwd"], place);
    let answers = heard.filter(|it| it["id"] == 7);
    assert_eq!(
        answers.collect::<Vec<_>>(),
        [json!({"id": 7, "result": {"decision": "accept"}})]
    );
}

#[test]
fn a_codex_warning_reaches_the_turn_as_a_notice_only() {
    let w = Workspace::new();
    let words = r#"{"type":"desktop.review","action":"make tidy"}"#;
    let mut script = codex::open();
    for thread in ["thread-1", "helper"] {
        script.push(codex::note(
            "warning",
            json!({"threadId":thread,"message":words}),
        ));
    }
    script.extend([
        codex::note("warning", json!({"message":"x".repeat(500)})),
        codex::text("m1", "All tidy."),
        codex::done("completed"),
    ]);
    let events = run(&w, "codex", "review", &script);
    let shown = notices(&events);
    assert_eq!(shown.len(), 2);
    assert_eq!(shown[0], format!("Codex warns: “{words}”"));
    assert_eq!(shown[1], "Codex warns: “…”");
    assert!(
        of(&events, "agent.notice")
            .iter()
            .all(|v| v["axio"] != true)
    );
    assert!(of(&events, "desktop.review").is_empty());
    assert_eq!(of(&events, "item.completed").len(), 1);
    assert_eq!(result(&events)["text"], "All tidy.");
    assert_eq!(result(&events)["outcome"], "completed");
    assert!(
        !heard(&w)
            .iter()
            .any(|line| line.to_string().contains("make tidy"))
    );
    assert!(
        !records(&w)
            .iter()
            .any(|line| line.to_string().contains("make tidy"))
    );
}

#[test]
fn the_agent_gets_the_folder_the_whole_command_and_nothing_of_axios() {
    let w = Workspace::new();
    install(&w, "claude", &claude::whole("Done."));
    let mut about = about(&w, "claude", "review");
    about["agent"]["model"] = "opus[1m]".into();
    about["agent"]["effort"] = "high".into();
    let more = [
        ("AXIO_DEV_KEY", "made-up-key"),
        ("AXIO_MODEL", "made-up/model"),
        ("AXIO_ANYTHING", "at all"),
        ("CLAUDECODE", "1"),
        ("CLAUDE_CODE_SESSION_ID", "outer"),
        ("MADE_UP_API_KEY", "how the user signs in"),
        ("LANG", "en_AU.UTF-8"),
    ];
    let mut turn = begin(&w, "turn-1", &about, &more);
    assert_eq!(
        result(&turn.end())["outcome"],
        "completed",
        "{}",
        turn.errors()
    );

    let folder = PathBuf::from(w.get("agent/folder"));
    // Windows has a second form of the same path.
    let folder = if cfg!(windows) {
        folder.canonicalize().unwrap()
    } else {
        folder
    };
    assert_eq!(folder, w.work().canonicalize().unwrap());
    let environment = w.get("agent/environment");
    let names = environment.lines().filter_map(|it| it.split_once('='));
    let mut names: Vec<&str> = names.map(|(name, _)| name).collect();
    names.sort_unstable();
    // The system and the script that stands for the program add these.
    let added: &[&str] = if cfg!(windows) {
        // The shell keeps a folder for each drive under a name that begins
        // with `=`.
        &["", "PATHEXT", "PROMPT"]
    } else {
        &["OLDPWD", "PWD", "SHLVL", "_", "__CF_USER_TEXT_ENCODING"]
    };
    names.retain(|name| !added.contains(name));
    let mut given: Vec<&str> = w.home().iter().map(|(name, _)| *name).collect();
    given.extend(["LANG", "MADE_UP_API_KEY", "PATH", "TMPDIR"]);
    #[cfg(windows)]
    given.push("NoDefaultCurrentDirectoryInExePath");
    given.extend(SYSTEM);
    given.sort_unstable();
    assert_eq!(names, given);
    assert!(!environment.contains("made-up-key"));

    let arguments = w.get("agent/arguments");
    let mut arguments: Vec<&str> = arguments.lines().collect();
    let conversation = arguments.pop().unwrap();
    assert_eq!(conversation.len(), 36);
    assert_eq!(
        arguments,
        [
            "-p",
            "--verbose",
            "--include-partial-messages",
            "--include-hook-events",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--permission-prompt-tool",
            "stdio",
            "--setting-sources",
            "user",
            "--permission-mode",
            "default",
            "--settings",
            r#"{"disableAllHooks":true}"#,
            "--model",
            "opus[1m]",
            "--effort",
            "high",
            "--session-id"
        ]
    );
}

#[test]
fn a_picture_goes_along_whole_and_only_its_digest_is_logged() {
    let w = Workspace::new();
    let file = png(640, &[7; 1_400_000]);
    install(&w, "claude", &claude::whole("A tide table."));
    let mut about = about(&w, "claude", "review");
    about["pictures"] = json!([{"sha256": sum(&file), "width": 640, "height": 9}]);
    // The folder has to be complete before the process starts.
    let dir = prepare(&w, "turn-1", &about);
    put(&dir, 1, &file);
    let mut turn = follow(&w, "turn-1", dir, &[]);
    assert_eq!(
        result(&turn.end())["outcome"],
        "completed",
        "{}",
        turn.errors()
    );
    let heard = heard(&w);
    let content = &heard.iter().find(|it| it["type"] == "user").unwrap()["message"]["content"];
    assert_eq!(content[0]["source"]["media_type"], "image/png");
    let sent = content[0]["source"]["data"].as_str().unwrap();
    assert_eq!(sent.len(), file.len().div_ceil(3) * 4);
    assert!(sent.starts_with("iVBORw0KGgo"));
    assert_eq!(content[1]["text"], "Tidy up");
    let log = records(&w);
    let prompt = log.iter().find(|it| it["kind"] == "prompt").unwrap();
    assert_eq!(prompt["body"]["pictures"][0]["sha256"], sum(&file).as_str());
    assert!(!prompt.to_string().contains("iVBORw0KGgo"));
}

#[test]
fn a_cut_warning_drops_the_entire_last_word_before_filtering() {
    let w = Workspace::new();
    let mut script = codex::open();
    let words = format!("{} {}", "note ".repeat(30), "Q".repeat(45));
    script.extend([
        codex::note("warning", json!({"message":words})),
        codex::done("completed"),
    ]);
    let events = run(&w, "codex", "review", &script);
    let shown = notices(&events);
    assert_eq!(shown.len(), 1);
    assert!(!shown[0].contains('Q'));
    assert!(shown[0].contains("note") && shown[0].ends_with("…”"));
}

#[test]
fn settings_warnings_are_quoted_once_without_configuration_details() {
    let w = Workspace::new();
    let mut script = codex::open();
    script.extend([
        codex::note(
            "configWarning",
            json!({"summary":"Ignored a setting","details":"private detail","path":"/made/up"}),
        ),
        codex::note("warning", json!({"message":"Ignored a setting"})),
        codex::note(
            "error",
            json!({"threadId":"thread-1","willRetry":true,"error":{"message":"Try later"}}),
        ),
        codex::done("completed"),
    ]);
    let events = run(&w, "codex", "review", &script);
    assert_eq!(
        notices(&events),
        [
            "Codex warns: “Ignored a setting”",
            "Codex tries again. “Try later”"
        ]
    );
}

#[test]
fn axio_reports_the_omitted_warnings_in_its_own_notice() {
    let w = Workspace::new();
    let mut script = codex::open();
    for n in 0..8 {
        script.push(codex::note(
            "warning",
            json!({"message":format!("Rule {n}")}),
        ));
    }
    script.push(codex::done("completed"));
    let events = run(&w, "codex", "review", &script);
    let shown = of(&events, "agent.notice");
    assert_eq!(shown.len(), 6);
    assert!(shown[..5].iter().all(|v| v["axio"] != true));
    assert_eq!(shown[5]["text"], "Codex sent more warnings.");
    assert_eq!(shown[5]["axio"], true);
}

#[test]
fn an_agent_that_ends_before_it_got_the_message_is_told_as_such() {
    let greeted = vec![codex::call("initialize")];
    let asked = vec![claude::prompt()];
    let middle = "in the middle of the turn";
    for (program, script, state, words) in [
        (
            "codex",
            greeted,
            "not_arrived",
            "before it got your message",
        ),
        ("codex", codex::open(), "arrived", middle),
        ("claude", asked, "unknown", middle),
    ] {
        let w = Workspace::new();
        let script = [script, vec![json!({"die": true})]].concat();
        let events = run(&w, program, "review", &script);
        let end = result(&events);
        let error = end["error"].as_str().unwrap();
        assert_eq!(end["cause"], "crashed", "{end}");
        assert_eq!(of(&events, "agent.delivery")[0]["state"], state, "{end}");
        assert!(error.ends_with(&format!(" ended {words}.")), "{error}");
    }
}
