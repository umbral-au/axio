//! Which program an agent is and what it gets from Axio.

mod project;

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::Duration;

use axio_agents::{Agent, Launch, SignIn, Variable};
use axio_runtime::process::{Cleanup, End, Spec};
use axio_runtime::{Cancel, Runtime};

/// How long an agent may take to answer once it is started, which a test can shorten.
pub(super) fn start_limit() -> Duration {
    #[cfg(debug_assertions)]
    if let Some(millis) = std::env::var("AXIO_DEV_AGENT_START_MS")
        .ok()
        .and_then(|value| value.parse().ok())
    {
        return Duration::from_millis(millis);
    }
    Duration::from_secs(60)
}

/// Keep the accepted search path with the program. A launcher may in turn
/// use PATH to find its interpreter.
pub(crate) struct Program {
    pub path: PathBuf,
    search: OsString,
}

pub(crate) enum Missing {
    NotInstalled,
    InsideProject,
}

/// The first executable on an absolute search path outside `project`.
pub(crate) fn find(name: &str, project: &Path) -> Result<Program, Missing> {
    let ends: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd"]
    } else {
        &[""]
    };
    let project = project::Project::new(project);
    let search = std::env::var_os("PATH").ok_or(Missing::NotInstalled)?;
    let mut entries = Vec::new();
    let mut found = None;
    let mut missing = Missing::NotInstalled;
    for entry in std::env::split_paths(&search).filter(|p| p.is_absolute() && p.is_dir()) {
        let outside = project.outside(&entry);
        if found.is_none() {
            for end in ends {
                let path = entry.join(format!("{name}{end}"));
                let runnable = executable(&path);
                if !runnable && (!path.is_symlink() || matches!(path.try_exists(), Ok(false))) {
                    continue;
                }
                // An unresolved link cannot establish that the agent is outside.
                if !outside || !project.outside(&path) {
                    missing = Missing::InsideProject;
                } else if runnable {
                    found = Some(path);
                    break;
                }
            }
        }
        if outside {
            entries.push(entry);
        }
    }
    Ok(Program {
        path: found.ok_or(missing)?,
        search: std::env::join_paths(entries).map_err(|_| Missing::NotInstalled)?,
    })
}

#[cfg(unix)]
fn executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let metadata = std::fs::metadata(path);
    metadata.is_ok_and(|it| it.is_file() && it.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn executable(path: &Path) -> bool {
    path.is_file()
}

/// Apply the driver's arguments and environment changes to the program
/// and search path chosen together.
pub(crate) fn spec(program: &Program, launch: &Launch, folder: &Path) -> Spec {
    let spec = Spec::new(&program.path, folder).envs(environment(
        std::env::vars_os(),
        launch.remove,
        launch.set,
        &program.search,
    ));
    launch.arguments.iter().fold(spec, Spec::arg)
}

fn probe(program: &Program, launch: &Launch, folder: &Path) -> Spec {
    spec(program, launch, folder).timeout(start_limit().min(Duration::from_secs(10)))
}

pub(crate) enum VersionError {
    Unreadable,
    TimedOut,
}

pub(crate) fn version(
    runtime: &Runtime,
    program: &Program,
    agent: Agent,
    folder: &Path,
    stop: &Cancel,
) -> (Result<String, VersionError>, Cleanup) {
    let spec = probe(program, &agent.version_command(), folder).stdout_only();
    let Ok(outcome) = runtime.run_process(spec, stop) else {
        return (Err(VersionError::Unreadable), Cleanup::Done);
    };
    let read = match outcome.end {
        End::Exited(0) if !outcome.output.is_cut() => std::str::from_utf8(outcome.output.head())
            .ok()
            .and_then(|line| agent.read_version(line))
            .ok_or(VersionError::Unreadable),
        End::TimedOut => Err(VersionError::TimedOut),
        _ => Err(VersionError::Unreadable),
    };
    (read, outcome.cleanup)
}

/// Sign-in status can come on either stream, even when the command fails.
pub(crate) fn status(runtime: &Runtime, program: &Program, agent: Agent, folder: &Path) -> SignIn {
    let spec = probe(program, &agent.sign_in_status_command(), folder);
    let Ok(outcome) = runtime.run_process(spec, &Cancel::new()) else {
        return SignIn::Unknown;
    };
    let End::Exited(code) = outcome.end else {
        return SignIn::Unknown;
    };
    let printed = [outcome.output.head(), outcome.output.tail()].concat();
    agent.sign_in(code == 0, &String::from_utf8_lossy(&printed))
}

fn environment(
    all: impl Iterator<Item = (OsString, OsString)>,
    remove: &[Variable],
    set: &[(&str, &str)],
    search: &OsStr,
) -> Vec<(OsString, OsString)> {
    let is = |name: &OsStr, other: &str| match cfg!(windows) {
        true => name.eq_ignore_ascii_case(other),
        false => name == other,
    };
    let own = |name: &OsStr| {
        let start = name.as_encoded_bytes().get(..5);
        start.is_some_and(|start| start.eq_ignore_ascii_case(b"AXIO_"))
    };
    let mut vars: Vec<_> = all
        .filter(|(name, _)| {
            !own(name)
                && !is(name, "PATH")
                && !(cfg!(windows) && is(name, "NoDefaultCurrentDirectoryInExePath"))
                && !remove.iter().any(|it| is(name, it.name))
                && !set.iter().any(|(key, _)| is(name, key))
        })
        .collect();
    vars.extend(set.iter().map(|&(name, value)| (name.into(), value.into())));
    vars.push(("PATH".into(), search.into()));
    #[cfg(windows)]
    vars.push(("NoDefaultCurrentDirectoryInExePath".into(), "1".into()));
    vars
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_gets_all_but_what_is_axios_or_would_mislead_it() {
        let all = [
            ("PATH", "/bin"),
            ("AXIO_DIR", "/data"),
            ("AXIO_DEV_KEY", "made up"),
            ("axio_model", "x"),
            ("AXIOM", "stays"),
            ("OUTER", "1"),
            ("PROVIDER_API_KEY", "how the person signs in"),
        ];
        let all = all.map(|(name, value)| (name.into(), value.into()));
        let remove = [Variable {
            name: "OUTER",
            why: "a test",
        }];
        let left = environment(all.into_iter(), &remove, &[], OsStr::new("/outside"));
        let names: Vec<_> = left
            .iter()
            .map(|(name, _)| name.to_str().unwrap())
            .collect();
        let expected = ["AXIOM", "PROVIDER_API_KEY", "PATH"];
        #[cfg(windows)]
        let expected = [expected.as_slice(), &["NoDefaultCurrentDirectoryInExePath"]].concat();
        assert_eq!(names, expected);
        assert_eq!(left[2].1, "/outside");
    }
}
