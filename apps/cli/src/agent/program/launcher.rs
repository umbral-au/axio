//! The program that a launcher on the search path stands for. A version
//! manager puts one small launcher there for every command. The launcher picks
//! a version by the folder it is started in, so Axio asks the manager in the
//! home folder and starts what it names.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use axio_agents::Agent;
use axio_runtime::process::{Cleanup, End};
use axio_runtime::{Cancel, Runtime};

use super::project::File;
use super::{ENDS, Program, environed, executable, home, look, question};

/// Why a program that was found is not used, and what to do about it.
pub(crate) struct Refusal {
    /// As the list of agents has it.
    pub state: &'static str,
    pub said: String,
    pub next: String,
}

#[derive(Clone, Copy, PartialEq)]
enum Manager {
    Volta,
    Asdf,
    Mise,
}

impl Manager {
    fn name(self) -> &'static str {
        match self {
            Self::Volta => "Volta",
            Self::Asdf => "asdf",
            Self::Mise => "mise",
        }
    }

    fn command(self) -> &'static str {
        match self {
            Self::Volta => "volta",
            Self::Asdf => "asdf",
            Self::Mise => "mise",
        }
    }
}

struct Launcher {
    /// `None` for one that only looks like a launcher.
    manager: Option<Manager>,
    /// The manager's own program, if the launcher leads to it.
    program: Option<PathBuf>,
    /// The tool and version of asdf that brought the command.
    tool: Option<String>,
}

/// What `file` is a launcher of, if it is one.
fn launcher(file: &File) -> Option<Launcher> {
    let of = |manager| {
        Some(Launcher {
            manager: Some(manager),
            program: None,
            tool: None,
        })
    };
    let native = file
        .end
        .extension()
        .is_some_and(|it| it.eq_ignore_ascii_case("exe"));
    let stem = match native {
        true => file.end.file_stem(),
        false => file.end.file_name(),
    };
    let is = |name| stem.is_some_and(|it| it.eq_ignore_ascii_case(name));
    let beside = |name: &str| {
        let name = match native {
            true => format!("{name}.exe"),
            false => name.to_owned(),
        };
        Some(file.end.with_file_name(name)).filter(|it| executable(it))
    };
    if is("volta-shim") || native && beside("volta-shim").is_some() {
        let program = beside("volta");
        return of(Manager::Volta).map(|it| Launcher { program, ..it });
    }
    if is("mise") {
        let program = Some(file.end.clone());
        return of(Manager::Mise).map(|it| Launcher { program, ..it });
    }
    // Only what a manager wrote itself. A script of the person's own may add
    // to it, so that one starts as it is.
    let text = script(&file.end);
    let lines = || text.lines().map(str::trim_end);
    let mut tools = lines().filter_map(|it| it.strip_prefix("# asdf-plugin: "));
    if let Some(tool) = tools.next()
        && text.contains("asdf exec ")
    {
        let plain = |b: u8| b.is_ascii_alphanumeric() || b" ._+-".contains(&b);
        let fits = tool.split(' ').count() == 2 && tool.bytes().all(plain);
        let tool = fits.then(|| tool.to_owned());
        return of(Manager::Asdf).map(|it| Launcher { tool, ..it });
    }
    if lines().eq(["@echo off", "volta run %~n0 %*"]) {
        return of(Manager::Volta);
    }
    if lines().any(|it| matches!(it, "rem mise generated shim" | "# mise generated shim")) {
        return of(Manager::Mise);
    }
    let named = |folder: Option<&Path>, name: &str| {
        folder
            .and_then(Path::file_name)
            .is_some_and(|it| it.eq_ignore_ascii_case(name))
    };
    let shims = [&file.path, &file.end].map(|it| it.parent());
    if let Some(shims) = shims.into_iter().find(|it| named(*it, "shims")) {
        if named(shims.and_then(Path::parent), "mise") {
            return of(Manager::Mise);
        }
        // Scoop's always start the program that this file names.
        if file.path.with_extension("shim").is_file() {
            return None;
        }
    } else if !is("aqua-proxy") && !is("proto-shim") {
        return None;
    }
    Some(Launcher {
        manager: None,
        program: None,
        tool: None,
    })
}

