//! `axio runs`: lists the turns that Axio Desktop started and that have not
//! ended, and `axio runs stop` ends one. Both work without Desktop. Neither
//! answers a question or lets a turn work on alone, which is up to the user
//! in the window that shows what they decide about.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{self, BufRead, BufReader};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use axio_protocol::event::EventName;
use axio_protocol::item;
use axio_protocol::tool;
use axio_runtime::places::Places;
use axio_runtime::runs::{self, Seen, State};
use serde_json::{Value, json};

use crate::flags;
use crate::help;
use crate::launcher::hint;
use crate::report;
use crate::sessions::{timestamp, write_stdout};

/// Longer than an engine may take to end once it was asked to.
const STOP_LIMIT: Duration = Duration::from_secs(10);

const UNSUPPORTED: &str =
    "Unsupported arguments for axio runs. Run axio runs --help for its options.";

pub(crate) fn main(args: impl Iterator<Item = OsString>) -> u8 {
    let args: Vec<OsString> = args.collect();
    let words: Vec<_> = args.iter().map(|arg| arg.to_str()).collect();
    if let Some(text) = help::asked("runs", &words) {
        return crate::print_help(text);
    }
    let run: fn(Vec<Seen>, &str) -> u8 = match words[..] {
        [] => |turns, _| list(turns, false),
        [Some("--json")] => |turns, _| list(turns, true),
        [Some("stop"), Some(id)] if id.trim().is_empty() => {
            // Every ID starts with nothing.
            return report(
                2,
                &hint("Give the ID of the turn to stop. Run axio runs to list them."),
            );
        }
        [Some("stop"), Some(id)] if !id.starts_with('-') => stop,
        _ => {
            let mut given = words.iter().flatten();
            let unknown = given.find_map(|word| flags::unknown("runs", word));
            return report(
                2,
                &unknown.unwrap_or_else(|| hint(UNSUPPORTED).into_owned()),
            );
        }
    };
    let data = match Places::from_env() {
        Ok(places) => places.data,
        Err(error) => return report(2, &format!("{error}.")),
    };
    let found = data
        .ok_or_else(|| io::Error::other("there is no data folder"))
        .and_then(|data| runs::all(&data));
    match found {
        Ok(turns) => run(turns, words.last().copied().flatten().unwrap_or_default()),
        Err(error) => report(1, &format!("Could not look for turns: {error}.")),
    }
}

/// What a turn does, as far as its record tells.
#[derive(Default)]
enum Doing {
    #[default]
    Model,
    Retry,
    Compaction,
    Tool(Option<Tool>),
    /// Another agent has yet to answer.
    Start,
    /// Another agent waits for work it left running.
    Background,
    End,
}

/// A tool Axio has. A model can also ask for one with a name of its own,
/// which is not shown.
type Tool = &'static (&'static str, &'static str, &'static str);

const TOOLS: &[(&str, &str, &str)] = &[
    (tool::SHELL, "running a command", "asks to run a command"),
    (tool::EDIT_FILE, "editing a file", "asks to edit a file"),
    (tool::WRITE_FILE, "writing a file", "asks to write a file"),
    (tool::READ_FILE, "reading a file", "asks to read a file"),
    (tool::FIND_FILES, "finding files", "asks to find files"),
    (
        tool::SEARCH_FILES,
        "searching files",
        "asks to search files",
    ),
    (
        tool::PROCESS,
        "using a background command",
        "asks to use a background command",
    ),
    (tool::READ_OUTPUT, "reading output", "asks to read output"),
    (
        tool::UPDATE_TASKS,
        "updating its tasks",
        "asks to update tasks",
    ),
];

/// The kinds of steps that another agent takes.
const KINDS: &[(&str, &str, &str)] = &[
    (item::RUN, "running a command", "asks to run a command"),
    (item::EDIT, "editing files", "asks to edit files"),
    (item::READ, "reading files", "asks to read files"),
    (item::SEARCH, "searching files", "asks to search files"),
    (item::WEB, "using the web", "asks to use the web"),
];

fn tool(name: &Value) -> Option<Tool> {
    TOOLS.iter().find(|(known, ..)| name == known)
}

fn kind(name: &Value) -> Option<Tool> {
    KINDS.iter().find(|(known, ..)| name == known)
}

/// A question without an answer in the record.
struct Asked {
    request: u64,
    tool: Option<Tool>,
    /// What it asks for if that is no known tool.
    otherwise: &'static str,
    /// Whether more was written since. Axio's own turns write nothing until
    /// they have an answer.
    more: bool,
}

#[derive(Default)]
struct Read {
    doing: Doing,
    /// The last question asked.
    asked: Option<Asked>,
}

