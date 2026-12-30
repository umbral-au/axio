//! Which program an agent is and what it gets from Axio.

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

/// An agreed turn can use the person's own programs when the project
/// holds their whole home folder. Listing agents has no such agreement.
pub(super) fn for_turn(name: &str, project: &Path) -> Option<PathBuf> {
    let home = std::env::home_dir().and_then(|home| home.canonicalize().ok());
    let exclude = home.is_none_or(|home| !home.starts_with(project));
    find(name, exclude.then_some(project))
}

/// The first executable on an absolute search path outside `project`.
pub(crate) fn find(name: &str, project: Option<&Path>) -> Option<PathBuf> {
    let ends: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd"]
    } else {
        &[""]
    };
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .filter(|entry| entry.is_absolute())
        .flat_map(|entry| {
            ends.iter()
                .map(move |end| entry.join(format!("{name}{end}")))
        })
        .find(|program| {
            // Check the target and the folders on the way. A project can
            // supply a link to a program or a search folder outside it.
            let outside = |real: PathBuf| project.is_none_or(|it| !real.starts_with(it));
            executable(program)
                && program
                    .ancestors()
                    .take_while(|path| path.is_absolute())
                    .all(|path| path.canonicalize().is_ok_and(outside))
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
pub(crate) fn spec(program: &Path, launch: &Launch, folder: &Path) -> Spec {
    let spec = Spec::new(program, folder).envs(environment(std::env::vars_os(), launch.remove));
    launch.arguments.iter().fold(spec, Spec::arg)
}

/// Runs `program` for one line of text about itself, such as its version,
/// and gives whether it ended well and what it printed, and what is left of
/// it. It has as long as an agent has to start, but at most 10 seconds.
pub(crate) fn ask(
    runtime: &Runtime,
    program: &Path,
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

fn environment(
    all: impl Iterator<Item = (OsString, OsString)>,
    remove: &[Variable],
) -> Vec<(OsString, OsString)> {
    let is = |name: &OsStr, other: &str| match cfg!(windows) {
        true => name.eq_ignore_ascii_case(other),
        false => name == other,
    };
    let own = |name: &OsStr| {
        let start = name.as_encoded_bytes().get(..5);
        start.is_some_and(|start| start.eq_ignore_ascii_case(b"AXIO_"))
    };
    all.filter(|(name, _)| !own(name) && !remove.iter().any(|it| is(name, it.name)))
        .collect()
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
        let left = environment(all.into_iter(), &remove);
        let names: Vec<_> = left
            .iter()
            .map(|(name, _)| name.to_str().unwrap())
            .collect();
        assert_eq!(names, ["PATH", "AXIOM", "PROVIDER_API_KEY"]);
    }
}
