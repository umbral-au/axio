// Writes are never issued by the comparison reader. The user has chosen
// a trusted checkout and confirmed a specific operation. Git still runs
// normal hooks, clean filters and configured signing.
use std::ffi::{OsStr, OsString};
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const IDENTITY: &str = "Set a Git author and email for this repository before committing.";
const FAILED: &str = "Git declined the change. Check hooks, signing and the index before retrying.";
const UNCERTAIN: &str = "Git did not finish normally. Check the branch and index before retrying.";

/// What Git may use of the person's own. By default that is nothing. Each
/// command asks for it anew, once its time is running.
#[derive(Default)]
pub struct Own {
    /// Read their settings and those of the computer, as Git in a terminal does.
    pub settings: bool,
    /// Variables that name their folders, such as `HOME`.
    pub folders: Vec<(&'static str, OsString)>,
    /// Where hooks look for programs. Folders in the project are left out.
    pub path: Option<OsString>,
}

// Hooks may run any program outside the project, never one it contains.
fn search(cmd: &mut Command, root: &Path, path: &OsStr) {
    let folders = std::env::split_paths(path).filter(|p| external(root, p));
    if let Ok(safe) = std::env::join_paths(folders) {
        cmd.env("PATH", safe);
    }
}

pub(super) fn external(root: &Path, p: &Path) -> bool {
    p.is_absolute()
        && !p.starts_with(root)
        && p.canonicalize().is_ok_and(|path| {
            !path
                .ancestors()
                .any(|parent| super::storage::same(parent, root))
        })
}

fn command(root: &Path, own: &dyn Fn(&Path) -> Own) -> Command {
    let mut cmd = super::git_command();
    // Start with the same absolute Git binary and cleared environment as
    // the reader. In particular, never inherit GIT_DIR or GIT_INDEX_FILE.
    let own = own(root);
    if own.settings {
        cmd.env_remove("GIT_CONFIG_GLOBAL");
    } else {
        cmd.env("GIT_CONFIG_NOSYSTEM", "1");
    }
    for (key, value) in &own.folders {
        cmd.env(key, value);
    }
    if let Some(path) = &own.path {
        search(&mut cmd, root, path);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    cmd.current_dir(root)
        .env("GIT_ALLOW_PROTOCOL", "")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .args([
            "--no-pager",
            "--literal-pathspecs",
            "--no-replace-objects",
            "-c",
            "user.useConfigOnly=true",
            "-c",
            "core.fsmonitor=false",
        ]);
    cmd
}

// An unreadable branch must not turn Unstage into removal. Only a
// genuinely absent ref is an empty starting point for a new branch.
pub(super) fn head(root: &Path, deadline: Instant) -> Result<(String, String), &'static str> {
    const BAD: &str = "Git could not verify the current branch and commit.";
    let name = super::git(root, &["symbolic-ref", "-q", "HEAD"], None, 4096, deadline)?;
    let branch = match name.code {
        Some(0) if !name.capped => std::str::from_utf8(&name.out)
            .ok()
            .map(str::trim_end)
            .and_then(|s| s.strip_prefix("refs/heads/"))
            .filter(|s| axio_protocol::review_text::visible(s, false))
            .ok_or(BAD)?
            .to_owned(),
        Some(1) => String::new(),
        _ => return Err(BAD),
    };
    let current = super::git(
        root,
        &["rev-parse", "-q", "--verify", "HEAD^{commit}"],
        None,
        256,
        deadline,
    )?;
    if current.ok && !current.capped {
        return Ok((branch, super::line(&current.out)));
    }
    let reference = format!("refs/heads/{branch}");
    if branch.is_empty()
        || super::git(
            root,
            &["show-ref", "--exists", &reference],
            None,
            256,
            deadline,
        )?
        .code
            != Some(2)
    {
        return Err(BAD);
    }
    Ok((branch, String::new()))
}

pub(super) fn identity(root: &Path, own: &dyn Fn(&Path) -> Own) -> Result<String, &'static str> {
    let read = |key: &str| {
        let raw = execute(root, &["var", key], None, true, Duration::from_secs(5), own).ok()?;
        let line = std::str::from_utf8(&raw)
            .ok()?
            .trim_end_matches(['\r', '\n']);
        let (name, _) = line.rsplit_once("> ")?;
        let id = format!("{name}>");
        (id.len() <= 512 && id.contains(" <") && axio_protocol::review_text::visible(&id, false))
            .then_some(id)
    };
    let author = read("GIT_AUTHOR_IDENT").ok_or(IDENTITY)?;
    let committer = read("GIT_COMMITTER_IDENT").ok_or(IDENTITY)?;
    if committer == author {
        Ok(author)
    } else {
        Ok(format!("{author} · Committed by {committer}"))
    }
}