/// The start of a script, or nothing for any other file.
fn script(path: &Path) -> String {
    let mut start = Vec::new();
    let read = fs::File::open(path).and_then(|it| it.take(64 * 1024).read_to_end(&mut start));
    let batch = path
        .extension()
        .is_some_and(|it| it.eq_ignore_ascii_case("cmd"));
    match read {
        Ok(_) if batch || start.starts_with(b"#!") => String::from_utf8_lossy(&start).into(),
        _ => String::new(),
    }
}

/// How npm has a program started: the options for Node, unless the program
/// needs none, and the program's own file.
type Script = (Option<Vec<String>>, PathBuf);

/// What `path` stands for if npm put it there. This is read, so that Axio
/// starts Node itself and no shell on Windows sees the arguments.
fn npm(path: &Path) -> Option<Script> {
    let text = script(path);
    if cfg!(windows) {
        let (options, name) = batch(&text)?;
        return Some((options, path.parent()?.join(name)));
    }
    Some((Some(shebang(&text)?), path.to_owned()))
}

/// The options in a first line such as `#!/usr/bin/env node`.
fn shebang(text: &str) -> Option<Vec<String>> {
    let line = text.lines().next()?.strip_prefix("#!")?.trim();
    let line = line.strip_prefix("/usr/bin/env ")?.trim_start();
    let mut words = words(line.strip_prefix("-S ").unwrap_or(line))?;
    (words.first()? == "node").then(|| words.split_off(1))
}

/// The last line of npm's batch file is `"%_prog%" OPTIONS "%dp0%\FILE" %*`,
/// or only the file and `%*` for a program that needs no Node.
fn batch(text: &str) -> Option<(Option<Vec<String>>, &str)> {
    if !text.contains("SET dp0=%~dp0") {
        return None;
    }
    let line = text.trim_end().lines().last()?.trim_end();
    let line = line.strip_suffix("%*")?.trim_end().strip_suffix('"')?;
    let (start, name) = line.rsplit_once(r#""%dp0%\"#)?;
    if name.contains(['%', '"']) {
        return None;
    }
    match start.rsplit_once(r#""%_prog%""#) {
        Some((_, options)) if text.contains(r#"SET "_prog=node""#) => {
            Some((Some(words(options)?), name))
        }
        None if start.trim().is_empty() => Some((None, name)),
        _ => None,
    }
}

/// Plain words. Quotes and the like stay a matter for a shell.
fn words(text: &str) -> Option<Vec<String>> {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b" ._=:/@,-".contains(&b);
    let words = text.split(' ').filter(|it| !it.is_empty());
    text.bytes()
        .all(plain)
        .then(|| words.map(str::to_owned).collect())
}

impl Program {
    /// Finds out what to start. That takes one question for each launcher on
    /// the way, so at most two, each with the time that a version check has.
    /// None is asked any more once `stopping` says so.
    pub(crate) fn resolve(
        &mut self,
        runtime: &Runtime,
        agent: Agent,
        stop: &Cancel,
        stopping: &dyn Fn() -> bool,
    ) -> (Result<(), Refusal>, Cleanup) {
        let mut asking = Asking {
            runtime,
            agent,
            stop,
            stopping,
            left: Cleanup::Done,
        };
        let done = self.follow(&mut asking);
        (done, asking.left)
    }

    fn follow(&mut self, asking: &mut Asking<'_>) -> Result<(), Refusal> {
        let command = asking.agent.version_command().program;
        let mut manager = None;
        if let Some(launcher) = launcher(&self.start) {
            self.start = asking.ask(self, command, &launcher)?;
            manager = launcher.manager;
        }
        let Some((options, script)) = npm(&self.start.path) else {
            return Ok(());
        };
        let name = asking.agent.name();
        let refuse = |said: String, next: String| Refusal {
            state: "unknown",
            said,
            next,
        };
        let file = self.project.check(&script).map_err(|_| {
            let said = format!("Axio cannot use the file that `{command}` starts.");
            refuse(said, format!("Install {name} with its own installer"))
        })?;
        let Some(options) = options else {
            self.start = file;
            return Ok(());
        };
        // It starts a package with the Node that it was installed with, and
        // Axio does not ask which one that is.
        if manager == Some(Manager::Volta) {
            return Err(Refusal {
                state: "launcher",
                said: format!(
                    "Volta keeps a Node of its own for {name}, and Axio cannot tell which one."
                ),
                next: format!("Install {name} with its own installer"),
            });
        }
        // npm's launcher on Windows takes the Node beside it first.
        let beside = self.start.path.with_file_name("node.exe");
        let node = match cfg!(windows) && beside.is_file() {
            true => self.project.check(&beside),
            false => look("node", &self.entries, &self.project),
        };
        let mut node = node.map_err(|_| {
            let said =
                format!("{name} runs with `node`, and Axio found none outside this project.");
            refuse(
                said,
                format!("Install Node, or {name} with its own installer"),
            )
        })?;
        if let Some(launcher) = launcher(&node) {
            node = asking.ask(self, "node", &launcher)?;
        }
        self.start = node;
        self.script = Some((options, file));
        Ok(())
    }
}

/// Why a manager's answer leads nowhere.
enum NoProgram {
    Unusable,
    TimedOut,
}

struct Asking<'a> {
    runtime: &'a Runtime,
    agent: Agent,
    stop: &'a Cancel,
    stopping: &'a dyn Fn() -> bool,
    left: Cleanup,
}

