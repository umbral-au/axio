//! A made-up agent. It is this test program, started again by a small script
//! that stands as `claude` or `codex` on a search path of the test's own, so
//! no test ever finds a real one. It follows `agent/script.json` in the
//! workspace, one step at a time, and notes in `agent` how it was started
//! and all that it was told.

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, Lines, StdinLock};
use std::time::Duration;

use super::super::runs::wait_for;
use super::super::*;
use serde_json::json;

const PLACE: &str = "MADE_UP_AGENT";
const CHILD: &str = "MADE_UP_CHILD";

/// The file that Axio finds as `program` in the folder `dir`.
pub fn file(dir: &Path, program: &str) -> PathBuf {
    let end = if cfg!(windows) { ".cmd" } else { "" };
    dir.join(format!("{program}{end}"))
}

/// Writes a script for the system's own shell that can be run.
pub fn put_script(path: &Path, unix: &str, windows: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    if cfg!(windows) {
        fs::write(path, windows.replace('\n', "\r\n")).unwrap();
    } else {
        fs::write(path, unix).unwrap();
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }
}

/// This test program, started again for one of the helpers in it.
pub fn again(helper: &str) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args([helper, "--exact", "--ignored", "--quiet", "--nocapture"]);
    command
}

/// Puts the made-up agent on the search path as `program`. The script tells
/// its version and its account and leaves all else to [`made_up`].
pub fn install(w: &Workspace, program: &str, script: &[Value]) {
    w.put("agent/script.json", &json!(script).to_string());
    let version = match program {
        "claude" => "9.8.7 (Claude Code)",
        "codex" => "codex-cli 9.8.7",
        _ => unreachable!(),
    };
    let place = w.0.join("agent");
    let place = place.display();
    let exe = std::env::current_exe().unwrap();
    let exe = exe.display();
    let options = "--exact --ignored --quiet --nocapture";
    put_script(
        &file(&w.0.join("bin"), program),
        &format!(
            r#"#!/bin/sh
export {PLACE}='{place}'
case "$1" in
--version)
  if [ -e '{place}/silent' ]; then
    export {CHILD}=silent
    exec '{exe}' agent::program::a_child {options}
  fi
  /bin/cat '{place}/version' 2>/dev/null || echo '{version}';;
auth|login) /bin/cat '{place}/account';;
*) exec '{exe}' agent::program::made_up {options} -- "$@";;
esac
"#
        ),
        &format!(
            r#"@echo off
set "{PLACE}={place}"
if "%~1"=="--version" goto version
if "%~1"=="auth" goto account
if "%~1"=="login" goto account
"{exe}" agent::program::made_up {options} -- %*
exit /b %errorlevel%
:version
if exist "{place}\silent" goto silent
if exist "{place}\version" goto told
echo {version}
exit /b 0
:told
type "{place}\version"
exit /b 0
:silent
set "{CHILD}=silent"
"{exe}" agent::program::a_child {options}
exit /b 0
:account
type "{place}\account"
exit /b 0
"#
        ),
    );
}

/// Lets the made-up agent never get to say its version.
pub fn keep_the_version(w: &Workspace) {
    w.put("agent/silent", "");
}

/// All that the agent was told, one message each.
pub fn heard(w: &Workspace) -> Vec<Value> {
    let heard = fs::read_to_string(w.0.join("agent/heard")).unwrap_or_default();
    let lines = heard.split_inclusive('\n').filter(|it| it.ends_with('\n'));
    lines.map(|it| serde_json::from_str(it).unwrap()).collect()
}

/// Waits until nothing of the agent runs any more.
pub fn gone(w: &Workspace) {
    for name in ["processes", "asked"] {
        let pids = fs::read_to_string(w.0.join("agent").join(name)).unwrap_or_default();
        for pid in pids.lines().map(|pid| pid.parse().unwrap()) {
            wait_for("a process to end", || (!alive(pid)).then_some(()));
        }
    }
}

#[cfg(unix)]
fn alive(pid: u32) -> bool {
    // SAFETY: signal 0 only checks that the process exists.
    unsafe { libc::kill(pid as i32, 0) == 0 }
}

