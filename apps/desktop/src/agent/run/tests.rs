use super::super::tests::{end_engines, left_behind, whole_turn};
use super::super::{Agent, Mode, tests::harbour as who};
#[cfg(unix)]
use super::left::WEEK;
use super::*;
use crate::project::fixture;
use axio_protocol::folder::START;
use serde_json::json;
#[cfg(unix)]
use std::process::Command;
use std::{
    fs::TryLockError,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Instant, UNIX_EPOCH},
};

fn about(mode: Mode) -> About {
    About {
        mode,
        prompt: "check\nthe build".into(),
        shown: Vec::new(),
        project: "sample".into(),
        session: None,
        used: "Sample model".into(),
        started: SystemTime::now(),
        web_search: false,
        agent: None,
        known: true,
    }
}

fn made(data: &Path) -> Run {
    Run::create(data, &about(Mode::Review), &[]).unwrap().0
}

// An agent that works alone ends when no window has this lock, and its
// process starts only once the folder is made.
#[test]
fn the_window_is_there_before_the_turn_can_start() {
    let data = fixture();
    let run = made(&data);
    let place = disk::read(&run.file("desktop")).unwrap();
    assert!(matches!(place.try_lock(), Err(TryLockError::WouldBlock)));
}

fn turns(data: &Path) -> Vec<PathBuf> {
    fs::read_dir(data.join("runs"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect()
}

#[test]
fn a_turns_pictures_wait_in_its_folder_and_go_with_it() {
    use crate::pictures::sample;
    let data = fixture();
    let pictures = [sample(8), sample(6)];
    let mut run = Run::create(&data, &about(Mode::Review), &pictures)
        .unwrap()
        .0;
    for (number, picture) in [(1, &pictures[0]), (2, &pictures[1])] {
        let path = run.file(&format!("picture-{number}"));
        assert_eq!(fs::read(&path).unwrap(), &*picture.bytes);
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            assert_eq!(path.metadata().unwrap().mode() & 0o777, 0o600);
        }
    }
    let (mut second, about, _) = Run::attach(run.dir()).unwrap();
    assert_eq!(about.shown, [(8, 4), (6, 4)]);
    run.remove();
    second.remove();
    assert!(turns(&data).is_empty());
}

#[test]
fn a_turns_folder_is_private_and_says_what_was_asked() {
    let data = fixture();
    let run = made(&data);
    let (_second, about, _) = Run::attach(run.dir()).unwrap();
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
        assert!(Run::create(&data, &about, &[]).is_err());
    }
}

#[test]
#[cfg(unix)]
fn a_data_folder_that_is_a_link_is_used_and_a_link_below_it_is_not() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let (place, data) = (fixture(), fixture());
    let link = place.join("linked");
    symlink(&*data, &link).unwrap();
    let mut run = Run::create(&link, &about(Mode::Review), &[]).unwrap().0;
    let made = data.join("runs").join(run.id());
    assert!(made.join("about").exists());
    run.leave();
    let found = left(&link).unwrap();
    assert_eq!(found.len(), 1);
    assert!(Run::attach(&found[0]).is_ok());
    // The folder it leads to has to be the user's own.
    fs::set_permissions(&*data, fs::Permissions::from_mode(0o770)).unwrap();
    for refused in [
        Run::create(&link, &about(Mode::Review), &[]).err(),
        left(&link).err(),
    ] {
        assert!(refused.unwrap().to_string().contains("Other users"));
    }
    fs::set_permissions(&*data, fs::Permissions::from_mode(0o700)).unwrap();
    // Nothing below it may be a link, wherever that leads.
    fs::rename(data.join("runs"), place.join("runs")).unwrap();
    symlink(place.join("runs"), data.join("runs")).unwrap();
    for refused in [
        Run::create(&link, &about(Mode::Review), &[]).err(),
        left(&link).err(),
    ] {
        let said = refused.unwrap().to_string();
        assert!(said.contains("is a link or not a folder"), "{said}");
    }
}

#[test]
fn a_turn_of_axios_own_is_written_as_it_always_was() {
    let mut own = about(Mode::Review);
    own.started = UNIX_EPOCH + Duration::from_millis(7);
    assert_eq!(
        own.write(&[]).to_string(),
        r#"{"format":1,"mode":"review","prompt":"check\nthe build","pictures":[],"web_search":false,"project":"sample","session":null,"used":"Sample model","started":7}"#
    );
}

#[test]
fn a_turn_of_another_agent_has_a_format_of_its_own_and_comes_back_whole() {
    let data = fixture();
    let mut sent = about(Mode::Review);
    sent.agent = Some(who());
    let mut run = Run::create(&data, &sent, &[]).unwrap().0;
    let text = fs::read_to_string(run.file("about")).unwrap();
    let written: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(written["format"], 2);
    assert_eq!(written["message"], who().message.as_str());
    assert_eq!(
        written["agent"],
        json!({"id":"harbour-1","kind":"acp","name":"Harbour","program":"/opt/harbour/bin/harbour","command":["harbour","--stdio"],"model":"large"})
    );
    assert!(written.get("web_search").is_none());
    run.leave();
    assert_eq!(left(&data).unwrap(), [run.dir()]);
    let (_, back, _) = Run::attach(run.dir()).unwrap();
    assert!(back.known && back.agent == Some(who()));

    // Both kinds of turn lie side by side.
    let mut own = made(&data);
    own.leave();
    let dirs = left(&data).unwrap();
    let formats = dirs.iter().map(|dir| {
        let (mut run, about, _) = Run::attach(dir).unwrap();
        run.leave();
        assert!(about.known);
        about.agent.is_some()
    });
    let mut formats: Vec<_> = formats.collect();
    formats.sort();
    assert_eq!(formats, [false, true]);
}

#[test]
fn a_turn_that_asks_for_more_than_this_version_knows_is_only_named() {
    let about = |format: u64, more: Value| {
        let mut about = json!({"format":format,"mode":"review","prompt":"go","project":"p","message":"m","agent":who().write()});
        for (key, value) in more.as_object().unwrap() {
            about[key] = value.clone();
        }
        About::read(about.to_string().as_bytes()).unwrap()
    };
    for format in [1, 2] {
        assert!(about(format, json!({})).known);
        assert!(about(format, json!({"needs":[]})).known);
        for needs in [json!(["tides"]), json!("tides"), json!({}), json!([1])] {
            assert!(!about(format, json!({"needs":needs})).known, "{needs}");
        }
    }
    // A damaged agent is none that this version could show.
    for agent in [
        json!(null),
        json!([]),
        json!({"id":"x"}),
        json!({"name":"\u{202e}"}),
    ] {
        assert!(!about(2, json!({"agent":agent})).known, "{agent}");
    }
    let odd = json!({"id":"x","kind":"acp","name":"Har\nbour\u{202e}","program":"/x"});
    assert_eq!(
        about(2, json!({"agent":odd})).agent.unwrap().name,
        "Har bour"
    );
    // Nobody takes a turn of Axio's own for one of another agent.
    assert!(about(1, json!({})).agent.is_none());
}

#[test]
fn a_word_to_the_agent_gets_the_next_number_and_is_never_replaced() {
    let data = fixture();
    let run = made(&data);
    assert_eq!(run.steer("m-1", "Use\nmake").unwrap(), 1);
    fs::write(run.file("steer-2"), "taken").unwrap();
    assert_eq!(run.steer("m-2", "Then stop").unwrap(), 3);
    let first = fs::read(run.file("steer-1")).unwrap();
    assert!(first.ends_with(b"\n"));
    assert_eq!(
        serde_json::from_slice::<Value>(&first).unwrap(),
        json!({"steer":1,"message":"m-1","text":"Use\nmake"})
    );
    assert_eq!(run.steered(1).as_deref(), Some("Use\nmake"));
    assert_eq!(run.steered(3).as_deref(), Some("Then stop"));
    assert!(run.steered(2).is_none() && run.steered(4).is_none());
    let names = fs::read_dir(run.dir()).unwrap();
    let steers = names.filter(|e| {
        e.as_ref()
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("steer")
    });
    assert_eq!(steers.count(), 3, "a draft stayed");
}

