use super::*;
use crate::project::fixture;
use std::time::{Duration, Instant};

/// A shell script in place of the engine. `$run` is the turn's folder. The
/// app's own arguments follow the script, so `$1` is the turn's id.
#[cfg(unix)]
pub(crate) fn stand_in(dir: &Path, script: &str) -> Command {
    let mut cmd = Command::new("/bin/sh");
    cmd.env_clear()
        .current_dir(dir)
        .env("PATH", "/usr/bin:/bin")
        .env("AXIO_DIR", dir.join("data"))
        .arg("-c")
        .arg(format!("run=\"$AXIO_DIR/runs/$1\"\n{script}"));
    cmd
}

/// Script text that waits until the turn's folder holds `name`.
#[cfg(unix)]
pub(crate) fn awaiting(name: &str) -> String {
    format!("until [ -e \"$run/{name}\" ]; do sleep 0.02; done")
}

/// A turn that an earlier window sent and nobody follows. `None` as its mode
/// stands for another version. Its engine is at work until the file it holds
/// is unlocked.
pub(crate) fn left_behind(
    data: &Path,
    mode: Option<Mode>,
    session: Option<&str>,
    events: &[Value],
) -> (PathBuf, std::fs::File) {
    let (dir, held) = behind(data, mode.unwrap_or(Mode::Review), session, None, events);
    if mode.is_none() {
        let other = std::fs::read_to_string(dir.join("about")).unwrap();
        std::fs::write(
            dir.join("about"),
            other.replace("\"format\":1", "\"format\":2"),
        )
        .unwrap();
    }
    (dir, held)
}

/// The same for a turn of another agent.
pub(crate) fn left_by_other(
    data: &Path,
    mode: Mode,
    session: Option<&str>,
    events: &[Value],
) -> (PathBuf, std::fs::File) {
    behind(data, mode, session, Some(harbour()), events)
}

/// Ends the engines of such turns. A chat that goes while its engine is at
/// work waits for it as long as an engine may take to stop.
pub(crate) fn end_engines(engines: impl IntoIterator<Item = std::fs::File>) {
    for engine in engines {
        engine.unlock().unwrap();
    }
}

/// An agent that nobody has.
pub(crate) fn harbour() -> run::Who {
    run::Who {
        message: "0e7c1a52-5b0e-4a1f-9a55-3f0d2c6b8e11".into(),
        id: "harbour-1".into(),
        kind: "acp".into(),
        name: "Harbour".into(),
        program: "/opt/harbour/bin/harbour".into(),
        command: vec!["harbour".into(), "--stdio".into()],
        model: Some("large".into()),
        effort: None,
        anew: false,
    }
}

fn behind(
    data: &Path,
    mode: Mode,
    session: Option<&str>,
    agent: Option<run::Who>,
    events: &[Value],
) -> (PathBuf, std::fs::File) {
    use std::io::Write;
    let about = run::About {
        mode,
        prompt: "check the tide".into(),
        shown: Vec::new(),
        project: data.to_owned(),
        session: session.map(str::to_owned),
        used: String::new(),
        started: SystemTime::now(),
        web_search: false,
        agent,
        known: true,
    };
    let (mut run, mut record, _errors) = run::Run::create(data, &about, &[]).unwrap();
    for event in events {
        writeln!(record, "{event}").unwrap();
    }
    let dir = run.dir().to_owned();
    let mut held = crate::disk::create(&dir.join("lock")).unwrap();
    held.lock().unwrap();
    held.write_all(b"held\n").unwrap();
    run.leave();
    (dir, held)
}

/// A turn of a chat that Axio saved.
pub(crate) fn recorded(prompt: &str) -> Answer {
    Answer {
        prompt: prompt.into(),
        session: Some("bay".into()),
        status: "Complete",
        ..Default::default()
    }
}

/// One from the folder `run` that this window shows whole, of Axio's `own` or
/// of another agent.
pub(crate) fn whole(own: bool, run: &str, prompt: &str) -> Answer {
    Answer {
        run: run.into(),
        outcome: Some("Complete"),
        numbered: Some(0),
        steered: Some(0),
        text: format!("Reply of {run}."),
        other: (!own).then(|| Other::new(&harbour())),
        ..recorded(prompt)
    }
}

/// What an engine writes for a turn that ends by itself.
pub(crate) fn whole_turn(session: &str, reply: &str) -> Vec<Value> {
    use serde_json::json;
    vec![
        json!({"type":"turn.started","session":session,"version":1}),
        json!({"type":"item.started","id":1,"item":{"type":"message","text":""}}),
        json!({"type":"item.completed","id":1,"item":{"type":"message","text":reply}}),
        json!({"type":"turn.ended","outcome":"completed"}),
        json!({"type":"result","version":1,"session":session,"turn_outcome":"completed","outcome":"completed","exit_code":0,"cleanup":"complete","items":1,"steers":0}),
    ]
}

#[test]
fn a_turn_picked_up_again_knows_its_chat_and_when_it_ended() {
    let data = fixture();
    let (first, engine) = left_behind(
        &data,
        Some(Mode::ReadOnly),
        None,
        &whole_turn("bay", "Low."),
    );
    engine.unlock().unwrap();
    // It took a minute, and that was two hours ago.
    let about = std::fs::read_to_string(first.join("about")).unwrap();
    let mut value: Value = serde_json::from_str(&about).unwrap();
    let sent = value["started"].as_u64().unwrap() - 2 * 60 * 60 * 1000;
    value["started"] = sent.into();
    std::fs::write(first.join("about"), value.to_string()).unwrap();
    let ended = SystemTime::UNIX_EPOCH + Duration::from_millis(sent) + Duration::from_secs(60);
    let record = std::fs::File::options()
        .append(true)
        .open(first.join("record"))
        .unwrap();
    record.set_modified(ended).unwrap();

    let mut agent = Agent::default();
    let (project, continues) = agent.attach(&first).unwrap();
    assert_eq!((project, continues), (data.to_path_buf(), false));
    assert_eq!(agent.session.as_deref(), Some("bay"), "before any event");
    finish(&mut agent);
    assert_eq!(agent.activity(), "1:00");
    assert!(!first.exists());

    let (next, engine) = left_behind(&data, Some(Mode::Review), Some("bay"), &[]);
    let mut other = Agent::default();
    assert!(other.attach(&next).unwrap().1, "its chat has a past");
    agent.adopt(other);
    assert_eq!(agent.history.len(), 2);
    assert_eq!(agent.session.as_deref(), Some("bay"));
    assert!(agent.target().is_some());
    // The platform ends the app. The turn is asked to stop, and its folder
    // tells the next launch about it.
    agent.quit();
    assert!(!agent.running() && next.join("stop").exists());
    engine.unlock().unwrap();
    let mut last = Agent::default();
    last.attach(&next).unwrap();
    assert!(last.session.is_some());
    finish(&mut last);
}

#[test]
fn an_attached_stop_waits_for_the_grace_period_when_the_lock_is_unreadable() {
    let data = fixture();
    let (dir, engine) = left_behind(&data, Some(Mode::Review), None, &[]);
    drop(engine);
    // A directory itself can be locked. A file with two names cannot be
    // read as an engine lock on either platform.
    std::fs::hard_link(dir.join("lock"), dir.join("other")).unwrap();
    assert_eq!(run::Lock::of(&dir, None).state(), run::State::Unknown);
    let mut a = Agent::default();
    a.attach(&dir).unwrap();
    let id = a.target().unwrap();
    assert!(!a.stop_target(id + 1).unwrap());
    assert!(!dir.join("stop").exists());
    assert!(a.stop_target(id).unwrap());
    assert!(!a.stop_target(id).unwrap());
    assert!(std::fs::read(dir.join("stop")).unwrap().is_empty());
    assert!(!a.give_way());
    assert!(a.running());
    let f = a.flight.as_mut().unwrap();
    assert!(f.unsure.is_some());
    f.unsure = Some(Instant::now() - STOP_GRACE);
    assert!(a.give_way());
    assert!(!a.running());
    assert_eq!(a.history.last().unwrap().status, UNCHECKED);
    assert!(dir.join("about").is_file() && dir.join("stop").is_file());
    assert!(!dir.join("keep").exists());
}

#[test]
fn a_losing_follower_cannot_remember_its_answer() {
    use serde_json::json;
    for allow in [false, true] {
        let data = fixture();
        let (dir, _engine) = left_behind(
            &data,
            Some(Mode::Review),
            None,
            &[
                json!({"type":"turn.started","session":"bay","version":1}),
                json!({"type":"desktop.review","request":1,"tool":"shell","path":"","preview":"echo bay"}),
            ],
        );
        let follow = || {
            let mut a = Agent::default();
            a.attach(&dir).unwrap();
            let (run, request) = wait_review(&mut a);
            assert_eq!(request, 1);
            a.show_review(run, 1, true);
            (a, run)
        };
        let (mut first, run) = follow();
        let (mut late, other) = follow();
        let (status, bytes) = if allow {
            assert!(first.decide(run, 1, true));
            assert!(!late.decline_with_note(other, 1, "Wait for high tide."));
            ("Running action", "{\"request\":1,\"allow\":true}\n")
        } else {
            assert!(first.decline_with_note(run, 1, "Wait for high tide."));
            assert!(!late.allow_command(other, 1));
            (
                "Declined",
                "{\"request\":1,\"allow\":false,\"note\":\"Wait for high tide.\"}\n",
            )
        };
        assert_eq!(first.last().status, status);
        assert_eq!(late.last().status, status);
        assert!(late.allowed.is_empty(), "a lost reply granted permission");
        assert!(late.pending_review().is_none());
        assert_eq!(
            std::fs::read_to_string(dir.join("answer-1")).unwrap(),
            bytes
        );
        assert!(!dir.join("stop").exists());
        assert_eq!(
            std::fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .filter(|f| f.file_name().to_string_lossy().starts_with("answer-"))
                .count(),
            1
        );
        first.leave();
        late.leave();
    }
}

#[test]
fn a_question_an_earlier_window_showed_waits_even_before_this_one_has_read_it() {
    use serde_json::json;
    let mut events = vec![json!({"type":"turn.started","session":"bay","version":1})];
    let word = json!({"type":"item.delta","kind":"message","id":1,"delta":"tide "});
    events.extend(std::iter::repeat_n(word, 400));
    events.push(
        json!({"type":"desktop.review","request":1,"call_id":"c","tool":"write_file",
        "path":"chart.txt","preview":"+low"}),
    );
    let seen = |dir: &Path| std::fs::read_to_string(dir.join("keep")).ok();
    // Axio crashed, and the user quits again before the new window has read
    // that far. They may have let the turn go on there or not.
    for goes_on in [false, true] {
        let data = fixture();
        let (dir, _engine) = left_behind(&data, Some(Mode::Alone), None, &events);
        let mut a = Agent::default();
        a.attach(&dir).unwrap();
        a.pump();
        if goes_on {
            let turn = a.held().unwrap();
            assert!(a.go_on(turn).unwrap() && a.alone());
        }
        a.catch_up(Instant::now());
        let refused = a.keep().map_err(|e| e.kind());
        assert_eq!(refused, Err(io::ErrorKind::WouldBlock), "it was not read");
        assert_eq!(seen(&dir), None);
        a.catch_up(Instant::now() + Duration::from_secs(5));
        assert!(!a.approve_unasked(|_| false));
        a.keep().unwrap();
        assert_eq!(seen(&dir).unwrap(), "{\"seen\":1}\n");
        a.quit();
    }
}

#[test]
fn a_turn_goes_on_only_once_it_is_clear_what_it_has_asked() {
    use serde_json::json;
    let data = fixture();
    let begun = json!({"type":"turn.started","session":"bay","version":1});
    let (dir, _engine) = left_behind(&data, Some(Mode::Alone), None, &[begun]);
    let mut a = Agent::default();
    a.attach(&dir).unwrap();
    a.catch_up(Instant::now() + Duration::from_secs(5));
    let turn = a.held().unwrap();
    let (record, away) = (dir.join("record"), dir.join("away"));
    std::fs::rename(&record, &away).unwrap();
    assert!(a.go_on(turn).is_err());
    assert!(!a.alone() && a.held() == Some(turn), "nothing to try again");
    a.catch_up(Instant::now());
    assert!(a.keep().is_err());
    std::fs::rename(&away, &record).unwrap();
    assert!(a.go_on(turn).unwrap() && a.alone());
    a.quit();

    // Nor one whose record makes no sense.
    let data = fixture();
    let odd = json!({"type":"desktop.review","request":7});
    let (dir, _engine) = left_behind(&data, Some(Mode::Alone), None, &[odd]);
    let mut a = Agent::default();
    a.attach(&dir).unwrap();
    let turn = a.held().unwrap();
    a.catch_up(Instant::now() + Duration::from_secs(5));
    assert!(a.running() && a.held().is_none(), "it offers to go on");
    assert!(!a.go_on(turn).unwrap() && !a.alone());
    a.keep().unwrap();
    assert!(!dir.join("keep").exists(), "nobody knows what it asked");
    a.quit();
}

#[test]
fn a_question_asked_just_before_the_user_quits_is_read_before_the_choice() {
    use serde_json::json;
    let data = fixture();
    let begun = json!({"type":"turn.started","session":"bay","version":1});
    let (dir, _engine) = left_behind(&data, Some(Mode::Alone), None, &[begun]);
    let mut a = Agent::default();
    a.attach(&dir).unwrap();
    a.catch_up(Instant::now() + Duration::from_secs(5));
    let word = json!({"type":"item.delta","kind":"message","id":1,"delta":"tide "});
    let mut events = vec![word; 400];
    events.push(
        json!({"type":"desktop.review","request":1,"call_id":"c","tool":"write_file",
        "path":"chart.txt","preview":"+low"}),
    );
    let text: String = events.iter().map(|event| format!("{event}\n")).collect();
    let mut record = std::fs::OpenOptions::new()
        .append(true)
        .open(dir.join("record"))
        .unwrap();
    std::io::Write::write_all(&mut record, text.as_bytes()).unwrap();
    let seen = || std::fs::read_to_string(dir.join("keep")).ok();
    a.catch_up(Instant::now());
    let refused = a.keep().map_err(|e| e.kind());
    assert_eq!(refused, Err(io::ErrorKind::WouldBlock));
    assert_eq!(seen(), None);
    a.catch_up(Instant::now() + Duration::from_secs(5));
    a.keep().unwrap();
    assert_eq!(seen().unwrap(), "{\"seen\":1}\n");
    a.quit();
}

#[test]
fn a_turn_whose_engine_does_not_start_keeps_its_message_until_it_is_discarded() {
    let folder = fixture();
    let mut cmd = Command::new(folder.join("no-such-engine"));
    cmd.current_dir(&*folder)
        .env("AXIO_DIR", folder.join("data"));
    let mut a = Agent::default();
    let turn = a
        .prepare(cmd, Mode::Review, String::new(), "check the tide")
        .unwrap();
    let failed = a.launch(turn).unwrap_err();
    assert!(!a.running() && a.history.is_empty());
    let mut runs = std::fs::read_dir(folder.join("data/runs")).unwrap();
    let dir = runs.next().unwrap().unwrap().path();
    let about = std::fs::read_to_string(dir.join("about")).unwrap();
    assert!(about.contains("check the tide"));
    failed.1.discard();
    assert!(!dir.exists());
}

#[test]
fn a_question_does_not_outlive_its_turn() {
    use crate::state::{self, State};
    use serde_json::json;
    let asks = [
        json!({"type":"turn.started","session":"local-one","version":1}),
        json!({"type":"desktop.review","request":1,"tool":"shell","path":"","preview":"make"}),
    ];
    // The engine has said that its turn is over, but is not gone yet.
    let [over, failed] = ended("failed", "provider".into(), json!({"error":"No route."}));
    for (last, expected) in [(over.clone(), "Running"), (failed, "Failed")] {
        let data = fixture();
        let mut events = asks.to_vec();
        events.push(over.clone());
        if last["type"] == "result" {
            events.push(last);
        }
        let (dir, _engine) = left_behind(&data, Some(Mode::Review), None, &events);
        let mut chat = crate::project::Chat::default();
        chat.agent.attach(&dir).unwrap();
        chat.agent.catch_up(Instant::now() + Duration::from_secs(5));
        assert!(chat.agent.running() && chat.agent.pending_review().is_none());
        assert_ne!(chat.agent.last().status, "Needs you");
        assert_eq!(state::turn(&chat).unwrap().word(), expected);
        assert_eq!(chat.failed(), expected == "Failed");
        chat.agent.quit();
    }

    // Another version of the same, with a question that no longer counts.
    let data = fixture();
    let (dir, _engine) = left_behind(&data, None, None, &asks);
    let mut chat = crate::project::Chat::default();
    chat.agent.attach(&dir).unwrap();
    chat.agent.flight.as_mut().unwrap().started -= Duration::from_secs(65);
    chat.agent.pump();
    assert_eq!(state::turn(&chat), Some(State::CantTell));
    // It never says anything, so how long it is quiet means nothing.
    assert_eq!(chat.agent.activity(), "From another version of Axio · 1:05");
    chat.agent.quit();
}

