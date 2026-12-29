//! A made-up agent. It is this test program, started again by a small shell
//! script that stands as `claude` or `codex` on a search path of the test's
//! own, so no test ever finds a real one. It follows `agent/script.json` in
//! the workspace, one step at a time, and notes in `agent` how it was
//! started and all that it was told.

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, Lines, StdinLock};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::time::Duration;

use super::super::runs::wait_for;
use super::super::*;
use serde_json::json;

const PLACE: &str = "MADE_UP_AGENT";

/// Puts the made-up agent on the search path as `program`.
pub fn install(w: &Workspace, program: &str, script: &[Value]) -> PathBuf {
    let place = w.0.join("agent");
    w.put("agent/script.json", &json!(script).to_string());
    w.put(
        &format!("bin/{program}"),
        &format!(
            r#"#!/bin/sh
place='{place}'
case "$1" in
--version) /bin/cat "$place/version" 2>/dev/null || echo '{program} 9.8.7'; exit;;
auth|login) /bin/cat "$place/account"; exit;;
esac
pwd > "$place/folder"
printf '%s\n' "$@" > "$place/arguments"
/usr/bin/env > "$place/environment"
export {PLACE}="$place"
exec '{exe}' --exact agent::program::made_up --ignored --quiet --nocapture
"#,
            place = place.display(),
            exe = std::env::current_exe().unwrap().display(),
        ),
    );
    let path = w.0.join("bin").join(program);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    path
}

/// All that the agent was told, one message each.
pub fn heard(w: &Workspace) -> Vec<Value> {
    let heard = fs::read_to_string(w.0.join("agent/heard")).unwrap_or_default();
    let lines = heard.split_inclusive('\n').filter(|it| it.ends_with('\n'));
    lines.map(|it| serde_json::from_str(it).unwrap()).collect()
}

/// Waits until nothing of the agent runs any more.
pub fn gone(w: &Workspace) {
    let pids = fs::read_to_string(w.0.join("agent/processes")).unwrap_or_default();
    for pid in pids.lines().map(|pid| pid.parse().unwrap()) {
        wait_for("a process to end", || {
            // SAFETY: signal 0 only checks that the process exists.
            let alive = unsafe { libc::kill(pid, 0) == 0 };
            (!alive).then_some(())
        });
    }
}

/// Not a test: the agent's process.
#[test]
#[ignore = "a helper that other tests start as a child process"]
fn made_up() {
    let Some(place) = std::env::var_os(PLACE).map(PathBuf::from) else {
        return;
    };
    let script = fs::read_to_string(place.join("script.json")).unwrap();
    let script: Vec<Value> = serde_json::from_str(&script).unwrap();
    let mut program = Program {
        names: HashMap::from([("arguments".into(), flags(&place))]),
        place,
        input: std::io::stdin().lock().lines(),
        kept: VecDeque::new(),
    };
    program.note("processes", &std::process::id().to_string());
    for step in &script {
        program.follow(step);
    }
    // A real one stays until its input ends.
    while program.next().is_some() {}
    std::process::exit(0);
}

/// The arguments that follow a flag, by its name.
fn flags(place: &Path) -> Value {
    let arguments = fs::read_to_string(place.join("arguments")).unwrap();
    let arguments: Vec<&str> = arguments.lines().collect();
    let pairs = arguments.windows(2).filter(|pair| pair[0].starts_with('-'));
    pairs.map(|pair| (pair[0], pair[1])).collect()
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
        self.note("heard", &line);
        Some(serde_json::from_str(&line).unwrap())
    }

    fn note(&self, name: &str, line: &str) {
        let file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.place.join(name));
        file.unwrap()
            .write_all(format!("{line}\n").as_bytes())
            .unwrap();
    }

    fn follow(&mut self, step: &Value) {
        let (name, value) = step.as_object().unwrap().iter().next().unwrap();
        let number = value.as_u64().unwrap_or_default();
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
            "pause" => std::thread::sleep(Duration::from_millis(number)),
            // A file in its own folder, by which the test and it take turns.
            "await" => {
                while !self.place.join(text).exists() {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            "mark" => fs::write(self.place.join(text), "").unwrap(),
            "child" => self.child(text),
            // Goes on for as long as the program does.
            "write" => {
                let file = PathBuf::from(text);
                std::thread::spawn(move || {
                    loop {
                        let mut kept = fs::OpenOptions::new();
                        let mut kept = kept.create(true).append(true).open(&file).unwrap();
                        kept.write_all(b"tide\n").unwrap();
                        std::thread::sleep(Duration::from_millis(5));
                    }
                });
            }
            "leave" => std::process::exit(number as i32),
            // SAFETY: these act on this process alone, which writes nothing
            // to its output afterwards.
            "die" => unsafe {
                libc::raise(libc::SIGKILL);
            },
            "close" => unsafe {
                libc::close(libc::STDOUT_FILENO);
            },
            "deaf" => unsafe {
                libc::close(libc::STDIN_FILENO);
            },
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

    /// Leaves a process at work that has no part in the output.
    fn child(&self, how: &str) {
        let mut child = Command::new("/bin/sh");
        let line = match how {
            "stubborn" => "trap '' TERM; while :; do /bin/sleep 1; done",
            "writing" => "while :; do echo moon >> by-command; /bin/sleep 0.01; done",
            // Its own child goes on when it has ended.
            "leaving" => {
                "/bin/sleep 60 & echo $! >> \"$MADE_UP_AGENT/processes\"; exec /bin/sleep 1"
            }
            _ => "exec /bin/sleep 300",
        };
        child.args(["-c", line]).stdin(Stdio::null());
        child.stdout(Stdio::null()).stderr(Stdio::null());
        if matches!(how, "writing" | "leaving") {
            // Real ones give each command a group of its own.
            child.process_group(0);
        }
        let mut child = child.spawn().unwrap();
        self.note("processes", &child.id().to_string());
        // Reaps it once it ends.
        std::thread::spawn(move || child.wait());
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