#[cfg(windows)]
fn alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    };
    // SAFETY: the handle is checked and closed, and waiting on it does not
    // block.
    unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if process.is_null() {
            return false;
        }
        let running = WaitForSingleObject(process, 0) == WAIT_TIMEOUT;
        CloseHandle(process);
        running
    }
}

/// Not a test: the agent's process.
#[test]
#[ignore = "a helper that other tests start as a child process"]
fn made_up() {
    let Some(place) = std::env::var_os(PLACE).map(PathBuf::from) else {
        return;
    };
    note(&place, "processes", &std::process::id().to_string());
    let folder = std::env::current_dir().unwrap();
    fs::write(place.join("folder"), folder.to_str().unwrap()).unwrap();
    let given = std::env::vars().filter(|(name, _)| name != PLACE);
    let given: Vec<_> = given.map(|(name, it)| format!("{name}={it}\n")).collect();
    fs::write(place.join("environment"), given.concat()).unwrap();
    // The first ones are for the test program.
    let arguments: Vec<String> = std::env::args().skip_while(|it| it != "--").collect();
    let arguments = &arguments[1..];
    fs::write(place.join("arguments"), arguments.join("\n") + "\n").unwrap();

    let script = fs::read_to_string(place.join("script.json")).unwrap();
    let script: Vec<Value> = serde_json::from_str(&script).unwrap();
    let mut program = Program {
        names: HashMap::from([
            ("arguments".into(), flags(arguments)),
            // How a program names its folder and a file in it.
            (
                "own".into(),
                json!({"folder": folder, "file": folder.join("notes.md")}),
            ),
        ]),
        place,
        input: std::io::stdin().lock().lines(),
        kept: VecDeque::new(),
    };
    for step in &script {
        program.follow(step);
    }
    // A real one stays until its input ends.
    while program.next().is_some() {}
    std::process::exit(0);
}

/// The arguments that follow a flag, by its name.
fn flags(arguments: &[String]) -> Value {
    let pairs = arguments.windows(2).filter(|pair| pair[0].starts_with('-'));
    pairs.map(|pair| (&*pair[0], &*pair[1])).collect()
}

/// Adds a line to a file in the agent's own folder.
fn note(place: &Path, name: &str, line: &str) {
    let mut file = fs::OpenOptions::new();
    let file = file.create(true).append(true).open(place.join(name));
    let line = format!("{line}\n");
    file.unwrap().write_all(line.as_bytes()).unwrap();
}

/// Leaves a process at work that has no part in the output.
fn leave(place: &Path, how: &str) {
    let mut child = again("agent::program::a_child");
    child.env(CHILD, how).stdin(Stdio::null());
    child.stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(unix)]
    if matches!(how, "writing" | "leaving") {
        use std::os::unix::process::CommandExt;
        // Real ones give each command a group of its own.
        child.process_group(0);
    }
    let mut child = child.spawn().unwrap();
    note(place, "processes", &child.id().to_string());
    // Reaps it once it ends.
    std::thread::spawn(move || child.wait());
}

/// Not a test: a process that the agent leaves at work.
#[test]
#[ignore = "a helper that other tests start as a child process"]
fn a_child() {
    let Ok(how) = std::env::var(CHILD) else {
        return;
    };
    match how.as_str() {
        // SAFETY: this acts on this process alone.
        #[cfg(unix)]
        "stubborn" => unsafe {
            libc::signal(libc::SIGTERM, libc::SIG_IGN);
        },
        "writing" => write(Path::new("by-command")),
        // It was asked for the version.
        "silent" => {
            let place = PathBuf::from(std::env::var_os(PLACE).unwrap());
            note(&place, "asked", &std::process::id().to_string());
        }
        // Its own child goes on when it has ended.
        "leaving" => {
            leave(&PathBuf::from(std::env::var_os(PLACE).unwrap()), "plain");
            return std::thread::sleep(Duration::from_secs(1));
        }
        _ => {}
    }
    std::thread::sleep(Duration::from_secs(300));
}

