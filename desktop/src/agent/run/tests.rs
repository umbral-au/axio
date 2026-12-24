use super::super::Agent;
use super::*;
use crate::project::fixture;

fn about(mode: Mode) -> About {
    About {
        mode,
        prompt: "check\nthe build".into(),
        project: "sample".into(),
        session: None,
        used: "Sample model".into(),
        started: SystemTime::now(),
    }
}

fn made(data: &Path) -> Run {
    Run::create(data, &about(Mode::Review)).unwrap().0
}

fn turns(data: &Path) -> Vec<PathBuf> {
    fs::read_dir(data.join("runs"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect()
}

#[test]
fn a_turns_folder_is_private_and_says_what_was_asked() {
    let data = fixture();
    let run = made(&data);
    let (_second, about) = Run::attach(run.dir()).unwrap();
    assert!(about.mode == Mode::Review && about.session.is_none());
    assert_eq!(about.prompt, "check\nthe build");
    assert_eq!(about.project, Path::new("sample"));
    assert_eq!(about.used, "Sample model");
    assert!(about.started.elapsed().unwrap() < Duration::from_secs(60));
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let mode = |path: &Path| path.metadata().unwrap().mode() & 0o777;
        assert_eq!(mode(&data.join("runs")), 0o700);
        assert_eq!(mode(run.dir()), 0o700);
        for entry in fs::read_dir(run.dir()).unwrap() {
            assert_eq!(mode(&entry.unwrap().path()), 0o600);
        }
        // Someone else could answer for the user there.
        fs::set_permissions(run.dir(), fs::Permissions::from_mode(0o770)).unwrap();
        assert!(Run::attach(run.dir()).is_err());
        fs::set_permissions(data.join("runs"), fs::Permissions::from_mode(0o770)).unwrap();
        assert!(Run::create(&data, &about).is_err());
    }
}

#[test]
fn a_turn_from_another_version_is_read_or_refused_in_plain_words() {
    let data = fixture();
    let run = made(&data);
    let read = |text: &str| {
        fs::write(run.file("about"), text).unwrap();
        Run::attach(run.dir()).map(|(_, about)| about)
    };
    // The first version of this format may say less.
    let first = read(r#"{"format":1,"mode":"read","prompt":"go","project":"p"}"#).unwrap();
    assert!(first.mode == Mode::ReadOnly && first.prompt == "go");
    for text in [
        r#"{"format":2,"mode":"read","prompt":"go","project":"p"}"#,
        r#"{"format":"1","mode":"read","prompt":"go","project":"p"}"#,
        r#"{"mode":"read","prompt":"go","project":"p"}"#,
    ] {
        let error = read(text).err().unwrap().to_string();
        assert!(error.contains("different version of Axio"), "{error}");
    }
    for text in [
        "",
        "[]",
        r#"{"format":1,"mode":"new","prompt":"go","project":"p"}"#,
        r#"{"format":1,"mode":"read","project":"p"}"#,
    ] {
        assert!(read(text).is_err(), "{text}");
    }
}

#[test]
fn only_a_lock_that_is_held_looks_alive() {
    let data = fixture();
    let run = made(&data);
    let mut lock = Lock::of(run.dir());
    assert_eq!(lock.state(), State::Starting);
    let mut held = disk::create(&run.file("lock")).unwrap();
    assert_eq!(lock.state(), State::Starting);
    held.lock().unwrap();
    held.write_all(b"held\n").unwrap();
    assert_eq!(lock.state(), State::Working);
    assert_eq!(Lock::of(run.dir()).state(), State::Working);
    // The engine is gone, however it ended. Closing the file is not enough
    // here, where another test may just be starting a child that holds a copy.
    held.unlock().unwrap();
    assert_eq!(lock.state(), State::Ended);
    assert_eq!(Lock::of(run.dir()).state(), State::Ended);
    // Another window read the result and deleted the folder.
    fs::remove_dir_all(run.dir()).unwrap();
    assert_eq!(lock.state(), State::Ended);
}

#[test]
fn the_first_answer_counts_and_silence_is_not_one() {
    let data = fixture();
    let run = made(&data);
    let (other, _) = Run::attach(run.dir()).unwrap();
    let reply = |allow: bool| json!({"request":1,"allow":allow});
    assert_eq!(run.answered(1), None);
    other.answer(1, &reply(false)).unwrap();
    let second = run.answer(1, &reply(true)).unwrap_err();
    assert_eq!(second.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(run.answered(1), Some(false));
    assert_eq!(run.answered(2), None);
    assert_eq!(
        fs::read_to_string(run.file("answer-1")).unwrap(),
        "{\"request\":1,\"allow\":false}\n"
    );
    assert!(
        fs::read_dir(run.dir()).unwrap().all(|e| !e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains("answer-1.")),
        "a losing answer was left behind"
    );
    // An answer nobody can read may have let the action run.
    fs::write(run.file("answer-2"), "{").unwrap();
    assert_eq!(run.answered(2), Some(true));
    run.stop().unwrap();
    other.stop().unwrap();
}

#[test]
fn the_last_window_to_read_a_turn_deletes_its_folder() {
    let data = fixture();
    let mut run = made(&data);
    let (mut other, _) = Run::attach(run.dir()).unwrap();
    run.remove();
    assert_eq!(turns(&data).len(), 1, "the other window still reads it");
    other.remove();
    assert!(turns(&data).is_empty());
}

#[test]
fn an_action_answered_just_before_the_engine_died_may_have_run() {
    for (reply, result) in [
        (Some(true), "Outcome unknown"),
        (Some(false), "Not run"),
        (None, "Not run"),
    ] {
        let data = fixture();
        let (run, mut record, _errors) = Run::create(&data, &about(Mode::Review)).unwrap();
        let call = json!({"type":"tool_call","call_id":"c1","name":"shell","arguments":"{\"command\":\"make\"}"});
        for event in [
            json!({"type":"turn.started","session":"local-one","version":1}),
            json!({"type":"item.started","id":1,"item":call}),
            json!({"type":"item.completed","id":1,"item":call}),
            json!({"type":"desktop.review","request":1,"call_id":"c1","tool":"shell","path":"","preview":"make"}),
        ] {
            writeln!(record, "{event}").unwrap();
        }
        if let Some(allow) = reply {
            run.answer(1, &json!({"request":1,"allow":allow})).unwrap();
        }
        fs::write(run.file("lock"), "held\n").unwrap();
        let mut agent = Agent::default();
        agent.attach(run.dir()).unwrap();
        // Everything is read by now, so one look takes it all in.
        std::thread::sleep(Duration::from_millis(300));
        agent.pump();
        assert!(!agent.running(), "{}", agent.last().status);
        assert_eq!(agent.last().tools[0].result, result, "{reply:?}");
        assert_eq!(
            agent.last().notice.contains("may have partly run"),
            reply == Some(true)
        );
    }
}

#[cfg(unix)]
mod whole_turns {
    use super::*;
    use crate::agent::command;
    use crate::agent::tests::{awaiting, stand_in};
    use crate::project::Fixture;
    use std::time::Instant;

    const STARTED: &str = r#"printf '{"type":"turn.started","session":"local-one","version":1}\n'"#;

    #[test]
    fn a_line_the_engine_never_finished_is_a_lost_turn_and_not_a_fault() {
        let dir = fixture();
        let mut agent = Agent::default();
        let torn = format!(r#"{STARTED}; printf '{{"type":"item.del'; exit 1"#);
        agent
            .start(stand_in(&dir, &torn), Mode::ReadOnly, String::new(), "go")
            .unwrap();
        finish(&mut agent);
        assert_eq!(agent.last().status, "Incomplete reply");
        assert!(turns(&dir.join("data")).is_empty());
    }

    #[test]
    fn a_turn_keeps_its_folder_until_its_result_was_read() {
        let dir = fixture();
        let mut agent = Agent::default();
        let script = format!("{STARTED}; {}; exit 130", awaiting("stop"));
        agent
            .start(stand_in(&dir, &script), Mode::ReadOnly, String::new(), "go")
            .unwrap();
        assert_eq!(turns(&dir.join("data")).len(), 1);
        let run = agent.target().unwrap();
        assert!(agent.stop_target(run));
        finish(&mut agent);
        assert_eq!(agent.last().status, "Stopped");
        assert!(turns(&dir.join("data")).is_empty());
    }

    #[test]
    fn a_turn_does_not_share_the_apps_process_session() {
        let dir = fixture();
        let mut agent = Agent::default();
        let cmd = stand_in(&dir, &awaiting("stop"));
        agent
            .start(cmd, Mode::ReadOnly, String::new(), "go")
            .unwrap();
        let engine = agent.flight.as_ref().unwrap().child.as_ref().unwrap().id() as i32;
        // SAFETY: the engine has not been reaped, so it still owns its id.
        assert_eq!(unsafe { libc::getsid(engine) }, engine);
    }

    #[test]
    fn a_program_that_cannot_start_leaves_no_folder() {
        let dir = fixture();
        let mut agent = Agent::default();
        let mut cmd = Command::new(dir.join("missing"));
        cmd.current_dir(&*dir).env("AXIO_DIR", dir.join("data"));
        assert!(
            agent
                .start(cmd, Mode::ReadOnly, String::new(), "go")
                .is_err()
        );
        assert!(!agent.running() && agent.history.is_empty());
        assert!(turns(&dir.join("data")).is_empty());
    }

    fn wait(agent: &mut Agent, what: &str, ready: impl Fn(&Agent) -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !ready(agent) {
            assert!(Instant::now() < end, "{what}: {}", agent.last().status);
            agent.pump();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn finish(agent: &mut Agent) {
        wait(agent, "the turn to end", |a| !a.running());
    }

    fn pending(agent: &mut Agent, request: u64) -> u64 {
        wait(agent, "a question", |a| {
            a.pending_review()
                .is_some_and(|(_, review)| review.request == request)
        });
        agent.target().unwrap()
    }

    fn approve(agent: &mut Agent, request: u64) -> bool {
        let run = pending(agent, request);
        agent.show_review(run, request, true);
        agent.decide(run, request, true)
    }

    struct Real {
        dir: Fixture,
        data: Fixture,
    }

    impl Real {
        fn new() -> Self {
            Self {
                dir: fixture(),
                data: fixture(),
            }
        }

        fn start(&self, mode: Mode, calls: Value) -> Agent {
            let script = self.data.join("script.json");
            let replies = json!({"replies":[calls, [{"text":"finished"}]]});
            fs::write(&script, replies.to_string()).unwrap();
            let engine = std::env::var_os("AXIO_TEST_ENGINE").unwrap();
            let mut cmd = command(Path::new(&engine), &self.dir, None, mode);
            cmd.env_clear()
                .env("HOME", &*self.data)
                .env("AXIO_DIR", &*self.data)
                .env("AXIO_DEV_SCRIPT", script)
                .env("PATH", "/usr/bin:/bin");
            let mut agent = Agent::default();
            agent
                .start(cmd, mode, "Sample model".into(), "work")
                .unwrap();
            agent
        }

        /// What the next launch finds, in a window that started nothing.
        fn follow(&self) -> Agent {
            let mut agent = Agent::default();
            agent.attach(&turns(&self.data)[0]).unwrap();
            agent
        }

        fn count(&self) -> usize {
            fs::read_to_string(self.dir.join("count")).map_or(0, |text| text.lines().count())
        }
    }

    fn counted(id: &str) -> Value {
        json!({"tool_call":{"id":id,"name":"shell","arguments":{"command":"echo ran >> count"}}})
    }

    /// As if the app had crashed: its locks go, and nobody stops the engine.
    fn vanish(mut agent: Agent) {
        agent.flight.take().unwrap().leave();
    }

    #[test]
    #[ignore = "requires locally built engine"]
    fn a_turn_outlives_the_app_and_its_question_waits_for_the_next_one() {
        let real = Real::new();
        let mut agent = real.start(
            Mode::Review,
            json!([{"text":"First."}, counted("a"), counted("b")]),
        );
        assert!(approve(&mut agent, 1));
        pending(&mut agent, 2);
        vanish(agent);
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(real.count(), 1, "silence let an action run");

        let mut next = real.follow();
        let run = pending(&mut next, 2);
        assert_eq!(next.last().prompt, "work");
        assert_eq!(next.last().used, "Sample model");
        // The first question had its answer and does not come back.
        assert_eq!(next.last().tools[0].result, "Done");
        next.show_review(run, 2, true);
        assert!(next.decide(run, 2, true));
        finish(&mut next);
        assert_eq!(next.last().status, "Complete", "{}", next.last().cause);
        assert_eq!(next.last().text, "First.\n\nfinished");
        assert_eq!(real.count(), 2);
        assert!(turns(&real.data).is_empty());
    }

    #[test]
    #[ignore = "requires locally built engine"]
    fn work_without_asking_finishes_without_the_app_and_is_read_afterwards() {
        let real = Real::new();
        let mut agent = real.start(
            Mode::Alone,
            json!([{"text":"Working."}, {"pause_ms":400}, counted("a"), counted("b")]),
        );
        wait(&mut agent, "the first words", |a| !a.last().text.is_empty());
        vanish(agent);
        let mut lock = Lock::of(&turns(&real.data)[0]);
        let end = Instant::now() + Duration::from_secs(10);
        while lock.state() != State::Ended {
            assert!(Instant::now() < end, "the turn never ended");
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(real.count(), 2);
        let mut next = real.follow();
        finish(&mut next);
        assert_eq!(next.last().status, "Complete", "{}", next.last().cause);
        assert_eq!(next.last().tools.len(), 2);
        assert!(next.last().tools.iter().all(|step| step.result == "Done"));
        assert_eq!(real.count(), 2, "reading a turn ran it again");
    }

    #[test]
    #[ignore = "requires locally built engine"]
    fn two_windows_show_one_turn_and_run_each_action_once() {
        let real = Real::new();
        let mut first = real.start(Mode::Review, json!([counted("a"), counted("b")]));
        pending(&mut first, 1);
        let mut second = real.follow();
        let run = pending(&mut second, 1);
        assert!(approve(&mut first, 1));
        // This window still showed the question when the other one answered.
        second.show_review(run, 1, true);
        assert!(!second.decide(run, 1, true));
        pending(&mut first, 2);
        assert!(approve(&mut second, 2));
        wait(&mut first, "the other answer", |a| {
            a.pending_review().is_none()
        });
        finish(&mut first);
        finish(&mut second);
        for agent in [&first, &second] {
            assert_eq!(agent.last().status, "Complete", "{}", agent.last().cause);
            assert!(agent.last().tools.iter().all(|step| step.result == "Done"));
        }
        assert_eq!(real.count(), 2);
        assert!(turns(&real.data).is_empty());
    }

    #[test]
    #[ignore = "requires locally built engine"]
    fn stop_works_from_a_window_that_did_not_start_the_turn() {
        let real = Real::new();
        let long = json!({"tool_call":{"id":"a","name":"shell","arguments":{"command":"echo $$ > pid; sleep 60"}}});
        let agent = real.start(Mode::Alone, json!([long]));
        vanish(agent);
        let pid = command_of(&real);
        let mut next = real.follow();
        let run = next.target().unwrap();
        assert!(next.stop_target(run));
        finish(&mut next);
        assert_eq!(next.last().status, "Stopped");
        assert!(gone(pid), "a command outlived its turn");
    }

    #[test]
    #[ignore = "requires locally built engine"]
    fn a_killed_turn_is_shown_as_ended_with_what_may_have_partly_run() {
        let real = Real::new();
        let long = json!({"tool_call":{"id":"a","name":"shell","arguments":{"command":"echo ran >> count; echo $$ > pid; sleep 60"}}});
        let mut agent = real.start(Mode::Review, json!([long]));
        assert!(approve(&mut agent, 1));
        let pid = command_of(&real);
        let engine = agent.flight.as_ref().unwrap().child.as_ref().unwrap().id();
        // SAFETY: the engine has not been reaped, so it still owns its id.
        unsafe { libc::kill(engine as i32, libc::SIGKILL) };
        vanish(agent);
        let mut next = real.follow();
        finish(&mut next);
        let answer = next.last();
        assert_eq!(answer.status, "Incomplete reply");
        assert_eq!(answer.tools[0].result, "Outcome unknown");
        assert!(answer.notice.contains("may have partly run"));
        let end = Instant::now() + Duration::from_secs(5);
        while !gone(pid) {
            assert!(Instant::now() < end, "a command outlived its turn");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(real.count(), 1);
    }

    fn command_of(real: &Real) -> i32 {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            if let Ok(pid) = fs::read_to_string(real.dir.join("pid"))
                && let Ok(pid) = pid.trim().parse()
            {
                return pid;
            }
            assert!(Instant::now() < end, "the command never started");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn gone(pid: i32) -> bool {
        // SAFETY: signal 0 only asks whether the process exists.
        unsafe { libc::kill(pid, 0) == -1 }
    }
}