#[test]
fn a_turn_from_another_version_is_read_or_named_and_left_alone() {
    let data = fixture();
    let run = made(&data);
    let read = |text: &str| {
        fs::write(run.file("about"), text).unwrap();
        Run::attach(run.dir())
    };
    // The first version of this format may say less, and a later one more.
    for text in [
        r#"{"format":1,"mode":"read","prompt":"go","project":"p"}"#,
        r#"{"format":1,"mode":"read","prompt":"go","project":"p","later":[1]}"#,
    ] {
        let (_, about, _) = read(text).unwrap();
        assert!(about.known && about.mode == Mode::ReadOnly && about.prompt == "go");
    }
    for text in [
        r#"{"format":2,"mode":"read","prompt":"go","project":"p"}"#,
        r#"{"format":"1","mode":"read","prompt":"go","project":"p"}"#,
        r#"{"mode":"later","project":"p"}"#,
    ] {
        fs::write(run.file("keep"), choice(0)).unwrap();
        let (mut other, about, _) = read(text).unwrap();
        assert!(!about.known && about.project == Path::new("p"), "{text}");
        // What it finds there may mean something else, so it stays.
        other.keep(7).unwrap();
        other.leave();
        assert_eq!(fs::read_to_string(run.file("keep")).unwrap(), choice(0));
    }
    for text in [
        "",
        "[]",
        r#"{"format":1,"mode":"new","prompt":"go","project":"p"}"#,
        r#"{"format":1,"mode":"read","project":"p"}"#,
        r#"{"format":2,"mode":"read"}"#,
    ] {
        assert!(read(text).is_err(), "{text}");
    }
}

#[test]
fn only_the_users_choice_says_that_a_turn_may_work_on() {
    let data = fixture();
    let mut run = made(&data);
    // The app is gone, and nobody was asked.
    run.leave();
    assert!(!run.file("keep").exists());
    let (mut next, _, kept) = Run::attach(run.dir()).unwrap();
    assert_eq!(kept, None);
    next.keep(3).unwrap();
    assert_eq!(
        fs::read_to_string(next.file("keep")).unwrap(),
        "{\"seen\":3}\n"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        assert_eq!(next.file("keep").metadata().unwrap().mode() & 0o777, 0o600);
    }
    // A second question on the way out replaces the first answer to it.
    next.keep(4).unwrap();
    next.leave();
    let free = disk::read(&run.file("desktop")).unwrap();
    free.try_lock().unwrap();
    free.unlock().unwrap();
    // Following the turn again ends the choice.
    let (again, _, kept) = Run::attach(run.dir()).unwrap();
    assert_eq!(kept, Some(4));
    assert!(!again.file("keep").exists());
    drop(again);
    assert_eq!(Run::attach(run.dir()).unwrap().2, None);
    // Staying open after all takes it back.
    let (stays, ..) = Run::attach(run.dir()).unwrap();
    stays.keep(0).unwrap();
    stays.forget_choice().unwrap();
    assert!(!stays.file("keep").exists());
    for damaged in ["", "{}\n", "{\"seen\":0}", "{\"seen\":00}\n", "seen\n"] {
        fs::write(run.file("keep"), damaged).unwrap();
        let (_, _, kept) = Run::attach(run.dir()).unwrap();
        assert_eq!(kept, None, "{damaged:?}");
        assert!(!run.file("keep").exists());
    }
}

#[test]
fn a_window_that_closes_does_not_choose_for_one_that_stays() {
    let data = fixture();
    let mut run = made(&data);
    let (mut other, ..) = Run::attach(run.dir()).unwrap();
    run.keep(0).unwrap();
    run.leave();
    assert!(!other.file("keep").exists());
    other.keep(0).unwrap();
    other.leave();
    assert!(other.file("keep").exists());
}

fn sent(data: &Path, ago: Duration) -> Run {
    let mut about = about(Mode::Alone);
    about.started -= ago;
    Run::create(data, &about, &[]).unwrap().0
}

#[test]
fn a_turn_whose_engine_never_started_does_not_look_busy_for_ever() {
    let data = fixture();
    let mut old = sent(&data, START + Duration::from_secs(1));
    old.leave();
    let mut agent = Agent::default();
    agent.attach(old.dir()).unwrap();
    finish(&mut agent);
    assert_eq!(agent.last().status, "Could not start");

    let mut young = sent(&data, Duration::ZERO);
    young.leave();
    agent.attach(young.dir()).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    agent.pump();
    assert!(agent.running());
    // The app that sends a turn sees for itself whether its engine lives.
    let dir = old.dir();
    assert_eq!(Lock::of(dir, None).state(), State::Starting);
    agent.leave();
}

#[test]
fn a_turn_that_cannot_be_read_is_only_stopped_by_the_user() {
    let started = json!({"type":"turn.started","session":"local-one","version":1});
    let later = json!({"type":"turn.started","session":"local-one","version":2});
    let odd = json!({"type":"item.completed","item":{"type":"message"}});
    for (format, record) in [
        (2, String::new()),
        (1, format!("{later}\n")),
        (1, format!("{started}\n{odd}\n{started}\n")),
        (1, format!("{started}\n[\n")),
    ] {
        let data = fixture();
        let run = made(&data);
        let mut text: Value =
            serde_json::from_slice(&fs::read(run.file("about")).unwrap()).unwrap();
        text["format"] = format.into();
        fs::write(run.file("about"), text.to_string()).unwrap();
        fs::write(run.file("record"), record).unwrap();
        let mut held = disk::create(&run.file("lock")).unwrap();
        held.lock().unwrap();
        held.write_all(b"held\n").unwrap();

        let mut agent = Agent::default();
        agent.attach(run.dir()).unwrap();
        wait(&mut agent, "the engine's events", |a| {
            a.last().status == super::super::UNREADABLE
        });
        for _ in 0..10 {
            std::thread::sleep(Duration::from_millis(20));
            agent.pump();
        }
        assert!(agent.running() && agent.pending_review().is_none());
        assert!(!run.file("stop").exists(), "a newer app stopped a turn");
        let id = agent.target().unwrap();
        assert!(agent.stop_target(id).unwrap());
        assert!(run.file("stop").exists());
        held.unlock().unwrap();
        finish(&mut agent);
        assert_eq!(agent.last().status, "Stopped");
    }
}

#[test]
fn a_launch_finds_only_turns_that_no_window_follows() {
    let data = fixture();
    assert!(left(&data).unwrap().is_empty(), "nothing was ever sent");
    let mut first = made(&data);
    std::thread::sleep(Duration::from_millis(3));
    let mut second = made(&data);
    let followed = made(&data);
    for name in [
        "notes",
        "0123456789ab-short",
        "0123456789xy-0123456789abcdef",
    ] {
        make(&data.join("runs").join(name)).unwrap();
    }
    second.leave();
    first.leave();
    assert_eq!(
        left(&data).unwrap(),
        [first.dir().to_owned(), second.dir().to_owned()]
    );
    // It is still there for the window that follows it.
    assert!(followed.file("record").exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let open = fs::Permissions::from_mode(0o770);
        fs::set_permissions(data.join("runs"), open).unwrap();
        assert!(left(&data).is_err(), "someone else can write there");
    }
}