pub(super) fn run(
    root: &Path,
    args: &[&str],
    input: Option<&[u8]>,
    own: &dyn Fn(&Path) -> Own,
) -> Result<(), &'static str> {
    execute(root, args, input, false, Duration::from_secs(60), own).map(|_| ())
}

fn execute(
    root: &Path,
    args: &[&str],
    input: Option<&[u8]>,
    capture: bool,
    limit: Duration,
    own: &dyn Fn(&Path) -> Own,
) -> Result<Vec<u8>, &'static str> {
    let deadline = Instant::now() + limit;
    // stderr and hook output may contain credentials. Never echo them to a
    // chat or diagnostic log. Only the local identity query needs stdout.
    let mut child = command(root, own)
        .args(args)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(if capture {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Git is not available.")?;
    #[cfg(windows)]
    let Some(job) = job::attach(&child) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(UNCERTAIN);
    };
    let (send, recv) = mpsc::channel();
    let writer = child.stdin.take().zip(input.map(<[u8]>::to_vec));
    let reader = child.stdout.take();
    thread::spawn(move || {
        let mut out = Vec::new();
        if let Some((mut pipe, text)) = writer
            && pipe.write_all(&text).is_err()
        {
            return;
        }
        if let Some(pipe) = reader
            && (pipe.take(4097).read_to_end(&mut out).is_err() || out.len() > 4096)
        {
            return;
        }
        let _ = send.send(out);
    });
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => {
                return recv
                    .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    .map_err(|_| UNCERTAIN);
            }
            Ok(Some(_)) => return Err(FAILED),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
            _ => {
                #[cfg(unix)]
                // SAFETY: an unreaped child owns the group we created at spawn.
                unsafe {
                    // Give Git time to remove its own locks. It might be
                    // waiting on an unresponsive hook. Never remove a lock
                    // ourselves or signal the group after reaping Git.
                    libc::kill(-(child.id() as i32), libc::SIGTERM);
                    thread::sleep(Duration::from_millis(200));
                    libc::kill(-(child.id() as i32), libc::SIGKILL);
                }
                #[cfg(windows)]
                job::terminate(&job);
                let _ = child.kill();
                let _ = child.wait();
                return Err(UNCERTAIN);
            }
        }
    }
}

