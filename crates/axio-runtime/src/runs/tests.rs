use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};

use super::*;

/// A data folder of its own, removed on drop.
struct Data(PathBuf);

impl Data {
    fn new() -> Data {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("axio-runs-{}-{number}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        make(&path);
        Data(path)
    }

    /// The folder Desktop makes for the turn `id`.
    fn turn(&self, id: &str, about: &Value) -> PathBuf {
        let dir = self.0.join("runs").join(id);
        make(&dir);
        for (name, text) in [("about", about.to_string()), ("record", String::new())] {
            put(&dir.join(name), &text);
        }
        dir
    }
}

impl Drop for Data {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn make(path: &std::path::Path) {
    let mut folders = fs::DirBuilder::new();
    folders.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut folders, 0o700);
    folders.create(path).unwrap();
}

fn put(path: &std::path::Path, text: &str) {
    fs::write(path, text).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
    }
}

const MESSAGE: &str = "0b8f7a52-3c1d-4e6f-8a90-1b2c3d4e5f60";

fn about(agent: Value) -> Value {
    json!({"format":2, "mode":"review", "prompt":"Tidy the notes", "message":MESSAGE,
        "agent":agent})
}

/// An absolute path on this system.
fn program(name: &str) -> String {
    let root = if cfg!(windows) { "C:\\" } else { "/" };
    format!("{root}{name}")
}

fn example() -> Value {
    json!({"id":"example-1", "kind":"acp", "name":"Example agent",
        "program":program("example-agent"), "command":["example-agent", "--stdio"]})
}

fn known(kind: &str, name: &str) -> Value {
    json!({"id":kind, "kind":kind, "name":name, "program":program(kind)})
}

/// What an Axio from before format 2 checks before it takes a folder, and
/// what `axio runs` calls known.
fn earlier_takes(about: &Value) -> bool {
    about["format"] == 1
}

#[test]
fn the_saved_mode_has_its_original_meaning() {
    for (name, mode) in [
        ("read", Mode::Read),
        ("review", Mode::Review),
        ("alone", Mode::Alone),
    ] {
        let data = Data::new();
        data.turn("one", &json!({"format":1, "mode":name, "prompt":"Look"}));
        assert_eq!(Run::open(&data.0, "one").unwrap().mode(), mode, "{name}");
    }
}

#[test]
fn a_turn_of_another_agent_is_for_its_own_process_only() {
    let data = Data::new();
    let theirs = about(example());
    let dir = data.turn("theirs", &theirs);
    assert!(!earlier_takes(&theirs));
    let refused = Run::open(&data.0, "theirs").err().unwrap().to_string();
    assert!(refused.contains("Example agent"), "{refused}");
    assert!(!dir.join("lock").exists(), "a refused folder stays unused");

    let own = json!({"format":1, "mode":"read", "prompt":"Look"});
    let dir = data.turn("own", &own);
    assert!(earlier_takes(&own));
    assert!(Run::open_for_agent(&data.0, "own").is_err());
    assert!(!dir.join("lock").exists());
    assert_eq!(Run::open(&data.0, "own").unwrap().prompt(), "Look");

    let (run, agent) = Run::open_for_agent(&data.0, "theirs").unwrap();
    assert_eq!((run.mode(), run.prompt()), (Mode::Review, "Tidy the notes"));
    assert_eq!(run.message(), MESSAGE);
    assert_eq!(
        (agent.id.as_str(), agent.kind.as_str()),
        ("example-1", "acp")
    );
    assert_eq!(agent.program, PathBuf::from(program("example-agent")));
    assert_eq!(agent.name, "Example agent");
    assert_eq!(agent.command, ["example-agent", "--stdio"]);
    assert_eq!((agent.model, agent.effort, agent.anew), (None, None, false));
    assert!(Run::open_for_agent(&data.0, "theirs").is_err(), "it ran");
}

#[test]
fn the_choices_for_a_known_agent_are_read() {
    let data = Data::new();
    let mut chosen = known("claude", "Claude Code");
    chosen["model"] = "opus[1m]".into();
    chosen["effort"] = "high".into();
    chosen["anew"] = true.into();
    let mut sent = about(chosen);
    sent["session"] = "chat-1".into();
    data.turn("known", &sent);
    let (run, agent) = Run::open_for_agent(&data.0, "known").unwrap();
    assert_eq!(run.session(), Some("chat-1"));
    assert_eq!(agent.model.as_deref(), Some("opus[1m]"));
    assert_eq!(agent.effort.as_deref(), Some("high"));
    assert!(agent.anew && agent.command.is_empty());
}