// Directory times can only be set this way on Unix.
#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_read_stays_a_week_and_an_unsent_one_a_minute() {
    let data = fixture();
    let aged = |dir: &Path, age: Duration| {
        let dir = File::open(dir).unwrap();
        dir.set_modified(SystemTime::now() - age).unwrap();
    };
    let found = || left(&data).unwrap().len();
    let day = Duration::from_secs(24 * 60 * 60);
    for (about, record, known) in [
        ("[]", true, false),
        (r#"{"format":2,"project":"p"}"#, true, true),
        (r#"{"format":2,"project":"p"}"#, false, true),
    ] {
        let mut run = made(&data);
        run.leave();
        fs::write(run.file("about"), about).unwrap();
        if !record {
            fs::remove_file(run.file("record")).unwrap();
        }
        aged(run.dir(), 6 * day);
        assert_eq!(found(), 1);
        assert_eq!(Run::attach(run.dir()).is_ok(), known);
        // Its own version may still show it, so reading its end keeps it.
        let mut other = Agent::default();
        if other.attach(run.dir()).is_ok() {
            fs::write(run.file("lock"), "held\n").unwrap();
            finish(&mut other);
            assert_eq!(other.last().status, super::super::UNREADABLE);
            assert_eq!(other.last().label(), "Unknown");
        }
        let engine = File::create(run.file("lock")).unwrap();
        engine.lock().unwrap();
        aged(run.dir(), 8 * day);
        assert_eq!(found(), 1, "its engine is at work");
        engine.unlock().unwrap();
        assert_eq!(found(), 0);
        assert!(!run.dir().exists());
    }
    // Axio did not make this one, so it is never Axio's to delete.
    let other = data.join("runs/notes");
    make(&other).unwrap();
    aged(&other, 8 * day);
    assert_eq!(found(), 0);
    assert!(other.exists());
    // The app ended in the middle of making it, so no engine ever started.
    let mut unsent = made(&data);
    unsent.leave();
    fs::remove_file(unsent.file("record")).unwrap();
    assert_eq!(found(), 0);
    assert!(unsent.dir().exists(), "another window may be making it");
    aged(unsent.dir(), START + Duration::from_secs(1));
    assert_eq!(found(), 0);
    assert!(!unsent.dir().exists());
    // One that this version can read is listed however old it is.
    let mut old = made(&data);
    old.leave();
    aged(old.dir(), 30 * day);
    assert_eq!(found(), 1);
}

#[cfg(unix)]
#[test]
fn a_turn_whose_folder_was_damaged_can_still_be_answered_and_stopped() {
    let ask = |n: u64| json!({"type":"desktop.review","request":n,"tool":"shell","path":"","preview":"make"});
    let started = json!({"type":"turn.started","session":"bay","version":1});
    for damage in ["missing", "link", "folder", "choice"] {
        let data = fixture();
        let mut run = made(&data);
        run.leave();
        let file = run.file("desktop");
        if damage != "choice" {
            fs::remove_file(&file).unwrap();
        }
        match damage {
            "choice" => fs::create_dir_all(run.file("keep").join("inside")).unwrap(),
            "link" => std::os::unix::fs::symlink(data.join("README.md"), &file).unwrap(),
            "folder" => fs::create_dir_all(file.join("inside")).unwrap(),
            _ => {}
        }
        fs::write(run.file("record"), format!("{started}\n{}\n", ask(1))).unwrap();
        let mut held = disk::create(&run.file("lock")).unwrap();
        held.lock().unwrap();
        held.write_all(b"held\n").unwrap();

        assert_eq!(left(&data).unwrap(), [run.dir().to_owned()], "{damage}");
        let mut agent = Agent::default();
        agent.attach(run.dir()).expect(damage);
        // The engine can tell again that an app is there.
        let seen = disk::read(&file).unwrap();
        assert!(seen.try_lock().is_err(), "{damage}");
        wait(&mut agent, "the question", |a| a.pending_review().is_some());
        let id = agent.target().unwrap();
        agent.show_review(id, 1, true);
        assert!(agent.decide(id, 1, true));
        assert!(run.file("answer-1").exists());
        assert!(agent.stop_target(id).unwrap());
        assert!(run.file("stop").exists());
        held.unlock().unwrap();
        finish(&mut agent);
        assert!(!run.dir().exists(), "{damage}");
        assert_eq!(
            fs::read_to_string(data.join("README.md")).unwrap(),
            "read me"
        );
    }
}

#[test]
fn a_damaged_file_stays_until_there_is_one_to_take_its_place() {
    let data = fixture();
    let path = data.join("desktop");
    fs::write(&path, "damaged").unwrap();
    let full = |_: &Path| Err(io::Error::from(io::ErrorKind::StorageFull));
    assert!(renew(&path, full).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "damaged");
    let files = || fs::read_dir(&*data).unwrap().count();
    let before = files();
    renew(&path, disk::create).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"");
    assert_eq!(files(), before, "a draft was left behind");
}

#[test]
fn an_engine_that_is_just_starting_never_looks_dead() {
    let data = fixture();
    let run = made(&data);
    let path = run.file("lock");
    for _ in 0..1000 {
        let engine = disk::create(&path).unwrap();
        let looks = AtomicBool::new(false);
        std::thread::scope(|scope| {
            // It takes the lock while the app is looking.
            scope.spawn(|| {
                while !looks.load(Ordering::Acquire) || engine.try_lock().is_err() {
                    std::hint::spin_loop();
                }
                (&engine).write_all(b"held\n").unwrap();
            });
            let mut lock = Lock::of(run.dir(), None);
            loop {
                match lock.state() {
                    State::Starting => looks.store(true, Ordering::Release),
                    State::Working => break,
                    state => panic!("a live engine looked {state:?}"),
                }
            }
        });
        engine.unlock().unwrap();
        fs::remove_file(&path).unwrap();
    }
}

#[test]
fn only_a_lock_that_is_held_looks_alive() {
    let data = fixture();
    let run = made(&data);
    let mut lock = Lock::of(run.dir(), None);
    assert_eq!(lock.state(), State::Starting);
    let mut held = disk::create(&run.file("lock")).unwrap();
    assert_eq!(lock.state(), State::Starting);
    held.lock().unwrap();
    held.write_all(b"held\n").unwrap();
    assert_eq!(lock.state(), State::Working);
    assert_eq!(Lock::of(run.dir(), None).state(), State::Working);
    // The engine is gone, however it ended. Closing the file is not enough
    // here, where another test may just be starting a child that holds a copy.
    held.unlock().unwrap();
    assert_eq!(lock.state(), State::Ended);
    assert_eq!(Lock::of(run.dir(), None).state(), State::Ended);
    // Another window read the result and deleted the folder.
    fs::remove_dir_all(run.dir()).unwrap();
    assert_eq!(lock.state(), State::Ended);
}

// A file that the system opens but does not lock.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn lockless() -> File {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let mut options = fs::OpenOptions::new();
        options.read(true).custom_flags(libc::O_PATH);
        options.open("/").unwrap()
    }
    #[cfg(target_os = "macos")]
    File::from(std::os::fd::OwnedFd::from(io::pipe().unwrap().0))
}

// Axio refuses to open the lock while it has a second name. Returns that name.
fn unreadable(dir: &Path) -> PathBuf {
    let other = dir.with_extension("other");
    fs::hard_link(dir.join("lock"), &other).unwrap();
    other
}

#[test]
fn a_lock_that_cannot_be_checked_says_nothing() {
    let data = fixture();
    let run = made(&data);
    fs::write(run.file("lock"), "held\n").unwrap();
    let other = unreadable(run.dir());
    let old = SystemTime::now() - 2 * START;
    let mut lock = Lock::of(run.dir(), Some(old));
    assert_eq!(lock.state(), State::Unknown);
    fs::remove_file(other).unwrap();
    assert_eq!(lock.state(), State::Ended);
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        lock.file = Some(lockless());
        assert_eq!(lock.state(), State::Unknown);
    }
}

// Directory times can only be set this way on Unix.
#[cfg(unix)]
#[test]
fn no_folder_goes_while_its_lock_cannot_be_checked() {
    let data = fixture();
    let aged = |dir: &Path| {
        let dir = File::open(dir).unwrap();
        dir.set_modified(SystemTime::now() - 8 * WEEK).unwrap();
    };
    // One that cannot be followed, and one that looks as if it was never sent.
    for sent in [true, false] {
        let mut run = made(&data);
        run.leave();
        fs::write(run.file("about"), "[]").unwrap();
        fs::write(run.file("lock"), "held\n").unwrap();
        if !sent {
            fs::remove_file(run.file("record")).unwrap();
        }
        let other = unreadable(run.dir());
        aged(run.dir());
        assert_eq!(left(&data).unwrap().len(), usize::from(sent));
        assert!(!expire(run.dir()));
        assert!(run.dir().exists());
        fs::remove_file(other).unwrap();
        aged(run.dir());
        assert!(left(&data).unwrap().is_empty());
        assert!(!run.dir().exists());
    }
}

// Whether a turn was sent decides if its folder may go after a minute.
#[cfg(unix)]
#[test]
fn a_record_that_cannot_be_looked_for_counts_as_sent() {
    let data = fixture();
    let mut run = made(&data);
    run.leave();
    fs::write(run.file("about"), "[]").unwrap();
    fs::remove_file(run.file("record")).unwrap();
    // A link to itself.
    std::os::unix::fs::symlink("record", run.file("record")).unwrap();
    let dir = File::open(run.dir()).unwrap();
    dir.set_modified(SystemTime::now() - 2 * START).unwrap();
    assert_eq!(left(&data).unwrap(), [run.dir().to_owned()]);
}

#[test]
fn a_lock_that_cannot_be_checked_for_a_moment_changes_nothing() {
    let data = fixture();
    let (dir, engine) = left_behind(&data, Some(Mode::Review), None, &whole_turn("bay", "High."));
    let other = unreadable(&dir);
    // An engine that has not begun by now never will.
    let mut about: Value = serde_json::from_slice(&fs::read(dir.join("about")).unwrap()).unwrap();
    about["started"] = 1.into();
    fs::write(dir.join("about"), about.to_string()).unwrap();
    let mut agent = Agent::default();
    agent.attach(&dir).unwrap();
    wait(&mut agent, "the reply", |a| a.last().text == "High.");
    engine.unlock().unwrap();
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(10));
        agent.pump();
    }
    assert!(agent.running(), "{}", agent.last().status);
    assert!(agent.last().cause.is_empty());
    fs::remove_file(other).unwrap();
    finish(&mut agent);
    assert_eq!(agent.last().status, "Complete");
    assert!(!dir.exists());
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_window_that_goes_keeps_the_folder_of_a_turn_it_cannot_check() {
    let data = fixture();
    let start = &whole_turn("bay", "")[..1];
    let (dir, engine) = left_behind(&data, Some(Mode::Review), None, start);
    let mut agent = Agent::default();
    agent.attach(&dir).unwrap();
    let flight = agent.flight.as_mut().unwrap();
    flight.lock.file = Some(lockless());
    // The time an engine has to stop is over.
    flight.stopped = Instant::now().checked_sub(super::super::STOP_GRACE);
    drop(agent);
    assert!(
        dir.join("record").exists(),
        "an engine at work lost its folder"
    );
    assert!(dir.join("stop").exists());
    engine.unlock().unwrap();
}

