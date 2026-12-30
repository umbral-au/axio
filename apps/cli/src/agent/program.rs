//! Which program an agent is and what it gets from Axio.

mod project;

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::Duration;

use axio_agents::{Launch, Variable};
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

/// An agreed turn can use the person's own programs when the project
/// holds their whole home folder. Listing agents has no such agreement.
pub(super) fn for_turn(name: &str, project: &Path) -> Option<Program> {
    let home = std::env::home_dir().and_then(|home| home.canonicalize().ok());
    let exclude = home.is_none_or(|home| !home.starts_with(project));
    find(name, exclude.then_some(project)).ok()
}

pub(crate) enum Missing {
    NotInstalled,
    InsideProject,
}

/// The first executable on an absolute search path outside `project`.
pub(crate) fn find(name: &str, project: Option<&Path>) -> Result<Program, Missing> {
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
                if !runnable && !path.is_symlink() {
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

/// Starts `program` in `folder` as the agent's driver says, with this
/// process's own environment except for what is Axio's and what the
/// driver keeps from it.
pub(crate) fn spec(program: &Program, launch: &Launch, folder: &Path) -> Spec {
    let spec = Spec::new(&program.path, folder).envs(environment(
        std::env::vars_os(),
        launch.remove,
        launch.set,
        &program.search,
    ));
    launch.arguments.iter().fold(spec, Spec::arg)
}

/// Runs `program` for one line of text about itself, such as its version,
/// and gives whether it ended well and what it printed, and what is left of
/// it. It has as long as an agent has to start, but at most 10 seconds.
pub(crate) fn ask(
    runtime: &Runtime,
    program: &Program,
    launch: &Launch,
    folder: &Path,
    stop: &Cancel,
) -> (Option<(bool, String)>, Cleanup) {
    let spec = spec(program, launch, folder).timeout(start_limit().min(Duration::from_secs(10)));
    let Ok(outcome) = runtime.run_process(spec, stop) else {
        return (None, Cleanup::Done);
    };
    let printed = [outcome.output.head(), outcome.output.tail()].concat();
    let printed = String::from_utf8_lossy(&printed).into_owned();
    let said = (outcome.end == End::Exited(0), printed);
    let said = matches!(outcome.end, End::Exited(_)).then_some(said);
    (said, outcome.cleanup)
}

/// An error can name a version too. Only use a successful answer.
pub(crate) fn version(printed: Option<(bool, String)>) -> Option<String> {
    let (true, text) = printed? else {
        return None;
    };
    axio_agents::version(&text)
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
