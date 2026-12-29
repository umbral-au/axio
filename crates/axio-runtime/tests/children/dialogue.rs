//! A child that Axio talks with: its standard output comes apart from its
//! standard error and in bounded pieces, and neither a child that does not
//! read nor one that never stops writing holds up the other direction.
//!
//! The children are helpers of this binary, so every platform runs them.

use std::fs;
use std::io::Write;
use std::process::Stdio;
use std::thread;
use std::time::{Duration, Instant};

use axio_runtime::Runtime;
use axio_runtime::process::{Dialogue, ERRORS_KEPT, End, InputError, Said, Spec, UNREAD};

use crate::common::{PIDS, REAPED, Scratch, WATCHDOG, base_env, gone_within, runtime};

/// A little more than waits here without a reader. A pipe holds the rest.
const BURST: usize = UNREAD + 24 * 1024;

/// This binary running one of the helpers below.
fn helper(scratch: &Scratch, name: &str) -> Spec {
    Spec::new(std::env::current_exe().unwrap(), scratch.path())
        .arg("--exact")
        .arg(format!("dialogue::{name}"))
        .arg("--ignored")
        .arg("--quiet")
        .arg("--nocapture")
        .envs(base_env())
        .envs([scratch.env()])
        .grace(Duration::from_millis(200))
}

/// Whether this process is a helper that a test started.
fn helping() -> bool {
    std::env::var_os(PIDS).is_some()
}

/// Reads until `done` holds for all that was said so far, or it is over.
/// Nothing may be missing.
fn hear(dialogue: &Dialogue, done: impl Fn(&[u8]) -> bool) -> (Vec<u8>, bool) {
    let deadline = Instant::now() + WATCHDOG;
    let mut heard = Vec::new();
    while !done(&heard) {
        match dialogue.read(Duration::from_millis(50)) {
            Said::Bytes(bytes) => heard.extend(bytes),
            Said::Nothing => assert!(Instant::now() < deadline, "heard {} bytes", heard.len()),
            Said::Over => return (heard, true),
            Said::Lost => panic!("cut short after {} bytes", heard.len()),
        }
    }
    (heard, false)
}

fn has(heard: &[u8], needle: &str) -> bool {
    String::from_utf8_lossy(heard).contains(needle)
}

fn ended(dialogue: &Dialogue) -> End {
    assert!(dialogue.wait(WATCHDOG), "the child stayed");
    dialogue.exit().unwrap().unwrap().end
}

fn start(runtime: &Runtime, spec: Spec) -> Dialogue {
    runtime.start_dialogue(spec).unwrap()
}

#[test]
fn what_a_child_says_comes_apart_from_its_errors() {
    let scratch = Scratch::new();
    let runtime = runtime();
    let echo = start(&runtime, helper(&scratch, "echo"));
    echo.write(b"one\n", false).unwrap();
    let (heard, _) = hear(&echo, |heard| has(heard, "said one\n"));
    assert!(!has(&heard, "heard"), "{}", String::from_utf8_lossy(&heard));
    echo.write(b"two\n", true).unwrap();
    assert_eq!(echo.write(b"three\n", false), Err(InputError::Closed));
    let (heard, over) = hear(&echo, |_| false);
    assert!(over && has(&heard, "said two\n"));
    assert_eq!(ended(&echo), End::Exited(0));
    assert_eq!(echo.errors(), b"heard one\nheard two\n");
    crate::common::finish(runtime);
}

#[test]
fn a_child_that_never_stops_writing_waits_until_it_is_read() {
    let scratch = Scratch::new();
    let runtime = runtime();
    let flood = start(&runtime, helper(&scratch, "flood"));
    hear(&flood, |heard| !heard.is_empty());
    // Nobody reads now, so it soon gets no further.
    let written = || {
        let count = fs::read_to_string(scratch.path().join("written")).ok()?;
        count.parse::<usize>().ok()
    };
    let deadline = Instant::now() + WATCHDOG;
    loop {
        let before = written();
        thread::sleep(Duration::from_millis(200));
        if before.is_some() && written() == before {
            break;
        }
        assert!(Instant::now() < deadline, "it wrote {before:?} bytes");
    }
    // What waits here, and at most as much again in the pipe.
    let held = written().unwrap();
    assert!(held <= 2 * UNREAD, "{held} bytes");
    // Its errors are read all the same, and only the last of them kept.
    assert!(flood.errors().len() <= ERRORS_KEPT);
    // Reading lets it go on.
    hear(&flood, |heard| heard.len() > 4 * UNREAD);
    flood.stop();
    assert_ne!(ended(&flood), End::Exited(0));
    crate::common::finish(runtime);
}