#[test]
fn a_window_that_goes_waits_until_the_engine_has_stopped() {
    let data = fixture();
    let start = &whole_turn("bay", "")[..1];
    let (dir, engine) = left_behind(&data, Some(Mode::Review), None, start);
    let mut agent = Agent::default();
    agent.attach(&dir).unwrap();
    let (stop, ended) = (dir.join("stop"), Arc::new(AtomicBool::new(false)));
    let ends = ended.clone();
    let engine = std::thread::spawn(move || {
        let end = Instant::now() + Duration::from_secs(10);
        while !stop.exists() {
            assert!(Instant::now() < end, "nobody asked it to stop");
            std::thread::sleep(Duration::from_millis(5));
        }
        // It ends its commands and saves the chat first.
        std::thread::sleep(Duration::from_millis(100));
        ends.store(true, Ordering::Release);
        engine.unlock().unwrap();
    });
    drop(agent);
    assert!(ended.load(Ordering::Acquire), "the window did not wait");
    engine.join().unwrap();

    // One that hangs does not hold the window for ever, and keeps its folder.
    let (dir, engine) = left_behind(&data, Some(Mode::Review), None, start);
    let mut agent = Agent::default();
    agent.attach(&dir).unwrap();
    let grace = Duration::from_millis(100);
    agent.flight.as_mut().unwrap().grace = grace;
    let left = Instant::now();
    drop(agent);
    assert!(left.elapsed() >= grace);
    assert!(dir.join("record").exists() && dir.join("stop").exists());
    end_engines([engine]);
}

#[test]
fn a_turn_that_can_never_be_checked_can_be_left() {
    let data = fixture();
    let call = json!({"type":"tool_call","call_id":"c1","name":"shell","arguments":"{\"command\":\"make\"}"});
    let events = [
        whole_turn("bay", "").swap_remove(0),
        json!({"type":"item.started","id":1,"item":call}),
        json!({"type":"item.completed","id":1,"item":call}),
        json!({"type":"desktop.review","request":1,"call_id":"c1","tool":"shell","path":"","preview":"make"}),
    ];
    let (dir, _engine) = left_behind(&data, Some(Mode::Review), None, &events);
    let other = unreadable(&dir);
    let mut agent = Agent::default();
    agent.attach(&dir).unwrap();
    wait(&mut agent, "the question", |a| a.pending_review().is_some());
    let id = agent.target().unwrap();
    assert!(agent.stop_target(id).unwrap());
    agent.pump();
    assert_eq!(agent.last().status, "Stopping");

    // An error that goes away starts the wait again.
    let flight = |a: &mut Agent| a.flight.as_mut().unwrap().unsure.take();
    assert!(flight(&mut agent).is_some());
    fs::remove_file(&other).unwrap();
    agent.flight.as_mut().unwrap().unsure = Some(Instant::now());
    agent.pump();
    assert!(flight(&mut agent).is_none() && agent.running());

    agent.flight.as_mut().unwrap().lock.file = None;
    unreadable(&dir);
    agent.flight.as_mut().unwrap().unsure = Instant::now().checked_sub(super::super::STOP_GRACE);
    assert!(agent.pump());
    assert!(!agent.running());
    let last = agent.last();
    assert_eq!(last.status, super::super::UNCHECKED);
    assert_eq!(last.label(), "Unknown");
    assert!(
        last.cause.contains("may still be at work"),
        "{}",
        last.cause
    );
    // Another window can still have allowed it.
    assert_eq!(last.tools[0].result, "Outcome unknown");
    assert!(last.notice.contains("may have partly run"));
    // The queue does not go on, and nothing says that it was not sent.
    assert!(!last.finished() && agent.pending_prompt().is_none());
    assert!(dir.join("record").exists());
    // The next launch can look again.
    assert_eq!(left(&data).unwrap(), [dir]);
}