#[test]
fn an_agent_that_is_not_described_exactly_is_refused() {
    let data = Data::new();
    let with = |key: &str, value: Value| {
        let mut agent = example();
        agent[key] = value;
        agent
    };
    let codex = known("codex", "Codex");
    let mut commanded = codex.clone();
    commanded["command"] = json!(["other-program"]);
    let mut turns: Vec<Value> = [
        json!(null),
        json!("claude"),
        json!({}),
        with("command", json!(null)),
        with("kind", json!("example")),
        commanded,
        with("id", json!(null)),
        with("id", json!("")),
        with("id", json!("../example")),
        // One the user added cannot pass for one that Axio knows, nor the
        // other way round.
        with("id", json!("claude")),
        known("claude", "Claude Code")
            .as_object()
            .map(|agent| {
                let mut agent = agent.clone();
                agent.insert("id".into(), json!("example-1"));
                Value::from(agent)
            })
            .unwrap(),
        with("program", json!(null)),
        with("program", json!("example-agent")),
        with("program", json!("./example-agent")),
        with("name", json!("")),
        with("name", json!("a\u{1b}[2J")),
        with("name", json!("x".repeat(101))),
        with("command", json!([])),
        with("command", json!([""])),
        with("command", json!("example-agent --stdio")),
        with("command", json!(["example-agent", 1])),
        with("command", json!(["example-agent\u{0}"])),
        with("command", json!(vec!["x"; 65])),
        with("model", json!("--resume")),
        with("model", json!("")),
        with("model", json!("a\nb")),
        with("model", json!(3)),
        with("model", json!("a b")),
        with("model", json!("%PATH%")),
        with("effort", json!("high&x")),
        with("effort", json!("-x")),
        with("anew", json!("yes")),
    ]
    .map(about)
    .into();
    let mut searching = about(example());
    searching["web_search"] = false.into();
    turns.push(searching);
    for message in [
        json!(null),
        json!(""),
        json!("message-1"),
        json!("0b8f7a52-3c1d-4e6f-8a90-1b2c3d4e5f6"),
        json!("0b8f7a52-3c1d-4e6f-8a90-1b2c3d4e5fg0"),
    ] {
        let mut sent = about(example());
        sent["message"] = message;
        turns.push(sent);
    }
    // An earlier Axio would run this prompt with its own model.
    let mut mixed = about(example());
    mixed["format"] = 1.into();
    turns.push(mixed.clone());
    for (number, sent) in turns.iter().enumerate() {
        let id = format!("odd-{number}");
        let dir = data.turn(&id, sent);
        assert!(Run::open_for_agent(&data.0, &id).is_err(), "{sent}");
        assert!(!dir.join("lock").exists(), "{sent}");
    }
    data.turn("mixed", &mixed);
    assert!(Run::open(&data.0, "mixed").is_err());
    data.turn("codex", &about(codex));
    assert!(Run::open_for_agent(&data.0, "codex").is_ok());
}

#[test]
fn turns_are_listed_with_their_agent_and_an_odd_one_is_not_known() {
    let data = Data::new();
    data.turn(
        "a-own",
        &json!({"format":1, "mode":"read", "prompt":"Look"}),
    );
    data.turn("b-theirs", &about(example()));
    data.turn("c-odd", &about(json!({"kind":"acp"})));
    data.turn(
        "d-newer",
        &json!({"format":3, "mode":"read", "prompt":"Look"}),
    );
    let mut needing = about(example());
    needing["needs"] = json!(["something-new"]);
    data.turn("e-needing", &needing);
    let found: Vec<_> = all(&data.0)
        .unwrap()
        .into_iter()
        .map(|turn| (turn.id, turn.sent.unwrap()))
        .map(|(id, sent)| (id, sent.known, sent.agent))
        .collect();
    let name = Some("Example agent".to_owned());
    assert_eq!(
        found,
        [
            ("a-own".to_owned(), true, None),
            ("b-theirs".to_owned(), true, name),
            ("c-odd".to_owned(), false, None),
            ("d-newer".to_owned(), false, None),
            ("e-needing".to_owned(), false, None),
        ]
    );
}

/// Whoever does not know what a folder needs may name the turn and stop it.
#[test]
fn a_turn_that_needs_something_unknown_is_not_taken() {
    let data = Data::new();
    let own = json!({"format":1, "mode":"read", "prompt":"Look"});
    for (number, needs, taken) in [
        (1, json!([]), true),
        (2, json!(["something-new"]), false),
        (3, json!("something-new"), false),
        (4, json!([1]), false),
    ] {
        for (kind, mut sent) in [("own", own.clone()), ("theirs", about(example()))] {
            sent["needs"] = needs.clone();
            let id = format!("{kind}-{number}");
            let dir = data.turn(&id, &sent);
            let opened = match kind {
                "own" => Run::open(&data.0, &id).is_ok(),
                _ => Run::open_for_agent(&data.0, &id).is_ok(),
            };
            assert_eq!(opened, taken, "{sent}");
            assert_eq!(dir.join("lock").exists(), taken, "{sent}");
        }
    }
}