#[test]
fn a_child_that_does_not_read_holds_up_nobody() {
    let scratch = Scratch::new();
    let runtime = runtime();
    let deaf = start(&runtime, helper(&scratch, "deaf"));
    let asked = Instant::now();
    // More than any pipe holds.
    deaf.write(&vec![b'x'; 8 * 1024 * 1024], false).unwrap();
    deaf.write(b"\n", false).unwrap();
    assert!(asked.elapsed() < Duration::from_secs(1));
    // It still speaks, and is heard.
    hear(&deaf, |heard| has(heard, "still here 3\n"));
    let refused = deaf.write(&vec![b'x'; 16 * 1024 * 1024], false);
    assert_eq!(refused, Err(InputError::Full));
    let stopped = Instant::now();
    deaf.stop();
    ended(&deaf);
    assert!(stopped.elapsed() < WATCHDOG);
    assert_eq!(deaf.write(b"x", false), Err(InputError::Ended));
    crate::common::finish(runtime);
}

#[test]
fn output_that_ends_before_the_child_is_noticed() {
    let scratch = Scratch::new();
    let runtime = runtime();
    let mute = start(&runtime, helper(&scratch, "mute"));
    let (heard, over) = hear(&mute, |_| false);
    assert!(over && has(&heard, "goodbye\n"));
    assert!(mute.exit().is_none(), "it lives on");
    let pids = scratch.sleepers(1);
    drop(mute);
    assert!(gone_within(&pids, WATCHDOG).is_some());
    crate::common::finish(runtime);
}

#[test]
fn everything_said_before_an_exit_arrives_however_late_it_is_read() {
    let scratch = Scratch::new();
    let runtime = runtime();
    let burst = start(&runtime, helper(&scratch, "burst"));
    // It can write all of it without a reader, and is cleaned up.
    burst.wait(Duration::from_secs(3));
    let (heard, over) = hear(&burst, |_| false);
    assert!(over);
    let xs = heard.iter().filter(|&&byte| byte == b'x').count();
    assert_eq!(xs, BURST);
    assert!(has(&heard[heard.len() - 200..], "last line\n"));
    assert_eq!(ended(&burst), End::Exited(0));
    crate::common::finish(runtime);
}

/// A process that left the group holds the pipe, so its end never comes.
/// Whoever reads learns that instead of taking it for the end.
#[cfg(unix)]
#[test]
fn output_without_an_end_is_told_apart_from_an_end() {
    let scratch = Scratch::new();
    let runtime = runtime();
    let parent = start(&runtime, helper(&scratch, "leaver"));
    let pids = scratch.sleepers(1);
    let deadline = Instant::now() + WATCHDOG;
    let last = loop {
        match parent.read(Duration::from_millis(50)) {
            said @ (Said::Over | Said::Lost) => break said,
            _ => assert!(Instant::now() < deadline),
        }
    };
    for &pid in &pids {
        // SAFETY: the sleeper this test started, which nothing else ends.
        unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) };
    }
    assert_eq!(last, Said::Lost);
    crate::common::finish(runtime);
}

