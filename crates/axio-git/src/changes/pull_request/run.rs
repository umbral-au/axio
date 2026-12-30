//! Runs `gh` and the few Git commands that reach the network. Each has a time
//! limit, can be stopped, keeps a bounded part of its output and has no
//! terminal, so that nothing can wait for an answer nobody sees.
use crate::changes::{git_command, write};
use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// Set once the person no longer wants the result.
#[derive(Clone, Default)]
pub struct Stop(Arc<AtomicBool>);

impl Stop {
    pub fn now(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
    pub fn asked(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
    /// Waits until the work that shares it has let go of it, which it does once
    /// its program has ended.
    pub fn wait(&self, limit: Duration) {
        let end = Instant::now() + limit;
        while Arc::strong_count(&self.0) > 1 && Instant::now() < end {
            thread::sleep(Duration::from_millis(5));
        }
    }
}

/// Where the person's programs are and what those programs may know. By default
/// that is nothing.
#[derive(Clone, Default)]
pub struct Tools {
    pub path: OsString,
    pub home: PathBuf,
    pub env: Vec<(&'static str, OsString)>,
    /// Where the person's SSH agent listens. Only Git gets it, for a push.
    pub agent: Option<OsString>,
    /// Git reads their settings and those of the computer, as in a terminal.
    pub settings: bool,
}

impl Tools {
    /// Only these programs and this home, without anybody's settings.
    pub fn new(path: impl Into<OsString>, home: impl Into<PathBuf>) -> Self {
        let home = home.into();
        Self {
            path: path.into(),
            env: vec![("HOME", home.clone().into())],
            home,
            ..Self::default()
        }
    }

    // Never a program that the project itself contains.
    fn folders(&self, root: &Path) -> Vec<PathBuf> {
        std::env::split_paths(&self.path)
            .filter(|p| write::external(root, p))
            .collect()
    }

    pub(super) fn find(&self, root: &Path, name: &str) -> Option<PathBuf> {
        let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
        self.folders(root)
            .into_iter()
            .map(|folder| folder.join(&file))
            .find(|path| executable(path))
    }

    fn settle(&self, cmd: &mut Command, root: &Path) {
        if let Ok(path) = std::env::join_paths(self.folders(root)) {
            cmd.env("PATH", path);
        }
        cmd.envs(self.env.iter().map(|(name, value)| (name, value)));
    }

    /// `gh` outside the project, whose Git settings it would otherwise read.
    pub(super) fn gh(&self, program: &Path, root: &Path) -> Command {
        let mut cmd = Command::new(program);
        cmd.env_clear();
        self.settle(&mut cmd, root);
        cmd.current_dir(&self.home)
            .env("GH_PROMPT_DISABLED", "1")
            .env("GH_NO_UPDATE_NOTIFIER", "1")
            .env("GH_NO_EXTENSION_UPDATE_NOTIFIER", "1")
            .env("GH_SPINNER_DISABLED", "1")
            .env("GH_PAGER", "cat")
            .env("NO_COLOR", "1")
            .env("CLICOLOR", "0")
            .env("TERM", "dumb");
        cmd
    }

    /// Git with the person's own settings, if they are handed in. Those decide
    /// where a remote leads and how to sign in. The reader in `changes` leaves
    /// them out.
    pub(super) fn git(&self, root: &Path) -> Command {
        let mut cmd = git_command();
        if self.settings {
            cmd.env_remove("GIT_CONFIG_GLOBAL");
        } else {
            cmd.env("GIT_CONFIG_NOSYSTEM", "1");
        }
        self.settle(&mut cmd, root);
        if let Some(agent) = &self.agent {
            cmd.env("SSH_AUTH_SOCK", agent);
        }
        cmd.current_dir(root)
            // English results, without taking UTF-8 from a hook.
            .env("LC_MESSAGES", "C")
            .env("GIT_ALLOW_PROTOCOL", "https:ssh")
            .env("GIT_NO_LAZY_FETCH", "1")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_ASKPASS", "")
            .env("SSH_ASKPASS_REQUIRE", "never")
            .env("GCM_INTERACTIVE", "never")
            .args(["--no-pager", "--no-replace-objects"])
            .args(["-c", "core.fsmonitor=false"]);
        cmd
    }
}

pub(super) fn executable(path: &Path) -> bool {
    let Ok(meta) = path.metadata() else {
        return false;
    };
    #[cfg(unix)]
    let runs = std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o111 != 0;
    #[cfg(windows)]
    let runs = true;
    meta.is_file() && runs
}

/// Which part of a program's output is of use. More than the first part ends
/// the program. A hook may say as much as it likes before Git's own result.
#[derive(Clone, Copy)]
pub(super) enum Keep {
    First(usize),
    Last(usize),
}

pub(super) struct Done {
    pub code: Option<i32>,
    pub out: Vec<u8>,
    pub err: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Halt {
    Absent,
    Stopped,
    Slow,
    Endless,
}

#[derive(Default)]
struct Kept {
    text: Vec<u8>,
    ended: bool,
    over: bool,
}

type Shared = Arc<Mutex<Kept>>;

fn lock(kept: &Shared) -> std::sync::MutexGuard<'_, Kept> {
    kept.lock().unwrap_or_else(PoisonError::into_inner)
}

fn collect(mut pipe: impl Read + Send + 'static, keep: Keep) -> Shared {
    let kept = Shared::default();
    let into = kept.clone();
    thread::spawn(move || {
        let mut buffer = [0; 8192];
        while let Ok(n @ 1..) = pipe.read(&mut buffer) {
            let mut kept = lock(&into);
            kept.text.extend_from_slice(&buffer[..n]);
            let len = kept.text.len();
            match keep {
                Keep::First(cap) if len > cap => {
                    kept.over = true;
                    break;
                }
                Keep::Last(cap) if len > 2 * cap => drop(kept.text.drain(..len - cap)),
                _ => {}
            }
        }
        lock(&into).ended = true;
    });
    kept
}

pub(super) fn run(
    mut cmd: Command,
    input: Option<Vec<u8>>,
    keep: Keep,
    limit: Duration,
    stop: &Stop,
) -> Result<Done, Halt> {
    let deadline = Instant::now() + limit;
    if stop.asked() {
        return Err(Halt::Stopped);
    }
    cmd.stdin(if input.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    })
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: signal and setsid are async-signal-safe. A script's
        // background job starts Axio with SIGINT ignored, which a child would
        // go on doing. A session of its own has no terminal, where ssh would
        // otherwise ask its questions.
        unsafe {
            cmd.pre_exec(|| {
                if libc::signal(libc::SIGINT, libc::SIG_DFL) == libc::SIG_ERR || libc::setsid() < 0
                {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
    }
    let mut child = cmd.spawn().map_err(|_| Halt::Absent)?;
    #[cfg(windows)]
    let Some(job) = write::job::attach(&child) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(Halt::Absent);
    };
    if let Some((mut pipe, text)) = child.stdin.take().zip(input) {
        thread::spawn(move || pipe.write_all(&text));
    }
    let (Some(out), Some(err)) = (child.stdout.take(), child.stderr.take()) else {
        unreachable!("both were piped above");
    };
    let out = collect(out, keep);
    let err = collect(err, Keep::Last(16 * 1024));
    let halt = loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                // A helper that stays, such as a shared SSH connection, can
                // hold the output open long after the program has ended.
                let grace = Instant::now() + Duration::from_millis(500);
                while !(lock(&out).ended && lock(&err).ended) && Instant::now() < grace {
                    thread::sleep(Duration::from_millis(5));
                }
                if lock(&out).over {
                    return Err(Halt::Endless);
                }
                let take = |kept: &Shared| std::mem::take(&mut lock(kept).text);
                return Ok(Done {
                    code: status.code(),
                    out: take(&out),
                    err: take(&err),
                });
            }
            Ok(None) if stop.asked() => break Halt::Stopped,
            Ok(None) if lock(&out).over => break Halt::Endless,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
            _ => break Halt::Slow,
        }
    };
    #[cfg(unix)]
    // SAFETY: the unreaped child leads the group that setsid made for it.
    unsafe {
        // Give Git a moment to remove its own locks.
        libc::kill(-(child.id() as i32), libc::SIGTERM);
        thread::sleep(Duration::from_millis(200));
        libc::kill(-(child.id() as i32), libc::SIGKILL);
    }
    #[cfg(windows)]
    write::job::terminate(&job);
    let _ = child.kill();
    let _ = child.wait();
    Err(halt)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::changes::tests::Repo;

    #[cfg(unix)]
    #[test]
    fn a_program_takes_an_interrupt_although_axio_ignores_it() {
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", "kill -INT $$; echo ignored"]);
        let limit = Duration::from_secs(20);
        // SAFETY: no other test here changes this or depends on it.
        let before = unsafe { libc::signal(libc::SIGINT, libc::SIG_IGN) };
        let done = run(cmd, None, Keep::First(64), limit, &Stop::default());
        // SAFETY: this puts back what was there.
        unsafe { libc::signal(libc::SIGINT, before) };
        let done = done.unwrap();
        assert_eq!((done.code, done.out), (None, Vec::new()));
    }

    #[test]
    fn git_reads_a_persons_settings_only_when_they_are_handed_in() {
        let (work, home) = (Repo::new(), Repo::new());
        home.write(".gitconfig", "[tide]\n\tmark = high\n");
        // Git finds no settings below a folder in Windows' long form.
        let folder = home.0.to_str().unwrap();
        let mut tools = Tools::new("", folder.strip_prefix(r"\\?\").unwrap_or(folder));
        let mark = |tools: &Tools| {
            let mut cmd = tools.git(&work.0);
            cmd.args(["config", "--get", "tide.mark"]);
            let limit = Duration::from_secs(20);
            let done = run(cmd, None, Keep::First(64), limit, &Stop::default()).unwrap();
            String::from_utf8(done.out).unwrap()
        };
        assert_eq!(mark(&tools), "");
        tools.settings = true;
        assert_eq!(mark(&tools), "high\n");
    }
}