#[test]
fn the_first_answer_counts_and_silence_is_not_one() {
    let data = fixture();
    let run = made(&data);
    let (other, ..) = Run::attach(run.dir()).unwrap();
    let reply = |allow: bool| json!({"request":1,"allow":allow});
    let answered = |n| run.answered(n, axio_protocol::answer::AGENT_LIMIT);
    assert_eq!(answered(1).unwrap(), None);
    assert!(other.answer(1, &reply(false)).unwrap());
    let second = run.answer(1, &reply(true)).unwrap_err();
    assert_eq!(second.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(answered(1).unwrap(), Some(false));
    assert_eq!(answered(2).unwrap(), None);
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
    // The engine allows nothing for what is no answer.
    for (n, damaged) in [
        "",
        "{",
        "{\"request\":2}",
        "{\"request\":9,\"allow\":true}\n",
        "{\"request\":6,\"allow\":true,\"note\":\"go\"}\n",
        "{\"request\":7,\"allow\":\"true\"}\n",
        "{\"request\":8,\"allow\":true}",
    ]
    .iter()
    .enumerate()
    {
        let request = n as u64 + 2;
        fs::write(run.file(&format!("answer-{request}")), damaged).unwrap();
        assert_eq!(answered(request).unwrap(), None, "{damaged}");
    }
    // It may have read what this window cannot.
    fs::create_dir(run.file("answer-9")).unwrap();
    assert!(answered(9).is_err());
    run.stop().unwrap();
    other.stop().unwrap();
    assert!(run.answer(10, &json!({"request":10,"allow":true})).is_err());
    assert!(!run.file("answer-10").exists(), "written after the stop");
}

#[test]
fn the_last_window_to_read_a_turn_deletes_its_folder() {
    let data = fixture();
    let mut run = made(&data);
    let (mut other, ..) = Run::attach(run.dir()).unwrap();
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
        let (run, mut record, _errors) = Run::create(&data, &about(Mode::Review), &[]).unwrap();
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

#[test]
fn a_reason_is_only_named_if_it_is_known() {
    use io::ErrorKind::{NotFound, Other, PermissionDenied, ReadOnlyFilesystem, StorageFull};
    for (kind, names) in [
        (StorageFull, "your disk isn’t full, then press Stop again."),
        (NotFound, "your disk isn’t full, then press Stop again."),
        (Other, "your disk isn’t full, then press Stop again."),
        (
            PermissionDenied,
            "Axio’s data folder, then press Stop again.",
        ),
        (
            ReadOnlyFilesystem,
            "Axio’s data folder, then press Stop again.",
        ),
    ] {
        use super::super::lifetime::{UNSTOPPED, reason};
        let said = reason(&kind.into(), UNSTOPPED);
        assert!(said.ends_with(names), "{kind:?}: {said}");
        assert!(super::super::unheard(said));
    }
    assert!(!super::super::unheard(
        "The request changed. Nothing was approved."
    ));
}

/// Nothing can be written into the folder of a turn that another app started.
#[cfg(unix)]
mod closed_folder {
    use super::super::super::{STOP_GRACE, UNCHECKED, lifetime::UNSENT};
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn set(dir: &Path, mode: u32) {
        fs::set_permissions(dir, fs::Permissions::from_mode(mode)).unwrap();
    }

    fn make() -> Value {
        json!({"type":"desktop.review","request":1,"call_id":"c1","tool":"shell","path":"","preview":"make"})
    }

    fn waiting(data: &Path, mode: Mode) -> (Agent, PathBuf, File) {
        let (dir, engine) = asking(data, mode, &make());
        if mode == Mode::Alone {
            fs::write(dir.join("keep"), choice(0)).unwrap();
        }
        let mut agent = Agent::default();
        agent.attach(&dir).unwrap();
        wait(&mut agent, "the question", |a| a.pending_review().is_some());
        (agent, dir, engine)
    }

    fn goes_on(agent: &Agent, dir: &Path) {
        assert_eq!(agent.last().status, "Needs you");
        assert!(agent.pending_review().is_some(), "the question is gone");
        assert!(!agent.stopped() && agent.target().is_some());
        assert!(!dir.join("stop").exists() && !dir.join("answer-1").exists());
    }

    // What the user has yet to read about it.
    fn news(agent: &mut Agent) -> Option<&'static str> {
        agent.unsaid().then(|| agent.unheard().unwrap())
    }

    fn late(agent: &mut Agent) {
        let flight = agent.flight.as_mut().unwrap();
        flight.stopped = Instant::now().checked_sub(STOP_GRACE);
    }

    #[test]
    fn a_stop_that_could_not_be_written_changes_nothing_and_can_be_tried_again() {
        let data = fixture();
        let (mut agent, dir, engine) = waiting(&data, Mode::Review);
        let id = agent.target().unwrap();
        set(&dir, 0o500);
        for _ in 0..2 {
            agent.stop_target(id).unwrap_err();
            let said = news(&mut agent).unwrap();
            assert!(said.contains("still running") && said.contains("data folder"));
            agent.pump();
            goes_on(&agent, &dir);
        }
        set(&dir, 0o700);
        assert!(agent.stop_target(id).unwrap());
        assert_eq!(agent.last().status, "Stopping");
        assert!(dir.join("stop").exists() && agent.pending_review().is_none());
        end_engines([engine]);
        finish(&mut agent);
        assert_eq!(agent.last().status, "Stopped");
    }

    #[test]
    fn a_turn_that_was_not_told_to_stop_ends_with_its_own_result() {
        for (more, says) in [(0, "Incomplete reply"), (usize::MAX, "Complete")] {
            let data = fixture();
            let mut events = whole_turn("bay", "High tide.");
            let rest = events.split_off(1);
            let (dir, engine) = left_behind(&data, Some(Mode::ReadOnly), None, &events);
            let mut agent = Agent::default();
            agent.attach(&dir).unwrap();
            wait(&mut agent, "the start", |a| a.session.is_some());
            set(&dir, 0o500);
            agent.stop_target(agent.target().unwrap()).unwrap_err();
            set(&dir, 0o700);
            let mut record = File::options()
                .append(true)
                .open(dir.join("record"))
                .unwrap();
            for event in rest.iter().take(more) {
                writeln!(record, "{event}").unwrap();
            }
            end_engines([engine]);
            finish(&mut agent);
            assert_eq!(agent.last().status, says);
            // The user wanted it to stop, so nothing follows by itself.
            assert!(!agent.last().finished());
        }
    }

    #[test]
    fn a_stop_that_is_lost_later_is_not_said_to_be_on_its_way() {
        let data = fixture();
        let (mut agent, dir, engine) = waiting(&data, Mode::Review);
        let id = agent.target().unwrap();
        let stop = dir.join("stop");
        assert!(agent.stop_target(id).unwrap());
        fs::remove_file(&stop).unwrap();
        // The second try can put it back.
        late(&mut agent);
        agent.pump();
        assert!(stop.exists() && agent.unheard().is_none());
        assert_eq!(agent.last().status, "Stopping");

        fs::remove_file(&stop).unwrap();
        set(&dir, 0o500);
        assert!(agent.pump());
        assert!(news(&mut agent).unwrap().contains("still running"));
        goes_on(&agent, &dir);
        agent.pump();
        assert_eq!(news(&mut agent), None, "it says so again and again");
        set(&dir, 0o700);
        assert!(agent.stop_target(id).unwrap() && stop.exists());
        end_engines([engine]);
        finish(&mut agent);
        assert_eq!(agent.last().status, "Stopped");
    }

    #[test]
    fn a_folder_that_cannot_be_read_is_no_stop_on_its_way() {
        let data = fixture();
        let (mut agent, dir, engine) = waiting(&data, Mode::Review);
        let id = agent.target().unwrap();
        assert!(agent.stop_target(id).unwrap());
        fs::remove_file(dir.join("stop")).unwrap();
        // The window has looked at the lock before, so it can still tell.
        agent.flight.as_mut().unwrap().lock.state();
        set(&dir, 0o000);
        late(&mut agent);
        assert!(agent.pump());
        assert!(news(&mut agent).unwrap().contains("still running"));
        set(&dir, 0o700);
        goes_on(&agent, &dir);

        // Once nobody can tell whether it runs either, nobody says that it does.
        assert!(agent.stop_target(id).unwrap());
        fs::remove_file(dir.join("stop")).unwrap();
        set(&dir, 0o000);
        agent.flight.as_mut().unwrap().lock.file = None;
        late(&mut agent);
        assert!(agent.pump());
        assert_eq!(agent.last().status, UNCHECKED);
        assert!(agent.unheard().is_none() && agent.untold() == Some(id));
        set(&dir, 0o700);
        assert!(agent.pump() && dir.join("stop").exists());
        assert_eq!(agent.last().status, "Stopping");
        end_engines([engine]);
        finish(&mut agent);
        assert_eq!(agent.last().status, "Stopped");
    }

    #[test]
    fn a_turn_whose_stop_got_lost_is_not_said_to_have_stopped() {
        for (mode, waited) in [(0o700, false), (0o700, true), (0o500, true)] {
            for closes in [false, true] {
                let data = fixture();
                let (mut agent, dir, engine) = waiting(&data, Mode::Review);
                assert!(agent.stop_target(agent.target().unwrap()).unwrap());
                fs::remove_file(dir.join("stop")).unwrap();
                set(&dir, mode);
                // It dies by itself, with nothing said about a stop.
                end_engines([engine]);
                if waited {
                    late(&mut agent);
                }
                if closes {
                    closes_over(&mut agent);
                }
                finish(&mut agent);
                let case = format!("{mode:o} {waited} {closes}");
                assert_eq!(agent.last().status, "Incomplete reply", "{case}");
                assert!(!agent.last().finished());
            }
        }
    }

    // Closing finds nothing to stop in a turn that has just ended.
    fn closes_over(agent: &mut Agent) {
        let mut chat = crate::project::Chat {
            agent: std::mem::take(agent),
            ..Default::default()
        };
        let stop = crate::closing::Agents::Stop;
        let (end, _) = crate::closing::stop_turns(&mut [&mut chat], &stop);
        *agent = chat.agent;
        assert_eq!(end, crate::closing::End::Closed);
        assert_eq!(agent.unheard(), None);
    }

    #[test]
    fn a_folder_that_cannot_be_read_for_a_moment_loses_no_stop() {
        for waited in [false, true] {
            let data = fixture();
            let (mut agent, dir, engine) = waiting(&data, Mode::Review);
            assert!(agent.stop_target(agent.target().unwrap()).unwrap());
            agent.flight.as_mut().unwrap().lock.state();
            set(&dir, 0);
            if waited {
                late(&mut agent);
                agent.pump();
            } else {
                agent.check_stop();
            }
            assert!(agent.untold().is_some(), "nobody can see the stop");
            set(&dir, 0o700);
            end_engines([engine]);
            finish(&mut agent);
            assert_eq!(agent.last().status, "Stopped", "waited: {waited}");
        }
    }

    #[test]
    fn closing_tells_no_engine_to_stop_that_is_over() {
        let data = fixture();
        let (mut agent, dir, engine) = waiting(&data, Mode::Review);
        set(&dir, 0o500);
        agent.stop_target(agent.target().unwrap()).unwrap_err();
        set(&dir, 0o700);
        end_engines([engine]);
        closes_over(&mut agent);
        assert!(!dir.join("stop").exists());
        assert!(agent.stopped(), "its queue could go on");
        finish(&mut agent);
        assert_eq!(agent.last().status, "Incomplete reply");

        // One whose folder is gone by then.
        let (mut agent, dir, engine) = waiting(&data, Mode::Review);
        assert!(agent.stop_target(agent.target().unwrap()).unwrap());
        agent.flight.as_mut().unwrap().lock.state();
        end_engines([engine]);
        fs::remove_dir_all(&dir).unwrap();
        closes_over(&mut agent);
        assert_eq!(agent.last().status, "Stopping");
    }

    #[test]
    fn an_answer_and_a_stop_that_could_not_be_written_leave_the_question() {
        let data = fixture();
        let (mut agent, dir, engine) = waiting(&data, Mode::Review);
        let id = agent.target().unwrap();
        agent.show_review(id, 1, true);
        set(&dir, 0o500);
        for allow in [true, false] {
            assert!(!agent.decide(id, 1, allow));
            assert_eq!(news(&mut agent), Some(UNSENT[1]));
            goes_on(&agent, &dir);
        }
        set(&dir, 0o700);
        assert!(agent.decide(id, 1, true));
        assert!(dir.join("answer-1").exists() && agent.unheard().is_none());
        end_engines([engine]);

        // Axio itself tries once, and then the user has to.
        let (mut agent, dir, engine) = waiting(&data, Mode::Alone);
        let id = agent.target().unwrap();
        set(&dir, 0o500);
        assert!(!agent.approve_unasked(|_| false));
        assert_eq!(news(&mut agent), Some(UNSENT[1]));
        assert!(!agent.pending_review().unwrap().1.open, "it grew");
        set(&dir, 0o700);
        assert!(!agent.approve_unasked(|_| false) && news(&mut agent).is_none());
        goes_on(&agent, &dir);
        agent.show_review(id, 1, true);
        assert!(agent.decide(id, 1, true) && dir.join("answer-1").exists());
        end_engines([engine]);
    }

    #[test]
    fn an_answer_from_another_window_ends_what_failed_here() {
        for tries in [false, true] {
            let data = fixture();
            let (mut agent, dir, engine) = waiting(&data, Mode::Review);
            let id = agent.target().unwrap();
            agent.show_review(id, 1, true);
            set(&dir, 0o500);
            assert!(!agent.decide(id, 1, true));
            assert_eq!(news(&mut agent), Some(UNSENT[1]));
            set(&dir, 0o700);

            let mut other = Agent::default();
            other.attach(&dir).unwrap();
            wait(&mut other, "the question", |a| a.pending_review().is_some());
            let turn = other.target().unwrap();
            other.show_review(turn, 1, true);
            assert!(other.decide(turn, 1, true));
            // This window tries again, or only looks.
            if tries {
                assert!(!agent.decide(id, 1, true));
            } else {
                assert!(agent.pump());
            }
            assert!(agent.pending_review().is_none());
            assert_eq!(agent.unheard(), None, "tries: {tries}");
            end_engines([engine]);
        }
    }

    #[test]
    fn axio_answers_nothing_by_itself_after_a_stop_that_failed() {
        for alone in [true, false] {
            // The user pressed Stop, or a stop got lost and could not be
            // written again.
            for pressed in [true, false] {
                let data = fixture();
                let mode = if alone { Mode::Alone } else { Mode::Review };
                let (mut agent, dir, engine) = waiting(&data, mode);
                let id = agent.target().unwrap();
                if !alone {
                    agent
                        .allowed
                        .extend(agent.pending_review().unwrap().1.allowed());
                }
                if !pressed {
                    assert!(agent.stop_target(id).unwrap());
                    fs::remove_file(dir.join("stop")).unwrap();
                    late(&mut agent);
                }
                set(&dir, 0o500);
                if pressed {
                    agent.stop_target(id).unwrap_err();
                }
                agent.pump();
                set(&dir, 0o700);

                for n in [1, 2] {
                    if n == 2 {
                        let mut next = make();
                        next["request"] = 2.into();
                        next["call_id"] = "c2".into();
                        let mut record = File::options()
                            .append(true)
                            .open(dir.join("record"))
                            .unwrap();
                        writeln!(record, "{next}").unwrap();
                        let second = |a: &mut Agent| a.asks() == Some((id, 2));
                        wait(&mut agent, "the next question", second);
                    }
                    let why = format!("question {n}, alone {alone}, pressed {pressed}");
                    assert!(!agent.approve_unasked(|_| false), "{why}");
                    assert_eq!(agent.asks(), Some((id, n)), "{why}");
                    assert!(!agent.alone(), "{why}");
                    assert_eq!(agent.held(), alone.then_some(id), "{why}");
                    assert!(!agent.go_on(id).unwrap(), "{why}");
                    agent.show_review(id, n, true);
                    assert!(agent.decide(id, n, true), "{why}");
                    assert!(dir.join(format!("answer-{n}")).exists());
                }
                assert!(agent.stop_target(id).unwrap());
                end_engines([engine]);
            }
        }
    }

    #[test]
    fn closing_does_not_take_a_stop_that_nobody_knows_of_for_one() {
        let data = fixture();
        let (mut agent, dir, engine) = waiting(&data, Mode::Review);
        let id = agent.target().unwrap();
        assert_eq!(agent.untold(), Some(id));
        agent.flight.as_mut().unwrap().lock.file = None;
        set(&dir, 0o000);
        for before in [false, true] {
            let e = agent.stop_to_close().unwrap_err();
            assert_eq!(e.kind(), io::ErrorKind::PermissionDenied);
            assert_eq!(agent.last().status, UNCHECKED);
            assert_eq!(agent.stance(), "may still be working");
            assert_eq!(agent.untold(), Some(id), "Axio would close");
            assert_eq!(agent.stays_unclosed(), before);
        }
        set(&dir, 0o700);
        agent.stop_to_close().unwrap();
        assert!(dir.join("stop").exists() && agent.untold().is_none());
        assert_eq!(agent.last().status, "Stopping");
        end_engines([engine]);
        // The turn was over before anybody saw that.
        let (mut agent, dir, engine) = waiting(&data, Mode::Review);
        set(&dir, 0o500);
        end_engines([engine]);
        agent.stop_to_close().unwrap();
        set(&dir, 0o700);
    }

    #[test]
    fn closing_anyway_leaves_only_the_turns_that_the_question_named() {
        use crate::closing::{Agents, End, stop_turns};
        use crate::project::Chat;
        use std::collections::BTreeSet;
        let closes = |chats: &mut [&mut Chat], agents| stop_turns(chats, &agents).0;
        // The window may have noticed by itself that a stop got lost.
        for noticed in [true, false] {
            let data = fixture();
            let chat = || {
                let (agent, dir, engine) = waiting(&data, Mode::Review);
                let chat = Chat {
                    agent,
                    ..Default::default()
                };
                (chat, dir, engine)
            };
            let (mut first, dir, engine) = chat();
            set(&dir, 0o500);
            assert_eq!(closes(&mut [&mut first], Agents::Stop), End::Open);
            let (mut second, place, other) = chat();
            let ends = closes(&mut [&mut first, &mut second], Agents::Stop);
            assert_eq!(ends, End::Unheard);
            let named = BTreeSet::from([first.agent.untold().unwrap()]);
            assert_eq!(second.agent.untold(), None);

            // The question is on screen while the second one loses its stop.
            fs::remove_file(place.join("stop")).unwrap();
            set(&place, 0o500);
            if noticed {
                late(&mut second.agent);
                assert!(second.agent.pump());
            }
            let anyway = || Agents::StopOrWork(named.clone());
            let ends = closes(&mut [&mut first, &mut second], anyway());
            assert_eq!(ends, End::Unheard, "it goes on without a word");
            assert_ne!(second.agent.last().status, "Stopping");
            // The next question names both.
            let turn = second.agent.untold().unwrap();
            let both = Agents::StopOrWork(&named | &BTreeSet::from([turn]));
            let ends = closes(&mut [&mut first, &mut second], both);
            assert_eq!(ends, End::Closed);
            // One that can be told again needs no question.
            set(&place, 0o700);
            let ends = closes(&mut [&mut first, &mut second], anyway());
            assert_eq!(ends, End::Closed);
            assert!(place.join("stop").exists());
            set(&dir, 0o700);
            end_engines([engine, other]);
        }
    }

    #[test]
    fn a_stop_is_not_on_its_way_if_nobody_can_tell_whether_the_turn_runs() {
        for (told, says) in [(true, "Stopped"), (false, "Incomplete reply")] {
            let data = fixture();
            let (mut agent, dir, engine) = waiting(&data, Mode::Review);
            agent.flight.as_mut().unwrap().lock.file = None;
            set(&dir, 0o000);
            assert!(agent.stop_target(agent.target().unwrap()).unwrap());
            agent.pump();
            assert_eq!(agent.last().status, UNCHECKED);
            // Somebody puts the rights back before the turn ends, or after.
            if told {
                set(&dir, 0o700);
                late(&mut agent);
                assert!(agent.pump() && dir.join("stop").exists());
                assert_eq!(agent.last().status, "Stopping");
            }
            end_engines([engine]);
            set(&dir, 0o700);
            finish(&mut agent);
            assert_eq!(agent.last().status, says);
        }
    }
}

/// What another window did about the only question of a turn.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Other {
    Nothing,
    Says(bool),
    /// This window cannot read it.
    SaysSomething,
}

