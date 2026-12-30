//! The user's own shell, and the PATH it gives to agent commands and Git
//! hooks. An app opened from Finder or a launcher inherits only the system
//! folders, so tools the user installed would be missing.
use std::ffi::{OsStr, OsString};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::{ErrorKind, Read};
use std::os::{
    fd::AsRawFd,
    unix::{ffi::OsStrExt, process::CommandExt},
};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(5);
const OUTPUT: usize = 1 << 20;
const DEFAULT: &str = if cfg!(target_os = "macos") {
    "/bin/zsh"
} else {
    "/bin/bash"
};
// What macOS and Linux sessions provide before any shell has started.
pub const SYSTEM: &[&str] = if cfg!(target_os = "macos") {
    &["/usr/bin", "/bin", "/usr/sbin", "/sbin"]
} else {
    &[
        "/usr/local/sbin",
        "/usr/local/bin",
        "/usr/sbin",
        "/usr/bin",
        "/sbin",
        "/bin",
        "/usr/local/games",
        "/usr/games",
        "/snap/bin",
    ]
};
// The only inherited variables a user's shell receives. Startup files need
// them to find themselves. Anything else could be a credential.
const PASSED: [&str; 7] = [
    "USER",
    "LOGNAME",
    "LANG",
    "TMPDIR",
    "ZDOTDIR",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
];

static FOUND: OnceLock<Option<OsString>> = OnceLock::new();
// Process groups that quitting must end: shells being asked for their PATH and
// the command that sets up a new worktree.
static ASKING: Mutex<Option<Vec<i32>>> = Mutex::new(Some(Vec::new()));

/// Starts looking for the user's folders without holding up the window.
pub fn start() {
    // Without this thread the first caller of `path` looks for them.
    let _ = std::thread::Builder::new()
        .name("shell-path".into())
        .spawn(path);
}

/// The PATH for agent commands and Git hooks. Waits for the user's shell to
/// answer, for up to `LIMIT`, so call it on a worker first.
pub fn path() -> Option<OsString> {
    let inherited = std::env::var_os("PATH");
    FOUND
        .get_or_init(|| choose(inherited.as_deref(), &Shell::current(), LIMIT))
        .clone()
        .or(inherited)
}

/// Starts a program that leads a group of its own. Quitting ends that group
/// until `ended` is called, which has to be before the program is reaped.
/// Once the app quits, nothing starts any more.
pub fn start_group(cmd: &mut Command) -> std::io::Result<Child> {
    let mut groups = asking();
    let groups = groups
        .as_mut()
        .ok_or_else(|| std::io::Error::other("Axio is closing."))?;
    let child = cmd.spawn()?;
    groups.push(child.id() as i32);
    Ok(child)
}

pub fn ended(child: &Child) {
    if let Some(groups) = asking().as_mut() {
        groups.retain(|group| *group != child.id() as i32);
    }
}

/// Ends what `start_group` started when the app quits.
pub fn cancel() {
    for group in asking().take().into_iter().flatten() {
        // SAFETY: a listed group's leader has not been reaped yet.
        unsafe { libc::kill(-group, libc::SIGKILL) };
    }
}