#[test]
fn input_that_the_child_no_longer_takes_is_noticed() {
    let scratch = Scratch::new();
    let runtime = runtime();
    let closed = start(&runtime, helper(&scratch, "closed"));
    hear(&closed, |heard| has(heard, "closed\n"));
    assert!(!closed.input_failed(), "nothing was written yet");
    closed.write(b"anybody there?\n", false).unwrap();
    let deadline = Instant::now() + WATCHDOG;
    while !closed.input_failed() {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(5));
    }
    assert!(closed.exit().is_none(), "it lives on");
    // Nor is the last message lost in silence when the input ends with it.
    let last = start(&runtime, helper(&scratch, "closed"));
    hear(&last, |heard| has(heard, "closed\n"));
    last.write(b"goodbye\n", true).unwrap();
    let deadline = Instant::now() + WATCHDOG;
    while !last.input_failed() {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(5));
    }
    // Closing the input oneself is not a failure.
    let echo = start(&runtime, helper(&scratch, "echo"));
    echo.write(b"one\n", true).unwrap();
    hear(&echo, |_| false);
    ended(&echo);
    assert!(!echo.input_failed());
    drop((closed, last));
    crate::common::finish(runtime);
}

#[test]
fn stopping_ends_what_the_child_started_even_when_nobody_reads() {
    let scratch = Scratch::new();
    let runtime = runtime();
    let parent = start(&runtime, helper(&scratch, "parent"));
    let pids = scratch.sleepers(1);
    let stopped = Instant::now();
    parent.stop();
    ended(&parent);
    assert!(stopped.elapsed() < Duration::from_secs(2));
    assert!(gone_within(&pids, REAPED).is_some());
    crate::common::finish(runtime);
}

#[test]
fn what_a_child_leaves_behind_is_ended_and_told() {
    let scratch = Scratch::new();
    let runtime = runtime();
    let parent = start(&runtime, helper(&scratch, "goer"));
    let pids = scratch.sleepers(1);
    assert_eq!(ended(&parent), End::Exited(0));
    assert!(gone_within(&pids, REAPED).is_some());
    assert!(parent.left_behind());
    // A child that ends with all it started leaves nothing.
    let echo = start(&runtime, helper(&scratch, "echo"));
    echo.write(b"one\n", true).unwrap();
    hear(&echo, |_| false);
    ended(&echo);
    assert!(!echo.left_behind() && !echo.killed());
    crate::common::finish(runtime);
}

#[cfg(unix)]
#[test]
fn only_a_child_that_does_not_stop_when_asked_is_killed() {
    let scratch = Scratch::new();
    let runtime = runtime();
    for (line, killed) in [
        (
            "trap '' TERM; echo ready; while :; do sleep 0.1; done",
            true,
        ),
        ("echo ready; exec sleep 60", false),
    ] {
        let spec = crate::common::script(scratch.path(), line, "");
        let child = start(&runtime, spec.grace(Duration::from_millis(300)));
        hear(&child, |heard| has(heard, "ready"));
        child.stop();
        assert_eq!(ended(&child), End::Cancelled);
        assert_eq!(child.killed(), killed, "{line}");
    }
    crate::common::finish(runtime);
}

#[test]
fn shutdown_ends_a_child_that_nobody_reads() {
    let scratch = Scratch::new();
    let runtime = runtime();
    let flood = start(&runtime, helper(&scratch, "flood"));
    hear(&flood, |heard| !heard.is_empty());
    crate::common::finish(runtime);
    assert!(flood.wait(Duration::ZERO));
}

/// Not a test: repeats each line of its input on standard output, and
/// says on standard error that it came.
#[test]
#[ignore = "a helper that other tests start as a child process"]
fn echo() {
    if !helping() {
        return;
    }
    for line in std::io::stdin().lines() {
        let line = line.unwrap();
        std::io::stderr()
            .write_all(format!("heard {line}\n").as_bytes())
            .unwrap();
        say(&format!("said {line}\n"));
    }
    quit()
}

/// Not a test: writes to both outputs for as long as it can.
#[test]
#[ignore = "a helper that other tests start as a child process"]
fn flood() {
    if !helping() {
        return;
    }
    let line = format!("{}\n", "y".repeat(999));
    let mut written = 0;
    loop {
        say(&line);
        std::io::stderr().write_all(line.as_bytes()).unwrap();
        written += line.len();
        fs::write("written", written.to_string()).unwrap();
    }
}