/// Reads the record of a turn as far as it is written. Text in it, such as a
/// reply or a command, is never kept.
fn read(record: impl BufRead) -> Read {
    let mut read = Read::default();
    let mut names = HashMap::new();
    let mut calls: Vec<String> = Vec::new();
    for line in record.split(b'\n') {
        let Ok(event) = line.map(|line| serde_json::from_slice::<Value>(&line)) else {
            break;
        };
        // The last line may still be on its way.
        let Ok(event) = event else { continue };
        if let Some(asked) = &mut read.asked {
            asked.more = true;
        }
        let ask = |tool: Option<Tool>, otherwise: &'static str| {
            let request = event["request"].as_u64()?;
            Some(Asked {
                request,
                tool,
                otherwise,
                more: false,
            })
        };
        let item = &event["item"];
        let call = || item["call_id"].as_str().unwrap_or_default().to_owned();
        match (
            event["type"].as_str().map(EventName::parse),
            item["type"].as_str(),
        ) {
            (Some(EventName::ItemStarted | EventName::ItemCompleted), Some(item::TOOL_CALL)) => {
                names.insert(call(), tool(&item["name"]));
                read.doing = Doing::Model;
            }
            (Some(EventName::ItemStarted), Some(item::TOOL_RESULT)) => calls.push(call()),
            (Some(EventName::ItemCompleted), Some(item::TOOL_RESULT)) => {
                let call = call();
                calls.retain(|other| *other != call);
            }
            (Some(EventName::ItemStarted), Some(item::AGENT_STEP)) => {
                let step = event["id"].to_string();
                names.insert(step.clone(), kind(&item["kind"]));
                calls.push(step);
            }
            (Some(EventName::ItemCompleted), Some(item::AGENT_STEP)) => {
                let step = event["id"].to_string();
                calls.retain(|other| *other != step);
            }
            (Some(EventName::CompactionStarted), _) => read.doing = Doing::Compaction,
            (Some(EventName::StepRetrying), _) => read.doing = Doing::Retry,
            (Some(EventName::TurnEnded | EventName::Result), _) => read.doing = Doing::End,
            (Some(EventName::DesktopReview), _) => {
                let tool = match event["tool"].as_str() {
                    Some(tool::AGENT) => kind(&event["kind"]),
                    _ => tool(&event["tool"]),
                };
                read.asked = ask(tool, "asks to use a tool");
            }
            (Some(EventName::DesktopQuestion), _) => read.asked = ask(None, "asks you a question"),
            (Some(EventName::RequestWithdrawn), _) => {
                let request = event["request"].as_u64();
                read.asked.take_if(|asked| Some(asked.request) == request);
            }
            (Some(EventName::AgentStarting), _) => read.doing = Doing::Start,
            (Some(EventName::AgentWaiting), _) => read.doing = Doing::Background,
            _ => read.doing = Doing::Model,
        }
    }
    if let Some(call) = calls.last() {
        read.doing = Doing::Tool(names.get(call).copied().flatten());
    }
    read
}

/// One turn as the list shows it.
struct Row {
    id: String,
    /// The other agent that runs the turn, if one does.
    agent: Option<String>,
    state: &'static str,
    /// When the state began, or the turn for one that works. `None` if
    /// nobody can tell.
    since: Option<SystemTime>,
    started: Option<SystemTime>,
    project: Option<String>,
    doing: Option<&'static str>,
    tool: Option<Tool>,
    says: &'static str,
}

fn row(turn: Seen) -> Option<Row> {
    let known = turn.sent.as_ref().is_some_and(|sent| sent.known);
    let mut asked_at = None;
    let mut read = Read::default();
    if known && let Ok(record) = turn.record() {
        // Counts only if a question is the last that was written.
        asked_at = record.metadata().and_then(|file| file.modified()).ok();
        read = self::read(BufReader::new(record));
    }
    // Looked at last, so a turn that ended meanwhile is not listed.
    let state = turn.state();
    if state == State::Ended {
        return None;
    }
    let question = read.asked.filter(|asked| !turn.answered(asked.request));
    let started = turn.sent.as_ref().and_then(|sent| sent.at);
    let mut row = Row {
        state: "working",
        since: started,
        started,
        doing: None,
        tool: None,
        says: match turn.sent {
            Some(_) => "from another version of Axio",
            None => "its folder is damaged",
        },
        project: None,
        agent: None,
        id: String::new(),
    };
    if known {
        (row.doing, row.says) = match (&question, read.doing) {
            (Some(asked), _) => {
                row.state = "waiting";
                row.since = asked_at.filter(|_| !asked.more);
                row.tool = asked.tool;
                let says = asked.tool.map_or(asked.otherwise, |tool| tool.2);
                (Some("question"), says)
            }
            (None, Doing::Tool(tool)) => {
                row.tool = tool;
                (Some("tool"), tool.map_or("using a tool", |tool| tool.1))
            }
            (None, Doing::Model) => (Some("model"), "thinking"),
            (None, Doing::Retry) => (Some("retry"), "waiting to try its request again"),
            (None, Doing::Compaction) => (Some("compaction"), "summarising older work"),
            (None, Doing::Start) => (Some("start"), "starting"),
            (None, Doing::Background) => {
                (Some("background"), "waiting for its work in the background")
            }
            (None, Doing::End) => (Some("end"), "saving its result"),
        };
    }
    if state == State::Starting {
        row.state = "starting";
    }
    if turn.stopping() {
        row.state = "stopping";
    }
    if state == State::Unknown {
        // It may have ended since, so what its record says is not what it does.
        row.state = "unknown";
        row.says = "may still be working";
        row.since = started;
        (row.doing, row.tool) = (None, None);
    }
    if let Some(sent) = turn.sent {
        (row.project, row.agent) = (sent.project, sent.agent);
    }
    row.id = turn.id;
    Some(row)
}

