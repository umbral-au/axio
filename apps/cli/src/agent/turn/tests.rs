use super::*;
use std::fs;

#[test]
fn a_stopped_turn_can_finish_writing_its_result() {
    let mut child = std::process::Command::new(std::env::current_exe().unwrap());
    child.args([
        "--exact",
        "agent::turn::tests::a_stopped_turn_can_finish_writing_its_result",
    ]);
    slow_result(child, false);
}

#[test]
fn a_stopped_turn_can_finish_after_ending_a_running_agent() {
    if std::env::var_os("AXIO_TEST_WAIT_FOR_STOP").is_some() {
        // The agent stays alive even after its input closes.
        fs::write("ready", "").unwrap();
        thread::sleep(Duration::from_secs(20));
        return;
    }
    let mut child = std::process::Command::new(std::env::current_exe().unwrap());
    child.args([
        "--exact",
        "agent::turn::tests::a_stopped_turn_can_finish_after_ending_a_running_agent",
    ]);
    slow_result(child, true);
}

fn start_agent(task: &mut Turn, data: &Path) {
    let runtime = Runtime::start(Config::default()).unwrap();
    let spec = process::Spec::new(std::env::current_exe().unwrap(), data)
        .arg("--exact")
        .arg("agent::turn::tests::a_stopped_turn_can_finish_after_ending_a_running_agent")
        .env("AXIO_TEST_WAIT_FOR_STOP", "1")
        .grace(GRACE);
    let dialogue = runtime.start_dialogue(spec).unwrap();
    let started = Instant::now();
    while !data.join("ready").exists() {
        assert!(started.elapsed() < Duration::from_secs(10) && dialogue.exit().is_none());
        thread::sleep(TICK);
    }
    task.runtime = Some(Arc::new(runtime));
    task.starting = true;
    task.strays = Strays::of(&dialogue);
    task.dialogue = Some(dialogue);
}

/// A data folder with one run that no agent has begun.
fn run_folder(name: &str) -> PathBuf {
    let data = std::env::temp_dir().join(format!("axio-{name}-{}", std::process::id()));
    let dir = data.join("runs/one");
    let mut folders = fs::DirBuilder::new();
    folders.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut folders, 0o700);
    folders.create(&dir).unwrap();
    let about = serde_json::json!({"format":2, "mode":"review", "prompt":"go",
        "message":uuid(), "agent":{"id":"codex", "kind":"codex", "name":"Example",
        "program":data.join("unused")}});
    fs::write(dir.join("about"), about.to_string()).unwrap();
    data
}

fn slow_result(mut child: std::process::Command, running: bool) {
    const CHILD: &str = "AXIO_TEST_SLOW_RESULT";
    if let Some(data) = std::env::var_os(CHILD) {
        struct Slow(fs::File);
        impl Write for Slow {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                if serde_json::from_slice::<Value>(bytes).unwrap()["type"] == "result" {
                    // A slow write needs the longer of the two Stop limits.
                    thread::sleep(Duration::from_millis(1500));
                }
                self.0.write_all(bytes)?;
                Ok(bytes.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                self.0.flush()
            }
        }

        let data = Path::new(&data);
        let (folder, agent) = Folder::open_for_agent(data, "one").unwrap();
        let folder = Arc::new(folder);
        let log = Log::open(&folder, &agent, data).unwrap();
        let record = Record::new(Box::new(Slow(
            fs::File::create(data.join("record")).unwrap(),
        )));
        let (turn, cancel) = axio_core::turn();
        let token = turn.stop_token();
        let (seen, wait) = mpsc::channel();
        let _wake = token
            .register(move || {
                let _ = seen.send(());
            })
            .unwrap();
        let mut task = Turn::new(folder.clone(), agent, data, data, token, log, record);
        if running {
            start_agent(&mut task, data);
        }
        let watch = crate::ask::desktop::watch(&folder, cancel).unwrap();
        // Start the slow write only after the watchdog has seen Stop.
        wait.recv_timeout(Duration::from_secs(10)).unwrap();
        // The agent has already had its two seconds to leave. The
        // watchdog in this test allows only one second to begin cleanup.
        task.stopping = Some(Instant::now() - INTERRUPT);
        let code = task.finish(Over::new(Cause::Interrupted), watch);
        std::process::exit(code.into());
    }

    let data = run_folder(&format!("result-{running}"));
    fs::write(data.join("runs/one/stop"), "").unwrap();
    let child = child.env(CHILD, &data).env("AXIO_DIR", &data).output();
    let record = fs::read_to_string(data.join("record"));
    fs::remove_dir_all(data).unwrap();
    let child = child.unwrap();
    assert_eq!(child.status.code(), Some(130), "{child:?}");
    let record = record.unwrap();
    let last: Value = serde_json::from_str(record.lines().last().unwrap()).unwrap();
    assert_eq!(last["type"], "result", "{record}");
    assert_eq!(last["outcome"], "interrupted");
    if running {
        assert!(
            record.contains("Example did not leave by itself"),
            "{record}"
        );
        assert_eq!(last["cleanup"], "complete");
    }
}