/// Reading pictures can take a while, and a window that attaches meanwhile
/// must not take the turn for dead.
#[test]
fn the_lock_is_taken_before_anything_slow() {
    let data = Data::new();
    let mut sent = about(example());
    sent["pictures"] = json!([{"sha256":"00"}]);
    let dir = data.turn("pictured", &sent);
    assert!(Run::open_for_agent(&data.0, "pictured").is_err());
    assert!(fs::metadata(dir.join("lock")).unwrap().len() > 0);
}

#[test]
fn a_word_for_a_working_agent_is_read_once_it_is_whole() {
    let data = Data::new();
    let dir = data.turn("steered", &about(example()));
    let (run, _) = Run::open_for_agent(&data.0, "steered").unwrap();
    assert!(matches!(run.steer(1), Ok(None)));
    let word = |number: u64, text: &str| json!({"steer":number, "message":MESSAGE, "text":text});
    put(
        &dir.join("steer-1"),
        &format!("{}\n", word(1, "Keep the\nheadings")),
    );
    let read = run.steer(1).unwrap().unwrap();
    assert_eq!(read.text, "Keep the\nheadings");
    assert_eq!(read.message, MESSAGE);
    let with = |key: &str, value: Value| {
        let mut word = word(2, "One");
        word[key] = value;
        format!("{word}\n")
    };
    for text in [
        word(2, "No line end").to_string(),
        format!("{}\n", word(1, "Another number")),
        with("text", json!(" ")),
        with("text", json!(3)),
        with("more", json!(1)),
        with("message", json!(null)),
        with("message", json!("message-1")),
        "not json\n".to_owned(),
    ] {
        put(&dir.join("steer-2"), &text);
        assert_eq!(kind(&run, 2), io::ErrorKind::InvalidInput, "{text}");
    }
}

/// A reader goes on to the next word only after one that is no good itself.
#[test]
#[cfg(unix)]
fn a_word_that_cannot_be_used_is_told_from_a_folder_that_cannot_be_read() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |path: &Path, mode: u32| {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    };
    let data = Data::new();
    let dir = data.turn("steered", &about(example()));
    let (run, _) = Run::open_for_agent(&data.0, "steered").unwrap();
    let word = json!({"steer":1, "message":MESSAGE, "text":"One"});
    put(&dir.join("steer-1"), &format!("{word}\n"));
    mode(&dir.join("steer-1"), 0o666);
    std::os::unix::fs::symlink("steer-1", dir.join("steer-2")).unwrap();
    for number in [1, 2] {
        assert_eq!(kind(&run, number), io::ErrorKind::InvalidInput, "{number}");
    }
    mode(&dir, 0);
    let unreadable = [1, 2, 3].map(|number| kind(&run, number));
    mode(&dir, 0o700);
    assert_eq!(unreadable, [io::ErrorKind::PermissionDenied; 3]);
}

fn kind(run: &Run, number: u64) -> io::ErrorKind {
    run.steer(number).expect_err("an error").kind()
}

/// Between a look at who is there and the note of what was allowed, a window
/// can come, so both happen under the lock that a window has to wait for.
#[test]
fn a_turn_allows_only_while_it_has_the_place_of_the_window() {
    let data = Data::new();
    let mut sent = about(example());
    sent["mode"] = "alone".into();
    let dir = data.turn("alone", &sent);
    let (run, _) = Run::open_for_agent(&data.0, "alone").unwrap();
    let allowed = |request: u64| {
        let allowed = run.allow(request).unwrap();
        assert_eq!(dir.join(format!("answer-{request}")).exists(), allowed);
        allowed
    };
    assert!(!allowed(1), "nobody chose that");
    put(&dir.join("keep"), "{\"seen\":1}\n");
    assert!(!allowed(1), "a window had shown it");
    put(&dir.join("desktop"), "");
    let window = File::open(dir.join("desktop")).unwrap();
    window.lock_shared().unwrap();
    assert!(!allowed(2), "a window is there");
    drop(window);
    assert!(allowed(2));
    assert!(!run.allow(2).unwrap(), "it has its answer");
    // The window is let in again.
    let window = File::open(dir.join("desktop")).unwrap();
    assert!(window.try_lock_shared().is_ok());
}