/// Not a test: never reads its input and goes on speaking.
#[test]
#[ignore = "a helper that other tests start as a child process"]
fn deaf() {
    if !helping() {
        return;
    }
    for n in 0..1000 {
        say(&format!("still here {n}\n"));
        thread::sleep(Duration::from_millis(50));
    }
}

/// Not a test: closes its output and lives on.
#[test]
#[ignore = "a helper that other tests start as a child process"]
fn mute() {
    if !helping() {
        return;
    }
    say("goodbye\n");
    record();
    close_output();
    thread::sleep(Duration::from_secs(60));
}

/// Not a test: closes its input and lives on.
#[test]
#[ignore = "a helper that other tests start as a child process"]
fn closed() {
    if !helping() {
        return;
    }
    close_input();
    say("closed\n");
    thread::sleep(Duration::from_secs(60));
}

/// Not a test: leaves behind a process of another group that holds its
/// output.
#[cfg(unix)]
#[test]
#[ignore = "a helper that other tests start as a child process"]
fn leaver() {
    use std::os::unix::process::CommandExt;
    if !helping() {
        return;
    }
    let mut sleeper = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "common::sleeper", "--ignored", "--quiet"])
        .process_group(0)
        .spawn()
        .unwrap();
    thread::spawn(move || sleeper.wait());
    let pids = std::path::PathBuf::from(std::env::var_os(PIDS).unwrap());
    while fs::read_dir(&pids).unwrap().next().is_none() {
        thread::sleep(Duration::from_millis(5));
    }
    quit()
}

/// Not a test: writes a burst and exits at once.
#[test]
#[ignore = "a helper that other tests start as a child process"]
fn burst() {
    if !helping() {
        return;
    }
    say(&"x".repeat(BURST));
    say("\nlast line\n");
    quit()
}

/// Not a test: starts a child of its own that stays, then ends.
#[test]
#[ignore = "a helper that other tests start as a child process"]
fn goer() {
    if !helping() {
        return;
    }
    let mut sleeper = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "common::sleeper", "--ignored", "--quiet"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    thread::spawn(move || sleeper.wait());
    let pids = std::path::PathBuf::from(std::env::var_os(PIDS).unwrap());
    while fs::read_dir(&pids).unwrap().next().is_none() {
        thread::sleep(Duration::from_millis(5));
    }
    quit()
}

/// Not a test: starts a child of its own that stays, then floods.
#[test]
#[ignore = "a helper that other tests start as a child process"]
fn parent() {
    if !helping() {
        return;
    }
    let mut sleeper = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "common::sleeper", "--ignored", "--quiet"])
        // The flood fills the pipe, which would keep it from starting.
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    thread::spawn(move || sleeper.wait());
    let line = format!("{}\n", "y".repeat(999));
    loop {
        say(&line);
    }
}

fn say(text: &str) {
    let mut out = std::io::stdout();
    out.write_all(text.as_bytes()).unwrap();
    out.flush().unwrap();
}

/// Leaves before the test harness says anything of its own.
fn quit() -> ! {
    std::process::exit(0)
}

/// Records this process as [`crate::common::Scratch::sleepers`] expects it.
fn record() {
    let pids = std::path::PathBuf::from(std::env::var_os(PIDS).unwrap());
    fs::write(pids.join(std::process::id().to_string()), "").unwrap();
}

#[cfg(unix)]
fn close_output() {
    // SAFETY: nothing in this helper writes to standard output any more.
    unsafe { libc::close(libc::STDOUT_FILENO) };
}

#[cfg(unix)]
fn close_input() {
    // SAFETY: nothing in this helper reads its standard input.
    unsafe { libc::close(libc::STDIN_FILENO) };
}

#[cfg(windows)]
fn close_input() {
    use std::os::windows::io::AsRawHandle;
    // SAFETY: nothing in this helper reads its standard input.
    unsafe { windows_sys::Win32::Foundation::CloseHandle(std::io::stdin().as_raw_handle()) };
}

#[cfg(windows)]
fn close_output() {
    use std::os::windows::io::AsRawHandle;
    // SAFETY: nothing in this helper writes to standard output any more.
    unsafe { windows_sys::Win32::Foundation::CloseHandle(std::io::stdout().as_raw_handle()) };
}