/// The system ends a turn without the file that a person's Stop leaves.
#[test]
fn an_answer_counts_for_nothing_once_the_system_ends_the_turn() {
    const CHILD: &str = "AXIO_TEST_INTERRUPTED";
    let Some(data) = std::env::var_os(CHILD).map(PathBuf::from) else {
        let data = run_folder("interrupted");
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        child.args([
            "--exact",
            "agent::turn::tests::an_answer_counts_for_nothing_once_the_system_ends_the_turn",
        ]);
        let child = child.env(CHILD, &data).env("AXIO_DIR", &data).output();
        fs::remove_dir_all(data).unwrap();
        let child = child.unwrap();
        assert!(child.status.success(), "{child:?}");
        return;
    };
    let (folder, agent) = Folder::open_for_agent(&data, "one").unwrap();
    let folder = Arc::new(folder);
    let log = Log::open(&folder, &agent, &data).unwrap();
    let record = Record::new(Box::new(io::sink()));
    let (turn, cancel) = axio_core::turn();
    let mut task = Turn::new(folder, agent, &data, &data, turn.stop_token(), log, record);
    // Nobody follows this run, which would end the turn as well.
    task.unasked = false;
    let until = Instant::now() + Duration::from_secs(10);
    // Whether the program saw before and after the end that the turn is over.
    let mut ask = |cancel: Option<axio_core::Cancel>| {
        let (tell, seen) = mpsc::channel();
        let answer = task.query(until, move |_, over| {
            let before = over();
            if let Some(cancel) = cancel {
                cancel.request();
            }
            tell.send((before, over())).unwrap();
            ((), process::Cleanup::Done)
        });
        (answer.map_err(|over| over.cause), seen.try_recv().ok())
    };
    assert_eq!(ask(None), (Ok(()), Some((false, false))));
    let ended = Err(Cause::Interrupted);
    assert_eq!(ask(Some(cancel)), (ended, Some((false, true))));
    assert_eq!(ask(None), (ended, None), "it was asked after the end");
}

#[test]
fn an_id_has_the_form_of_a_random_uuid_and_is_new_each_time() {
    let ids: std::collections::HashSet<String> = (0..1000).map(|_| super::uuid()).collect();
    assert_eq!(ids.len(), 1000);
    for id in ids {
        let parts: Vec<&str> = id.split('-').collect();
        let lengths: Vec<usize> = parts.iter().map(|part| part.len()).collect();
        assert_eq!(lengths, [8, 4, 4, 4, 12], "{id}");
        assert!(parts[2].starts_with('4') && parts[3].starts_with(['8', '9', 'a', 'b']));
    }
}

#[test]
fn a_later_word_ends_the_certainty_that_nothing_got_there() {
    use axio_agents::Delivery::{Accepted, Refused, Unknown};
    const CHILD: &str = "AXIO_TEST_UNSENT";
    let Some(data) = std::env::var_os(CHILD).map(PathBuf::from) else {
        let data = run_folder("unsent");
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        child.args([
            "--exact",
            "agent::turn::tests::a_later_word_ends_the_certainty_that_nothing_got_there",
        ]);
        let child = child.env(CHILD, &data).env("AXIO_DIR", &data).output();
        fs::remove_dir_all(data).unwrap();
        let child = child.unwrap();
        assert!(child.status.success(), "{child:?}");
        return;
    };
    let (folder, agent) = Folder::open_for_agent(&data, "one").unwrap();
    let folder = Arc::new(folder);
    let log = Log::open(&folder, &agent, &data).unwrap();
    let record = Record::new(Box::new(io::sink()));
    let (turn, _cancel) = axio_core::turn();
    let mut task = Turn::new(folder, agent, &data, &data, turn.stop_token(), log, record);
    let before = "Example ended before it got your message.";
    let middle = "Example ended in the middle of the turn.";
    for (word, said) in [
        (None, before),
        (Some(Refused), before),
        (Some(Unknown), middle),
        (Some(Accepted), middle),
    ] {
        let message = (Parcel::Message(uuid()), Some(Refused));
        for (parcel, state) in [message, (Parcel::Steer(1), word)] {
            let Some(state) = state else { continue };
            let (id, message) = (uuid(), uuid());
            task.sent.push(Sent {
                id: id.clone(),
                parcel,
                message,
            });
            task.delivered(&id, state);
        }
        let error = task.error(&Over::new(Cause::Crashed), Cleanup::Complete);
        assert_eq!(error.as_deref(), Some(said), "{word:?}");
    }
}