#[test]
fn a_stop_that_is_there_leaves_no_yes_and_no_note_of_one() {
    let data = Data::new();
    let mut sent = about(example());
    sent["mode"] = "alone".into();
    let dir = data.turn("alone", &sent);
    let (run, _) = Run::open_for_agent(&data.0, "alone").unwrap();
    put(&dir.join("keep"), "{\"seen\":0}\n");
    put(&dir.join("answer-1"), "{\"request\":1,\"allow\":true}\n");
    assert!(run.answer(1, 64).unwrap().is_some());
    assert!(run.allow(2).unwrap());
    put(&dir.join("stop"), "");
    assert_eq!(run.answer(1, 64).unwrap(), None);
    let written = || panic!("it wrote a yes");
    assert!(!run.allow_and(3, written).unwrap());
    // One that comes while the turn writes its own yes takes that back.
    fs::remove_file(dir.join("stop")).unwrap();
    let stop = || {
        assert!(dir.join("answer-4").exists());
        put(&dir.join("stop"), "");
    };
    assert!(!run.allow_and(4, stop).unwrap());
    assert!(!dir.join("answer-4").exists());
}

/// While a window has its place, the turn answers nothing, so what the window
/// sees then does not change under it.
#[test]
fn a_window_that_comes_waits_until_the_answer_is_written() {
    let data = Data::new();
    let mut sent = about(example());
    sent["mode"] = "alone".into();
    let dir = data.turn("alone", &sent);
    let (run, _) = Run::open_for_agent(&data.0, "alone").unwrap();
    put(&dir.join("keep"), "{\"seen\":0}\n");
    put(&dir.join("desktop"), "");
    let now = AtomicUsize::new(1);
    let last = 200;
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while now.load(Ordering::SeqCst) <= last {
                let window = File::open(dir.join("desktop")).unwrap();
                window.lock_shared().unwrap();
                let request = now.load(Ordering::SeqCst) as u64;
                let seen = run.answer(request, 64).unwrap();
                std::thread::sleep(std::time::Duration::from_micros(200));
                assert_eq!(run.answer(request, 64).unwrap(), seen, "{request}");
            }
        });
        for request in 1..=last {
            while !run.allow(request as u64).unwrap() {}
            now.store(request + 1, Ordering::SeqCst);
        }
    });
}

#[test]
fn a_window_that_cannot_be_looked_for_counts_as_gone_and_allows_nothing() {
    let data = Data::new();
    let mut sent = about(example());
    sent["mode"] = "alone".into();
    let dir = data.turn("alone", &sent);
    let (run, _) = Run::open_for_agent(&data.0, "alone").unwrap();
    make(&dir.join("desktop"));
    assert!(run.abandoned());
    put(&dir.join("keep"), "{\"seen\":0}\n");
    assert!(!run.allow(1).unwrap());
}

#[test]
fn a_turn_is_abandoned_when_no_window_follows_it_and_none_left_word() {
    let data = Data::new();
    let mut sent = about(example());
    sent["mode"] = "alone".into();
    let dir = data.turn("alone", &sent);
    let (run, _) = Run::open_for_agent(&data.0, "alone").unwrap();
    assert!(run.abandoned(), "none ever came");
    let window = File::open(dir.join("desktop")).unwrap();
    window.lock_shared().unwrap();
    assert!(!run.abandoned(), "one is there");
    drop(window);
    assert!(run.abandoned(), "it went without a word");
    put(&dir.join("keep"), "{\"seen\":0}\n");
    assert!(!run.abandoned(), "the user let it work on");
    put(&dir.join("keep"), "{\"seen\":0}");
    assert!(run.abandoned(), "nobody can tell what they chose");
    put(&dir.join("stop"), "");
    assert!(!run.abandoned(), "the user stopped it");
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_lock_that_cannot_be_tried_says_nothing_about_its_turn() {
    // Neither system locks these.
    #[cfg(target_os = "linux")]
    let odd = {
        use std::os::unix::fs::OpenOptionsExt;
        let mut options = fs::OpenOptions::new();
        options.read(true).custom_flags(libc::O_PATH);
        options.open("/").unwrap()
    };
    #[cfg(target_os = "macos")]
    let odd = File::from(std::os::fd::OwnedFd::from(io::pipe().unwrap().0));
    let turn = Seen {
        id: "one".into(),
        sent: None,
        dir: PathBuf::new(),
    };
    assert_eq!(turn.held(&odd), State::Unknown);
}

#[test]
fn answer_and_stop_use_the_shared_file_names() {
    use axio_protocol::folder::{ANSWER_PREFIX, STOP};
    let data = Data::new();
    let dir = data.turn("one", &about(example()));
    let (run, _) = Run::open_for_agent(&data.0, "one").unwrap();
    put(&dir.join(format!("{ANSWER_PREFIX}7")), "reply");
    assert_eq!(run.answer(7, 64).unwrap().unwrap(), b"reply");
    all(&data.0).unwrap()[0].stop().unwrap();
    assert!(dir.join(STOP).is_file());
}