impl Asking<'_> {
    fn ask(&mut self, from: &Program, name: &str, of: &Launcher) -> Result<File, Refusal> {
        let agent = self.agent.name();
        let what = match (of.manager, name == "node") {
            (None, false) => format!("`{name}` looks like a launcher"),
            (None, true) => format!("{agent} runs with `{name}`, which looks like a launcher"),
            (Some(it), false) => format!("`{name}` is a launcher of {}", it.name()),
            (Some(it), true) => format!("{agent} runs with `{name}`, a launcher of {}", it.name()),
        };
        let what = format!("{what} that chooses a version by folder");
        let refuse = |next| Refusal {
            state: "launcher",
            said: format!("{what}, and Axio could not find the program behind it."),
            next,
        };
        let Some(manager) = of.manager else {
            return Err(refuse(format!("Install {agent} with its own installer")));
        };
        // What the manager reads there is then up to the project.
        let home = home().filter(|home| from.project.check(home).is_ok());
        let home =
            home.ok_or_else(|| refuse("Open a folder that does not hold your home folder".into()))?;
        let answer = self.answer(from, name, of, manager, &home);
        if matches!(answer, Err(NoProgram::TimedOut)) {
            let (manager, ask) = (manager.name(), manager.command());
            return Err(Refusal {
                said: format!("{what}, and {manager} did not answer in time."),
                ..refuse(format!(
                    "Run `{ask} which {name}` in a terminal to see why, or install {agent} with its own installer"
                ))
            });
        }
        answer.map_err(|_| {
            let default = match (manager, name) {
                (Manager::Volta, "node") => "volta install node".into(),
                (Manager::Volta, _) => format!("volta install {}", self.agent.package()),
                (Manager::Mise, "node") => "mise use --global node".into(),
                (Manager::Mise, _) => format!("mise use --global npm:{}", self.agent.package()),
                (Manager::Asdf, _) => {
                    format!("asdf set -u {}", of.tool.as_deref().unwrap_or("nodejs latest"))
                }
            };
            let since = match manager {
                Manager::Asdf => " (asdf 0.16 or later)",
                _ => "",
            };
            refuse(format!(
                "Run `{default}`{since} in a terminal to set a default version, or install {agent} with its own installer"
            ))
        })
    }

    /// The program that the manager names.
    fn answer(
        &mut self,
        from: &Program,
        name: &str,
        of: &Launcher,
        manager: Manager,
        home: &Path,
    ) -> Result<File, NoProgram> {
        let program = match &of.program {
            Some(program) => from.project.check(program),
            None => look(manager.command(), &from.entries, &from.project),
        };
        let launch = self.agent.version_command();
        let program = program.map_err(|_| NoProgram::Unusable)?;
        let spec = environed(&program.path, &launch, &from.search, home);
        let spec = question(spec, home).arg("which").arg(name).stdout_only();
        if (self.stopping)() {
            self.stop.cancel();
        }
        let outcome = self.runtime.run_process(spec, self.stop);
        let outcome = outcome.map_err(|_| NoProgram::Unusable)?;
        if outcome.cleanup != Cleanup::Done {
            self.left = outcome.cleanup;
        }
        match outcome.end {
            End::Exited(0) if !outcome.output.is_cut() => {
                named(from, outcome.output.head()).ok_or(NoProgram::Unusable)
            }
            End::TimedOut => Err(NoProgram::TimedOut),
            _ => Err(NoProgram::Unusable),
        }
    }
}