#[test]
fn an_action_that_another_window_allowed_before_a_stop_may_have_run() {
    use Other::{Nothing, Says, SaysSomething};
    let call = json!({"type":"tool_call","call_id":"c1","name":"shell","arguments":"{\"command\":\"make\"}"});
    let native = [
        json!({"type":"turn.started","session":"bay","version":1}),
        json!({"type":"item.started","id":1,"item":call}),
        json!({"type":"item.completed","id":1,"item":call}),
        json!({"type":"desktop.review","request":1,"call_id":"c1","tool":"shell","path":"","preview":"make"}),
    ];
    let foreign = [
        native[0].clone(),
        json!({"type":"desktop.review","request":1,"tool":"agent","kind":"run","title":"Run a command","action":"make tidy","outside":false,"repeat":false,"note":false}),
    ];
    // Before the stop, or in the same moment and only seen after it.
    for (before, after, may_have_run) in [
        (Says(true), Nothing, true),
        (Nothing, Says(true), true),
        (SaysSomething, Nothing, true),
        (Says(false), Nothing, false),
        (Nothing, Says(false), false),
        (Nothing, Nothing, false),
    ] {
        for harbour in [false, true] {
            let what = format!("{before:?}, then {after:?}, Harbour {harbour}");
            let data = fixture();
            let (dir, engine) = if harbour {
                super::super::tests::left_by_other(&data, Mode::Review, None, &foreign)
            } else {
                left_behind(&data, Some(Mode::Review), None, &native)
            };
            let put = |other| match other {
                Nothing => {}
                Says(allow) => {
                    let reply = json!({"request":1,"allow":allow});
                    fs::write(dir.join("answer-1"), format!("{reply}\n")).unwrap();
                }
                SaysSomething => fs::create_dir(dir.join("answer-1")).unwrap(),
            };
            let mut agent = Agent::default();
            agent.attach(&dir).unwrap();
            wait(&mut agent, &what, |a| a.pending_review().is_some());
            // This window has not looked again since.
            put(before);
            assert!(agent.stop_target(agent.target().unwrap()).unwrap());
            assert!(agent.pending_review().is_none() && agent.last().review.is_none());
            put(after);
            end_engines([engine]);
            wait(&mut agent, &what, |a| !a.running());
            let last = agent.last();
            assert_eq!(last.status, "Stopped", "{what}");
            assert_eq!(
                last.notice == super::super::UNSETTLED,
                may_have_run,
                "{what}"
            );
            if !harbour {
                let says = if may_have_run {
                    "Outcome unknown"
                } else {
                    "Not run"
                };
                assert_eq!(last.tools[0].result, says, "{what}");
            }
        }
    }

    // What the engine says about it counts more than an answer.
    let data = fixture();
    let (dir, engine) = left_behind(&data, Some(Mode::Review), None, &native);
    let mut agent = Agent::default();
    agent.attach(&dir).unwrap();
    wait(&mut agent, "the question", |a| a.pending_review().is_some());
    fs::write(dir.join("answer-1"), "{\"request\":1,\"allow\":true}\n").unwrap();
    assert!(agent.stop_target(agent.target().unwrap()).unwrap());
    let result = json!({"type":"item.completed","id":2,"stop":null,"item":{"type":"tool_result","call_id":"c1","status":"interrupted","output":""}});
    let mut record = File::options()
        .append(true)
        .open(dir.join("record"))
        .unwrap();
    writeln!(record, "{result}").unwrap();
    end_engines([engine]);
    finish(&mut agent);
    assert_eq!(agent.last().tools[0].result, "Stopped");
    assert_eq!(agent.last().notice, "");
}

