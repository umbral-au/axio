//! Starts Git to read a repository: only the installed program, with a cleared
//! environment, no hooks, filters, monitors or settings of the person, and
//! within a time and a size.
#[cfg(all(test, windows))]
pub(super) mod starter;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

pub(super) const TIME: Duration = Duration::from_secs(10);

pub(super) fn line(out: &[u8]) -> String {
    String::from_utf8_lossy(out).trim_end().to_owned()
}

pub(super) fn records(out: &[u8], capped: bool) -> impl Iterator<Item = &str> {
    let mut parts: Vec<&[u8]> = out.split(|b| *b == 0).collect();
    // The last record is partial when the listing was cut short.
    if capped || parts.last().is_some_and(|p| p.is_empty()) {
        parts.pop();
    }
    parts
        .into_iter()
        .filter_map(|p| std::str::from_utf8(p).ok())
}

pub(super) struct Run {
    pub(super) code: Option<i32>,
    pub(super) ok: bool,
    pub(super) out: Vec<u8>,
    pub(super) capped: bool,
}

pub(crate) fn git_command() -> Command {
    #[cfg(unix)]
    let mut cmd = Command::new("/usr/bin/git");
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        let base = std::env::var_os("ProgramFiles")
            .map(std::path::PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| r"C:\Program Files".into());
        let git = base.join("Git/cmd/git.exe");
        #[cfg(test)]
        let git = starter::replace(git);
        let mut c = Command::new(git);
        c.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
        c
    };
    cmd.env_clear();
    #[cfg(unix)]
    cmd.env("PATH", "/usr/bin:/bin")
        .env("GIT_CONFIG_GLOBAL", "/dev/null");
    #[cfg(windows)]
    {
        cmd.env("GIT_CONFIG_GLOBAL", "NUL");
        if let Some(root) = std::env::var_os("SystemRoot") {
            cmd.env("SystemRoot", &root)
                .env("PATH", Path::new(&root).join("System32"));
        }
    }
    cmd
}

pub(super) fn git(
    root: &Path,
    args: &[&str],
    input: Option<Vec<u8>>,
    cap: usize,
    deadline: Instant,
) -> Result<Run, &'static str> {
    let mut cmd = git_command();
    cmd.current_dir(root)
        .env("LC_ALL", "C")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_ATTR_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_ALLOW_PROTOCOL", "")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .args(["--no-optional-locks", "--no-replace-objects", "--no-pager"])
        .args([
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.untrackedCache=false",
        ])
        .args(["-c", "protocol.allow=never", "-c", "core.quotePath=false"])
        .args(args)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = cmd.spawn().map_err(|_| "Git is not available.")?;
    if let (Some(mut stdin), Some(input)) = (child.stdin.take(), input) {
        thread::spawn(move || stdin.write_all(&input));
    }
    let stdout = child.stdout.take().ok_or("Git is not available.")?;
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        let mut out = Vec::new();
        let read = stdout.take(cap as u64 + 1).read_to_end(&mut out);
        let _ = send.send(read.map(|_| out));
    });
    let left = deadline.saturating_duration_since(Instant::now());
    let out = match receive.recv_timeout(left) {
        Ok(Ok(out)) => out,
        Ok(Err(_)) | Err(_) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Git took too long to respond.");
        }
    };
    let capped = out.len() > cap;
    if capped {
        let _ = child.kill();
    }
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut out = out;
                out.truncate(cap);
                return Ok(Run {
                    code: status.code(),
                    ok: status.success() || capped,
                    out,
                    capped,
                });
            }
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(2)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Git took too long to respond.");
            }
        }
    }
}