/// Adds to a file for as long as the process lives.
fn write(file: &Path) {
    loop {
        let mut kept = fs::OpenOptions::new();
        let mut kept = kept.create(true).append(true).open(file).unwrap();
        kept.write_all(b"tide\n").unwrap();
        std::thread::sleep(Duration::from_millis(5));
    }
}

struct Program {
    place: PathBuf,
    input: Lines<StdinLock<'static>>,
    /// What came before something it waited for.
    kept: VecDeque<Value>,
    /// What it heard, under the names the script gives.
    names: HashMap<String, Value>,
}

impl Program {
    fn next(&mut self) -> Option<Value> {
        let line = self.input.next()?.ok()?;
        note(&self.place, "heard", &line);
        Some(serde_json::from_str(&line).unwrap())
    }

    fn follow(&mut self, step: &Value) {
        let (name, value) = step.as_object().unwrap().iter().next().unwrap();
        let text = value.as_str().unwrap_or_default();
        match name.as_str() {
            // Waits for a message with all of these fields.
            "hear" => self.hear(&value["like"], value["as"].as_str()),
            // Text that begins with `$` is taken from what was heard.
            "say" => say(&format!("{}\n", self.fill(value))),
            "raw" => say(text),
            // A line of 5 MiB, most of it in place of `LONG`.
            "long" => {
                let long = "x".repeat(5 * 1024 * 1024);
                say(&format!("{}\n", text.replace("LONG", &long)));
            }
            "endless" => loop {
                say(&format!("{value}\n"));
            },
            "errors" => eprint!("{text}"),
            // A file in its own folder, by which the test and it take turns.
            "await" => {
                while !self.place.join(text).exists() {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            "mark" => fs::write(self.place.join(text), "").unwrap(),
            "child" => leave(&self.place, text),
            // Goes on for as long as the program does.
            "write" => {
                let file = PathBuf::from(text);
                std::thread::spawn(move || write(&file));
            }
            // SAFETY: these act on this process alone, which writes nothing
            // to its output afterwards.
            #[cfg(unix)]
            "die" => unsafe {
                libc::raise(libc::SIGKILL);
            },
            #[cfg(windows)]
            "die" => std::process::exit(9),
            #[cfg(unix)]
            "close" => unsafe {
                libc::close(libc::STDOUT_FILENO);
            },
            #[cfg(unix)]
            "stubborn" => unsafe {
                libc::signal(libc::SIGTERM, libc::SIG_IGN);
            },
            _ => panic!("no step {name}"),
        }
    }

    fn hear(&mut self, like: &Value, name: Option<&str>) {
        let at = self.kept.iter().position(|message| fits(message, like));
        let mut found = at.and_then(|at| self.kept.remove(at));
        while found.is_none() {
            let Some(message) = self.next() else {
                std::process::exit(0);
            };
            if fits(&message, like) {
                found = Some(message);
            } else {
                self.kept.push_back(message);
            }
        }
        if let Some(name) = name {
            self.names.insert(name.into(), found.unwrap());
        }
    }

    fn fill(&self, value: &Value) -> Value {
        match value {
            Value::String(text) if text.starts_with('$') => {
                let (name, path) = text[1..].split_at(text.find('/').unwrap() - 1);
                let found = self.names[name].pointer(path);
                found.unwrap_or_else(|| panic!("no {text}")).clone()
            }
            Value::Array(all) => all.iter().map(|it| self.fill(it)).collect(),
            Value::Object(all) => {
                let filled = all.iter().map(|(name, it)| (name.clone(), self.fill(it)));
                Value::Object(filled.collect())
            }
            other => other.clone(),
        }
    }
}

fn say(text: &str) {
    let mut out = std::io::stdout();
    // Nobody may read any more.
    if out
        .write_all(text.as_bytes())
        .and_then(|()| out.flush())
        .is_err()
    {
        std::process::exit(1);
    }
}

/// Whether a message has all that `like` has.
fn fits(message: &Value, like: &Value) -> bool {
    match like {
        Value::Object(fields) => fields.iter().all(|(name, it)| fits(&message[name], it)),
        like => message == like,
    }
}