/// A turn of this version that stopped being followed while it asked `event`.
fn asking(data: &Path, mode: Mode, event: &Value) -> (PathBuf, File) {
    let started = json!({"type":"turn.started","session":"bay","version":1});
    super::super::tests::left_behind(data, Some(mode), None, &[started, event.clone()])
}

#[test]
fn the_longest_change_fits_in_the_record_with_every_byte_escaped() {
    let data = fixture();
    let preview = "\"\\".repeat(512 * 1024);
    let ask = |preview: &str| json!({"type":"desktop.review","request":1,"tool":"edit_file","path":"a","preview":preview});
    assert!(ask(&preview).to_string().len() > 2 * preview.len());
    let (dir, engine) = asking(&data, Mode::Review, &ask(&preview));
    let mut agent = Agent::default();
    agent.attach(&dir).unwrap();
    wait(&mut agent, "the question", |a| {
        assert_ne!(a.last().status, "From another version of Axio");
        a.pending_review().is_some()
    });
    assert!(agent.pending_review().unwrap().1.preview == preview);

    // A longer one has to come from another version.
    let (dir, other) = asking(&data, Mode::Review, &ask(&format!("{preview}+")));
    let mut agent = Agent::default();
    agent.attach(&dir).unwrap();
    wait(&mut agent, "a problem", |a| {
        a.last().status == "From another version of Axio"
    });
    assert!(agent.pending_review().is_none());
    end_engines([engine, other]);
}

#[test]
fn only_a_turn_that_works_alone_can_ask_about_part_of_a_change() {
    let part = super::super::tests::shortened("a.txt", 3);
    for (mode, kept) in [
        (Mode::Review, false),
        (Mode::Alone, false),
        (Mode::Alone, true),
    ] {
        let data = fixture();
        let (dir, engine) = asking(&data, mode, &part);
        if kept {
            fs::write(dir.join("keep"), choice(0)).unwrap();
        }
        let mut agent = Agent::default();
        agent.attach(&dir).unwrap();
        if mode == Mode::Review {
            wait(&mut agent, "a problem", |a| {
                a.last().status == "From another version of Axio"
            });
            assert!(agent.pending_review().is_none());
            end_engines([engine]);
            continue;
        }
        wait(&mut agent, "the question", |a| a.pending_review().is_some());
        assert_eq!(agent.approve_unasked(|_| false), kept);
        assert_eq!(dir.join("answer-1").exists(), kept);
        assert_eq!(agent.held().is_some(), !kept);
        end_engines([engine]);
    }
}

#[cfg(unix)]
#[test]
fn an_event_that_is_too_long_ends_the_turn_and_says_so() {
    let dir = fixture();
    let mut agent = Agent::default();
    let script = format!(
        r#"printf '{{"type":"turn.started","session":"local-one","version":1}}\n'
           head -c {} /dev/zero | tr '\0' x; echo; sleep 60"#,
        super::super::LIMIT + 1
    );
    let cmd = super::super::tests::stand_in(&dir, &script);
    agent.start(cmd, Mode::Alone, String::new(), "go").unwrap();
    finish(&mut agent);
    let answer = agent.last();
    assert_eq!(
        (answer.status, answer.label()),
        ("Event too long", "Failed")
    );
    assert!(answer.cause.contains("too long"), "{}", answer.cause);
    assert!(answer.cause.contains("ended the turn"), "{}", answer.cause);
    assert!(turns(&dir.join("data")).is_empty());
}