pub(crate) fn asking() -> std::sync::MutexGuard<'static, Option<Vec<i32>>> {
    ASKING.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct Shell {
    program: PathBuf,
    home: PathBuf,
    vars: Vec<(&'static str, OsString)>,
    /// Where the user's SSH agent listens. Only a terminal they open gets it.
    pub agent: Option<OsString>,
}

impl Shell {
    pub fn new(program: impl Into<PathBuf>, home: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
            home: home.into(),
            vars: Vec::new(),
            agent: None,
        }
    }

    /// The shell and home folder of the person using the app.
    pub fn current() -> Self {
        // Trials use the default shell and their own data folder as its home,
        // so they never run a developer's startup files.
        if cfg!(any(test, feature = "navigation-trial")) {
            let home = std::env::var_os("AXIO_DIR");
            return Self::new(DEFAULT, home.unwrap_or_else(|| "/".into()));
        }
        Self::of(|name| std::env::var_os(name), std::env::home_dir())
    }

    fn of(var: impl Fn(&str) -> Option<OsString>, home: Option<PathBuf>) -> Self {
        let program = var("SHELL")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute() && p.is_file())
            .unwrap_or_else(|| DEFAULT.into());
        let home = home.filter(|p| p.is_absolute());
        Self {
            program,
            home: home.unwrap_or_else(|| "/".into()),
            vars: PASSED
                .into_iter()
                .filter_map(|name| Some((name, var(name)?)))
                .collect(),
            agent: var("SSH_AUTH_SOCK"),
        }
    }

    pub fn name(&self) -> String {
        let name = self.program.file_name().unwrap_or_default();
        name.to_string_lossy().into_owned()
    }

    /// An interactive login shell in a cleared environment.
    pub fn login(&self, path: impl AsRef<OsStr>) -> Command {
        let mut cmd = Command::new(&self.program);
        // Shells differ in their options, but all of them read a leading dash
        // as login(1) means it.
        let mut name = OsString::from("-");
        name.push(self.program.file_name().unwrap_or_default());
        cmd.arg0(name)
            .env_clear()
            .env(
                "LANG",
                if cfg!(target_os = "linux") {
                    "C.UTF-8"
                } else {
                    "en_US.UTF-8"
                },
            )
            .envs(self.vars.iter().map(|(name, value)| (name, value)))
            .env("HOME", &self.home)
            .env("PATH", path)
            .env("SHELL", &self.program)
            .env("TERM", "xterm-256color");
        cmd
    }

    fn ask(&self, limit: Duration) -> Option<OsString> {
        let deadline = Instant::now() + limit;
        let token = || format!("axio{:016x}", RandomState::new().build_hasher().finish());
        let (one, two) = (token(), token());
        // sh prints PATH the same way whatever the user's shell calls it. The
        // two halves of each marker meet only in its output, so a shell that
        // echoes this command does not print one. After exec no exit hook of
        // the user's shell is left to interrupt.
        let print = format!(
            r#"exec /bin/sh -c 'printf "%s%s%s%s%s" "$1" "$2" "$PATH" "$2" "$1"' sh {one} {two}"#
        );
        let mut cmd = self.login(std::env::join_paths(SYSTEM).ok()?);
        cmd.args(["-i", "-c", &print])
            .current_dir(&self.home)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        // SAFETY: setsid is async-signal-safe. Its own session keeps the shell
        // away from a terminal the app was started in.
        unsafe {
            cmd.pre_exec(|| {
                if libc::setsid() < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        crate::work::default_interrupt(&mut cmd);
        let mut child = start_group(&mut cmd).ok()?;
        let answer = child.stdout.take().and_then(|out| {
            let (start, end) = (format!("{one}{two}"), format!("{two}{one}"));
            between(out, start.as_bytes(), end.as_bytes(), deadline)
        });
        ended(&child);
        // SAFETY: the unreaped child still owns the group it leads.
        unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL) };
        let _ = child.wait();
        absolute(OsStr::from_bytes(&answer?))
    }
}

/// What `out` prints between the two markers before the deadline.
fn between(mut out: ChildStdout, start: &[u8], end: &[u8], deadline: Instant) -> Option<Vec<u8>> {
    let find = |text: &[u8], marker: &[u8]| text.windows(marker.len()).position(|w| w == marker);
    let mut text = Vec::new();
    let mut bytes = [0; 8192];
    while text.len() < OUTPUT {
        let left = deadline.checked_duration_since(Instant::now())?;
        let mut ready = libc::pollfd {
            fd: out.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: `ready` is one valid entry for a descriptor `out` keeps open.
        if unsafe { libc::poll(&mut ready, 1, left.as_millis() as i32 + 1) } < 1 {
            continue;
        }
        let n = match out.read(&mut bytes) {
            Ok(0) => return None,
            Ok(n) => n,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return None,
        };
        // Search only what is new, plus a marker that the last read cut.
        let from = text.len().saturating_sub(end.len());
        text.extend_from_slice(&bytes[..n]);
        if let Some(stop) = find(&text[from..], end) {
            let text = &text[..from + stop];
            let begin = find(text, start)? + start.len();
            return Some(text[begin..].to_vec());
        }
    }
    None
}

fn choose(inherited: Option<&OsStr>, shell: &Shell, limit: Duration) -> Option<OsString> {
    let short = inherited
        .filter(|path| !path.is_empty())
        .is_none_or(|path| {
            std::env::split_paths(path).all(|p| SYSTEM.iter().any(|s| p.as_os_str() == *s))
        });
    short
        .then(|| shell.ask(limit).or_else(|| usual(&shell.home)))
        .flatten()
}

// A relative folder would run programs from whichever project is open.
fn absolute(path: &OsStr) -> Option<OsString> {
    let folders: Vec<_> = std::env::split_paths(path)
        .filter(|p| p.is_absolute())
        .collect();
    (!folders.is_empty())
        .then(|| std::env::join_paths(folders).ok())
        .flatten()
}

/// Where common installers put programs, for when the shell cannot say.
fn usual(home: &Path) -> Option<OsString> {
    let own = [".cargo/bin", ".local/bin", ".local/share/mise/shims"].map(|f| home.join(f));
    let shared = [
        "/opt/homebrew/opt/rustup/bin",
        "/opt/homebrew/bin",
        "/usr/local/bin",
    ];
    let rest = SYSTEM.iter().filter(|f| !shared.contains(f));
    let folders = own
        .into_iter()
        // PATH cannot hold a folder whose name has a colon.
        .filter(|f| std::env::join_paths([f]).is_ok())
        .chain(shared.iter().chain(rest).map(PathBuf::from));
    std::env::join_paths(folders).ok()
}

#[cfg(test)]
pub mod tests;
