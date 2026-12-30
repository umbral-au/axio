//! Runs one command in a group of its own and ends all of it: when it is
//! done, when the user cancels and when its time is up.
use super::{CANCELLED, Run};
use crate::shell::Shell;
use crate::terminal::Line;
use std::fs::File;
use std::io::{ErrorKind, PipeReader, Read};
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const STEP: Duration = Duration::from_millis(50);
/// How long the command may take to end by itself once it is told to.
const PATIENCE: Duration = Duration::from_secs(2);
/// The same for what it left running after it ended.
const LEFT: Duration = Duration::from_millis(100);

pub(super) fn run(
    shell: &Shell,
    command: &str,
    folder: &File,
    run: &Run,
    limit: Duration,
) -> Result<(), String> {
    const START: &str = "Your shell did not start.";
    let path = crate::shell::path().unwrap_or_default();
    let deadline = Instant::now() + limit;
    let (mut out, into) = std::io::pipe().map_err(|_| START)?;
    let mut cmd = shell.login(path);
    cmd.args(["-c", command])
        .env("TERM", "dumb")
        .stdin(Stdio::null())
        .stdout(into.try_clone().map_err(|_| START)?)
        .stderr(into);
    enter(&mut cmd, folder);
    crate::work::own_session(&mut cmd);
    crate::work::default_interrupt(&mut cmd);
    // A command must not go on where nobody sees it once Axio is gone.
    let mut line = Line::hold(&mut cmd).map_err(|_| START)?;
    let started = run.start(&mut cmd).ok_or(CANCELLED)?;
    let mut child = started.map_err(|_| START)?;
    // It holds the end that the command writes to.
    drop(cmd);
    let mut why = None;
    while !exited(&child) {
        if run.cancelled() {
            why = Some(CANCELLED);
            break;
        }
        if Instant::now() >= deadline {
            why = Some("It took longer than 15 minutes, so Axio stopped it.");
            break;
        }
        read(&mut out, run, STEP);
        let mut bytes = [0; 1024];
        let asked = line.said(&mut bytes);
        run.said().add(&bytes[..asked]);
    }
    end(&child, &mut out, run);
    crate::shell::ended(&child);
    let status = child.wait();
    run.said().ended = true;
    match (why, status) {
        (Some(why), _) => Err(why.into()),
        (None, Ok(status)) if status.success() => Ok(()),
        (None, Ok(status)) => Err(match status.code() {
            Some(code) => format!("The command ended with exit code {code}."),
            None => "Something else ended the command.".into(),
        }),
        (None, Err(_)) => Err("Axio could not tell how the command ended.".into()),
    }
}

/// Starts the program in a folder that is open here. Its path can lead to
/// another one at any moment.
fn enter(cmd: &mut Command, folder: &File) {
    let folder = folder.as_raw_fd();
    // SAFETY: fchdir is async-signal-safe, and the caller keeps the folder
    // open until the program is started.
    unsafe {
        cmd.pre_exec(move || match libc::fchdir(folder) {
            -1 => Err(std::io::Error::last_os_error()),
            _ => Ok(()),
        });
    }
}

/// Whether the command itself is done. It keeps its number, and so the
/// number of its group, until it is waited for.
fn exited(child: &Child) -> bool {
    // SAFETY: all zeros is a valid value of this plain structure.
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    let how = libc::WEXITED | libc::WNOWAIT | libc::WNOHANG;
    // SAFETY: the structure lives through the call and the child is ours.
    let done = unsafe { libc::waitid(libc::P_PID, child.id(), &raw mut info, how) };
    // SAFETY: the call fills in this field, or leaves the zero.
    done != 0 || unsafe { info.si_pid() } != 0
}

fn end(child: &Child, out: &mut PipeReader, run: &Run) {
    let group = -child.id().cast_signed();
    let patience = if exited(child) { LEFT } else { PATIENCE };
    let until = Instant::now() + patience;
    // SAFETY: the child is not waited for yet, so the group is still its own.
    unsafe { libc::kill(group, libc::SIGTERM) };
    while Instant::now() < until && (read(out, run, STEP) || !exited(child)) {}
    // SAFETY: as above.
    unsafe { libc::kill(group, libc::SIGKILL) };
    // What left the group can hold the output open for ever.
    let until = Instant::now() + LEFT;
    while Instant::now() < until && read(out, run, STEP) {}
}

/// Takes what the command wrote, waiting for a moment at most. Returns whether
/// more can come.
fn read(out: &mut PipeReader, run: &Run, wait: Duration) -> bool {
    let mut ready = libc::pollfd {
        fd: out.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: `ready` is one valid entry for a descriptor `out` keeps open.
    if unsafe { libc::poll(&raw mut ready, 1, wait.as_millis() as i32) } < 1 {
        return true;
    }
    let mut bytes = [0; 16 * 1024];
    match out.read(&mut bytes) {
        Ok(0) => {
            // Nothing holds the output open, so only the end is still to come.
            std::thread::sleep(wait);
            false
        }
        Ok(n) => {
            run.said().add(&bytes[..n]);
            true
        }
        Err(e) => e.kind() == ErrorKind::Interrupted,
    }
}