fn wait(agent: &mut Agent, what: &str, ready: impl Fn(&mut Agent) -> bool) {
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

#[cfg(unix)]
mod whole_turns {
    use super::*;
    use crate::agent::command;
    use crate::agent::tests::{alone_turn, awaiting, finish_alone, stand_in, whole_turn};
    use crate::project::Fixture;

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
        assert!(agent.stop_target(run).unwrap());
        finish(&mut agent);
        assert_eq!(agent.last().status, "Stopped");
        assert!(turns(&dir.join("data")).is_empty());
    }

    #[test]
    fn a_turn_that_ends_while_axio_asks_about_closing_is_there_next_time() {
        let lines: String = whole_turn("local-one", "Done.")
            .iter()
            .map(|event| format!("printf '%s\\n' '{event}'; "))
            .collect();
        // A script cannot hold the lock. So it leaves its mark last, or the turn
        // could seem to have ended before it printed anything.
        let script = format!(r#"{lines} echo held > "$run/lock""#);
        for quits in [false, true] {
            let dir = fixture();
            let folders = || turns(&dir.join("data"));
            let mut agent = Agent::default();
            let send = |agent: &mut Agent| {
                agent
                    .start(stand_in(&dir, &script), Mode::ReadOnly, String::new(), "go")
                    .unwrap();
                agent.ask(true);
                finish(agent);
                assert_eq!(folders().len(), 1);
            };
            send(&mut agent);
            assert_eq!(agent.last().status, "Complete");
            // Axio stays open and shows it.
            agent.ask(false);
            assert!(folders().is_empty());

            send(&mut agent);
            if quits {
                agent.quit()
            } else {
                agent.leave()
            }
            drop(agent);
            let [turn] = &folders()[..] else {
                panic!("the turn is gone");
            };
            assert!(!turn.join("stop").exists() && !turn.join("keep").exists());
            let mut next = Agent::default();
            next.attach(turn).unwrap();
            finish(&mut next);
            assert_eq!(next.last().status, "Complete");
            assert!(folders().is_empty());
        }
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

    // A window looks again and again, as its work loop does.
    fn still_waits(agent: &mut Agent) {
        for _ in 0..40 {
            agent.pump();
            assert!(
                !agent.approve_unasked(|_| false),
                "it approved the question"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(agent.pending_review().is_some());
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
            let engine = std::env::var_os("AXIO_TEST_ENGINE").unwrap();
            self.start_with(Path::new(&engine), mode, calls)
        }

        fn start_with(&self, engine: &Path, mode: Mode, calls: Value) -> Agent {
            let script = self.data.join("script.json");
            let replies = json!({"replies":[calls, [{"text":"finished"}]]});
            fs::write(&script, replies.to_string()).unwrap();
            let mut cmd = command(engine, &self.dir, None, mode);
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

    /// As if the app had crashed: its locks go, nobody stops the engine, and
    /// nobody was asked anything.
    fn crash(mut agent: Agent) {
        agent.leave();
    }

    /// As if the user had quit and let the turn work on.
    fn quit(mut agent: Agent) {
        agent.catch_up(Instant::now() + Duration::from_secs(5));
        agent.keep().unwrap();
        agent.leave();
    }

    fn ended(real: &Real) {
        let mut lock = Lock::of(&turns(&real.data)[0], None);
        let end = Instant::now() + Duration::from_secs(10);
        while lock.state() != State::Ended {
            assert!(Instant::now() < end, "the turn never ended");
            std::thread::sleep(Duration::from_millis(20));
        }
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
        crash(agent);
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
    fn work_without_asking_finishes_without_the_app_once_the_user_chose_that() {
        let real = Real::new();
        let mut agent = real.start(
            Mode::Alone,
            json!([{"text":"Working."}, {"pause_ms":400}, counted("a"), counted("b")]),
        );
        wait(&mut agent, "the first words", |a| !a.last().text.is_empty());
        quit(agent);
        ended(&real);
        assert_eq!(real.count(), 2);
        let mut next = real.follow();
        assert!(next.held().is_none());
        finish(&mut next);
        assert_eq!(next.last().status, "Complete", "{}", next.last().cause);
        assert_eq!(next.last().tools.len(), 2);
        assert!(next.last().tools.iter().all(|step| step.result == "Done"));
        assert_eq!(real.count(), 2, "reading a turn ran it again");
    }

    #[test]
    #[ignore = "requires locally built engine"]
    fn a_question_that_was_on_screen_still_waits_after_keep_working() {
        let real = Real::new();
        // Axio kept this one for the user, as for a file with unsaved edits.
        let mut agent = real.start(Mode::Alone, json!([counted("a"), counted("b")]));
        pending(&mut agent, 1);
        quit(agent);
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(real.count(), 0, "it answered a question for the user");
        let mut next = real.follow();
        let run = pending(&mut next, 1);
        still_waits(&mut next);
        assert_eq!(real.count(), 0);
        assert_eq!(next.held(), Some(run));
        assert!(
            !next.go_on(run).unwrap(),
            "it goes on already, after this question"
        );
        still_waits(&mut next);
        assert!(approve(&mut next, 1));
        // What comes after it was the user's choice when they quit.
        pending(&mut next, 2);
        assert!(next.held().is_none() && next.alone());
        assert!(next.approve_unasked(|_| false));
        quit(next);
        ended(&real);
        assert_eq!(real.count(), 2, "it did not work on after that");
    }

    #[test]
    #[ignore = "requires locally built engine"]
    fn a_turn_runs_and_is_found_again_through_a_linked_data_folder() {
        let (dir, data) = (fixture(), fixture());
        let link = dir.join("linked");
        std::os::unix::fs::symlink(&*data, &link).unwrap();
        let calls = json!([counted("a"), counted("b")]);
        let mut agent = alone_turn(&dir, &link, calls, &[]);
        pending(&mut agent, 1);
        assert!(agent.approve_unasked(|_| false));
        quit(agent);
        let found = left(&link).unwrap();
        let mut next = Agent::default();
        next.attach(&found[0]).unwrap();
        finish_alone(&mut next, |_| false);
        assert_eq!(next.last().status, "Complete", "{}", next.last().cause);
        assert!(turns(&data).is_empty());
    }

    #[test]
    #[ignore = "requires locally built engine"]
    fn a_question_still_waits_when_the_next_window_closes_before_reading_it() {
        let real = Real::new();
        let mut agent = real.start(Mode::Alone, json!([counted("a")]));
        pending(&mut agent, 1);
        quit(agent);
        let next = real.follow();
        assert!(next.keep().is_err(), "nobody has read the question");
        quit(next);
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(real.count(), 0, "it answered a question for the user");
        let mut last = real.follow();
        assert!(approve(&mut last, 1));
        finish(&mut last);
        assert_eq!(real.count(), 1);
    }

    #[test]
    #[ignore = "requires locally built engine"]
    fn a_crash_while_working_without_asking_changes_nothing_until_the_user_goes_on() {
        for goes_on in [true, false] {
            let real = Real::new();
            let mut agent = real.start(
                Mode::Alone,
                json!([counted("a"), counted("b"), counted("c")]),
            );
            pending(&mut agent, 1);
            assert!(agent.approve_unasked(|_| false));
            pending(&mut agent, 2);
            crash(agent);
            std::thread::sleep(Duration::from_millis(600));
            assert_eq!(real.count(), 1, "a crash let an action run");

            let mut next = real.follow();
            pending(&mut next, 2);
            assert!(!next.alone());
            assert!(!next.approve_unasked(|_| false), "nobody let it go on");
            let run = next.held().unwrap();
            if goes_on {
                assert!(!next.go_on(run + 1).unwrap());
                assert!(next.go_on(run).unwrap());
                // It counts from the next question on. This one was waiting.
                still_waits(&mut next);
                assert_eq!(real.count(), 1);
                assert!(approve(&mut next, 2));
                wait(&mut next, "the end", |a| {
                    a.approve_unasked(|_| false);
                    !a.running()
                });
                assert_eq!(next.last().status, "Complete", "{}", next.last().cause);
                assert_eq!(real.count(), 3);
            } else {
                assert!(next.stop_target(run).unwrap());
                finish(&mut next);
                assert_eq!(next.last().status, "Stopped");
                assert_eq!(real.count(), 1);
            }
        }
    }

    #[test]
    #[ignore = "requires locally built engine"]
    fn a_later_crash_ends_an_earlier_choice() {
        let real = Real::new();
        let agent = real.start(Mode::Alone, json!([{"pause_ms":700}, counted("a")]));
        quit(agent);
        let next = real.follow();
        assert!(next.held().is_none() && next.alone());
        crash(next);
        std::thread::sleep(Duration::from_millis(1500));
        assert_eq!(real.count(), 0, "an old choice let an action run");
        let mut last = real.follow();
        assert!(last.held().is_some());
        // Quitting asks again, and this time the answer covers it.
        wait(&mut last, "a question", |a| a.pending_review().is_some());
        let run = last.held().unwrap();
        assert!(last.go_on(run).unwrap());
        still_waits(&mut last);
        assert!(approve(&mut last, 1));
        quit(last);
        ended(&real);
        assert_eq!(real.count(), 1);
    }

    #[test]
    #[ignore = "requires locally built engine"]
    fn an_update_leaves_a_running_turn_on_the_version_that_started_it() {
        let real = Real::new();
        // An updater puts the new program beside or over the name, never in
        // the file that is running.
        let program = real.dir.join("axio");
        fs::copy(std::env::var_os("AXIO_TEST_ENGINE").unwrap(), &program).unwrap();
        let mut agent =
            real.start_with(&program, Mode::Review, json!([counted("a"), counted("b")]));
        assert!(approve(&mut agent, 1));
        pending(&mut agent, 2);
        quit(agent);
        let newer = real.dir.join("newer");
        fs::write(&newer, "#!/bin/sh\nexit 9\n").unwrap();
        fs::rename(&newer, &program).unwrap();
        let mut next = real.follow();
        assert!(approve(&mut next, 2));
        finish(&mut next);
        assert_eq!(next.last().status, "Complete", "{}", next.last().cause);
        assert_eq!(real.count(), 2);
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
        quit(agent);
        let pid = command_of(&real);
        let mut next = real.follow();
        let run = next.target().unwrap();
        assert!(next.stop_target(run).unwrap());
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
        crash(agent);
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

#[test]
fn answer_and_stop_use_the_shared_file_names() {
    use axio_protocol::folder::{ANSWER_PREFIX, STOP};
    let data = fixture();
    let run = made(&data);
    run.answer(7, &json!({"request":7,"allow":false})).unwrap();
    assert!(run.file(&format!("{ANSWER_PREFIX}7")).is_file());
    run.stop().unwrap();
    assert!(run.file(STOP).is_file());
}

#[test]
fn an_answer_to_axios_own_turn_has_a_limit_of_its_own() {
    use axio_protocol::answer::NATIVE_LIMIT;
    let yes = "{\"request\":1,\"allow\":true}";
    for (size, counts) in [(NATIVE_LIMIT, true), (NATIVE_LIMIT + 1, false)] {
        let data = fixture();
        let asked =
            json!({"type":"desktop.review","request":1,"tool":"shell","path":"","preview":"make"});
        let (dir, engine) = asking(&data, Mode::Review, &asked);
        let mut agent = Agent::default();
        agent.attach(&dir).unwrap();
        for _ in 0..200 {
            agent.pump();
            if agent.pending_review().is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(agent.pending_review().is_some());
        let answer = format!("{yes}{}\n", " ".repeat(size - yes.len() - 1));
        fs::write(dir.join("answer-1"), answer).unwrap();
        agent.pump();
        assert_eq!(agent.pending_review().is_none(), counts, "{size} bytes");
        engine.unlock().unwrap();
    }
}

#[test]
fn an_answer_that_a_stop_overtook_stays_but_does_not_count() {
    for allow in [true, false] {
        let data = fixture();
        let run = made(&data);
        let reply = json!({"request":1,"allow":allow});
        let counts = run.answer_and(1, &reply, || run.stop().unwrap()).unwrap();
        assert!(!counts, "the stop came before anybody could read it");
        let kept = fs::read_to_string(run.file("answer-1")).unwrap();
        assert_eq!(kept, format!("{reply}\n"));
    }
}