#[cfg(unix)]
#[test]
fn an_engine_that_makes_no_sense_has_failed_before_it_is_gone() {
    use crate::state;
    let dir = fixture();
    let events = "{\"type\":\"turn.started\",\"session\":\"one\",\"version\":1}\n\
        {\"type\":\"desktop.review\",\"request\":1,\"tool\":\"shell\",\"path\":\"\",\"preview\":\"ls\"}\n";
    let script = format!(
        "printf %s \"$EVENTS\"; {}; echo nonsense; {}",
        awaiting("go"),
        awaiting("stop")
    );
    let mut cmd = stand_in(&dir, &script);
    cmd.env("EVENTS", events);
    let mut chat = crate::project::Chat::default();
    chat.agent
        .start(cmd, Mode::Review, String::new(), "check")
        .unwrap();
    let end = Instant::now() + Duration::from_secs(5);
    let wait = |chat: &mut crate::project::Chat, asks: bool| {
        while chat.agent.pending_review().is_some() != asks {
            assert!(Instant::now() < end, "the turn was not read");
            chat.agent.pump();
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    wait(&mut chat, true);
    let run = chat.agent.flight.as_ref().unwrap().run.dir().to_owned();
    std::fs::write(run.join("go"), "").unwrap();
    // No step between the question and the failure says anything else.
    wait(&mut chat, false);
    assert!(chat.agent.running(), "the engine was already gone");
    assert_eq!(state::turn(&chat).unwrap().word(), "Failed");
    assert_eq!(chat.agent.last().status, INVALID);
    finish(&mut chat.agent);
    assert_eq!(chat.agent.last().status, INVALID);
}

#[test]
fn an_unsent_first_turn_keeps_the_workspace_dirty_until_it_has_a_session() {
    let mut p = crate::project::Project::default();
    p.chat_mut().agent.history.push(Answer {
        prompt: "work I cannot recover from a session".into(),
        status: "Could not start",
        ..Default::default()
    });
    assert!(p.dirty());
    p.chat_mut().agent.history[0].session = Some("lagoon".into());
    assert!(!p.dirty());
}

#[test]
fn activity_clock_advances_during_quiet_turns_then_freezes() {
    let dir = fixture();
    let mut a = Agent::default();
    #[cfg(windows)]
    let mut cmd = {
        let mut c = Command::new(std::env::current_exe().unwrap());
        c.args(["--exact", "agent::tests::sleeping_process", "--"])
            .env("AXIO_TEST_SLEEP", "yes")
            .env("AXIO_DIR", dir.join("data"));
        c
    };
    #[cfg(unix)]
    let mut cmd = stand_in(&dir, &awaiting("stop"));
    cmd.current_dir(&*dir);
    a.start(cmd, Mode::ReadOnly, String::new(), "wait").unwrap();
    a.flight.as_mut().unwrap().started -= Duration::from_secs(65);
    assert!(a.pump());
    assert_eq!(a.elapsed(), "1:05");
    assert_eq!(a.activity(), "Starting · 1:05 · quiet 1:05");
    assert!(!a.pump(), "quiet polling must not redraw every frame");
    let id = a.target().unwrap();
    assert!(a.stop_target(id).unwrap());
    finish(&mut a);
    assert_eq!(a.last().status, "Stopped");
    let stopped = a.elapsed();
    assert!(!a.pump());
    assert_eq!(a.elapsed(), stopped);
    assert!(a.target().is_none());
}

#[cfg(unix)]
#[test]
fn an_engine_that_cannot_be_told_to_stop_is_ended_by_force() {
    use std::os::unix::fs::PermissionsExt;
    let dir = fixture();
    let mut a = Agent::default();
    let cmd = stand_in(&dir, "sleep 60");
    a.start(cmd, Mode::ReadOnly, String::new(), "wait").unwrap();
    let folder = a.flight.as_ref().unwrap().run.dir().to_owned();
    let set = |mode| {
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    set(0o500);
    assert!(a.stop_target(a.target().unwrap()).unwrap());
    assert!(!folder.join("stop").exists());
    assert_eq!(a.last().status, "Stopping");
    set(0o700);
    let end = Instant::now() + Duration::from_secs(2);
    while a.running() {
        assert!(Instant::now() < end, "it runs on");
        a.pump();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(a.last().status, "Stopped");
}

#[cfg(unix)]
#[test]
fn an_engine_ended_by_force_says_what_another_agent_may_have_left() {
    use std::os::unix::fs::PermissionsExt;
    let outlives = "A command of this agent may still be running.";
    let started = r#"echo '{"type":"turn.started","session":"bay","version":1}'
        echo '{"type":"agent.starting","name":"Harbour"}'"#;
    for (then, status) in [("sleep 60", "Stopped"), ("echo '{'; sleep 60", INVALID)] {
        let dir = fixture();
        let mut a = Agent::default();
        let cmd = stand_in(&dir, &format!("{started}\n{then}"));
        a.start_other(cmd, Mode::Review, harbour(), "wait").unwrap();
        let end = Instant::now() + Duration::from_secs(6);
        while !a.last().other.as_ref().unwrap().begun {
            assert!(Instant::now() < end, "it did not begin");
            a.pump();
            std::thread::sleep(Duration::from_millis(5));
        }
        if status == "Stopped" {
            // A disk without room cannot take the stop either.
            let folder = a.flight.as_ref().unwrap().run.dir().to_owned();
            let set = |mode| {
                std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode)).unwrap();
            };
            set(0o500);
            assert!(a.stop_target(a.target().unwrap()).unwrap());
            set(0o700);
        }
        finish(&mut a);
        assert_eq!(a.last().status, status);
        assert!(a.last().cause.ends_with(outlives), "{}", a.last().cause);
    }
}

pub(crate) fn finish(a: &mut Agent) {
    let end = Instant::now() + Duration::from_secs(6);
    while a.running() {
        assert!(Instant::now() < end, "turn did not exit");
        a.pump();
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn parser_never_displays_reasoning_or_treats_a_partial_reply_as_success() {
    let mut reply = Answer::default();
    reply
        .event(br#"{"type":"turn.started","session":"local-one","version":1}"#)
        .unwrap();
    reply
        .event(br#"{"type":"item.delta","kind":"reasoning","delta":"hidden"}"#)
        .unwrap();
    reply
        .event(br#"{"type":"item.delta","kind":"message","delta":"visible"}"#)
        .unwrap();
    assert_eq!(reply.text, "visible");
    assert!(!reply.complete());
    assert!(reply.event(b"{").is_err());
}

#[test]
#[ignore = "requires locally built engine"]
fn bundled_engine_streams_resumes_and_stops_without_accessing_an_account() {
    let dir = fixture();
    let data = fixture();
    let mut a = Agent::default();
    let script = data.join("script.json");
    let run = |a: &mut Agent, script_text: &str| {
        std::fs::write(&script, script_text).unwrap();
        let cmd = fixture_command(&dir, &data, &script);
        a.start(cmd, Mode::ReadOnly, String::new(), "--test\nsecond line")
            .unwrap();
    };
    run(
        &mut a,
        r#"{"replies":[[{"text":"first"},{"pause_ms":450},{"text":" reply"}]]}"#,
    );
    let end = Instant::now() + Duration::from_secs(4);
    while a.last().text.is_empty() && Instant::now() < end {
        a.pump();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(a.running());
    assert_eq!(a.last().text, "first");
    let previous = a.target().unwrap();
    finish(&mut a);
    assert!(a.last().complete(), "{:?}", a.last().status);
    let session = a.session.clone().unwrap();
    run(&mut a, r#"{"replies":[[{"text":"second"}]]}"#);
    finish(&mut a);
    assert_eq!(a.last().text, "second");
    assert_eq!(a.session.as_deref(), Some(session.as_str()));
    run(
        &mut a,
        r#"{"replies":[[{"text":"partial"},{"pause_ms":15000}]]}"#,
    );
    let end = Instant::now() + Duration::from_secs(4);
    while a.last().text.is_empty() && Instant::now() < end {
        a.pump();
        std::thread::sleep(Duration::from_millis(5));
    }
    let current = a.target().unwrap();
    assert_ne!(previous, current);
    assert!(!a.stop_target(previous).unwrap());
    assert_eq!(a.target(), Some(current));
    assert!(a.stop_target(current).unwrap());
    assert!(!a.stop_target(current).unwrap());
    a.stop().unwrap();
    finish(&mut a);
    assert_eq!(a.last().text, "partial");
    assert_eq!(a.last().status, "Stopped");
}

pub(crate) fn fixture_command(dir: &Path, data: &Path, script: &Path) -> Command {
    let mut cmd = command(
        Path::new(&std::env::var_os("AXIO_TEST_ENGINE").expect("test engine")),
        dir,
        None,
        Mode::ReadOnly,
    );
    cmd.env_clear()
        .env("HOME", data)
        .env("AXIO_DIR", data)
        .env("AXIO_DEV_SCRIPT", script)
        .env("PATH", "/usr/bin:/bin");
    cmd
}

#[test]
#[ignore = "requires locally built engine"]
fn agent_refuses_shell_and_file_writes_even_if_provider_requests_them() {
    let dir = fixture();
    let data = fixture();
    let script = data.join("script.json");
    std::fs::write(&script,r#"{"replies":[[{"tool_call":{"id":"c1","name":"shell","arguments":{"command":"touch marker"}}},{"tool_call":{"id":"c2","name":"write_file","arguments":{"path":"touched.txt","content":"test"}}}],[{"text":"done"}]]}"#).unwrap();
    let mut a = Agent::default();
    a.start(
        fixture_command(&dir, &data, &script),
        Mode::ReadOnly,
        String::new(),
        "fixture",
    )
    .unwrap();
    finish(&mut a);
    assert!(!dir.join("marker").exists() && !dir.join("touched.txt").exists());
    assert_eq!(a.last().status, "Tool refused");
    assert!(!a.last().complete());
}

#[test]
fn tool_steps_name_their_target_and_link_only_files_inside_the_project() {
    let dir = fixture();
    let other = fixture();
    let outside = format!(
        "../{}/README.md",
        other.file_name().unwrap().to_string_lossy()
    );
    let mut answer = Answer {
        root: dir.to_path_buf(),
        ..Default::default()
    };
    let call = |id: u64, name: &str, arguments: serde_json::Value| {
        let item = serde_json::json!({"type":"tool_call","call_id":format!("c{id}"),"name":name,"arguments":arguments.to_string()});
        let mut started = item.clone();
        started["arguments"] = "".into();
        [
            serde_json::json!({"type":"item.started","id":id,"item":started}).to_string(),
            serde_json::json!({"type":"item.completed","id":id,"item":item,"stop":null})
                .to_string(),
        ]
    };
    answer
        .event(br#"{"type":"turn.started","session":"local-one","version":1}"#)
        .unwrap();
    let [started, completed] = call(1, "read_file", serde_json::json!({"path":"src/clock.rs"}));
    answer.event(started.as_bytes()).unwrap();
    // The arguments arrive with the completed call.
    assert_eq!(answer.tools[0].name, "Read file");
    assert_eq!(answer.tools[0].target, "");
    answer.event(completed.as_bytes()).unwrap();
    let long = "x".repeat(300);
    for (id, name, arguments) in [
        (2, "read_file", serde_json::json!({"path": outside})),
        (3, "read_file", serde_json::json!({"path":"axio:copy/0"})),
        (
            4,
            "read_file",
            serde_json::json!({"path":"src/clock.rs\u{1b}[31m\u{202e}\nnext"}),
        ),
        (
            5,
            "find_files",
            serde_json::json!({"pattern":"**/*.rs","path":"src"}),
        ),
        (6, "shell", serde_json::json!({"command": long})),
        (7, "update_tasks", serde_json::json!({"tasks":[]})),
        (8, "search_files", serde_json::json!({"pattern":"tide"})),
    ] {
        for line in call(id, name, arguments) {
            answer.event(line.as_bytes()).unwrap();
        }
    }
    // A reply sent again voids the calls it had started.
    answer
        .event(br#"{"type":"step.retrying","step":1,"purpose":"turn","attempt":2,"attempts":3,"delay_ms":0,"reason":"network","status":null,"sent":true,"broken":true,"discarded":[8]}"#)
        .unwrap();
    let shown: Vec<_> = answer
        .tools
        .iter()
        .map(|s| (s.name, s.target.as_str(), s.file.as_deref()))
        .collect();
    assert_eq!(
        shown[..6],
        [
            ("Read file", "src/clock.rs", Some("src/clock.rs")),
            ("Read file", &*outside, None),
            ("Read file", "axio:copy/0", None),
            ("Read file", "src/clock.rs[31m next", None),
            ("Find files", "**/*.rs in src", None),
            ("Shell requested", shown[5].1, None),
        ]
    );
    assert!(shown[5].1.starts_with("xxx") && shown[5].1.ends_with('…'));
    assert!(shown[5].1.chars().count() <= 81);
    assert_eq!(shown[6], ("Tool requested", "", None));
    assert_eq!(shown.len(), 7);
}

#[test]
fn redaction_keeps_the_message_and_removes_credentials_and_home_paths() {
    // Built from parts so the repository's privacy check sees no home path.
    let mac = format!("/{}/example", "Users");
    let text = "Provider failed: 401 Unauthorized.\n\
        OPENAI_API_KEY=sk-proj-Ab12Cd34Ef56Gh78Ij90Kl12\n\
        Authorization: Bearer abc.def\n\
        {\"error\": {\"api_key\": \"short1\", \"model\": \"m\"}}\n\
        Read MAC/proj/notes.md and LINUX/.config/axio/auth.json\n\
        Proxy https://user:hunter2@example.invalid/v1 for ops@example.invalid\n\
        jwt eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.c2lnbmF0dXJlMTIzNDU2Nzg5MA\n\
        ghp_0123456789abcdefABCDEF0123456789abcd AKIAIOSFODNN7EXAMPLE\n\
        password=hunter3 more\n\
        GET https://api.example.invalid/v1?api_key=k9&x=1 failed\n\
        RandomLettersOnlyKeyWithNoDigitsAtAllHere\n\
        \u{1b}]52;c;aGk=\u{7} \u{202e}reversed\u{85}\n";
    let text = text
        .replace("MAC", &mac)
        .replace("LINUX", &format!("/{}/someone", "home"));
    let shown = redact(&text, Some(Path::new(&mac)));
    for secret in [
        "sk-proj",
        "Ab12Cd34",
        "abc.def",
        "short1",
        &*mac,
        "someone",
        "hunter2",
        "ops@",
        "eyJhbGci",
        "c2lnbmF0",
        "ghp_",
        "AKIAIOSFODNN7",
        "hunter3",
        "k9",
        "RandomLetters",
        "\u{1b}",
        "\u{7}",
        "\u{202e}",
        "\u{85}",
    ] {
        assert!(!shown.contains(secret), "{secret:?} in {shown}");
    }
    for kept in [
        "Provider failed: 401 Unauthorized.",
        "OPENAI_API_KEY=",
        "Authorization: [redacted]",
        "GET https://api.example.invalid/v1?api_key=[redacted]",
        "~/proj/notes.md",
        "~/.config/axio/auth.json",
        "reversed",
    ] {
        assert!(shown.contains(kept), "{kept:?} missing from {shown}");
    }
}

#[test]
fn redaction_bounds_what_it_shows() {
    let many = "a line of engine output\n".repeat(500);
    let shown = redact(&many, None);
    assert!(shown.len() <= 2100, "{}", shown.len());
    assert!(shown.lines().count() <= 25);
    assert!(shown.ends_with('…'));
    assert_eq!(redact("\n \n", None), "");
}

/// A program that runs has not said that its turn began.
#[test]
fn a_turn_begins_when_the_engine_says_so() {
    let data = fixture();
    let events = whole_turn("bay", "Low.");
    for (said, wanted) in [(&events[..0], false), (&events[..1], true)] {
        let (dir, engine) = left_behind(&data, Some(Mode::ReadOnly), None, said);
        let mut agent = Agent::default();
        agent.attach(&dir).unwrap();
        assert!(agent.running());
        assert_eq!(agent.began(), None);
        let end = Instant::now() + Duration::from_millis(if wanted { 5000 } else { 300 });
        while agent.began().is_none() && Instant::now() < end {
            agent.pump();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(agent.began(), wanted.then_some(true));
        engine.unlock().unwrap();
        finish(&mut agent);
        assert_eq!(agent.began(), Some(wanted), "{}", agent.last().status);
    }
}

#[test]
#[cfg(unix)]
fn a_turn_that_cannot_start_says_why_and_keeps_only_redacted_output() {
    let dir = fixture();
    let cmd = stand_in(
        &dir,
        "echo 'No model is configured. Choose one with --model.' >&2; \
         echo 'Authorization: Bearer synthetic-token-0000aaaa1111' >&2; exit 2",
    );
    let mut agent = Agent::default();
    agent
        .start(cmd, Mode::ReadOnly, String::new(), "check")
        .unwrap();
    finish(&mut agent);
    let answer = agent.last();
    assert_eq!(answer.status, "Could not start");
    assert!(
        answer.cause.contains("No model is configured"),
        "{}",
        answer.cause
    );
    assert!(!answer.cause.contains('\n'));
    assert!(answer.diagnostic.contains("No model is configured"));
    assert!(!answer.diagnostic.contains("synthetic-token"));
    assert!(!answer.diagnostic.contains("0000aaaa"));
}

#[test]
#[ignore = "requires locally built engine"]
fn a_failed_turn_names_the_provider_and_shows_the_engine_error() {
    let dir = fixture();
    let data = fixture();
    let script = data.join("script.json");
    std::fs::write(&script, r#"{"replies":[[{"text":"part"},{"fail":true}]]}"#).unwrap();
    let mut a = Agent::default();
    a.start(
        fixture_command(&dir, &data, &script),
        Mode::ReadOnly,
        String::new(),
        "fixture",
    )
    .unwrap();
    finish(&mut a);
    assert_eq!(a.last().status, "Turn failed");
    assert!(a.last().cause.contains("provider"), "{}", a.last().cause);
    assert!(a.last().diagnostic.contains("Provider failed."));
    assert_eq!(a.last().text, "part");
}

#[test]
fn contradictory_turn_outcomes_cannot_be_shown_as_complete() {
    let mut answer = Answer::default();
    answer
        .event(br#"{"type":"turn.started","session":"a","version":1}"#)
        .unwrap();
    answer
        .event(br#"{"type":"turn.ended","outcome":"failed"}"#)
        .unwrap();
    assert!(answer.event(br#"{"type":"result","session":"a","version":1,"turn_outcome":"completed","outcome":"completed","exit_code":0,"cleanup":"complete"}"#).is_err());
}

#[test]
#[ignore = "requires locally built engine"]
fn engine_reads_a_project_file_and_refuses_to_replace_a_busy_turn() {
    let dir = fixture();
    let data = fixture();
    let script = data.join("script.json");
    std::fs::write(&script,r#"{"replies":[[{"tool_call":{"id":"read-1","name":"read_file","arguments":{"path":"README.md"}}}],[{"text":"checked"}]]}"#).unwrap();
    let mut a = Agent::default();
    a.start(
        fixture_command(&dir, &data, &script),
        Mode::ReadOnly,
        String::new(),
        "check",
    )
    .unwrap();
    assert!(
        a.start(
            fixture_command(&dir, &data, &script),
            Mode::ReadOnly,
            String::new(),
            "replace"
        )
        .is_err()
    );
    finish(&mut a);
    assert!(a.last().complete(), "{:?}", a.last().status);
    assert_eq!(a.last().text, "checked");
    let step = &a.last().tools[0];
    assert_eq!(a.last().tools.len(), 1);
    assert_eq!(
        (step.name, step.target.as_str(), step.file.as_deref()),
        ("Read file", "README.md", Some("README.md"))
    );
    assert_eq!(a.last().prompt, "check");
}

#[test]
#[cfg(unix)]
fn an_engine_started_while_the_app_ignores_interrupts_can_still_be_interrupted() {
    let dir = fixture();
    let cmd = stand_in(&dir, "kill -INT $$; echo survived > survived");
    let mut agent = Agent::default();
    crate::work::ignoring_interrupts(|| agent.start(cmd, Mode::ReadOnly, String::new(), "check"))
        .unwrap();
    finish(&mut agent);
    assert!(
        !dir.join("survived").exists(),
        "the engine inherited an ignored SIGINT"
    );
}

#[test]
#[cfg(unix)]
fn closing_a_running_turn_allows_the_child_to_record_its_interruption() {
    let dir = fixture();
    let stopped = awaiting("stop");
    let cmd = stand_in(
        &dir,
        &format!("echo started > ready; {stopped}; sleep 0.7; echo saved > interrupted; exit 130"),
    );
    let mut agent = Agent::default();
    agent
        .start(cmd, Mode::ReadOnly, String::new(), "check")
        .unwrap();
    let end = Instant::now() + Duration::from_secs(2);
    while !dir.join("ready").exists() {
        assert!(Instant::now() < end, "child did not start");
        std::thread::sleep(Duration::from_millis(10));
    }
    drop(agent);
    assert!(dir.join("interrupted").exists());
}

#[test]
#[ignore = "requires locally built engine"]
fn overlapping_projects_resume_without_crossing_turns_or_recovering_sent_questions() {
    let folders = [fixture(), fixture()];
    let data = [fixture(), fixture()];
    let mut agents = [Agent::default(), Agent::default()];
    let mut sessions = [None, None];
    let mut previous = [None, None];
    for round in 0..8 {
        let interrupt = matches!(round, 2 | 5);
        for (i, agent) in agents.iter_mut().enumerate() {
            let script = data[i].join("script.json");
            let pause = if i == 0 && interrupt { 15000 } else { 20 };
            let reply = serde_json::json!({"replies":[[{"text":format!("project {i} round {round}")},{"pause_ms":pause}]]});
            std::fs::write(&script, reply.to_string()).unwrap();
            let question = format!("local {i} request {round}");
            agent
                .start(
                    fixture_command(&folders[i], &data[i], &script),
                    Mode::ReadOnly,
                    String::new(),
                    question.as_str(),
                )
                .unwrap();
            assert_eq!(agent.pending_prompt(), Some(question.as_str()));
            if let Some(old) = previous[i] {
                assert!(!agent.stop_target(old).unwrap());
            }
            previous[i] = agent.target();
        }
        assert!(!agents[0].stop_target(previous[1].unwrap()).unwrap());
        let deadline = Instant::now() + Duration::from_secs(6);
        while agents
            .iter()
            .any(|a| a.running() && a.last().text.is_empty())
        {
            assert!(
                Instant::now() < deadline,
                "neither stream should block the other"
            );
            for agent in &mut agents {
                agent.pump();
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        if interrupt {
            assert!(agents[0].stop_target(previous[0].unwrap()).unwrap());
        }
        for (i, agent) in agents.iter_mut().enumerate() {
            finish(agent);
            assert_eq!(agent.pending_prompt(), None);
            assert_eq!(agent.last().text, format!("project {i} round {round}"));
            assert_eq!(agent.last().complete(), !(i == 0 && interrupt));
            assert!(agent.session.is_some());
            if round == 0 {
                sessions[i] = agent.session.clone();
            }
            assert_eq!(agent.session, sessions[i]);
        }
        assert_ne!(sessions[0], sessions[1]);
    }
}
#[cfg(windows)]
#[test]
fn sleeping_process() {
    if std::env::var_os("AXIO_TEST_SLEEP").is_some() {
        std::thread::sleep(Duration::from_secs(60));
    }
}

#[test]
fn diagnostics_hide_windows_profile_components() {
    let line = format!(r"missing D:\{}\{}\workspace\notes", "Users", "sample-user");
    let shown = redact(&line, None);
    assert!(!shown.contains("sample-user"));
    assert!(shown.contains("notes"));
}

fn review_turn(dir: &Path, data: &Path, calls: Value) -> Agent {
    let script = data.join("script.json");
    std::fs::write(
        &script,
        serde_json::json!({"replies":[calls,[{"text":"finished"}]]}).to_string(),
    )
    .unwrap();
    let mut cmd = command(
        Path::new(&std::env::var_os("AXIO_TEST_ENGINE").unwrap()),
        dir,
        None,
        Mode::Review,
    );
    cmd.env_clear()
        .env("HOME", data)
        .env("AXIO_DIR", data)
        .env("AXIO_DEV_SCRIPT", script)
        .env("PATH", "/usr/bin:/bin");
    let mut a = Agent::default();
    a.start(
        cmd,
        Mode::Review,
        "Sample model".into(),
        "first line\nsecond line",
    )
    .unwrap();
    a
}

fn wait_review(a: &mut Agent) -> (u64, u64) {
    let end = Instant::now() + Duration::from_secs(6);
    loop {
        a.pump();
        if let Some((turn, review)) = a.pending_review() {
            return (turn, review.request);
        }
        assert!(a.running() && Instant::now() < end, "{}", a.last().status);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
#[ignore = "requires locally built engine"]
fn review_binds_each_decision_to_a_run_and_shows_real_command_results() {
    let dir = fixture();
    let data = fixture();
    let path = dir.join("task.txt");
    let line = if cfg!(windows) {
        "type task.txt"
    } else {
        "cat task.txt"
    };
    let mut a = review_turn(
        &dir,
        &data,
        serde_json::json!([
            {"tool_call":{"id":"write","name":"write_file","arguments":{"path":"task.txt","content":"verified\n"}}},
            {"tool_call":{"id":"test","name":"shell","arguments":{"command":line}}}
        ]),
    );
    let (run, first) = wait_review(&mut a);
    assert!(!path.exists());
    let review = a.pending_review().unwrap().1;
    assert_eq!(review.path, "task.txt");
    assert!(review.preview.contains("+verified"));
    assert!(!a.decide(run + 1, first, true));
    assert!(!a.decide(run, first + 1, true));
    assert!(
        !a.decide(run, first, true),
        "approval requires an open review"
    );
    a.show_review(run, first, true);
    assert!(a.decide(run, first, true));
    assert!(!a.decide(run, first, true));
    let (_, second) = wait_review(&mut a);
    assert!(a.changes_link().is_none());
    assert_eq!(std::fs::read_to_string(path).unwrap(), "verified\n");
    assert_eq!(a.pending_review().unwrap().1.preview, line);
    assert!(!a.decide(run, first, true));
    a.show_review(run, second, true);
    assert!(a.decide(run, second, true));
    finish(&mut a);
    assert!(a.last().complete(), "{}", a.last().status);
    let step = &a.last().tools[1];
    assert_eq!(step.result, "Done");
    assert!(step.output.contains("verified"));
    assert_eq!(a.changes_link(), Some(format!("axio:changes/{run}")));
}

#[test]
#[ignore = "requires locally built engine"]
fn declining_or_stopping_a_pending_review_never_applies_it() {
    for stop in [false, true] {
        let dir = fixture();
        let data = fixture();
        let mut a = review_turn(
            &dir,
            &data,
            serde_json::json!([
                {"tool_call":{"id":"write","name":"write_file","arguments":{"path":"unsafe.txt","content":"refuse"}}}
            ]),
        );
        let (run, request) = wait_review(&mut a);
        if stop {
            assert!(a.stop_target(run).unwrap())
        } else {
            assert!(a.decide(run, request, false))
        }
        assert!(a.pending_review().is_none());
        assert!(!a.decide(run, request, true));
        finish(&mut a);
        assert_eq!(
            a.last().status,
            if stop { "Stopped" } else { "Tool refused" }
        );
        assert!(!dir.join("unsafe.txt").exists());
    }
}

#[test]
fn review_only_renders_the_exact_plain_action_from_the_engine() {
    let mut chat = crate::project::Chat::default();
    let mut answer = Answer::default();
    answer
        .event(br#"{"type":"turn.started","session":"demo","version":1}"#)
        .unwrap();
    let request = serde_json::json!({"type":"desktop.review","tool":"shell","preview":"echo '[run](axio:doctor)'","request":1,"path":""});
    let reply =
        serde_json::json!({"type":"item.delta","kind":"message","delta":request.to_string()});
    answer.event(reply.to_string().as_bytes()).unwrap();
    assert!(answer.review.is_none());
    answer.event(request.to_string().as_bytes()).unwrap();
    assert!(answer.event(request.to_string().as_bytes()).is_err());
    answer.review.as_mut().unwrap().open = true;
    chat.agent.history.push(answer);
    let blocks = crate::transcript::blocks(&chat, false);
    assert!(
        blocks.iter().any(
            |b| b.kind == markdown::Kind::Code && b.runs[0].text == "echo '[run](axio:doctor)'"
        )
    );
    assert!(
        blocks
            .iter()
            .all(|b| b.href.is_none() && b.runs.iter().all(|r| r.href.is_none()))
    );
    assert!(blocks.iter().all(|b| b.kind != markdown::Kind::Prompt));
}

#[test]
#[ignore = "requires locally built engine"]
fn a_noted_decline_reads_as_the_users_own_and_never_shows_the_note() {
    let dir = fixture();
    let data = fixture();
    let mut a = review_turn(
        &dir,
        &data,
        serde_json::json!([
            {"tool_call":{"id":"write","name":"write_file","arguments":{"path":"unsafe.txt","content":"refuse"}}}
        ]),
    );
    let (run, request) = wait_review(&mut a);
    assert!(a.decline_with_note(run, request, "Use \"plan.txt\" instead"));
    assert!(a.pending_review().is_none());
    assert!(!a.decide(run, request, true));
    finish(&mut a);
    let answer = a.last();
    assert_eq!(
        (answer.status, answer.label()),
        ("Tool refused", "Declined")
    );
    assert_eq!(answer.cause, USER_DECLINED);
    assert_eq!(answer.tools[0].result, "Declined");
    assert_eq!(answer.tools[0].output, "");
    assert!(answer.diagnostic.contains("Declined in Desktop."));
    assert!(!answer.diagnostic.contains("plan.txt"));
    assert!(!dir.join("unsafe.txt").exists());
}

#[test]
#[ignore = "requires locally built engine"]
fn failed_command_keeps_the_real_result_visible_after_a_successful_reply() {
    let dir = fixture();
    let data = fixture();
    let mut a = review_turn(
        &dir,
        &data,
        serde_json::json!([
            {"tool_call":{"id":"test","name":"shell","arguments":{"command":"echo failing-test && exit 7"}}}
        ]),
    );
    let (run, request) = wait_review(&mut a);
    a.show_review(run, request, true);
    assert!(a.decide(run, request, true));
    finish(&mut a);
    let step = &a.last().tools[0];
    assert_eq!(step.result, "Failed");
    assert!(step.output.contains("failing-test"));
    assert_ne!(a.last().status, "Complete");
    assert_eq!(a.last().status, "Finished with errors");
    assert!(a.last().cause.contains("tool"));
}

#[test]
#[ignore = "requires locally built engine"]
fn active_chat_and_unsaved_editor_are_rechecked_before_applying() {
    let dir = fixture();
    let data = fixture();
    let mut project = crate::project::Project::open(&dir).unwrap();
    std::fs::write(dir.join("task.txt"), "red\n").unwrap();
    project.select("task.txt").unwrap();
    project.chat_mut().agent = review_turn(
        &dir,
        &data,
        serde_json::json!([
            {"tool_call":{"id":"r","name":"read_file","arguments":{"path":"task.txt"}}},
            {"tool_call":{"id":"edit","name":"edit_file","arguments":{"path":"task.txt","old_text":"red","new_text":"green"}}}
        ]),
    );
    let (run, request) = wait_review(&mut project.chat_mut().agent);
    assert!(crate::work::ready_action(&project, run, request).is_none());
    project.chat_mut().agent.show_review(run, request, true);
    assert!(crate::work::ready_action(&project, run, request).is_some());
    project.new_chat();
    assert!(crate::work::ready_action(&project, run, request).is_none());
    project.choose_chat(0);
    project.edit("unsaved".to_string());
    assert!(crate::work::ready_action(&project, run, request).is_none());
    assert!(project.chat_mut().agent.decide(run, request, false));
    finish(&mut project.chat_mut().agent);
    assert_eq!(project.current().unwrap().text, "unsaved");
    assert_eq!(
        std::fs::read_to_string(dir.join("task.txt")).unwrap(),
        "red\n"
    );
}

#[test]
#[ignore = "requires locally built engine"]
fn same_project_reads_have_independent_targets_and_do_not_allow_review_overlap() {
    let (dir, data) = (fixture(), fixture());
    let mut p = crate::Project::open(&dir).unwrap();
    assert!(p.allows_turn(Mode::Review));
    let mut ids = Vec::new();
    for i in 0..2 {
        let script = data.join(format!("read-{i}.json"));
        let body =
            serde_json::json!({"replies":[[{"text":format!("answer {i}")},{"pause_ms":15000}]]});
        std::fs::write(&script, body.to_string()).unwrap();
        assert!(p.allows_turn(Mode::ReadOnly));
        p.chat_mut()
            .agent
            .start(
                fixture_command(&dir, &data, &script),
                Mode::ReadOnly,
                String::new(),
                format!("question {i}").as_str(),
            )
            .unwrap();
        ids.push(p.chat().agent.target().unwrap());
        assert!(!p.allows_turn(Mode::ReadOnly));
        assert_eq!(p.visible_turn(), Some(ids[i]));
        p.new_chat();
        assert!(!p.allows_turn(Mode::Review));
        if i == 0 {
            assert_eq!(p.visible_turn(), Some(ids[0]));
        }
    }
    let end = Instant::now() + Duration::from_secs(8);
    for (i, c) in p.work.chats[..2].iter_mut().enumerate() {
        while c.agent.last().text.is_empty() {
            assert!(
                c.agent.running() && Instant::now() < end,
                "{}",
                c.agent.last().status
            );
            c.agent.pump();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(c.agent.last().text, format!("answer {i}"));
    }
    assert_ne!(p.work.chats[0].agent.session, p.work.chats[1].agent.session);
    assert_eq!(p.work.active_count(), 2);
    assert_eq!(p.visible_turn(), None);
    assert!(!p.allows_turn(Mode::ReadOnly));
    p.choose_chat(0);
    assert!(!p.chat_mut().agent.stop_target(ids[1]).unwrap());
    assert!(p.chat_mut().agent.stop_target(ids[0]).unwrap());
    finish(&mut p.chat_mut().agent);
    assert_eq!(p.work.chats[1].agent.target(), Some(ids[1]));
    assert_eq!(p.visible_turn(), Some(ids[1]));
    assert!(p.allows_turn(Mode::ReadOnly));
    p.chat_mut().agent.session = p.work.chats[1].agent.session.clone();
    assert!(!p.allows_turn(Mode::ReadOnly));
    p.choose_chat(1);
    assert!(p.chat_mut().agent.stop_target(ids[1]).unwrap());
    finish(&mut p.chat_mut().agent);
    assert!(p.allows_turn(Mode::Review));
}

#[test]
#[ignore = "requires locally built engine"]
fn a_project_and_its_worktree_are_written_at_the_same_time() {
    let base = fixture();
    let mut projects = Vec::new();
    for name in ["reef", "one"] {
        let folder = base.join(name);
        std::fs::create_dir(&folder).unwrap();
        if name == "one" {
            crate::group::tests::link(&base.join("reef"), &folder, "tide");
        }
        projects.push(crate::group::tests::opened(&folder));
    }
    assert_eq!(crate::group::branch(&projects, 1), Some("tide"));
    let data = [fixture(), fixture()];
    for (p, data) in projects.iter_mut().zip(&data) {
        assert!(p.allows_turn(Mode::Alone));
        let made = format!("in {}\n", p.root.file_name().unwrap().display());
        p.chat_mut().agent = alone_turn(
            &p.root,
            data,
            serde_json::json!([
                {"tool_call":{"id":"w","name":"write_file","arguments":{"path":"made.txt","content":made}}}
            ]),
            &[],
        );
        p.new_chat();
        assert!(!p.allows_turn(Mode::Alone), "one writer for each folder");
    }
    assert!(projects.iter().all(|p| p.work.running()));
    for p in &mut projects {
        finish_alone(&mut p.work.chats[0].agent, |_| false);
        let made = std::fs::read_to_string(p.root.join("made.txt")).unwrap();
        assert_eq!(
            made,
            format!("in {}\n", p.root.file_name().unwrap().display())
        );
        assert!(p.allows_turn(Mode::Alone));
    }
}

#[test]
#[ignore = "requires locally built engine"]
fn same_project_review_is_exclusive_through_cancellation() {
    let (dir, data) = (fixture(), fixture());
    let mut p = crate::Project::open(&dir).unwrap();
    p.chat_mut().agent = review_turn(
        &dir,
        &data,
        serde_json::json!([
            {"tool_call":{"id":"write","name":"write_file","arguments":{"path":"never.txt","content":"no"}}}
        ]),
    );
    let (run, _) = wait_review(&mut p.chat_mut().agent);
    p.new_chat();
    assert!(!p.allows_turn(Mode::ReadOnly));
    assert!(!p.allows_turn(Mode::Review));
    assert!(p.work.chats[0].agent.stop_target(run).unwrap());
    assert!(!p.allows_turn(Mode::ReadOnly));
    finish(&mut p.work.chats[0].agent);
    assert!(p.allows_turn(Mode::ReadOnly));
    assert!(p.allows_turn(Mode::Review));
    assert!(!dir.join("never.txt").exists());
}

#[test]
fn review_rejects_invisible_controls_in_command_diff_and_path() {
    let request = |tool: &str, path: &str, preview: &str| {
        Review::parse(
            &serde_json::json!({
                "type":"desktop.review","tool":tool,"request":1,"path":path,"preview":preview
            }),
            1,
        )
    };
    for c in [
        '\u{34f}',
        '\u{115f}',
        '\u{1160}',
        '\u{180e}',
        '\u{3164}',
        '\u{fe0f}',
        '\u{ffa0}',
        '\u{fffa}',
        '\u{e0061}',
        '\u{e0100}',
    ] {
        assert!(request("shell", "", &format!("echo a{c}b")).is_err());
        assert!(request("edit_file", "a", &format!("+a{c}b")).is_err());
        assert!(request("write_file", &format!("a{c}b"), "+ok").is_err());
    }
    assert!(request("shell", "", "echo cafe\u{301} 山").is_ok());
    assert!(request("edit_file", "a", "-a\n+\tb\n").is_ok());
}

/// A question about a change to `path` that is too long to show whole.
pub(crate) fn shortened(path: &str, omitted: u64) -> Value {
    serde_json::json!({"type":"desktop.review","request":1,"call_id":"c1","tool":"edit_file","path":path,
        "part":format!("--- a/{path}\n+++ b/{path}\n@@ -1,9 +1,9 @@\n-low\n"),"omitted":omitted})
}

#[test]
fn a_shortened_change_says_what_is_missing_and_never_passes_for_a_whole_one() {
    for (omitted, missing) in [(1, "1 more line is"), (12_345, "12,345 more lines are")] {
        let mut answer = begun();
        feed(&mut answer, &[shortened("tide.txt", omitted)]);
        let review = answer.review.as_mut().unwrap();
        assert!(review.preview.ends_with("-low\n"));
        assert_eq!(
            crate::question::Card::new(review, "shore", 80),
            None,
            "one click could approve it"
        );
        review.open = true;
        let mut chat = crate::project::Chat::default();
        chat.agent.history.push(answer);
        let blocks = crate::transcript::blocks(&chat, false);
        let texts: Vec<_> = blocks.iter().map(|b| b.text()).collect();
        assert!(texts[0].contains("part of"), "{}", texts[0]);
        assert!(texts[1].contains("not shown"), "{}", texts[1]);
        // The reader comes past this one at the end of the part.
        assert!(texts.last().unwrap().contains(missing), "{texts:?}");
        assert!(!texts.iter().any(|t| t.contains("in full because")));
        assert!(
            blocks
                .iter()
                .flat_map(|b| &b.runs)
                .all(|r| r.href.is_none())
        );
    }
}

#[test]
fn a_question_is_whole_or_says_how_much_is_missing() {
    let parse = |fields: Value| {
        let mut event =
            serde_json::json!({"type":"desktop.review","request":1,"tool":"edit_file","path":"a"});
        for (key, value) in fields.as_object().unwrap() {
            event[key] = value.clone();
        }
        Review::parse(&event, 1).is_ok()
    };
    assert!(parse(serde_json::json!({"preview":"+a\n"})));
    assert!(parse(serde_json::json!({"part":"+a\n","omitted":1})));
    for fields in [
        serde_json::json!({}),
        serde_json::json!({"part":"+a\n"}),
        serde_json::json!({"part":"+a\n","omitted":0}),
        serde_json::json!({"part":"+a\n","omitted":-1}),
        serde_json::json!({"part":"+a\n","omitted":"1"}),
        serde_json::json!({"preview":"+a\n","omitted":1}),
        serde_json::json!({"preview":"+a\n","part":"+a\n"}),
        serde_json::json!({"preview":"+a\n","part":"+a\n","omitted":1}),
        serde_json::json!({"part":"+a\u{200b}\n","omitted":1}),
        // A command is always shown whole.
        serde_json::json!({"tool":"shell","path":"","part":"ls","omitted":1}),
    ] {
        assert!(!parse(fields.clone()), "{fields}");
    }
}

pub(super) fn feed(answer: &mut Answer, events: &[Value]) {
    for event in events {
        answer.event(event.to_string().as_bytes()).unwrap();
    }
}

pub(super) fn begun() -> Answer {
    let mut answer = Answer::default();
    feed(
        &mut answer,
        &[serde_json::json!({"type":"turn.started","session":"local-one","version":1})],
    );
    answer
}

fn opened(id: u64, kind: &str) -> Value {
    serde_json::json!({"type":"item.started","id":id,"item":{"type":kind,"text":""}})
}

fn delta(id: u64, kind: &str, text: &str) -> Value {
    serde_json::json!({"type":"item.delta","id":id,"kind":kind,"delta":text})
}

fn completed(id: u64, text: &str) -> Value {
    serde_json::json!({"type":"item.completed","id":id,"item":{"type":"message","text":text},"stop":null})
}

pub(super) fn call(id: u64, name: &str, arguments: Value) -> [Value; 2] {
    let item = |arguments: String| serde_json::json!({"type":"tool_call","call_id":format!("c{id}"),"name":name,"arguments":arguments});
    [
        serde_json::json!({"type":"item.started","id":id,"item":item(String::new())}),
        serde_json::json!({"type":"item.completed","id":id,"item":item(arguments.to_string()),"stop":null}),
    ]
}

fn retrying(attempt: u64, discarded: &[u64], fields: Value) -> Value {
    let mut event = serde_json::json!({
        "type":"step.retrying","step":1,"purpose":"turn","attempt":attempt,"attempts":4,
        "delay_ms":8000,"reason":"rate_limit","status":429,"sent":true,"broken":false,
        "discarded":discarded,
    });
    for (key, value) in fields.as_object().unwrap() {
        event[key] = value.clone();
    }
    event
}

/// The end of a turn: `turn.ended`, then the result with `fields` over it.
pub(super) fn ended(turn: &str, stop: Value, fields: Value) -> [Value; 2] {
    let mut result = serde_json::json!({
        "type":"result","version":1,"session":"local-one","turn_outcome":turn,"outcome":turn,
        "stop":stop,"strict":true,"cleanup":"complete","error":null,"refusals":[],
        "exit_code":match turn { "completed" => 0, "interrupted" => 130, _ => 1 },
        "usage":null,"cost":null,
    });
    for (key, value) in fields.as_object().unwrap() {
        result[key] = value.clone();
    }
    [
        serde_json::json!({"type":"turn.ended","outcome":turn,"stop":stop}),
        result,
    ]
}

#[cfg(unix)]
fn refusal(reason: &str) -> Value {
    serde_json::json!({"call_id":"c1","tool":"shell","decision":"deny","reason":reason})
}

#[test]
fn a_reply_sent_again_replaces_only_its_own_text() {
    let broken = serde_json::json!({"reason":"network","status":null,"broken":true});
    let mut answer = begun();
    feed(
        &mut answer,
        &[
            opened(1, "message"),
            delta(1, "message", "par"),
            retrying(2, &[1], broken.clone()),
        ],
    );
    assert_eq!(answer.text, "");
    feed(
        &mut answer,
        &[
            opened(2, "message"),
            delta(2, "message", "partial"),
            completed(2, "partial"),
        ],
    );
    assert_eq!(answer.text, "partial");

    // A later step that breaks off leaves the earlier step's text and calls.
    let [started, done] = call(3, "read_file", serde_json::json!({"path":"a.rs"}));
    let [void, _] = call(6, "shell", serde_json::json!({"command":"ls"}));
    feed(
        &mut answer,
        &[
            started,
            done,
            opened(4, "reasoning"),
            opened(5, "message"),
            delta(5, "message", "The fi"),
            void,
            retrying(2, &[4, 5, 6], broken),
        ],
    );
    assert_eq!(answer.text, "partial");
    assert_eq!(answer.tools.len(), 1);
    feed(
        &mut answer,
        &[opened(7, "message"), delta(7, "message", "The file")],
    );
    assert_eq!(answer.text, "partial\n\nThe file");
}

#[test]
fn messages_stay_apart_as_they_do_in_a_reopened_chat() {
    let mut answer = begun();
    let first = "Look:\n\n```rust\nfn a() {}\n```";
    feed(
        &mut answer,
        &[
            opened(1, "message"),
            delta(1, "message", first),
            delta(1, "message", "\n"),
            completed(1, &format!("{first}\n")),
            // A message that never says anything leaves no gap.
            opened(2, "message"),
            completed(2, ""),
            opened(3, "message"),
            delta(3, "message", "```\nb\n"),
            delta(3, "message", "```"),
            completed(3, "```\nb\n```"),
            opened(4, "message"),
            delta(4, "message", "Do"),
            delta(4, "message", "ne."),
            completed(4, "Done."),
        ],
    );
    // `axio sessions export` ends each message and puts a blank line between.
    assert_eq!(answer.text, format!("{first}\n\n```\nb\n```\n\nDone."));
    let kinds: Vec<_> = markdown::parse(&answer.text)
        .iter()
        .map(|b| b.kind)
        .collect();
    use markdown::Kind::*;
    assert_eq!(kinds, [Paragraph, Code, Code, Paragraph]);
}

#[test]
fn text_belongs_to_the_message_it_names_and_the_completed_text_wins() {
    let mut answer = begun();
    feed(
        &mut answer,
        &[
            opened(1, "message"),
            delta(1, "message", "one"),
            opened(2, "message"),
            delta(2, "message", "two"),
            delta(1, "message", " more"),
        ],
    );
    assert_eq!(answer.text, "one more\n\ntwo");
    feed(&mut answer, &[completed(2, "two, in full")]);
    assert_eq!(answer.text, "one more\n\ntwo, in full");
    // Text without an owner or over the limit is still an error.
    let long = "x".repeat(LIMIT);
    let event = |v: Value| v.to_string().into_bytes();
    assert!(answer.event(&event(delta(3, "message", &long))).is_err());
    assert!(answer.event(&event(completed(1, &long))).is_err());
    assert!(
        answer
            .event(br#"{"type":"item.completed","id":9,"item":{"type":"message"}}"#)
            .is_err()
    );
    assert_eq!(answer.text, "one more\n\ntwo, in full");
}

#[test]
fn a_wait_to_send_again_shows_its_cause_length_and_attempt_until_the_reply_resumes() {
    let mut answer = begun();
    feed(
        &mut answer,
        &[retrying(2, &[], serde_json::json!({"delay_ms":7200}))],
    );
    assert_eq!(answer.status, "Retrying, attempt 2");
    assert_eq!(
        answer.notice,
        "The provider limited the request rate (status 429). Waiting 8 s before attempt 2 of 4."
    );
    // The conversation redraws on a new status, so each attempt has its own.
    let broken =
        serde_json::json!({"reason":"ended_early","status":200,"broken":true,"delay_ms":0});
    feed(&mut answer, &[retrying(3, &[1], broken)]);
    assert_eq!(answer.status, "Retrying, attempt 3");
    assert_eq!(
        answer.notice,
        "The reply ended early. The partial reply was discarded. Sending attempt 3 of 4 now."
    );
    feed(&mut answer, &[opened(2, "reasoning")]);
    assert_eq!((answer.status, answer.notice.as_str()), ("Thinking", ""));
    // Values a newer engine could send are left out, never guessed.
    let newer = serde_json::json!({"reason":"solar_flare","status":null,"attempts":null,"delay_ms":null,"attempt":null});
    feed(&mut answer, &[retrying(4, &[], newer)]);
    assert_eq!(
        (answer.status, answer.notice.as_str()),
        ("Retrying", "The request failed. Trying again.")
    );
    assert!(
        answer
            .event(br#"{"type":"step.retrying","attempt":2}"#)
            .is_err()
    );
}

#[test]
fn a_compaction_is_shown_while_it_runs_and_through_its_own_retry() {
    let mut answer = begun();
    feed(
        &mut answer,
        &[
            opened(1, "message"),
            delta(1, "message", "Kept."),
            completed(1, "Kept."),
            serde_json::json!({"type":"compaction.started","step":2,"automatic":true,"trigger":"threshold","tokens":900,"threshold":800}),
        ],
    );
    assert_eq!(answer.status, "Compacting");
    assert_eq!(
        answer.notice,
        "Summarizing earlier messages to free up context."
    );
    feed(
        &mut answer,
        &[retrying(
            2,
            &[],
            serde_json::json!({"purpose":"compaction","reason":"overloaded","status":529}),
        )],
    );
    assert_eq!(answer.status, "Retrying, attempt 2");
    assert_eq!(
        answer.notice,
        "Summarizing earlier messages. The provider is overloaded (status 529). Waiting 8 s before attempt 2 of 4."
    );
    feed(
        &mut answer,
        &[
            serde_json::json!({"type":"compaction.completed","step":2,"automatic":true,"outcome":"compacted"}),
        ],
    );
    assert_eq!((answer.status, answer.notice.as_str()), ("Thinking", ""));
    assert_eq!(answer.text, "Kept.");
}

#[test]
fn usage_and_cost_are_the_ones_the_engine_reports_and_never_a_sum() {
    let shown = |usage: Value, cost: Value| {
        let mut answer = begun();
        feed(
            &mut answer,
            &[
                serde_json::json!({"type":"step.usage","step":1,"purpose":"turn","usage":{"input_tokens":7,"output_tokens":7},"cost":{"usd":7.0,"source":"estimate"}}),
            ],
        );
        assert_eq!(answer.usage, "", "one reply is not the turn's total");
        feed(
            &mut answer,
            &ended(
                "completed",
                Value::Null,
                serde_json::json!({"usage":usage,"cost":cost}),
            ),
        );
        answer.usage
    };
    let usage = serde_json::json!({"input_tokens":12830,"output_tokens":49,"total_tokens":12879,"cached_tokens":420,"cache_write_tokens":null});
    let cost = |usd: f64| serde_json::json!({"usd":usd,"source":"estimate"});
    assert_eq!(
        shown(usage.clone(), cost(0.00162)),
        "12,830 tokens in (420 cached) · 49 out · ~$0.0016"
    );
    assert_eq!(
        shown(usage.clone(), Value::Null),
        "12,830 tokens in (420 cached) · 49 out"
    );
    for (searches, text) in [(0, ""), (1, " · 1 web search"), (3, " · 3 web searches")] {
        let mut usage = usage.clone();
        usage["web_searches"] = searches.into();
        assert_eq!(
            shown(usage, Value::Null),
            format!("12,830 tokens in (420 cached) · 49 out{text}")
        );
    }
    for (usd, text) in [
        (0., "$0"),
        (0.00001, "<$0.0001"),
        (0.99996, "~$1.00"),
        (3.456, "~$3.46"),
    ] {
        assert!(shown(usage.clone(), cost(usd)).ends_with(&format!(" · {text}")));
    }
    for bad in [cost(-1.), serde_json::json!({"usd":"free"})] {
        assert!(!shown(usage.clone(), bad).contains('$'));
    }
    assert_eq!(shown(Value::Null, Value::Null), "");
    assert_eq!(
        shown(
            serde_json::json!({"input_tokens":null,"output_tokens":5}),
            Value::Null
        ),
        "5 tokens out"
    );
}

/// Runs a turn whose engine writes `events` and `stderr`, then exits.
#[cfg(unix)]
fn scripted(events: &[Value], stderr: &str, code: u8) -> Agent {
    scripted_in(Mode::ReadOnly, events, stderr, code)
}

#[cfg(unix)]
fn scripted_in(mode: Mode, events: &[Value], stderr: &str, code: u8) -> Agent {
    let dir = fixture();
    let lines: String = events.iter().map(|e| format!("{e}\n")).collect();
    std::fs::write(dir.join("events"), lines).unwrap();
    std::fs::write(dir.join("errors"), stderr).unwrap();
    let cmd = stand_in(&dir, &format!("cat errors >&2; cat events; exit {code}"));
    let mut agent = Agent::default();
    agent.start(cmd, mode, String::new(), "check").unwrap();
    finish(&mut agent);
    agent
}

#[cfg(unix)]
fn turn(events: impl IntoIterator<Item = Value>, stderr: &str, code: u8) -> Agent {
    turn_in(Mode::ReadOnly, events, stderr, code)
}

#[cfg(unix)]
fn turn_in(mode: Mode, events: impl IntoIterator<Item = Value>, stderr: &str, code: u8) -> Agent {
    let start = serde_json::json!({"type":"turn.started","session":"local-one","version":1});
    let events: Vec<_> = std::iter::once(start).chain(events).collect();
    scripted_in(mode, &events, stderr, code)
}

#[test]
#[cfg(unix)]
fn a_refusal_never_hides_why_the_turn_really_ended() {
    let refused = serde_json::json!([refusal("a rule denies it")]);
    let end = |outcome: &str, stop: Value, error: &str| {
        let fields = serde_json::json!({"refusals":refused,"error":error});
        ended(outcome, stop, fields)
    };
    let overloaded = "The provider is overloaded (status 529) after 4 attempts. Try again later.";
    let agent = turn(
        end("failed", "provider".into(), overloaded),
        "Refused shell (c1): a rule denies it.\n",
        1,
    );
    let answer = agent.last();
    assert_eq!((answer.status, answer.label()), ("Turn failed", "Failed"));
    assert_eq!(answer.cause, "The provider is overloaded. Try again later.");
    // The error the engine names comes before what it printed on the way.
    assert!(
        answer.diagnostic.starts_with(overloaded),
        "{}",
        answer.diagnostic
    );
    assert!(answer.diagnostic.contains("Refused shell (c1)"));

    let agent = turn(
        end("failed", "step_limit".into(), "Reached the step limit."),
        "",
        1,
    );
    assert_eq!(agent.last().status, "Turn failed");
    assert!(agent.last().cause.contains("step limit"));

    let agent = turn(
        end("interrupted", "cancelled".into(), "Interrupted."),
        "",
        130,
    );
    assert_eq!(agent.last().status, "Stopped");
    assert_eq!(agent.last().cause, "");

    // A tool that failed is worse news than an action turned down. Only
    // the latter leaves something for the user to settle.
    for refusals in [vec![refusal(DECLINED)], vec![]] {
        let mut events = Vec::from(call(1, "shell", serde_json::json!({"command":"ls"})));
        events.push(serde_json::json!({"type":"item.completed","id":2,"stop":null,"item":{"type":"tool_result","call_id":"c1","status":"failed","output":"exit 7"}}));
        let fields = serde_json::json!({
            "refusals":refusals,"outcome":"failed","exit_code":1,
            "error":"Strict mode: 2 of 2 tool calls did not succeed.",
        });
        events.extend(ended("completed", Value::Null, fields));
        let agent = turn(events, "", 1);
        let answer = agent.last();
        assert_eq!(
            (answer.status, answer.label()),
            ("Finished with errors", "Errors")
        );
        assert_eq!(answer.finished(), refusals.is_empty());
    }

    // The reply finished, but the chat was not recorded.
    let unsaved = "Could not record the session: disk full.";
    let fields =
        serde_json::json!({"refusals":refused,"error":unsaved,"outcome":"failed","exit_code":1});
    let agent = turn(ended("completed", Value::Null, fields), "", 1);
    assert_eq!(agent.last().status, "Turn failed");
    assert!(
        agent.last().cause.contains("save this chat"),
        "{}",
        agent.last().cause
    );
}

#[test]
#[cfg(unix)]
fn declining_an_action_reads_differently_from_a_rule_blocking_it() {
    let run = |reasons: &[&str]| {
        let mut events = Vec::new();
        for (n, reason) in reasons.iter().enumerate() {
            let id = n as u64 + 1;
            events.extend(call(id, "shell", serde_json::json!({"command":"ls"})));
            events.push(serde_json::json!({"type":"tool.refused","call_id":format!("c{id}"),"tool":"shell","decision":"deny","reason":reason}));
            events.push(serde_json::json!({"type":"item.completed","id":id + 10,"stop":null,"item":{"type":"tool_result","call_id":format!("c{id}"),"status":"not_run","reason":"refused","output":format!("Refused: {reason}. Do not try the same call again.")}}));
        }
        let refusals: Vec<_> = reasons.iter().map(|r| refusal(r)).collect();
        let error = "Strict mode: 1 of 1 tool call did not succeed.";
        events.extend(ended(
            "completed",
            Value::Null,
            serde_json::json!({"refusals":refusals,"outcome":"failed","exit_code":1,"error":error}),
        ));
        turn(events, "", 1)
    };
    let user = "Declined in Desktop";
    let noted = format!("{NOTED}{}", serde_json::json!("Use \"plan.txt\" instead"));
    // The words come from the model or a rule, so only the exact reason counts.
    let rule = "a rule denies `echo Declined in Desktop`";
    let noted = noted.as_str();
    for reasons in [vec![user], vec![noted], vec![user, noted]] {
        let agent = run(&reasons);
        let answer = agent.last();
        assert_eq!(
            (answer.status, answer.label()),
            ("Tool refused", "Declined")
        );
        assert_eq!(answer.cause, "You declined an action, so it did not run.");
        for step in &answer.tools {
            assert_eq!((step.result, step.output.as_str()), ("Declined", ""));
        }
    }
    for reason in [
        format!("a rule denies `{noted}`"),
        format!("{noted} and more"),
        format!("{NOTED}unquoted"),
        format!("{NOTED}\"\""),
        format!("{user}: reworded"),
    ] {
        let agent = run(&[reason.as_str()]);
        assert_eq!(agent.last().label(), "Blocked", "{reason}");
        assert_eq!(agent.last().tools[0].result, "Blocked", "{reason}");
    }

    let agent = run(&[rule]);
    let answer = agent.last();
    assert_eq!((answer.status, answer.label()), ("Tool refused", "Blocked"));
    assert_eq!(
        answer.cause,
        "The current permissions or a safety check blocked an action, so it did not run."
    );
    assert_eq!(answer.tools[0].result, "Blocked");
    assert!(answer.tools[0].output.contains("a rule denies"));

    let agent = run(&[user, rule]);
    let answer = agent.last();
    assert_eq!((answer.status, answer.label()), ("Tool refused", "Blocked"));
    assert_eq!(
        answer.cause,
        "Some actions did not run. You declined at least one, and Axio blocked another."
    );
}

#[test]
#[cfg(unix)]
fn a_change_nobody_could_review_is_explained_to_the_user_in_other_words() {
    let run = |reasons: &[&str]| {
        let mut events = Vec::new();
        for (n, reason) in reasons.iter().enumerate() {
            let id = n as u64 + 1;
            events.extend(call(id, "edit_file", serde_json::json!({"path":"a.txt"})));
            events.push(serde_json::json!({"type":"tool.refused","call_id":format!("c{id}"),"tool":"edit_file","decision":"deny","reason":reason}));
            events.push(serde_json::json!({"type":"item.completed","id":id + 10,"stop":null,"item":{"type":"tool_result","call_id":format!("c{id}"),"status":"not_run","reason":"refused","output":format!("Refused: {reason}. Advice for the model.")}}));
        }
        let refusals: Vec<_> = reasons.iter().map(|r| refusal(r)).collect();
        events.extend(ended(
            "completed",
            Value::Null,
            serde_json::json!({"refusals":refusals,"outcome":"failed","exit_code":1}),
        ));
        turn(events, "", 1)
    };
    let long = "This change is too long to review in full in Desktop";
    let hidden = "This change has characters that do not show, so nobody can review it in Desktop";
    for (reason, why, help) in [
        (long, "too long", "smaller parts"),
        (hidden, "do not show", "by hand"),
    ] {
        for count in [1, 2] {
            let agent = run(&vec![reason; count]);
            let answer = agent.last();
            assert_eq!((answer.status, answer.label()), ("Tool refused", "Blocked"));
            for text in [&*answer.cause, &answer.tools[0].output] {
                assert!(text.contains(why) && text.contains(help), "{text}");
                assert!(!text.contains("Advice"), "{text}");
            }
        }
    }
    // Several reasons have no single cause. Each step still tells its own.
    let agent = run(&[long, "a rule denies `edit_file`"]);
    let answer = agent.last();
    assert!(
        answer.cause.contains("current permissions"),
        "{}",
        answer.cause
    );
    assert!(answer.tools[0].output.contains("smaller parts"));
    assert!(answer.tools[1].output.contains("a rule denies"));
    let agent = run(&[long, DECLINED]);
    assert!(agent.last().cause.contains("You declined at least one"));
    // Words that a rule only quotes are not the engine's own.
    let agent = run(&[&format!("a rule denies `{long}`")]);
    assert!(agent.last().cause.contains("current permissions"));
}

#[test]
#[cfg(unix)]
fn a_turn_without_a_key_offers_to_save_one_that_axio_can_keep() {
    let offers = |provider: &str, printed: &str| {
        let mut agent = turn(Vec::new(), printed, 1);
        assert_eq!(agent.last().cause == NO_KEY, printed.contains("API key"));
        agent.consent = Some(provider.into());
        let chat = crate::project::Chat {
            agent,
            ..Default::default()
        };
        let blocks = crate::transcript::blocks(&chat, false);
        let mut runs = blocks.into_iter().flat_map(|b| b.runs);
        runs.any(|r| r.href.as_deref() == Some("axio:key"))
    };
    let missing = "ANTHROPIC_API_KEY is not set to a usable API key.";
    assert!(offers("anthropic", missing));
    assert!(!offers("cove", missing));
    assert!(!offers("anthropic", "The provider is overloaded."));
}

#[test]
#[cfg(unix)]
fn a_turn_without_a_sign_in_offers_one_and_names_no_command() {
    let offers = |provider: &str, printed: &str| {
        let mut agent = turn(Vec::new(), printed, 1);
        assert!(!agent.last().cause.contains("axio "), "{printed}");
        agent.consent = Some(provider.into());
        let chat = crate::project::Chat {
            agent,
            ..Default::default()
        };
        let blocks = crate::transcript::blocks(&chat, false);
        let mut runs = blocks.into_iter().flat_map(|b| b.runs);
        runs.any(|r| r.href.as_deref() == Some("axio:chatgpt"))
    };
    let engine = include_str!("../../../../crates/axio-providers/src/provider/chatgpt/mod.rs");
    for (said, shared, producer, shown) in [
        (
            "Sign in with axio auth login chatgpt before using a chatgpt: model.",
            axio_protocol::words::LOGIN,
            "ok_or(LOGIN)",
            "You are not signed in to ChatGPT. Sign in, then send your message again.",
        ),
        (
            "Choose a model from axio models --provider chatgpt or sign in again to refresh the list.",
            axio_protocol::words::UNLISTED,
            "Err(UNLISTED)",
            "This ChatGPT account does not list the chosen model. Choose another, or sign in again to refresh the list.",
        ),
    ] {
        assert_eq!(said, shared);
        assert!(engine.contains(producer), "{said}");
        assert_eq!(hint(said), Some(shown));
        assert!(offers("chatgpt", said));
        assert!(!offers("openai", said));
    }
    let refused = "ChatGPT authentication failed. Run axio auth login chatgpt.";
    assert_eq!(refused, axio_protocol::words::REFUSED);
    assert!(offers("chatgpt", refused));
    assert!(!offers("chatgpt", "The provider is overloaded."));
    assert!(!offers("chatgpt", "ChatGPT usage limit reached."));
}

#[test]
#[cfg(unix)]
fn a_blocked_step_speaks_to_the_user_and_names_a_read_only_turn() {
    let run = |mode, refusals: &[(&str, &str, &str)]| {
        let mut events = Vec::new();
        let mut listed = Vec::new();
        for (n, (tool, decision, reason)) in refusals.iter().enumerate() {
            let id = n as u64 + 1;
            let refusal = serde_json::json!({"call_id":format!("c{id}"),"tool":tool,"decision":decision,"reason":reason});
            events.extend(call(
                id,
                tool,
                serde_json::json!({"path":"a.txt","command":"ls"}),
            ));
            let mut event = refusal.clone();
            event["type"] = "tool.refused".into();
            events.push(event);
            events.push(serde_json::json!({"type":"item.completed","id":id + 10,"stop":null,"item":{"type":"tool_result","call_id":format!("c{id}"),"status":"not_run","reason":"refused","output":"Refused. Do not try the same call again."}}));
            listed.push(refusal);
        }
        events.extend(ended(
            "completed",
            Value::Null,
            serde_json::json!({"refusals":listed,"outcome":"failed","exit_code":1}),
        ));
        turn_in(mode, events, "", 1)
    };
    let shell = ("shell", "deny", "the rule deny shell forbids it");
    let write = ("write_file", "deny", "the rule deny write_file forbids it");
    let own = ("shell", "deny", "the rule deny shell:rm * forbids it");
    let links = |agent: Agent| {
        let chat = crate::project::Chat {
            agent,
            ..Default::default()
        };
        let blocks = crate::transcript::blocks(&chat, false);
        assert!(blocks[1].text().contains("Blocked"), "{}", blocks[1].text());
        let runs = blocks.into_iter().flat_map(|b| b.runs);
        runs.filter_map(|r| r.href)
            .filter(|href| href == "axio:access")
            .count()
    };

    let agent = run(Mode::ReadOnly, &[shell, write]);
    let answer = agent.last();
    assert!(answer.cause.contains("Read only"), "{}", answer.cause);
    assert!(answer.tools[0].output.contains("command did not run"));
    assert!(answer.tools[1].output.contains("file was not changed"));
    assert_eq!(links(agent), 1);
    // The chat may change files by now.
    let mut agent = run(Mode::ReadOnly, &[shell]);
    agent.access = Some(Mode::Review);
    assert_eq!(links(agent), 0);

    // A rule of the user's own is not about the mode, in any turn.
    for (mode, refusals) in [
        (Mode::ReadOnly, vec![shell, own]),
        (Mode::ReadOnly, vec![own]),
        (Mode::Review, vec![shell]),
    ] {
        let agent = run(mode, &refusals);
        let answer = agent.last();
        assert!(answer.cause.contains("current permissions"));
        let last = &answer.tools.last().unwrap().output;
        let reason = refusals.last().unwrap().2;
        assert_eq!(last, &format!("Axio blocked this: {reason}."));
        assert_eq!(links(agent), 0);
    }
    let asks = ("shell", "ask", "running commands needs approval by default");
    let agent = run(Mode::ReadOnly, &[asks]);
    let output = &agent.last().tools[0].output;
    assert!(output.ends_with("by default, and this turn could not ask you."));
}

#[test]
fn each_setup_problem_names_its_own_fix() {
    let signed_out = "Sign in with axio auth login chatgpt before using a chatgpt: model.";
    let ineligible =
        "Choose a model from axio models --provider chatgpt or sign in again to refresh the list.";
    let says = |text: &str| hint(text).unwrap_or_else(|| panic!("no hint for {text}"));
    assert!(says(signed_out).starts_with("You are not signed in to ChatGPT."));
    assert!(says(ineligible).starts_with("This ChatGPT account does not list the chosen model."));
    for (text, start) in [
        (
            "No model is configured. Choose one with --model, and put an API key in OPENAI_API_KEY.",
            "No model is configured.",
        ),
        (
            "ChatGPT authentication failed. Run axio auth login chatgpt.",
            "ChatGPT did not accept the saved sign-in.",
        ),
        (
            "This request uses a model or feature unsupported by the ChatGPT plan. Try another ChatGPT model with /model.",
            "The ChatGPT plan does not support",
        ),
        (
            "ChatGPT plan access is unavailable for this account, workspace or policy.",
            "This ChatGPT account or workspace does not allow",
        ),
        (
            "ChatGPT usage limit reached. Manage usage at https://chatgpt.com/settings/usage",
            "The ChatGPT usage limit",
        ),
        (
            "Review your ChatGPT plan and app limits at https://chatgpt.com/settings/usage",
            "The ChatGPT usage limit",
        ),
        (
            "OPENAI_API_KEY is not set to a usable API key. Run axio auth set openai in your shell.",
            "The provider has no usable API key.",
        ),
        (
            "The provider refused the API key in OPENAI_API_KEY (status 401).",
            "The provider has no usable API key.",
        ),
        (
            "The provider account has no quota left (status 429).",
            "The provider account has no quota left.",
        ),
        (
            "The spending limit of your Anthropic account is reached (status 429). Axio will not try again by itself.",
            "The spending limit of your Anthropic account is reached. Axio will not try again by itself.",
        ),
        (
            "The provider's rate limit was reached (status 429) after 4 attempts. Try again later.",
            "The provider limited the request rate.",
        ),
        (
            "The conversation is too long for the model.",
            "The conversation is too long",
        ),
        (
            "The provider rejected the request (status 404). Check that the model id is right.",
            "The provider rejected the request.",
        ),
    ] {
        assert!(says(text).starts_with(start), "{text} gave {}", says(text));
    }
    assert_eq!(hint("Provider failed."), None);
    // The engine's own words, whatever else the message says.
    let provider = concat!(
        include_str!("../../../../crates/axio-engine/src/provider.rs"),
        include_str!("../../../../crates/axio-engine/src/provider/explain.rs"),
    );
    for (said, shared, producer, shown) in [
        (
            "It had searched the web, so Axio did not send the request again.",
            axio_protocol::words::SEARCHED.trim_start(),
            "words::SEARCHED",
            "The reply broke off after it searched the web. Axio did not send your message again, because searches cost money or use up your plan. Send it again if you want to.",
        ),
        (
            "The model began another web search",
            axio_protocol::words::SEARCH_LIMIT,
            "words::SEARCH_LIMIT",
            "The model began more than the 5 web searches that one message may use, so Axio stopped the reply. Ask again with a narrower question, or switch web search off for this chat.",
        ),
        (
            "This account or model may not offer web search",
            axio_protocol::words::SEARCH_UNAVAILABLE
                .trim_start()
                .split_once(':')
                .unwrap()
                .0,
            "words::SEARCH_UNAVAILABLE",
            "The provider refused the request. This account or model may not offer web search. Switch it off for this chat, or choose another model.",
        ),
    ] {
        assert_eq!(said, shared);
        assert!(provider.contains(producer), "{said}");
        let text = format!("The conversation is too long for the model (status 400). {said}");
        assert_eq!(says(&text), shown);
    }
}

#[test]
#[cfg(unix)]
fn a_provider_error_is_explained_from_the_result_and_stays_bounded_and_redacted() {
    let error =
        "Choose a model from axio models --provider chatgpt or sign in again to refresh the list.";
    let fail = |error: Value, stderr: &str| {
        let fields = serde_json::json!({"error":error});
        turn(ended("failed", "provider".into(), fields), stderr, 1)
    };
    // Earlier notices on stderr neither choose the cause nor push the error out.
    let noise = "Run axio auth login chatgpt for an API key.\n".repeat(60);
    let agent = fail(error.into(), &noise);
    let answer = agent.last();
    assert!(
        answer.cause.contains("does not list the chosen model"),
        "{}",
        answer.cause
    );
    assert!(answer.diagnostic.starts_with(error));
    assert!(answer.diagnostic.lines().count() <= 25);
    assert!(answer.diagnostic.len() <= 2100);

    // The engine prints the same error last, and it is shown once.
    let error = "The provider failed: refused token=abc123 for ops@example.invalid.";
    let agent = fail(error.into(), &format!("{error}\n"));
    let answer = agent.last();
    assert!(answer.cause.contains("provider"));
    assert!(!answer.diagnostic.contains("abc123") && !answer.diagnostic.contains("ops@"));
    assert_eq!(
        answer.diagnostic.matches("The provider failed").count(),
        1,
        "{}",
        answer.diagnostic
    );

    // Without a structured error the engine's own output still explains it.
    let agent = fail(Value::Null, "Provider failed.\n");
    assert_eq!(agent.last().diagnostic, "Provider failed.");
}

#[test]
#[cfg(unix)]
fn stopping_a_turn_stays_visible_while_the_engine_finishes() {
    let dir = fixture();
    let start = serde_json::json!({"type":"turn.started","session":"local-one","version":1});
    let wait = retrying(2, &[], serde_json::json!({}));
    let late = opened(1, "reasoning");
    std::fs::write(dir.join("events"), format!("{start}\n{wait}\n")).unwrap();
    std::fs::write(dir.join("late"), format!("{late}\n")).unwrap();
    let stopped = awaiting("stop");
    let cmd = stand_in(
        &dir,
        &format!("cat events; {stopped}; cat late; sleep 0.4; exit 130"),
    );
    let mut agent = Agent::default();
    agent
        .start(cmd, Mode::ReadOnly, String::new(), "check")
        .unwrap();
    let end = Instant::now() + Duration::from_secs(3);
    while agent.last().notice.is_empty() {
        assert!(Instant::now() < end, "no wait was shown");
        agent.pump();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(agent.activity().starts_with("Retrying, attempt 2 · "));
    let id = agent.target().unwrap();
    assert!(agent.stop_target(id).unwrap());
    let end = Instant::now() + Duration::from_secs(6);
    while agent.running() {
        assert!(Instant::now() < end, "turn did not exit");
        assert_eq!(agent.last().status, "Stopping");
        assert_eq!(agent.last().notice, "");
        agent.pump();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(agent.last().status, "Stopped");
}

/// Starts `script` in place of an engine that asks before each action, with
/// `events` in a file and `late` in another.
#[cfg(unix)]
fn reviewed(events: &[Value], late: &[Value], script: &str) -> (Agent, crate::project::Fixture) {
    let dir = fixture();
    for (name, events) in [("events", events), ("late", late)] {
        let lines: String = events.iter().map(|e| format!("{e}\n")).collect();
        std::fs::write(dir.join(name), lines).unwrap();
    }
    let cmd = stand_in(&dir, script);
    let mut agent = Agent::default();
    agent
        .start(cmd, Mode::Review, String::new(), "check")
        .unwrap();
    (agent, dir)
}

#[cfg(unix)]
fn until(agent: &mut Agent, ready: impl Fn(&Agent) -> bool) {
    let end = Instant::now() + Duration::from_secs(5);
    while !ready(agent) {
        assert!(
            agent.running() && Instant::now() < end,
            "{}",
            agent.last().status
        );
        agent.pump();
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(unix)]
const PARTLY: &str = "may have partly run";

#[test]
#[cfg(unix)]
fn a_step_without_a_result_ends_as_unknown_when_the_engine_dies() {
    let mut events = Vec::from(call(1, "read_file", serde_json::json!({"path":"a.rs"})));
    events.push(serde_json::json!({"type":"item.completed","id":2,"stop":null,"item":{"type":"tool_result","call_id":"c1","status":"done","output":""}}));
    events.extend(call(3, "shell", serde_json::json!({"command":"make"})));
    let agent = turn(events, "", 1);
    let answer = agent.last();
    assert_eq!(answer.status, "Incomplete reply");
    let steps: Vec<_> = answer.tools.iter().map(|s| (s.name, s.result)).collect();
    assert_eq!(
        steps,
        [
            ("Read file", "Done"),
            ("Shell requested", "Outcome unknown")
        ]
    );
    assert!(answer.notice.contains(PARTLY), "{}", answer.notice);

    // Reading changes nothing, so an unknown read needs no warning.
    let read = call(1, "read_file", serde_json::json!({"path":"a.rs"}));
    let agent = turn(read, "", 1);
    assert_eq!(agent.last().tools[0].result, "Outcome unknown");
    assert_eq!(agent.last().notice, "");
}

#[test]
#[cfg(unix)]
fn a_step_the_model_never_finished_asking_for_did_not_run() {
    let [started, _] = call(1, "shell", serde_json::json!({"command":"make"}));
    let mut events = vec![started.clone()];
    events.extend(ended(
        "failed",
        "provider".into(),
        serde_json::json!({"error":"Provider failed."}),
    ));
    let agent = turn(events, "", 1);
    let answer = agent.last();
    assert_eq!(
        (answer.status, answer.tools[0].result),
        ("Turn failed", "Not run")
    );
    assert_eq!(answer.notice, "");
    // Without the engine's own account the rest of its events may be lost.
    let agent = turn([started], "", 1);
    assert_eq!(agent.last().tools[0].result, "Outcome unknown");
}

#[test]
#[cfg(unix)]
fn an_approved_action_past_the_visible_step_limit_still_warns_on_lost_results() {
    let mut events =
        vec![serde_json::json!({"type":"turn.started","session":"local-one","version":1})];
    let done = |id| serde_json::json!({"type":"item.completed","item":{"type":"tool_result","call_id":format!("c{id}"),"status":"done"}});
    for id in 1..=128 {
        events.extend(call(
            id,
            "read_file",
            serde_json::json!({"path":"example.txt"}),
        ));
        events.push(done(id));
    }
    events.extend(call(129, "shell", serde_json::json!({"command":"make"})));
    events.push(serde_json::json!({"type":"desktop.review","request":1,"call_id":"c129","tool":"shell","path":"","preview":"make"}));
    for late in [vec![], vec![done(129)]] {
        let (mut agent, _dir) = reviewed(
            &events,
            &late,
            &format!("cat events; {}; cat late; exit 3", awaiting("answer-1")),
        );
        until(&mut agent, |a| a.pending_review().is_some());
        let run = agent.target().unwrap();
        agent.show_review(run, 1, true);
        assert!(agent.decide(run, 1, true));
        finish(&mut agent);
        assert_eq!(agent.last().tools.len(), 128);
        assert_eq!(agent.last().notice.contains(PARTLY), late.is_empty());
    }
}

#[test]
#[cfg(unix)]
fn only_an_approved_action_may_have_partly_run() {
    let mut events =
        vec![serde_json::json!({"type":"turn.started","session":"local-one","version":1})];
    events.extend(call(1, "shell", serde_json::json!({"command":"make"})));
    events.push(serde_json::json!({"type":"desktop.review","request":1,"call_id":"c1","tool":"shell","path":"","preview":"make"}));
    for approve in [true, false] {
        let next = awaiting(if approve { "answer-1" } else { "stop" });
        let (mut agent, _dir) = reviewed(&events, &[], &format!("cat events; {next}; exit 3"));
        until(&mut agent, |a| a.pending_review().is_some());
        let run = agent.target().unwrap();
        if approve {
            agent.show_review(run, 1, true);
            assert!(agent.decide(run, 1, true));
        } else {
            assert!(agent.stop_target(run).unwrap());
        }
        finish(&mut agent);
        let answer = agent.last();
        assert_eq!(
            (answer.status, answer.tools[0].result),
            if approve {
                ("Incomplete reply", "Outcome unknown")
            } else {
                ("Stopped", "Not run")
            }
        );
        assert_eq!(answer.notice.contains(PARTLY), approve);
    }
}

/// The window gave its yes first, but the engine found the stop before it.
#[test]
#[cfg(unix)]
fn an_approved_action_that_the_stop_kept_from_running_is_told_as_skipped() {
    let mut events =
        vec![serde_json::json!({"type":"turn.started","session":"local-one","version":1})];
    events.extend(call(1, "shell", serde_json::json!({"command":"make"})));
    events.push(serde_json::json!({"type":"desktop.review","request":1,"call_id":"c1","tool":"shell","path":"","preview":"make"}));
    let mut late = vec![
        serde_json::json!({"type":"item.completed","id":2,"stop":"cancelled","item":{
        "type":"tool_result","call_id":"c1","status":"not_run","reason":"stopped",
        "output":"The turn was interrupted before this call ran."}}),
    ];
    late.extend(ended(
        "interrupted",
        "cancelled".into(),
        serde_json::json!({}),
    ));
    let next = awaiting("stop");
    let (mut agent, _dir) = reviewed(
        &events,
        &late,
        &format!("cat events; {next}; cat late; exit 130"),
    );
    until(&mut agent, |a| a.pending_review().is_some());
    let run = agent.target().unwrap();
    agent.show_review(run, 1, true);
    assert!(agent.decide(run, 1, true));
    assert!(agent.stop_target(run).unwrap());
    finish(&mut agent);
    assert_eq!(agent.writes(), 0);
    let answer = agent.last();
    assert_eq!(
        (answer.status, answer.tools[0].result),
        ("Stopped", "Skipped")
    );
    assert_eq!(answer.notice, "");
}

#[test]
#[cfg(unix)]
fn stopping_a_turn_that_had_already_finished_keeps_its_result() {
    let start = [
        serde_json::json!({"type":"turn.started","session":"local-one","version":1}),
        opened(1, "message"),
        completed(1, "All done."),
    ];
    let none = serde_json::json!({});
    let complete = ended("completed", Value::Null, none.clone());
    let closed = serde_json::json!({"error":"Could not read the answer from Desktop."});
    for (late, code, status) in [
        (&complete[..], 0, "Complete"),
        // Only a result the engine then exits on counts as confirmed.
        (&complete[..], 3, "Stopped"),
        (&complete[..1], 0, "Stopped"),
        (&[], 0, "Stopped"),
        (
            &ended("interrupted", "cancelled".into(), none),
            130,
            "Stopped",
        ),
        // The engine can report that it will get no answer first.
        (&ended("failed", "input".into(), closed), 1, "Stopped"),
    ] {
        let script = format!("cat events; {}; cat late; exit {code}", awaiting("stop"));
        let (mut agent, _dir) = reviewed(&start, late, &script);
        until(&mut agent, |a| !a.last().text.is_empty());
        let run = agent.target().unwrap();
        assert!(agent.stop_target(run).unwrap());
        assert_eq!(agent.last().status, "Stopping");
        finish(&mut agent);
        let answer = agent.last();
        assert_eq!(answer.status, status, "exit {code} after {late:?}");
        assert_eq!(answer.complete(), status == "Complete");
        assert!(!answer.finished(), "the user asked it to stop");
        assert_eq!((&*answer.cause, answer.text.as_str()), ("", "All done."));
    }
}

#[test]
#[cfg(unix)]
fn a_chat_open_elsewhere_says_so_instead_of_blaming_the_engine() {
    let locked =
        "Could not open the session: the session is open for writing in another process.\n";
    let agent = scripted(&[], locked, 1);
    let answer = agent.last();
    assert_eq!(answer.status, "Could not start");
    assert_eq!(
        answer.cause,
        "Another Axio process has this chat open. Finish or close it there, then try again."
    );
    assert_eq!(answer.diagnostic, locked.trim_end());
}

#[test]
#[cfg(unix)]
fn a_folder_where_another_turn_works_is_named_as_the_cause() {
    let busy = "Another turn is working in this folder. Wait until it is done or stop it, then \
                try again.\n";
    let agent = scripted(&[], busy, 1);
    let answer = agent.last();
    assert_eq!(answer.status, "Could not start");
    assert_eq!(
        answer.cause,
        "Another turn is working in this folder. Wait until it is done or stop it, then send your message again."
    );
    assert_eq!(answer.diagnostic, busy.trim_end());
}

#[test]
fn a_decline_note_is_one_short_visible_line_without_credentials() {
    let longest = "\"".repeat(1024);
    for note in [
        "Use plan.txt instead",
        "Say \"why\" first; C:\\tmp is off limits",
        "cafe\u{301} 山",
        longest.as_str(),
    ] {
        assert!(valid_decline_note(note), "{note:?}");
    }
    let longer = format!("{longest}x");
    let wide = "山".repeat(342);
    let key = format!("use ghp_{}", "a1".repeat(18));
    for note in [
        "",
        " ",
        " padded",
        "padded ",
        "two\nlines",
        "two\rlines",
        "a\ttab",
        "a\0b",
        "a\u{1b}[2J",
        "a\u{200b}b",
        "a\u{202e}b",
        "a\u{2028}b",
        "a\u{fe0f}b",
        "a\u{e0041}",
        longer.as_str(),
        wide.as_str(),
        "the password: example",
        &format!("use ASIA{}", "A".repeat(16)),
        key.as_str(),
    ] {
        assert!(!valid_decline_note(note), "{note:?}");
    }
}

#[test]
#[cfg(unix)]
fn a_decline_sends_one_exact_frame_for_the_review_it_answers() {
    let mut events =
        vec![serde_json::json!({"type":"turn.started","session":"local-one","version":1})];
    events.extend(call(1, "shell", serde_json::json!({"command":"make"})));
    events.push(serde_json::json!({"type":"desktop.review","request":1,"call_id":"c1","tool":"shell","path":"","preview":"make"}));
    let note = "Say \"why\" first; C:\\tmp is off limits";
    for (note, frame) in [
        (None, serde_json::json!({"request":1,"allow":false})),
        (
            Some(note),
            serde_json::json!({"request":1,"allow":false,"note":note}),
        ),
    ] {
        let script = format!(
            "cat events; {}; cat \"$run/answer-1\" > sent; exit 3",
            awaiting("answer-1")
        );
        let (mut agent, dir) = reviewed(&events, &[], &script);
        until(&mut agent, |a| a.pending_review().is_some());
        let run = agent.target().unwrap();
        assert!(!agent.decline_with_note(run + 1, 1, "other run"));
        assert!(!agent.decline_with_note(run, 2, "other request"));
        assert!(!agent.decline_with_note(run, 1, "two\nlines"));
        assert!(agent.pending_review().is_some(), "the review still waits");
        assert!(match note {
            Some(note) => agent.decline_with_note(run, 1, note),
            None => agent.decide(run, 1, false),
        });
        assert_eq!(agent.last().status, "Declined");
        assert!(!agent.decline_with_note(run, 1, "again"));
        assert!(!agent.decide(run, 1, true));
        finish(&mut agent);
        let sent = std::fs::read_to_string(dir.join("sent")).unwrap();
        assert_eq!(sent, format!("{frame}\n"));
        // Nothing was approved, so nothing may have partly run.
        assert_eq!(agent.last().tools[0].result, "Not run");
        assert_eq!(agent.last().notice, "");
    }
}

#[test]
#[cfg(unix)]
fn a_note_on_stderr_is_neither_shown_nor_taken_for_the_cause() {
    let reason = format!("{NOTED}{}", serde_json::json!("Run axio auth login first"));
    let stderr = format!("Before.\nRefused shell (c1): {reason}.\nAfter.\n");
    let agent = turn(Vec::new(), &stderr, 1);
    let answer = agent.last();
    assert_eq!(answer.status, "Incomplete reply");
    assert_eq!(answer.cause, "The engine ended without a complete reply.");
    assert_eq!(
        answer.diagnostic,
        "Before.\nRefused shell (c1): Declined in Desktop.\nAfter."
    );
}

#[test]
#[ignore = "requires locally built engine"]
fn turn_files_bind_to_the_reviewed_result_and_expire_on_new_input() {
    let dir = fixture();
    let data = fixture();
    let mut agent = review_turn(
        &dir,
        &data,
        serde_json::json!([
            {"tool_call":{"id":"file","name":"write_file","arguments":{"path":"test.txt","content":"new file\n"}}}
        ]),
    );
    let (run, first) = wait_review(&mut agent);
    assert!(agent.turn_files().is_none());
    agent.show_review(run, first, true);
    assert!(agent.decide(run, first, true));
    finish(&mut agent);
    let target = agent.turn_files().unwrap();
    assert_eq!(target.run, run);
    let mut chat = crate::project::Chat {
        agent,
        ..Default::default()
    };
    let blocks = crate::transcript::blocks(&chat, true);
    assert!(blocks.iter().any(|b| b.text().contains("Review this turn")));
    let mut cmd = command(
        Path::new(&std::env::var_os("AXIO_TEST_ENGINE").unwrap()),
        &dir,
        None,
        Mode::Review,
    );
    let next = data.join("next.json");
    std::fs::write(&next, r#"{"replies":[[{"text":"no changes"}]]}"#).unwrap();
    cmd.env_clear()
        .env("HOME", &*data)
        .env("AXIO_DIR", &*data)
        .env("AXIO_DEV_SCRIPT", next)
        .env("PATH", "/usr/bin:/bin");
    chat.agent
        .start(cmd, Mode::Review, String::new(), "what changed?")
        .unwrap();
    assert!(chat.agent.turn_files().is_none());
    finish(&mut chat.agent);
    assert!(chat.agent.turn_files().is_none());
}

pub(crate) fn alone_turn(dir: &Path, data: &Path, calls: Value, flags: &[&str]) -> Agent {
    let script = data.join("script.json");
    std::fs::write(
        &script,
        serde_json::json!({"replies":[calls,[{"text":"finished"}]]}).to_string(),
    )
    .unwrap();
    let mut cmd = command(
        Path::new(&std::env::var_os("AXIO_TEST_ENGINE").unwrap()),
        dir,
        None,
        Mode::Alone,
    );
    cmd.args(flags)
        .env_clear()
        .env("HOME", data)
        .env("AXIO_DIR", data)
        .env("AXIO_DEV_SCRIPT", script)
        .env("PATH", "/usr/bin:/bin");
    let mut a = Agent::default();
    a.start(cmd, Mode::Alone, String::new(), "work").unwrap();
    a
}

pub(crate) fn finish_alone(a: &mut Agent, unsaved: impl Fn(&Review) -> bool) {
    let end = Instant::now() + Duration::from_secs(8);
    while a.running() {
        a.pump();
        a.approve_unasked(&unsaved);
        assert!(Instant::now() < end, "{}", a.last().status);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
#[ignore = "requires locally built engine"]
fn a_turn_that_works_alone_edits_and_runs_commands_without_a_decision() {
    let (dir, data) = (fixture(), fixture());
    // An allow rule cannot check a substitution or this redirection.
    let copy = if cfg!(windows) {
        "type made.txt > seen.txt"
    } else {
        "echo $(cat made.txt) > seen.txt"
    };
    let mut a = alone_turn(
        &dir,
        &data,
        serde_json::json!([
            {"tool_call":{"id":"w","name":"write_file","arguments":{"path":"made.txt","content":"tide\n"}}},
            {"tool_call":{"id":"s","name":"shell","arguments":{"command":copy}}}
        ]),
        &[],
    );
    assert!(a.alone());
    finish_alone(&mut a, |_| false);
    assert_eq!(a.last().status, "Complete", "{}", a.last().cause);
    assert_eq!(
        std::fs::read_to_string(dir.join("seen.txt")).unwrap(),
        "tide\n"
    );
    assert!(a.last().tools.iter().all(|s| s.result == "Done"));
    assert!(!a.alone(), "the next turn starts without this one's access");
}

#[test]
#[ignore = "requires locally built engine"]
fn working_alone_keeps_deny_rules_and_waits_for_unsaved_edits() {
    let (dir, data) = (fixture(), fixture());
    let mut a = alone_turn(
        &dir,
        &data,
        serde_json::json!([
            {"tool_call":{"id":"s","name":"shell","arguments":{"command":"touch denied"}}},
            {"tool_call":{"id":"w","name":"write_file","arguments":{"path":"open.txt","content":"agent"}}}
        ]),
        &["--deny", "shell"],
    );
    let end = Instant::now() + Duration::from_secs(6);
    while a.pending_review().is_none() {
        a.pump();
        assert!(!a.approve_unasked(|it| it.path == "open.txt"));
        assert!(a.running() && Instant::now() < end, "{}", a.last().status);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!dir.join("open.txt").exists());
    assert!(
        a.approve_unasked(|_| false),
        "saving the edits lets it go on"
    );
    finish_alone(&mut a, |_| false);
    assert_eq!(
        std::fs::read_to_string(dir.join("open.txt")).unwrap(),
        "agent"
    );
    assert!(!dir.join("denied").exists());
}

#[test]
#[ignore = "requires locally built engine"]
fn working_alone_changes_a_file_of_any_length() {
    let (dir, data) = (fixture(), fixture());
    let tide = "low \"tide\"\n";
    std::fs::write(dir.join("long.txt"), tide.repeat(100_000)).unwrap();
    let mut a = alone_turn(
        &dir,
        &data,
        serde_json::json!([
            {"tool_call":{"id":"r","name":"read_file","arguments":{"path":"long.txt"}}},
            {"tool_call":{"id":"w","name":"write_file","arguments":{"path":"long.txt","content":"high\n"}}}
        ]),
        &[],
    );
    wait_review(&mut a);
    let blocked = |it: &Review| it.path == "long.txt";
    assert!(!a.approve_unasked(blocked), "it has unsaved edits");
    assert!(a.approve_unasked(|_| false));
    finish_alone(&mut a, |_| false);
    assert_eq!(a.last().status, "Complete", "{}", a.last().cause);
    assert_eq!(
        std::fs::read_to_string(dir.join("long.txt")).unwrap(),
        "high\n"
    );
}

#[test]
#[ignore = "requires locally built engine"]
fn a_reviewed_turn_is_never_approved_for_the_user() {
    let (dir, data) = (fixture(), fixture());
    let mut a = review_turn(
        &dir,
        &data,
        serde_json::json!([{"tool_call":{"id":"s","name":"shell","arguments":{"command":"touch no"}}}]),
    );
    let (run, _) = wait_review(&mut a);
    assert!(!a.approve_unasked(|_| false));
    assert!(a.pending_review().is_some());
    assert!(a.stop_target(run).unwrap());
    finish(&mut a);
    assert!(!dir.join("no").exists());
}

// Pumps the turn as the app does and counts the questions it shows.
fn asks_until_done(a: &mut Agent) -> Vec<String> {
    let mut asked = Vec::new();
    let end = Instant::now() + Duration::from_secs(8);
    while a.running() {
        a.pump();
        a.approve_unasked(|_| false);
        if let Some((run, review)) = a.pending_review() {
            let request = review.request;
            asked.push(review.preview.clone());
            assert!(a.decide(run, request, false));
        }
        assert!(Instant::now() < end, "{}", a.last().status);
        std::thread::sleep(Duration::from_millis(5));
    }
    asked
}

fn shell(id: &str, line: &str) -> Value {
    serde_json::json!({"tool_call":{"id":id,"name":"shell","arguments":{"command":line}}})
}

#[test]
#[ignore = "requires locally built engine"]
fn an_allowed_command_runs_again_word_for_word_and_nothing_else_does() {
    let (dir, data) = (fixture(), fixture());
    let calls = serde_json::json!([
        shell("a", "echo tide"),
        shell("b", "echo tide"),
        shell("c", "echo tide "),
        shell("d", "echo tide; echo reef"),
        {"tool_call":{"id":"w","name":"write_file","arguments":{"path":"new.txt","content":"echo tide"}}},
        shell("e", "echo tide"),
    ]);
    let mut a = review_turn(&dir, &data, calls);
    let (run, first) = wait_review(&mut a);
    assert!(!a.allow_command(run, first), "it was not open to read");
    a.show_review(run, first, true);
    assert!(!a.allow_command(run + 1, first) && !a.allow_command(run, first + 1));
    assert_eq!(a.allowed(), None);
    assert!(a.allow_command(run, first));
    assert_eq!(a.allowed().unwrap(), "1 command allowed");
    let asked = asks_until_done(&mut a);
    assert_eq!(asked[..2], ["echo tide ", "echo tide; echo reef"]);
    assert_eq!(asked.len(), 3, "the change to a file asks as before");
    let steps = &a.last().tools;
    let ran = |n: usize| (steps[n].result, steps[n].unasked);
    assert_eq!(
        [ran(0), ran(1), ran(5)],
        [("Done", false), ("Done", true), ("Done", true)]
    );
    assert!([2, 3, 4].iter().all(|&n| ran(n) == ("Declined", false)));
    assert!(!dir.join("new.txt").exists());

    // The next turn of the chat keeps it, until the user chooses again.
    let data = fixture();
    let mut next = review_turn(&dir, &data, serde_json::json!([shell("a", "echo tide")]));
    next.allowed.clone_from(&a.allowed);
    assert!(asks_until_done(&mut next).is_empty());
    assert_eq!(next.last().tools[0].result, "Done");

    // A page can try to make the model run it, so it asks while the turn
    // can search the web.
    let data = fixture();
    let mut web = review_turn(&dir, &data, serde_json::json!([shell("a", "echo tide")]));
    web.allowed.clone_from(&a.allowed);
    web.flight.as_mut().unwrap().web = true;
    assert_eq!(asks_until_done(&mut web), ["echo tide"]);
    assert_eq!(web.allowed().unwrap(), "1 command allowed");

    let _ = next.agree(Mode::Review);
    assert_eq!(next.allowed(), None);
}

#[test]
#[ignore = "requires locally built engine"]
fn an_allowed_command_never_passes_a_deny_rule() {
    let (dir, data) = (fixture(), fixture());
    std::fs::write(
        data.join("user-settings.json"),
        r#"{"permissions":{"deny":["shell:touch *"]}}"#,
    )
    .unwrap();
    let mut a = review_turn(&dir, &data, serde_json::json!([shell("a", "touch denied")]));
    a.allowed.push("touch denied".into());
    assert!(asks_until_done(&mut a).is_empty());
    assert_eq!(a.last().tools[0].result, "Blocked");
    assert!(!dir.join("denied").exists());
}

#[test]
fn a_command_allowed_or_taken_back_changes_what_a_chat_may_do() {
    let mut agent = Agent::default();
    let _ = agent.agree(Mode::Review);
    let before = agent.rights();
    agent.allowed.push("cargo test".into());
    let more = agent.rights();
    assert!(before != more);
    // Choosing the same again takes it back.
    let _ = agent.agree(Mode::Review);
    assert!(agent.rights() == before && agent.rights() != more);
}

#[test]
fn an_allowed_command_stays_in_its_chat() {
    let mut p = crate::Project::default();
    let agent = &mut p.chat_mut().agent;
    let _ = agent.agree(Mode::Review);
    agent.allowed.push("cargo test".into());
    p.new_chat();
    assert!(p.chat().agent.access == Some(Mode::Review));
    assert_eq!(p.chat().agent.allowed(), None);
    p.choose_chat(0);
    assert_eq!(p.chat().agent.allowed.len(), 1);
    p.archive_chat();
    p.choose_chat(0);
    assert_eq!(p.chat().agent.allowed(), None, "archiving closes the chat");
}

#[test]
fn agreed_access_covers_one_provider_and_carries_to_a_new_chat() {
    let mut p = crate::Project::default();
    assert!(p.chat().agent.agreed("openai").is_none());
    let agent = &mut p.chat_mut().agent;
    agent.access = Some(Mode::Alone);
    assert!(agent.agreed("openai").is_none(), "access is not consent");
    agent.consent = Some("openai".into());
    p.new_chat();
    let agent = &p.chat().agent;
    assert!(agent.agreed("openai") == Some(Mode::Alone));
    assert!(agent.agreed("anthropic").is_none());
}

pub(super) fn answered(id: u64, status: &str, output: &str) -> Value {
    serde_json::json!({"type":"item.completed","id":id + 1000,"item":{"type":"tool_result","call_id":format!("c{id}"),"status":status,"output":output}})
}

/// A chat with one turn, whose text and links a test can compare.
fn shown_turn(events: &[Value]) -> crate::project::Chat {
    let mut answer = begun();
    feed(&mut answer, events);
    let mut chat = crate::project::Chat::default();
    chat.agent.history.push(answer);
    chat
}

/// What the turn shows below its header, a line for each line on screen.
pub(super) fn below(chat: &crate::project::Chat) -> Vec<String> {
    crate::transcript::blocks(chat, false)[2..]
        .iter()
        .flat_map(|b| b.text().lines().map(str::to_owned).collect::<Vec<_>>())
        .collect()
}

pub(super) fn hrefs(chat: &crate::project::Chat, words: &str) -> Vec<String> {
    crate::transcript::blocks(chat, false)
        .iter()
        .flat_map(|b| b.runs.clone())
        .filter(|r| r.text == words)
        .filter_map(|r| r.href)
        .collect()
}

#[test]
fn a_turn_shows_its_steps_and_text_in_the_order_they_arrived() {
    let mut events = vec![
        opened(1, "message"),
        delta(1, "message", "First the size.\n\n```\na\n```"),
        completed(1, "First the size.\n\n```\na\n```"),
    ];
    events.extend(call(2, "shell", serde_json::json!({"command":"wc -l"})));
    events.push(answered(2, "failed", "no such file"));
    events.extend([
        opened(4, "message"),
        delta(4, "message", "Now the readme.\n\n```\nb\n```"),
    ]);
    events.extend(call(
        5,
        "read_file",
        serde_json::json!({"path":"README.md"}),
    ));
    events.push(answered(5, "done", ""));
    events.extend([opened(7, "message"), delta(7, "message", "All good.")]);
    let mut chat = shown_turn(&events);
    let order = [
        "First the size.",
        "a",
        "Command wc -l · Failed   Hide output",
        "no such file",
        "Now the readme.",
        "b",
        "Read file README.md · Done",
        "All good.",
    ];
    assert_eq!(below(&chat), order);
    let codes = |chat: &crate::project::Chat| -> Vec<String> {
        crate::transcript::blocks(chat, false)
            .into_iter()
            .filter_map(|b| b.href)
            .collect()
    };
    assert_eq!(codes(&chat), ["axio:code/0/0", "axio:code/0/1"]);
    let copied = chat.agent.history[0].text.clone();

    // The end of the turn moves nothing.
    feed(
        &mut chat.agent.history[0],
        &ended(
            "completed",
            Value::Null,
            serde_json::json!({"outcome":"tool_failed","exit_code":1}),
        ),
    );
    assert_eq!(below(&chat), order);
    let answer = &chat.agent.history[0];
    assert_eq!(answer.text, copied);
    assert_eq!(crate::transcript::code_in(answer, 0).as_deref(), Some("a"));
    assert_eq!(crate::transcript::code_in(answer, 1).as_deref(), Some("b"));
    assert_eq!(crate::transcript::code_in(answer, 2), None);
}

#[test]
fn an_open_fence_ends_with_its_message_and_its_copy_link_matches() {
    let mut events = vec![opened(1, "message"), delta(1, "message", "```\ncut off")];
    events.extend(call(2, "read_file", serde_json::json!({"path":"a.rs"})));
    events.extend([
        opened(3, "message"),
        delta(3, "message", "Then this.\n\n```\nwhole\n```"),
    ]);
    let chat = shown_turn(&events);
    assert_eq!(
        below(&chat),
        ["cut off", "Read file a.rs", "Then this.", "whole"]
    );
    let answer = &chat.agent.history[0];
    assert_eq!(
        crate::transcript::code_in(answer, 1).as_deref(),
        Some("whole")
    );
}

#[test]
fn a_reply_sent_again_leaves_the_order_of_the_rest() {
    let mut events = vec![opened(1, "message"), delta(1, "message", "One.")];
    events.extend(call(2, "read_file", serde_json::json!({"path":"a.rs"})));
    events.push(answered(2, "done", ""));
    events.extend([opened(4, "message"), delta(4, "message", "Tw")]);
    events.extend(call(5, "read_file", serde_json::json!({"path":"void.rs"})));
    events.push(retrying(2, &[4, 5], serde_json::json!({"broken":true})));
    events.extend([opened(6, "message"), delta(6, "message", "Two.")]);
    events.extend(call(7, "read_file", serde_json::json!({"path":"b.rs"})));
    let chat = shown_turn(&events);
    assert_eq!(
        below(&chat),
        ["One.", "Read file a.rs · Done", "Two.", "Read file b.rs"]
    );
}

#[test]
fn output_stays_folded_under_a_command_that_succeeded() {
    let mut events = Vec::new();
    for (id, status) in [(1, "done"), (3, "failed")] {
        events.extend(call(
            id,
            "shell",
            serde_json::json!({"command":format!("make {id}")}),
        ));
        events.push(answered(id, status, &format!("output {id}")));
    }
    let mut chat = shown_turn(&events);
    assert_eq!(
        below(&chat),
        [
            "Command make 1 · Done   Show output",
            "Command make 3 · Failed   Hide output",
            "output 3"
        ]
    );
    assert_eq!(hrefs(&chat, "Show output"), ["axio:step/0/1"]);
    assert_eq!(hrefs(&chat, "Hide output"), ["axio:step/0/3"]);
    for id in [1, 3] {
        assert!(chat.agent.history[0].toggle(id));
    }
    assert_eq!(
        below(&chat),
        [
            "Command make 1 · Done   Hide output",
            "output 1",
            "Command make 3 · Failed   Show output"
        ]
    );
    // A step that is gone, or has nothing to show, takes no toggle.
    assert!(!chat.agent.history[0].toggle(9));
}

#[test]
fn more_than_five_finished_reads_in_a_row_become_one_line() {
    let look = |id: u64, name: &str, target: &str, status: &str| {
        let key = if name == "read_file" {
            "path"
        } else {
            "pattern"
        };
        let mut events = call(id, name, serde_json::json!({key: target})).to_vec();
        events.push(answered(id, status, "gone"));
        events
    };
    let mut events = Vec::new();
    for id in 1..=5 {
        events.extend(look(id, "read_file", &format!("{id}.rs"), "done"));
    }
    let mut chat = shown_turn(&events);
    chat.agent.fold();
    assert_eq!(below(&chat).len(), 5, "five stay as they are");
    // The same file again counts once.
    feed(
        &mut chat.agent.history[0],
        &[
            look(6, "read_file", "1.rs", "done"),
            look(7, "search_files", "tide", "done"),
        ]
        .concat(),
    );
    // Nothing folds until the view says that nobody reads there.
    assert_eq!(below(&chat).len(), 7);
    chat.agent.fold();
    assert_eq!(below(&chat), ["Read 5 files, searched 1 time   Show"]);
    assert_eq!(hrefs(&chat, "Show"), ["axio:step/0/1"]);

    // A step that did not end as Done, a command and a change keep their own
    // lines, and so do the few reads between them.
    let answer = &mut chat.agent.history[0];
    feed(answer, &look(8, "read_file", "missing.rs", "failed"));
    feed(answer, &look(9, "read_file", "9.rs", "done"));
    feed(
        answer,
        &call(10, "read_file", serde_json::json!({"path":"10.rs"})),
    );
    chat.agent.fold();
    let rest = [
        "Read file missing.rs · Failed   Hide output",
        "gone",
        "Read file 9.rs · Done",
        "Read file 10.rs",
    ];
    assert_eq!(below(&chat)[1..], rest);

    // The line that was followed stays, with the steps under it.
    assert!(chat.agent.history[0].toggle(1));
    let open = below(&chat);
    assert_eq!(open[0], "Read 5 files, searched 1 time   Hide");
    assert_eq!(open[1], "Read file 1.rs · Done");
    assert_eq!(open[7], "Search files tide · Done");
    assert_eq!(open[8..], rest);
    assert!(chat.agent.history[0].toggle(1));
    assert_eq!(below(&chat)[1..], rest);
}

#[test]
fn text_between_reads_keeps_them_in_separate_runs() {
    let mut events = Vec::new();
    for id in 1..=14u64 {
        if id == 7 {
            events.extend([opened(7, "message"), delta(7, "message", "Half way.")]);
            continue;
        }
        events.extend(call(
            id,
            "find_files",
            serde_json::json!({"pattern":format!("*.{id}")}),
        ));
        events.push(answered(id, "done", ""));
    }
    let mut chat = shown_turn(&events);
    chat.agent.fold();
    assert_eq!(
        below(&chat),
        [
            "Searched 6 times   Show",
            "Half way.",
            "Searched 7 times   Show"
        ]
    );
    // Opening one leaves the other folded.
    assert!(chat.agent.history[0].toggle(1));
    assert_eq!(below(&chat).len(), 9);
}

#[test]
fn a_chat_says_when_more_steps_ran_than_it_shows() {
    let mut events = Vec::new();
    for id in 1..=130 {
        events.extend(call(id, "shell", serde_json::json!({"command":"ls"})));
        events.push(answered(id, "done", ""));
    }
    events.extend([opened(131, "message"), delta(131, "message", "Done.")]);
    let mut chat = shown_turn(&events);
    let shown = below(&chat);
    assert_eq!(shown.len(), 130);
    assert_eq!(
        shown[128..],
        [
            "Only the first 128 steps are shown. 2 more followed.",
            "Done."
        ]
    );
    // What a later summary did comes below that line, which stands already.
    let summary = serde_json::json!({"type":"compaction.completed","outcome":"interrupted"});
    events.truncate(events.len() - 2);
    events.push(summary);
    let summarized = below(&shown_turn(&events));
    assert_eq!(
        summarized[128..],
        [shown[128].as_str(), "Stopped summarizing earlier messages."]
    );
    // A step of a reply that is sent again never ran.
    let [started, _] = call(132, "shell", serde_json::json!({"command":"ls"}));
    let answer = &mut chat.agent.history[0];
    feed(answer, &[started]);
    feed(
        answer,
        &[retrying(2, &[132], serde_json::json!({"broken":true}))],
    );
    assert_eq!(below(&chat)[128..129], shown[128..129]);
}

#[test]
#[cfg(unix)]
fn each_step_that_may_have_written_counts_once_it_ended() {
    let result = |id: u64, status: &str| serde_json::json!({"type":"item.completed","id":id,"item":{"type":"tool_result","call_id":format!("c{id}"),"status":status,"output":""}});
    let mut events = Vec::new();
    let mut step = |id, name, status: Option<&str>| {
        events.extend(call(
            id,
            name,
            serde_json::json!({"path":"a","command":"a"}),
        ));
        events.extend(status.map(|status| result(id, status)));
        turn(events.clone(), "", 1).writes()
    };
    assert_eq!(step(1, "read_file", Some("done")), 0);
    assert_eq!(step(2, "search_files", Some("failed")), 0);
    assert_eq!(step(3, "write_file", Some("done")), 1);
    assert_eq!(step(4, "edit_file", Some("not_run")), 1);
    // A command can write and then fail.
    assert_eq!(step(5, "shell", Some("failed")), 2);
    assert_eq!(step(6, "shell", Some("interrupted")), 3);
    assert_eq!(step(7, "another_tool", Some("done")), 4);
    assert_eq!(step(8, "write_file", None), 4);
    // Steps past the ones a reply lists still count.
    let many = (9..140).flat_map(|id| {
        let mut events = call(id, "read_file", Value::Null).to_vec();
        events.push(result(id, "done"));
        events
    });
    events.extend(many);
    events.extend(call(140, "write_file", Value::Null));
    events.push(result(140, "done"));
    let agent = turn(events, "", 1);
    assert!(agent.last().tools.iter().all(|s| s.id != 140));
    assert!(agent.writes() > 4);
}

/// Both sides check a picture on their own, so what one makes has to pass
/// the other.
#[test]
#[ignore = "requires locally built engine"]
fn the_engine_keeps_every_picture_that_desktop_prepares() {
    use crate::pictures::{Message, heavy, line, sample};
    let dir = fixture();
    let data = fixture();
    let script = data.join("script.json");
    let reply = r#"{"replies":[[{"text":"a shore"}]]}"#;
    std::fs::write(&script, reply).unwrap();
    let message = Message {
        text: "What is this?".into(),
        pictures: vec![sample(8), heavy(), sample(1_568)],
    };
    let mut agent = Agent::default();
    let command = || fixture_command(&dir, &data, &script);
    agent
        .start(command(), Mode::ReadOnly, String::new(), message.clone())
        .unwrap();
    finish(&mut agent);
    assert!(agent.last().complete(), "{}", agent.last().diagnostic);
    assert!(agent.last().pictures == message.pictures);
    for picture in &message.pictures {
        let kept = std::fs::read(data.join("blobs").join(&picture.digest)).unwrap();
        assert_eq!(kept, *picture.bytes);
    }

    // The saved chat says the same as this window.
    let session = agent.session.clone().unwrap();
    let export = Command::new(std::env::var_os("AXIO_TEST_ENGINE").unwrap())
        .args(["sessions", "export", &session])
        .current_dir(&*dir)
        .env("AXIO_DIR", &*data)
        .output()
        .unwrap();
    let shown = String::from_utf8(export.stdout).unwrap();
    let said = format!("What is this?{}", line(&agent.last().shown));
    assert!(shown.contains(&said), "{shown}");

    // Only the latest turn holds on to its pictures.
    std::fs::write(&script, reply).unwrap();
    agent
        .start(command(), Mode::ReadOnly, String::new(), "And now?")
        .unwrap();
    assert!(agent.history[0].pictures.is_empty() && agent.history[0].shown.len() == 3);
    finish(&mut agent);
}

fn searched(id: u64, query: &str, status: &str, pages: Value) -> [Value; 2] {
    let item = |query: &str, status: &str, pages: Value| serde_json::json!({"type":"web_search","query":query,"status":status,"sources":pages});
    [
        serde_json::json!({"type":"item.started","id":id,"item":item("", "running", serde_json::json!([]))}),
        serde_json::json!({"type":"item.completed","id":id,"item":item(query, status, pages),"stop":null}),
    ]
}

#[test]
fn a_web_search_shows_its_words_and_links_to_its_pages() {
    let page = |url: &str, title: &str| serde_json::json!({"url":url,"title":title});
    let many = serde_json::json!([
        page("https://www.example.com/a?b=c", "Tide tables"),
        // The engine sends no such address. One that arrives leads nowhere.
        page("javascript:alert(1)", "Run"),
        page("https://user@example.net/", "Sign in"),
        page("https://docs.example.org:8443/b", ""),
        page("http://example.net", "Moon\u{202e}\nphases"),
        page("https://example.edu/d", "Waves"),
    ]);
    let mut events = Vec::from(searched(1, "tide `times`\n# Darwin", "done", many));
    events.extend(searched(
        2,
        "",
        "done",
        serde_json::json!([page("https://example.com/long/page", "")]),
    ));
    events.extend(searched(3, "later", "later", serde_json::json!([])));
    events.extend(searched(4, "too much", "failed", serde_json::json!([])));
    let mut chat = shown_turn(&events);
    let first = "Web search tide `times` # Darwin · Done";
    let rest = [
        "Web page example.com/long/page · Done",
        "Web search too much · Failed",
    ];
    assert_eq!(
        below(&chat),
        [
            &*format!(
                "{first}   example.com   docs.example.org:8443   example.net   Show all 4 pages"
            ),
            rest[0],
            rest[1]
        ]
    );
    assert_eq!(
        hrefs(&chat, "example.com"),
        ["https://www.example.com/a?b=c"]
    );
    assert_eq!(
        hrefs(&chat, "example.com/long/page"),
        ["https://example.com/long/page"]
    );
    assert_eq!(hrefs(&chat, "Show all 4 pages"), ["axio:step/0/1"]);

    assert!(chat.agent.history[0].toggle(1));
    assert!(!chat.agent.history[0].toggle(2), "it has nothing to show");
    assert_eq!(
        below(&chat),
        [
            &*format!("{first}   Hide pages"),
            "Tide tables   example.com",
            "docs.example.org:8443",
            "Moon phases   example.net",
            "Waves   example.edu",
            rest[0],
            rest[1]
        ]
    );
    assert_eq!(hrefs(&chat, "Moon phases"), ["http://example.net"]);
}

// It left this machine, so nothing of it may be missing.
#[test]
fn everything_a_search_or_an_opened_page_sent_out_is_shown() {
    let words = "tide ".repeat(700);
    let words = words.trim_end();
    let address = format!("example.com/?q={}", "tide".repeat(400));
    let page = serde_json::json!([{"url":format!("https://{address}"),"title":""}]);
    let mut events = Vec::from(searched(1, words, "done", serde_json::json!([])));
    events.extend(searched(2, "", "done", page));
    events.extend(searched(3, "", "done", serde_json::json!([])));
    let chat = shown_turn(&events);
    assert_eq!(
        below(&chat),
        [
            &*format!("Web search {words} · Done"),
            &*format!("Web page {address} · Done"),
            "Web page address not given · Done",
        ]
    );
}

#[test]
fn a_web_search_that_never_ended_did_not_act() {
    let mut answer = begun();
    feed(&mut answer, &searched(1, "tide", "done", Value::Null)[..1]);
    assert_eq!(answer.status, "Searching the web");
    answer.settle();
    assert_eq!(answer.tools[0].result, "Outcome unknown");
    assert!(answer.notice.is_empty());
}

#[test]
fn a_chat_offers_web_search_for_a_plan_and_for_a_key() {
    let mut agent = Agent::default();
    for (model, offered) in [
        (None, true),
        (Some("openai:gpt-tide"), true),
        (Some("chatgpt:gpt-tide"), true),
        (Some("opencode-go:kelp"), false),
        (Some("cove:shell"), false),
    ] {
        agent.choice.model = model.map(str::to_owned);
        assert_eq!(agent.offers_web_search(), offered, "{model:?}");
    }
    agent.set_web_search(true);
    assert!(agent.offers_web_search(), "it can always go off");
}

#[test]
fn web_search_ends_when_another_model_pays_for_it_in_another_way() {
    let (key, plan) = (Some("openai:gpt-tide"), Some("chatgpt:gpt-tide"));
    for (before, after, ends) in [
        (key, plan, true),
        (plan, key, true),
        (plan, None, true),
        (key, Some("anthropic:claude-reef"), false),
        (plan, Some("chatgpt:gpt-reef"), false),
        // The question without a model described both.
        (None, plan, false),
        (None, key, false),
    ] {
        let mut agent = Agent::default();
        agent.choice.model = before.map(str::to_owned);
        agent.set_web_search(true);
        let old = agent.choice.clone();
        agent.choice.model = after.map(str::to_owned);
        assert_eq!(agent.chose_model(&old), ends, "{before:?} to {after:?}");
        assert_eq!(agent.web_search(), !ends);
        assert!(!agent.chose_model(&old), "it says so once");
    }
}

#[test]
fn the_web_search_of_axio_ends_when_another_agent_takes_the_chat() {
    for model in [None, Some("openai:gpt-tide")] {
        let mut agent = Agent::default();
        agent.choice.model = model.map(str::to_owned);
        agent.set_web_search(true);
        let old = agent.choice.clone();
        agent.choice.agent = Some(crate::agents::Other {
            id: "reef-1".into(),
            name: "Reef agent".into(),
        });
        assert!(agent.chose_model(&old) && !agent.web_search());
        assert!(!agent.offers_web_search());
        assert!(!agent.chose_model(&old), "it says so once");
    }
}

#[test]
fn web_search_belongs_to_one_chat_and_ends_with_work_without_asking() {
    let mut p = crate::Project::default();
    let agent = &mut p.chat_mut().agent;
    assert!(!agent.web_search(), "it is off by default");
    agent.set_web_search(true);
    assert!(!agent.agree(Mode::Review) && agent.web_search());
    assert!(!agent.agree(Mode::ReadOnly) && agent.web_search());
    p.new_chat();
    assert!(!p.chat().agent.web_search(), "a new chat starts without it");
    p.choose_chat(0);
    let agent = &mut p.chat_mut().agent;
    assert!(agent.web_search());
    assert!(agent.agree(Mode::Alone), "the user has to be told");
    assert!(!agent.web_search());
    agent.set_web_search(true);
    assert!(!agent.web_search(), "it is not offered there");
    assert!(!agent.agree(Mode::Review));
    assert!(!agent.web_search(), "only the user switches it on again");
}

#[test]
#[ignore = "requires locally built engine"]
fn the_engine_takes_the_switch_from_the_turns_folder() {
    let (dir, data) = (fixture(), fixture());
    let script = serde_json::json!({"replies":[[
        {"web_search":{"query":"tide","sources":[{"url":"https://example.com/a","title":"Tides"}]}},
        {"text":"High at noon."},
    ]]});
    let turn = |mode, web| {
        let file = data.join("script.json");
        std::fs::write(&file, script.to_string()).unwrap();
        let engine = std::env::var_os("AXIO_TEST_ENGINE").unwrap();
        let mut cmd = command(Path::new(&engine), &dir, None, mode);
        cmd.env_clear()
            .env("HOME", &*data)
            .env("AXIO_DIR", &*data)
            .env("AXIO_DEV_SCRIPT", file)
            .env("PATH", "/usr/bin:/bin");
        let mut a = Agent {
            web,
            ..Default::default()
        };
        a.start(cmd, mode, String::new(), "When is high tide?")
            .unwrap();
        let about = a.flight.as_ref().unwrap().run.dir().join("about");
        let about: Value = serde_json::from_slice(&std::fs::read(about).unwrap()).unwrap();
        assert!(asks_until_done(&mut a).is_empty());
        (about["web_search"].clone(), a)
    };
    let (sent, a) = turn(Mode::Review, true);
    assert_eq!(sent, true);
    assert_eq!(a.last().status, "Complete", "{}", a.last().diagnostic);
    let step = &a.last().tools[0];
    assert_eq!((step.name, &*step.target), ("Web search", "tide"));
    // Even a chat that was given both by mistake never sends both.
    let (sent, a) = turn(Mode::Alone, true);
    assert_eq!(sent, false);
    assert_eq!(a.last().status, "Complete", "{}", a.last().diagnostic);
}

#[test]
fn a_new_event_name_is_allowed_during_a_turn_but_not_after_the_result() {
    let future = br#"{"type":"future.event","field":true}"#;
    let mut answer = Answer::default();
    let turn = whole_turn("bay", "Low.");
    answer.event(turn[0].to_string().as_bytes()).unwrap();
    answer.event(future).unwrap();
    for event in &turn[1..] {
        answer.event(event.to_string().as_bytes()).unwrap();
    }
    assert_eq!(answer.text, "Low.");
    assert_eq!(answer.outcome, Some("Complete"));
    assert!(answer.event(future).is_err());
    assert!(Answer::default().event(br#"{"type":1}"#).is_err());
}

#[test]
fn known_stop_causes_keep_their_meaning() {
    use axio_protocol::cause::*;
    for cause in [PROVIDER, TOOL, STEP_LIMIT, OUTPUT, INPUT] {
        assert_eq!(stop(&Value::from(cause)), Some(cause));
    }
    for cause in [CANCELLED, "future"] {
        assert_eq!(stop(&Value::from(cause)), None);
    }
}

#[test]
fn a_turn_of_axio_is_whole_here_once_all_of_it_was_read_and_kept() {
    use serde_json::json;
    let came_back = |mode: Option<Mode>, events: &[Value]| {
        let data = fixture();
        let (dir, engine) = left_behind(&data, mode, None, events);
        engine.unlock().unwrap();
        let mut agent = Agent::default();
        agent.attach(&dir).unwrap();
        let end = Instant::now() + Duration::from_secs(10);
        while agent.running() {
            agent.catch_up(end);
            assert!(Instant::now() < end, "it did not end");
        }
        let run = dir.file_name().unwrap().to_str().unwrap();
        assert_eq!(agent.last().run, run);
        agent.history.remove(0)
    };
    let mut events = whole_turn("bay", "Low.");
    assert!(came_back(Some(Mode::Review), &events).whole());
    // Another version wrote it.
    assert!(!came_back(None, &events).whole());

    let result = events.pop().unwrap();
    let of = |items: usize| {
        let mut result = result.clone();
        result["items"] = items.into();
        result
    };
    let cut_off = came_back(Some(Mode::Review), &events);
    assert!(cut_off.recorded() && !cut_off.whole());

    let steps = |last: usize| {
        let mut events = events.clone();
        let step = |id| {
            let call = format!("call-{id}");
            let item =
                json!({"type":"tool_call","call_id":call,"name":"read_file","arguments":"{}"});
            let done = json!({"type":"tool_result","call_id":call,"status":"done","output":""});
            [
                json!({"type":"item.started","id":2 * id,"item":item}),
                json!({"type":"item.completed","id":2 * id,"item":item}),
                json!({"type":"item.started","id":2 * id + 1,"item":done}),
                json!({"type":"item.completed","id":2 * id + 1,"item":done}),
            ]
        };
        events.splice(1..1, (1..=last).flat_map(step));
        events.push(of(2 * last + 1));
        came_back(Some(Mode::Review), &events)
    };
    assert!(steps(STEPS).whole());
    let long = steps(STEPS + 1);
    assert!(long.complete() && !long.whole());

    // Each line of an item that the record lacks is noticed.
    let call = json!({"type":"tool_call","call_id":"c","name":"read_file","arguments":"{}"});
    let done = json!({"type":"tool_result","call_id":"c","status":"done","output":""});
    let mut all = events.clone();
    all.push(of(3));
    all.splice(
        1..1,
        [
            json!({"type":"item.started","id":2,"item":call}),
            json!({"type":"item.completed","id":2,"item":call}),
            json!({"type":"item.started","id":3,"item":done}),
            json!({"type":"item.completed","id":3,"item":done}),
        ],
    );
    assert!(came_back(Some(Mode::Review), &all).whole());
    for lost in 1..=6 {
        let mut some = all.clone();
        let line = some.remove(lost);
        assert!(!came_back(Some(Mode::Review), &some).whole(), "{line}");
    }
    for lost in [1, 3, 5] {
        let mut some = all.clone();
        let both: Vec<_> = some.drain(lost..lost + 2).collect();
        assert!(!came_back(Some(Mode::Review), &some).whole(), "{both:?}");
    }
    let nothing = [events[0].clone(), events[3].clone(), result.clone()];
    assert!(!came_back(Some(Mode::Review), &nothing).whole());
    let mut unsaid = whole_turn("bay", "Low.");
    unsaid[4].as_object_mut().unwrap().remove("items");
    assert!(!came_back(Some(Mode::Review), &unsaid).whole());
    // A reply that is sent again names the items it gives up.
    let again = json!({"type":"step.retrying","attempt":1,"discarded":[4],"delay_ms":1});
    let broke = json!({"type":"item.started","id":4,"item":{"type":"message","text":""}});
    all.splice(5..5, [broke.clone(), again]);
    *all.last_mut().unwrap() = of(4);
    assert!(came_back(Some(Mode::Review), &all).whole());
    all.remove(6);
    assert!(!came_back(Some(Mode::Review), &all).whole());
}