#[cfg(windows)]
pub(super) mod job {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, TerminateJobObject,
    };
    pub fn attach(child: &std::process::Child) -> Option<OwnedHandle> {
        // SAFETY: create an unnamed private job. The owned handle closes
        // exactly once, including on failed assignment.
        unsafe {
            let raw = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if raw.is_null() {
                return None;
            }
            let job = OwnedHandle::from_raw_handle(raw);
            (AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) != 0)
                .then_some(job)
        }
    }
    pub fn terminate(job: &OwnedHandle) {
        // SAFETY: the owned handle refers only to this Git action's job.
        unsafe {
            TerminateJobObject(job.as_raw_handle(), 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::changes::tests::{Repo, plain};

    // Nothing of the person who runs the tests.
    #[cfg(unix)]
    fn command(root: &Path) -> Command {
        super::command(root, &|_| Own::default())
    }
    fn identity(root: &Path) -> Result<String, &'static str> {
        super::identity(root, &|_| Own::default())
    }
    fn run(root: &Path, args: &[&str], input: Option<&[u8]>) -> Result<(), &'static str> {
        super::run(root, args, input, &|_| Own::default())
    }
    fn execute(
        root: &Path,
        args: &[&str],
        input: Option<&[u8]>,
        capture: bool,
        limit: Duration,
    ) -> Result<Vec<u8>, &'static str> {
        super::execute(root, args, input, capture, limit, &|_| Own::default())
    }

    fn fixture() -> Repo {
        let repo = Repo::new();
        repo.git(&["config", "user.name", "Example"]);
        repo.git(&["config", "user.email", "test@example.invalid"]);
        repo.write("edit.txt", "saved\n");
        repo.git(&["add", "edit.txt"]);
        repo
    }

    #[test]
    fn a_local_commit_uses_configured_identity_and_stdin_only() {
        let r = Repo::new();
        assert!(identity(&r.0).is_err());
        let r = fixture();
        assert_eq!(identity(&r.0).unwrap(), "Example <test@example.invalid>");
        run(
            &r.0,
            &["commit", "-F", "-"],
            Some(b"test: record staged file\n"),
        )
        .unwrap();
        assert_eq!(
            r.git(&["log", "-1", "--format=%s"]),
            "test: record staged file"
        );
        assert_eq!(r.git(&["log", "-1", "--format=%an"]), "Example");
        assert_eq!(r.git(&["status", "--porcelain"]), "");
    }

    #[test]
    fn user_hooks_can_refuse_a_write_without_leaking_their_output() {
        let r = fixture();
        install_hook(
            &r,
            "#!/bin/sh\n[ -z \"$GIT_TERMINAL_PROMPT\" ] && exit 0\necho private-marker > denied\necho private-marker >&2\nexit 1\n",
        );
        let err = run(&r.0, &["commit", "-F", "-"], Some(b"test: refused\n")).unwrap_err();
        assert!(!err.contains("private-marker"));
        assert!(r.0.join("denied").exists());
        assert_eq!(r.git(&["rev-list", "--all", "--count"]), "0");
        assert_eq!(r.git(&["show", ":edit.txt"]), "saved");
    }

    fn install_hook(r: &Repo, script: &str) {
        r.write("hooks/pre-commit", script);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(
                r.0.join("hooks/pre-commit"),
                std::fs::Permissions::from_mode(0o700),
            )
            .unwrap();
        }
        r.git(&["config", "core.hooksPath", "hooks"]);
    }

    #[test]
    fn timed_out_git_is_not_reported_as_an_ordinary_rejection() {
        let r = fixture();
        install_hook(&r, "#!/bin/sh\nsleep 7\n");
        let start = Instant::now();
        assert_eq!(
            execute(
                &r.0,
                &["commit", "-F", "-"],
                Some(b"test: slow\n"),
                false,
                Duration::from_millis(500)
            ),
            Err(UNCERTAIN)
        );
        assert!(start.elapsed() < Duration::from_secs(5));
        #[cfg(unix)]
        assert!(!r.0.join(".git/index.lock").exists());
    }
    #[cfg(unix)]
    #[test]
    fn hooks_find_the_users_tools_but_not_a_projects_own() {
        use std::os::unix::fs::PermissionsExt;
        let (r, tools) = (fixture(), Repo::new());
        for (folder, says) in [(&r, "project"), (&tools, "user")] {
            folder.write("bin/tide-lint", &format!("#!/bin/sh\necho {says} > ran\n"));
            let tool = folder.0.join("bin/tide-lint");
            std::fs::set_permissions(tool, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        install_hook(&r, "#!/bin/sh\ntide-lint\n");
        assert!(run(&r.0, &["commit", "-m", "test: no tools"], None).is_err());
        let path = std::env::join_paths([
            r.0.join("bin"),
            tools.0.join("bin"),
            "/usr/bin".into(),
            "/bin".into(),
        ]);
        let mut cmd = command(&r.0);
        search(&mut cmd, &r.0, &path.unwrap());
        let done = cmd
            .args(["commit", "--quiet", "-m", "test: found"])
            .status();
        assert!(done.unwrap().success());
        assert_eq!(std::fs::read_to_string(r.0.join("ran")).unwrap(), "user\n");
    }
    #[test]
    fn hooks_cannot_find_programs_from_project_path_entries() {
        let repo = Repo::new();
        let sub = repo.0.join("bin");
        std::fs::create_dir(&sub).unwrap();
        assert!(!external(&repo.0, &sub));
        assert!(!external(&repo.0, Path::new("bin")));
        assert!(external(&repo.0, repo.0.parent().unwrap()));
        #[cfg(unix)]
        {
            let other = Repo::new();
            let alias = other.0.join("programs");
            std::os::unix::fs::symlink(&sub, &alias).unwrap();
            assert!(!external(&repo.0, &alias));
        }
    }

    #[test]
    fn git_gets_only_what_the_caller_hands_in() {
        let (r, person) = (Repo::new(), Repo::new());
        std::fs::create_dir_all(r.0.join("bin")).unwrap();
        let path = std::env::join_paths([r.0.join("bin"), person.0.clone()]).unwrap();
        let sees = |own: &dyn Fn(&Path) -> Own| {
            let cmd = super::command(&r.0, own);
            let get = |key: &str| {
                let mut all = cmd.get_envs();
                all.find(|(k, _)| *k == key)
                    .and_then(|(_, v)| v.map(OsStr::to_owned))
            };
            ["GIT_CONFIG_GLOBAL", "GIT_CONFIG_NOSYSTEM", "HOME", "PATH"].map(get)
        };
        let [global, system, home, tools] = sees(&|_| Own::default());
        assert_eq!(
            global.unwrap(),
            if cfg!(windows) { "NUL" } else { "/dev/null" }
        );
        assert_eq!(system.unwrap(), "1");
        assert!(home.is_none() && !tools.unwrap().to_str().unwrap().contains("axio-changes"));
        let own = |_: &Path| Own {
            settings: true,
            folders: vec![("HOME", plain(&person.0))],
            path: Some(path.clone()),
        };
        let [global, system, home, tools] = sees(&own);
        assert!(global.is_none() && system.is_none());
        assert_eq!(home.unwrap(), plain(&person.0));
        assert_eq!(tools.unwrap(), person.0);

        person.write(
            ".gitconfig",
            "[user]\n\tname = Tide\n\temail = tide@example.invalid\n",
        );
        assert!(identity(&r.0).is_err());
        let named = super::identity(&r.0, &own).unwrap();
        assert_eq!(named, "Tide <tide@example.invalid>");
    }
}
