//! `axio agents --json`: tells Axio Desktop which other coding agents it can
//! run here, one JSON object on each line. For each it finds the program on
//! the search path and asks it, in the home folder and side by side, for its
//! version and whether someone is signed in. It skips the project, its
//! enclosing repositories and linked checkouts, even along links. At home
//! it can use the person’s own programs. It reads none of the
//! agents' own files, starts no conversation and signs nobody in.
//!
//! | Field | What it holds |
//! | --- | --- |
//! | `id`, `kind`, `name` | As a turn's `about` wants them |
//! | `program` | The absolute path of the program that would run |
//! | `version`, `lowest` | Its version, and the lowest one Axio can use |
//! | `state` | `ready`, `not_installed`, `inside_project` when Axio found it only there and did not ask it, `launcher` when Axio could not find the program that a launcher stands for, `too_old`, `not_signed_in`, or `unknown` when the program did not say or Axio could not follow the links to it |
//! | `account` | `subscription`, `api_key` or `other`, never whose it is |
//! | `plan` | The name of the plan, if the agent tells it |
//! | `sign_in` | What a person types in a terminal to sign in |
//! | `next` | One sentence on what to do when it is not ready |
//! | `modes` | Those of `read`, `review` and `alone` that a turn of it can have |
//! | `can` | As in `agent.ready` |

use std::ffi::OsString;
use std::path::Path;
use std::thread;

use axio_agents::{Access, Account, Agent, Setup, SignIn};
use axio_runtime::{Cancel, Config, Runtime};
use serde_json::{Value, json};

use crate::agent::filter::Filter;
use crate::agent::program;
use crate::agent::record::can;
use crate::json::line;
use crate::report;

pub(crate) fn main(args: impl Iterator<Item = OsString>) -> u8 {
    if !args.eq(["--json"]) {
        return report(
            2,
            "Axio Desktop uses this command to find other coding agents.",
        );
    }
    let Ok(project) = std::env::current_dir().and_then(std::fs::canonicalize) else {
        return report(1, "Could not read the working directory.");
    };
    let Ok(runtime) = Runtime::start(Config::default()) else {
        return report(1, "Could not start the I/O thread.");
    };
    let lines = thread::scope(|scope| {
        let (runtime, project) = (&runtime, project.as_path());
        let asked = Agent::ALL.map(|agent| scope.spawn(move || about(runtime, agent, project)));
        let told = asked.into_iter().filter_map(|it| it.join().ok());
        told.flat_map(|agent| line(&agent)).collect::<Vec<_>>()
    });
    crate::sessions::write_stdout(&String::from_utf8_lossy(&lines))
}

fn about(runtime: &Runtime, agent: Agent, project: &Path) -> Value {
    let command = agent.version_command().program;
    // Desktop names the program by its path in text.
    let found = program::find(command, project);
    let missing = found.as_ref().err().copied();
    let mut program = found.ok().filter(|it| it.path.to_str().is_some());
    let resolved = program
        .as_mut()
        .map(|it| it.resolve(runtime, agent, &Cancel::new(), &|| false).0);
    let refusal = resolved.and_then(Result::err);
    let program = program.filter(|_| refusal.is_none());
    let (version, sign_in) = match &program {
        None => (Err(program::VersionError::Unreadable), SignIn::Unknown),
        Some(program) => ask(runtime, agent, program),
    };
    let filter = Filter::new();
    let timed_out = matches!(version, Err(program::VersionError::TimedOut));
    let no_folder = match &version {
        Err(program::VersionError::NoFolder(refusal)) => {
            Some(format!("{} {}.", refusal.said, refusal.next))
        }
        _ => None,
    };
    let version = version.ok().and_then(|it| filter.name(&it));
    let lowest = agent.lowest_version();
    let old = version.as_deref().map(|it| agent.is_too_old(it));
    let (state, next) = match (&program, old, &sign_in) {
        (None, ..) if let Some(refusal) = &refusal => (
            refusal.state,
            Some(format!("{} {}.", refusal.said, refusal.next)),
        ),
        (None, ..) if matches!(missing, Some(program::Missing::InsideProject)) => (
            "inside_project",
            Some(format!(
                "Axio does not ask programs inside this project. Open a folder that does not hold `{command}`."
            )),
        ),
        (None, ..) if matches!(missing, Some(program::Missing::Unread)) => (
            "unknown",
            Some(format!(
                "Axio could not follow the links to `{command}`, so it did not ask it. Put the folder of the program itself on your search path."
            )),
        ),
        (None, ..) => (
            "not_installed",
            Some(format!(
                "Install {} so that `{command}` runs in a terminal.",
                agent.name()
            )),
        ),
        _ if timed_out => (
            "unknown",
            Some(format!(
                "{} did not report its version in time. Try `{command} --version` in a terminal.",
                agent.name()
            )),
        ),
        _ if no_folder.is_some() => ("unknown", no_folder),
        (_, Some(true), _) => (
            "too_old",
            Some(format!(
                "Run `{command} update` in a terminal. Axio needs {lowest} or later."
            )),
        ),
        (.., SignIn::Out) => (
            "not_signed_in",
            Some(format!("Run `{}` in a terminal.", agent.sign_in_command())),
        ),
        (_, Some(false), SignIn::In(_)) => ("ready", None),
        _ => (
            "unknown",
            Some(format!(
                "Run `{command}` in a terminal to see whether it works."
            )),
        ),
    };
    let (account, plan) = match sign_in {
        SignIn::In(Account::Subscription(plan)) => (Some("subscription"), plan),
        SignIn::In(Account::ApiKey) => (Some("api_key"), None),
        SignIn::In(Account::Other) => (Some("other"), None),
        SignIn::Out | SignIn::Unknown => (None, None),
    };
    // Only to hear what it can do. Nothing is started for it.
    let driver = agent.driver(Setup {
        folder: String::new(),
        resume: None,
        fresh: String::new(),
        model: None,
        effort: None,
        access: Access::Review,
    });
    let modes = agent.accesses().iter().map(|access| match access {
        Access::Read => "read",
        Access::Review => "review",
        Access::Alone => "alone",
    });
    json!({
        "id": agent.kind(),
        "kind": agent.kind(),
        "name": agent.name(),
        "program": program.map(|it| it.path),
        "version": version,
        "lowest": lowest,
        "state": state,
        "account": account,
        "plan": plan.map(|plan| filter.raw(&plan)),
        "sign_in": agent.sign_in_command(),
        "next": next,
        "modes": modes.collect::<Vec<_>>(),
        "can": can(driver.abilities()),
    })
}

/// Asks both at once, as each may take its time.
fn ask(
    runtime: &Runtime,
    agent: Agent,
    program: &program::Program,
) -> (Result<String, program::VersionError>, SignIn) {
    thread::scope(|scope| {
        let version = scope.spawn(|| program::version(runtime, program, agent, &Cancel::new()).0);
        let status = program::status(runtime, program, agent);
        (
            version
                .join()
                .unwrap_or(Err(program::VersionError::Unreadable)),
            status,
        )
    })
}
