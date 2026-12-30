//! What becomes of a turn that works without asking once no window follows
//! it. Its agent may act without a question, so to ask nobody is not enough.

use std::io::Read;
use std::process::Child;
use std::time::{Duration, Instant};

use super::super::super::runs::{A_WHILE, keep, working};
use super::*;

const PLACE: &str = "MADE_UP_WINDOW";
/// How it is told once all of it has ended.
const STOPPED: &str = "Axio closed before you chose to let this go on, so it stopped the agent and \
                       everything it saw it start. What it changed stays.";
/// How it is told when the agent was never started.
const NEVER_BEGAN: &str =
    "Axio closed before this began, so the agent didn't start. Nothing was changed.";

/// Not a test: the process of a window, which holds its place in the turn's
/// folder until it is killed.
#[test]
#[ignore = "a helper that other tests start as a child process"]
fn a_window() {
    let Some(dir) = std::env::var_os(PLACE) else {
        return;
    };
    let _place = open_window(Path::new(&dir));
    println!("here");
    std::thread::sleep(Duration::from_secs(60));
}

/// The process of a window. Its end is that of a crash: the system kills it,
/// and it does nothing more.
struct Window(Child);

impl Drop for Window {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Starts a window for the turn and waits until it has its place.
fn window(dir: &Path) -> Window {
    let mut command = again("agent::turn::alone::a_window");
    command.env(PLACE, dir).stdout(Stdio::piped());
    let mut window = Window(start(&mut command));
    let mut said = String::new();
    let out = window.0.stdout.as_mut().unwrap();
    while !said.contains("here") {
        let mut next = [0];
        out.read_exact(&mut next).unwrap();
        said.push(next[0].into());
    }
    window
}

/// How each agent begins a turn in which it works without asking.
fn opened(program: &str) -> Vec<Value> {
    match program {
        "claude" => claude::open("default"),
        _ => codex::open(),
    }
}

/// Starts the turn with a window that follows it.
fn followed(w: &Workspace, program: &str, script: &[Value]) -> (Turn, Window) {
    install(w, program, script);
    follow_with_a_window(w, program)
}

fn follow_with_a_window(w: &Workspace, program: &str) -> (Turn, Window) {
    let dir = prepare(w, "turn-1", &about(w, program, "alone"));
    let window = window(&dir);
    (follow(w, "turn-1", dir, &[]), window)
}

/// Checks that the turn was ended because nobody followed it.
fn unattended(events: &[Value], turn: &mut Turn, told: &str) {
    assert_eq!(turn.child.wait().unwrap().code(), Some(130));
    let result = result(events);
    assert_eq!(result["outcome"], "interrupted", "{result}");
    assert_eq!(result["cause"], "unattended");
    assert_eq!(result["cleanup"], "complete");
    assert_eq!(result["error"], told);
    assert_eq!(result["next"], Value::Null);
}

#[test]
fn a_crash_of_the_window_ends_the_agent_and_what_it_started() {
    for program in ["claude", "codex"] {
        let w = Workspace::new();
        let mut script = opened(program);
        // It takes no notice of the request to stop.
        script.extend([
            json!({"write": "by-agent"}),
            json!({"child": "writing"}),
            json!({"mark": "up"}),
            json!({"await": "never"}),
        ]);
        let (mut turn, window) = followed(&w, program, &script);
        marked(&w, "up");
        let read = || {
            ["by-agent", "by-command"].map(|name| {
                let text = fs::read(w.work().join(name)).unwrap_or_default();
                text.len()
            })
        };
        let wrote = |before: [usize; 2]| {
            let now = read();
            (now[0] > before[0] && now[1] > before[1]).then_some(now)
        };
        let before = wait_for("both to write", || wrote([0, 0]));
        // It goes on for as long as the window is there.
        std::thread::sleep(A_WHILE);
        assert!(working(&turn.dir), "{program}: {}", turn.errors());
        wait_for("both to write on", || wrote(before));

        let crashed = Instant::now();
        drop(window);
        let events = turn.end();
        let took = crashed.elapsed();
        assert!(took < Duration::from_secs(5), "{program}: {took:?}");
        unattended(&events, &mut turn, STOPPED);
        gone(&w);
        // What was written stays, and nothing writes any more.
        let after = read();
        std::thread::sleep(A_WHILE);
        assert_eq!(read(), after, "{program}");
        assert!(after[0] > before[0] && after[1] > before[1], "{program}");
    }
}

#[test]
fn a_turn_that_nobody_let_go_on_can_be_followed_by_another() {
    let w = Workspace::new();
    let mut script = codex::open();
    script.extend([
        json!({"mark": "up"}),
        codex::call("turn/interrupt"),
        codex::reply("turn/interrupt", json!({})),
        codex::done("interrupted"),
    ]);
    let (mut turn, window) = followed(&w, "codex", &script);
    marked(&w, "up");
    drop(window);
    let events = turn.end();
    unattended(&events, &mut turn, STOPPED);
    let log = records(&w);
    let end = log.iter().find(|it| it["kind"] == "turn_ended").unwrap();
    assert_eq!(end["body"]["outcome"], "interrupted");
    assert_eq!(end["body"]["cause"], "unattended");

    let mut again = codex::greet();
    again.extend([
        codex::call("thread/resume"),
        codex::reply("thread/resume", json!({"thread": {"id": "thread-1"}})),
    ]);
    again.extend(codex::begin());
    again.extend([codex::text("m", "Here again."), codex::done("completed")]);
    install(&w, "codex", &again);
    let mut about = about(&w, "codex", "review");
    about["session"] = events[0]["session"].clone();
    let mut next = begin(&w, "turn-2", &about, &[]);
    let events = next.end();
    assert_eq!(result(&events)["outcome"], "completed", "{}", next.errors());
}

#[test]
fn a_turn_that_the_user_let_go_on_outlives_the_window() {
    for program in ["claude", "codex"] {
        let w = Workspace::new();
        let mut script = opened(program);
        script.extend([json!({"mark": "up"}), json!({"await": "on"})]);
        script.push(match program {
            "claude" => claude::done(),
            _ => codex::done("completed"),
        });
        let (mut turn, window) = followed(&w, program, &script);
        marked(&w, "up");
        keep(&turn.dir, 0);
        drop(window);
        std::thread::sleep(A_WHILE);
        assert!(working(&turn.dir), "{program}: {}", turn.errors());
        go(&w, "on");
        let events = turn.end();
        assert_eq!(result(&events)["outcome"], "completed", "{program}");
    }
}

/// A window that comes ends the choice, so its crash counts like that of the
/// first one.
#[test]
fn the_choice_to_let_a_turn_go_on_ends_with_the_next_window() {
    let w = Workspace::new();
    let mut script = codex::open();
    script.extend([json!({"mark": "up"}), json!({"await": "never"})]);
    let (mut turn, first) = followed(&w, "codex", &script);
    marked(&w, "up");
    keep(&turn.dir, 0);
    drop(first);
    std::thread::sleep(A_WHILE);
    let next = window(&turn.dir);
    fs::remove_file(turn.dir.join("keep")).unwrap();
    std::thread::sleep(A_WHILE);
    assert!(working(&turn.dir), "{}", turn.errors());
    drop(next);
    let events = turn.end();
    unattended(&events, &mut turn, STOPPED);
}

#[test]
fn a_question_that_nobody_can_answer_ends_with_the_turn() {
    let w = Workspace::new();
    let mut script = claude::open("default");
    let line = json!({"command": "make one"});
    script.extend([
        claude::tool("t", "Bash", line.clone()),
        claude::ask("q", "t", "Bash", line),
        claude::answer("q"),
    ]);
    let (mut turn, window) = followed(&w, "claude", &script);
    turn.asked(1);
    drop(window);
    let events = turn.end();
    unattended(&events, &mut turn, STOPPED);
    // What is open is declined with the request to stop.
    let answers = told(&w, "q").into_iter();
    assert_eq!(answers.filter(|it| it["behavior"] != "deny").count(), 0);
    assert!(!turn.dir.join("answer-1").exists());
}

#[test]
fn a_turn_whose_window_never_came_starts_no_agent() {
    for program in ["claude", "codex"] {
        let w = Workspace::new();
        let mut turn = launch(&w, program, "alone", &opened(program));
        let events = turn.end();
        unattended(&events, &mut turn, NEVER_BEGAN);
        assert!(of(&events, "agent.starting").is_empty());
        let sent = of(&events, "agent.delivery");
        assert_eq!(sent[0]["state"], "not_arrived");
        assert!(
            !w.0.join("agent/processes").exists(),
            "{program}: it started"
        );
    }
}

/// Here the program that tells the agent's version is told to end, and
/// nothing waits for that.
#[test]
fn a_turn_is_called_stopped_only_when_all_of_it_was_seen_to_end() {
    let w = Workspace::new();
    install(&w, "claude", &claude::whole("Never."));
    keep_the_version(&w);
    let (mut turn, window) = follow_with_a_window(&w, "claude");
    marked(&w, "asked");
    drop(window);
    let events = turn.end();
    let result = result(&events);
    assert_eq!(result["cause"], "unattended");
    assert_eq!(result["cleanup"], "unknown");
    assert_eq!(
        result["error"],
        "Axio closed before you chose to let this go on, so the turn was told to stop. Axio \
         cannot tell whether all of it has ended. What it changed stays."
    );
    gone(&w);
    assert!(!w.0.join("agent/processes").exists());
}

#[test]
fn a_lost_window_after_launch_before_the_first_read_ends_the_dialogue() {
    let w = Workspace::new();
    let (mut turn, window) = followed(&w, "claude", &hold_with_child(Vec::new()));
    marked(&w, "up");
    drop(window);
    let events = turn.end();
    unattended(&events, &mut turn, STOPPED);
    gone(&w);
    assert!(heard(&w).is_empty());
}

/// The app writes `stop` before it lets go of the turn.
#[test]
fn a_stop_as_the_app_quits_is_the_users_own() {
    let w = Workspace::new();
    let mut script = codex::open();
    script.extend([json!({"mark": "up"}), json!({"await": "never"})]);
    let (mut turn, window) = followed(&w, "codex", &script);
    marked(&w, "up");
    turn.stop();
    drop(window);
    let events = turn.end();
    let result = result(&events);
    assert_eq!(result["outcome"], "interrupted");
    assert_eq!(result["cause"], Value::Null);
}

#[test]
fn a_turn_that_asks_does_not_need_a_window() {
    let w = Workspace::new();
    let mut script = codex::open();
    script.extend([json!({"mark": "up"}), json!({"await": "on"})]);
    script.push(codex::done("completed"));
    let mut turn = launch(&w, "codex", "review", &script);
    marked(&w, "up");
    std::thread::sleep(A_WHILE);
    assert!(working(&turn.dir), "{}", turn.errors());
    go(&w, "on");
    assert_eq!(result(&turn.end())["outcome"], "completed");
}
