//! Which program an agent is and what it gets from Axio.

mod launcher;
mod project;

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::Duration;

use axio_agents::{Agent, Launch, SignIn, Variable};
use axio_runtime::process::{Cleanup, End, Spec, StartError};
use axio_runtime::{Cancel, Runtime};

use launcher::Refusal;
use project::{File, Project};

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
    /// Where the search path has it, which is what a person agrees to.
    pub path: PathBuf,
    /// The program to start for it.
    start: File,
    /// What that program runs, if it is Node, after these options.
    script: Option<(Vec<String>, File)>,
    entries: Entries,
    search: OsString,
    project: Project,
}

/// The folders on the search path, and why some of them are not used.
type Entries = Vec<(PathBuf, Option<Missing>)>;

#[derive(Clone, Copy, Debug)]
pub(crate) enum Missing {
    NotInstalled,
    InsideProject,
    /// A link that leads in a circle, too far or to something Axio cannot
    /// read, so nobody can tell whose program it is.
    Unread,
}

const ENDS: &[&str] = if cfg!(windows) {
    &[".exe", ".cmd"]
} else {
    &[""]
};

/// The first executable on an absolute search path outside `project`.
pub(crate) fn find(name: &str, project: &Path) -> Result<Program, Missing> {
    let project = Project::new(project);
    let search = std::env::var_os("PATH").ok_or(Missing::NotInstalled)?;
    let entries = std::env::split_paths(&search).filter(|p| p.is_absolute() && p.is_dir());
    let entries: Entries = entries
        .map(|entry| {
            let refused = project.check(&entry).err();
            (entry, refused)
        })
        .collect();
    let start = look(name, &entries, &project)?;
    let accepted = entries.iter().filter(|(_, refused)| refused.is_none());
    let search = std::env::join_paths(accepted.map(|(entry, _)| entry));
    Ok(Program {
        path: start.path.clone(),
        start,
        script: None,
        search: search.map_err(|_| Missing::NotInstalled)?,
        entries,
        project,
    })
}

fn look(name: &str, entries: &Entries, project: &Project) -> Result<File, Missing> {
    let mut missing = Missing::NotInstalled;
    for (entry, refused) in entries {
        for end in ENDS {
            let path = entry.join(format!("{name}{end}"));
            let runnable = executable(&path);
            if !runnable && (!path.is_symlink() || matches!(path.try_exists(), Ok(false))) {
                continue;
            }
            match refused.map_or_else(|| project.check(&path), Err) {
                Err(refused) => missing = refused,
                Ok(file) if runnable => return Ok(file),
                Ok(_) => {}
            }
        }
    }
    Err(missing)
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

impl Program {
    /// The files that are started for it, in their order.
    pub(crate) fn started(&self) -> impl Iterator<Item = &Path> {
        let files = std::iter::once(&self.start).chain(self.script.iter().map(|(_, file)| file));
        files.map(|file| file.path.as_path())
    }

    /// Whether all of it still leads to the files that were checked.
    pub(crate) fn unchanged(&self) -> bool {
        let mut files = std::iter::once(&self.start).chain(self.script.iter().map(|(_, it)| it));
        files.all(|file| self.project.still(file))
    }

    /// What `agent` is asked about itself, at home or else in the temporary
    /// folder.
    fn asked(&self, agent: Agent, launch: &Launch) -> Result<Spec, VersionError> {
        let folders = home().into_iter().chain([std::env::temp_dir()]);
        let mut folders = folders.filter(|it| self.project.check(it).is_ok());
        let folder = folders.next().ok_or_else(|| {
            VersionError::NoFolder(Refusal {
                state: "unknown",
                said: format!(
                    "Axio found no folder outside this project to ask {} for its version in.",
                    agent.name()
                ),
                next: "Open a folder that holds neither your home folder nor the temporary one"
                    .into(),
            })
        })?;
        match self.unchanged() {
            true => Ok(question(spec(self, launch, &folder), &folder)),
            false => Err(VersionError::Changed),
        }
    }
}

/// Apply the driver's arguments and environment changes to the program
/// and search path chosen together.
pub(crate) fn spec(program: &Program, launch: &Launch, folder: &Path) -> Spec {
    let mut spec = environed(&program.start.path, launch, &program.search, folder);
    if let Some((options, script)) = &program.script {
        spec = options.iter().fold(spec, Spec::arg).arg(&script.path);
    }
    launch.arguments.iter().fold(spec, Spec::arg)
}

fn environed(program: &Path, launch: &Launch, search: &OsStr, folder: &Path) -> Spec {
    Spec::new(program, folder).envs(environment(
        std::env::vars_os(),
        launch.remove,
        launch.set,
        search,
    ))
}

/// A short question, which an agent or a launcher is asked at home so that no
/// project has a part in the answer through its folder or the search path.
fn question(spec: Spec, home: &Path) -> Spec {
    let spec = spec.timeout(start_limit().min(Duration::from_secs(10)));
    match cfg!(unix) {
        // What Axio inherited names the folder that Axio runs in.
        true => spec.env("PWD", home),
        false => spec,
    }
}

fn home() -> Option<PathBuf> {
    std::env::home_dir().filter(|home| home.is_dir())
}

pub(crate) enum VersionError {
    /// The project has a part in every folder to ask it in.
    NoFolder(Refusal),
    /// It is another program than the one that was found.
    Changed,
    NotStarted(StartError),
    /// It ended with an error of its own.
    Failed,
    Unreadable,
    TimedOut,
}

pub(crate) fn version(
    runtime: &Runtime,
    program: &Program,
    agent: Agent,
    stop: &Cancel,
) -> (Result<String, VersionError>, Cleanup) {
    let spec = match program.asked(agent, &agent.version_command()) {
        Ok(spec) => spec.stdout_only(),
        Err(error) => return (Err(error), Cleanup::Done),
    };
    let outcome = match runtime.run_process(spec, stop) {
        Ok(outcome) => outcome,
        Err(error) => return (Err(VersionError::NotStarted(error)), Cleanup::Done),
    };
    let read = match outcome.end {
        End::Exited(0) if outcome.output.is_cut() => Err(VersionError::Unreadable),
        End::Exited(0) => std::str::from_utf8(outcome.output.head())
            .ok()
            .and_then(|line| agent.read_version(line))
            .ok_or(VersionError::Unreadable),
        End::TimedOut => Err(VersionError::TimedOut),
        _ => Err(VersionError::Failed),
    };
    (read, outcome.cleanup)
}

/// Sign-in status can come on either stream, even when the command fails.
pub(crate) fn status(runtime: &Runtime, program: &Program, agent: Agent) -> SignIn {
    let Ok(spec) = program.asked(agent, &agent.sign_in_status_command()) else {
        return SignIn::Unknown;
    };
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