fn list(turns: Vec<Seen>, as_json: bool) -> u8 {
    let rows: Vec<Row> = turns.into_iter().filter_map(row).collect();
    if as_json {
        let time = |time: Option<SystemTime>| time.map(|time| timestamp(time, 'T', "Z", true));
        let lines: String = rows
            .iter()
            .map(|row| {
                let waiting = row.since.filter(|_| row.state == "waiting");
                let mut object = json!({
                    "doing": row.doing,
                    "id": row.id,
                    "project": row.project,
                    "started": time(row.started),
                    "state": row.state,
                    "tool": row.tool.map(|tool| tool.0),
                    "waiting_since": time(waiting),
                });
                if let Some(agent) = &row.agent {
                    object["agent"] = agent.as_str().into();
                }
                String::from_utf8(crate::json::line(&object)).unwrap_or_default()
            })
            .collect();
        return write_stdout(&lines);
    }
    if write_stdout(&table(&rows)) != 0 {
        return 1;
    }
    if rows.is_empty() {
        crate::stdio::diagnostic("No turns are working.");
    } else if rows.iter().any(|row| row.state == "waiting") {
        crate::stdio::diagnostic("Open Axio Desktop to answer a turn that waits.");
    }
    0
}

fn table(rows: &[Row]) -> String {
    let columns: Vec<[String; 4]> = rows
        .iter()
        .map(|row| {
            let state = match row.since.and_then(|since| since.elapsed().ok()) {
                Some(age) => format!("{} {}", row.state, lasted(age)),
                None => row.state.to_owned(),
            };
            // One turn stays on one line, whatever its folder is called.
            let one = |text: &str| axio_term::sanitize(text).replace(['\n', '\t'], " ");
            let says = match &row.agent {
                Some(agent) => format!("{}: {}", one(agent), row.says),
                None => row.says.to_owned(),
            };
            let project = one(row.project.as_deref().unwrap_or_default());
            [row.id.clone(), state, says, project]
        })
        .collect();
    let width = |n: usize| columns.iter().map(|row| row[n].len()).max().unwrap_or(0);
    let widths = [width(0), width(1), width(2)];
    let mut out = String::new();
    for [id, state, says, project] in &columns {
        let line = format!(
            "{id:<0$}  {state:<1$}  {says:<2$}  {project}",
            widths[0], widths[1], widths[2]
        );
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

/// `12 s`, `3 min`, `2 h 5 min` or `4 days`.
fn lasted(age: Duration) -> String {
    let secs = age.as_secs();
    match (secs / 86_400, secs / 3_600, secs / 60 % 60) {
        (1, ..) => "1 day".into(),
        (days @ 2.., ..) => format!("{days} days"),
        (_, 0, 0) => format!("{secs} s"),
        (_, 0, minutes) => format!("{minutes} min"),
        (_, hours, 0) => format!("{hours} h"),
        (_, hours, minutes) => format!("{hours} h {minutes} min"),
    }
}

fn stop(turns: Vec<Seen>, wanted: &str) -> u8 {
    let exact = turns.iter().find(|turn| turn.id == wanted);
    let mut close = turns.iter().filter(|turn| turn.id.starts_with(wanted));
    let turn = match (exact, close.next(), close.next()) {
        (Some(turn), ..) | (None, Some(turn), None) => turn,
        (None, None, _) => {
            return report(1, &hint("No turn has that ID. Run axio runs to list them."));
        }
        _ => {
            return report(1, "Several turns start with that ID. Give more of it.");
        }
    };
    if turn.state() == State::Ended {
        return report(1, "That turn has already ended.");
    }
    if let Err(error) = turn.stop() {
        return report(1, &format!("Could not ask the turn to stop: {error}."));
    }
    let end = Instant::now() + STOP_LIMIT;
    loop {
        let state = turn.state();
        if state == State::Ended {
            break;
        }
        if Instant::now() >= end {
            let said = if state == State::Unknown {
                "The turn was asked to stop, but Axio cannot tell whether it has. \
                 Run axio runs to look again."
            } else {
                "The turn was asked to stop but has not stopped yet. \
                 Run axio runs to look again."
            };
            return report(1, &hint(said));
        }
        thread::sleep(runs::POLL);
    }
    write_stdout(&format!("Stopped {}.\n", turn.id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_name_the_two_largest_parts_that_matter() {
        for (secs, shown) in [
            (0, "0 s"),
            (59, "59 s"),
            (60, "1 min"),
            (3_599, "59 min"),
            (3_600, "1 h"),
            (7_500, "2 h 5 min"),
            (86_399, "23 h 59 min"),
            (86_400, "1 day"),
            (200_000, "2 days"),
        ] {
            assert_eq!(lasted(Duration::from_secs(secs)), shown);
        }
    }
}