/// The program in the answer of a manager, if it is exactly one that Axio
/// can use.
fn named(from: &Program, answer: &[u8]) -> Option<File> {
    let answer = std::str::from_utf8(answer).ok()?;
    let answer = answer.strip_suffix('\n').unwrap_or(answer);
    let answer = answer.strip_suffix('\r').unwrap_or(answer);
    if answer.chars().any(char::is_control) || !Path::new(answer).is_absolute() {
        return None;
    }
    // On Windows the name may come without its ending.
    let names = ENDS
        .iter()
        .map(|end| match answer.to_ascii_lowercase().ends_with(end) {
            true => PathBuf::from(answer),
            false => PathBuf::from(format!("{answer}{end}")),
        });
    let path = names.into_iter().find(|it| executable(it))?;
    let file = from.project.check(&path).ok()?;
    launcher(&file).is_none().then_some(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_first_line_names_node_and_its_options() {
        let options = |line: &str| shebang(&format!("{line}\nrest"));
        assert_eq!(options("#!/usr/bin/env node"), Some(vec![]));
        assert_eq!(
            options("#!/usr/bin/env -S node --no-warnings --max-old-space-size=8"),
            Some(vec![
                "--no-warnings".into(),
                "--max-old-space-size=8".into()
            ])
        );
        for other in [
            "#!/bin/sh",
            "#!/usr/bin/env bash",
            "#!/opt/node/bin/node",
            "#!/usr/bin/env -S node --title='a b'",
            "",
        ] {
            assert_eq!(options(other), None, "{other}");
        }
    }

    #[test]
    fn a_batch_file_of_npm_names_what_it_starts() {
        let head = "@ECHO off\r\nGOTO start\r\n:find_dp0\r\nSET dp0=%~dp0\r\nEXIT /b\r\n:start\r\nSETLOCAL\r\nCALL :find_dp0\r\n";
        let node = "\r\nIF EXIST \"%dp0%\\node.exe\" (\r\n  SET \"_prog=%dp0%\\node.exe\"\r\n) ELSE (\r\n  SET \"_prog=node\"\r\n)\r\n\r\nendLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & set PATHEXT=%PATHEXT:;.JS;=;% & \"%_prog%\" ";
        let file = r"node_modules\@a\b\cli.js";
        assert_eq!(
            batch(&format!("{head}{node} \"%dp0%\\{file}\" %*\r\n")),
            Some((Some(vec![]), file))
        );
        assert_eq!(
            batch(&format!("{head}{node}--quiet \"%dp0%\\{file}\" %*\r\n")),
            Some((Some(vec!["--quiet".into()]), file))
        );
        let native = r"node_modules\@a\b\bin\c.exe";
        assert_eq!(
            batch(&format!("{head}\"%dp0%\\{native}\"   %*\r\n")),
            Some((None, native))
        );
        let python = node.replace("_prog=node", "_prog=python");
        for other in [
            format!("{head}{python} \"%dp0%\\{file}\" %*\r\n"),
            format!("{head}{node}\"%X%\" \"%dp0%\\{file}\" %*\r\n"),
            format!("{head}{node} \"%dp0%\\%NAME%\" %*\r\n"),
            "@echo off\r\nvolta run %~n0 %*\r\n".into(),
        ] {
            assert_eq!(batch(&other), None, "{other}");
        }
    }
}
