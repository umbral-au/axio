// The shipped Axio executable owns credentials, project policy, tools and
// session storage. Desktop consumes the versioned stream, never a TUI screen.
use crate::markdown;
use crate::pictures::{Message, Picture};
use axio_protocol::answer;
use axio_protocol::cause;
use axio_protocol::event::EventName;
use axio_protocol::item;
use axio_protocol::status;
use axio_protocol::tool;
use axio_protocol::{LINE_LIMIT as LIMIT, VERSION, exit};
use serde_json::Value;
use std::{
    borrow::Cow,
    collections::BTreeSet,
    hash::{DefaultHasher, Hash, Hasher},
    io,
    ops::Range,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    time::{Duration, Instant, SystemTime},
};

mod asks;
mod decisions;
mod display;
mod lifetime;
mod other;
mod report;
mod run;
mod start;
pub use asks::{Asks, Review};
pub use decisions::valid_decline_note;
pub use other::{Delivery, Helper, LONG_PLAN, Other, Progress, Task};
use report::{
    blocked, cause, declined, evidence, grouped, hint, money, one_line, only_reads, retrying,
    spent, unreviewable, wait, without_notes,
};
pub use run::{expire, left};
pub use start::command;

pub(crate) mod redact;
pub(super) use axio_protocol::review_text;
pub use redact::redact;
use review_text::{DECLINED, INVISIBLE, NOTED, PREVIEW_LIMIT, TOO_LONG};

// The engine gets two seconds to stop tools and one to write its result.
pub const HISTORY_LIMIT: usize = 100;
const STOP_GRACE: Duration = Duration::from_millis(3500);
// Another agent's turn can take up to 6.5 seconds from Stop to write its result.
const OTHER_GRACE: Duration = Duration::from_secs(7);
// JSON can escape every byte of the longest change, beside a path and an id.
const _: () = assert!(2 * PREVIEW_LIMIT + 64 * 1024 < LIMIT);
/// The steps a turn lists. Later ones are only counted.
pub const STEPS: usize = 128;
// This many finished reads and searches in a row still show line by line.
const FEW: usize = 5;
const INVALID: &str = "Invalid engine stream";
const UNREADABLE: &str = "From another version of Axio";
// It ended by itself, and something it started may still run.
const UNSURE: &str = "Ended";
const UNCHECKED: &str = "May still be working";
const OVERLONG: &str = "Event too long";

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    ReadOnly,
    Review,
    // Review's channel, answered by Axio instead of the user.
    Alone,
}

const READ_ONLY: &str = "This turn was Read only, so Axio blocked what would change something.";

/// One tool call of a turn: what it was and what it acted on.
#[derive(Default, Debug, Clone)]
pub struct Step {
    pub name: &'static str,
    // Untrusted text from the model, cleaned to one short line.
    pub target: String,
    // The project file it names, as `markdown::target` classified it.
    pub file: Option<String>,
    pub(crate) id: u64,
    pub(crate) call_id: String,
    pub(crate) declined: bool,
    // Why Axio blocked it, in words for the user.
    pub(crate) blocked: Option<String>,
    // Waiting for the user's approval, without which it cannot run.
    pub(crate) held: bool,
    // It ran because the user had allowed the same command in this chat.
    pub(crate) unasked: bool,
    pub result: &'static str,
    // As `redact::output` keeps it.
    pub output: String,
    // The part of a long output that shows only once the user asks for it.
    pub(crate) gap: Option<Range<usize>>,
    pub(crate) all: bool,
    // One of a long run of reads and searches that share a line.
    pub(crate) folded: bool,
    // The user asked for the opposite of what a step shows by itself.
    pub(crate) flipped: bool,
    /// What a web search found, or the one page it opened.
    pub pages: Vec<Page>,
    // What another agent calls it.
    pub(crate) title: String,
    /// The places it names outside the folder, as far as another agent's turn
    /// tells them.
    pub outside: String,
    /// The helper of another agent that did it.
    pub helper: Option<Helper>,
}

/// A page on the web, whose title and address its owner chose.
#[derive(Debug, Clone)]
pub struct Page {
    pub url: String,
    pub title: String,
    pub host: String,
}

/// A part of a turn, as `Answer::pieces` puts them in order.
pub enum Piece<'a> {
    Text(&'a str),
    /// Steps with no text between them, as a range of `tools`.
    Steps(Range<usize>),
    /// How many more steps there were than `tools` holds.
    Unlisted(usize),
    /// What the user said while another agent worked.
    Word(&'a other::Word),
}

/// Every word that `Answer::label` has. The list of open projects keeps them
/// in its file, and `state` turns them into what the window shows.
pub const LABELS: [&str; 7] = [
    "Done", "Errors", "Stopped", "Declined", "Blocked", "Unknown", "Failed",
];

#[derive(Default)]
pub struct Answer {
    // Finished steps that may have changed a file, also past the cap below.
    writes: usize,
    // The visible step list is capped. Approvals beyond it still need a result.
    // Actions that may have run and have no result yet.
    approved: BTreeSet<String>,
    pub prompt: String,
    /// The sizes of the pictures that went with it.
    pub shown: Vec<(u32, u32)>,
    /// The pictures themselves, while this is the latest turn and this
    /// window sent it.
    pub pictures: Vec<Picture>,
    pub text: String,
    pub status: &'static str,
    pub tools: Vec<Step>,
    // The item ids of the steps past `STEPS`.
    unlisted: Vec<u64>,
    pub review: Option<Review>,
    last_request: u64,
    receipt: Option<String>,
    // The app started it with rules that only let it read.
    read_only: bool,
    // An action was refused, by the user or by a rule.
    refused: bool,
    // Somebody asked for a stop, even if the turn completed first.
    stopped: bool,
    // Why a turn that did not complete ended, in one plain line.
    pub cause: Cow<'static, str>,
    // The engine's error output after `redact`.
    pub diagnostic: String,
    // Whether the conversation shows the diagnostic.
    pub details: bool,
    // What the engine is waiting for, while it waits. Once the turn is over,
    // a warning about an action whose result never arrived.
    pub notice: String,
    // The tokens and estimated cost the engine reported for the turn.
    pub usage: String,
    // The confirmed model and level, then those the engine reports.
    pub used: String,
    root: PathBuf,
    session: Option<String>,
    outcome: Option<&'static str>,
    ended: Option<String>,
    stop: Option<&'static str>,
    // Each message of the turn by item id, until the result: a reply that is
    // sent again voids its own. `text` joins them.
    messages: Vec<(Option<u64>, String)>,
    // Where each message that says something lies in `text`, which outlives
    // `messages`.
    said: Vec<(Option<u64>, Range<usize>)>,
    /// Counts the changes to `text` that did more than add to its end.
    pub joined: u64,
    // The result's own account of a turn that did not complete.
    error: String,
    why: Option<&'static str>,
    /// What only a turn of another agent has.
    pub other: Option<Other>,
}
impl Answer {
    // The index of the message `id` names, added when it is new.
    fn message(&mut self, id: Option<u64>) -> usize {
        self.messages
            .iter()
            .position(|(known, _)| *known == id)
            .unwrap_or_else(|| {
                self.messages.push((id, String::new()));
                self.messages.len() - 1
            })
    }
    fn add_text(&mut self, at: usize, delta: &str) {
        let last = at + 1 == self.messages.len();
        let message = &mut self.messages[at].1;
        let appends = last && !message.trim().is_empty();
        message.push_str(delta);
        if appends && let Some((_, text)) = self.said.last_mut() {
            self.text.push_str(delta);
            text.end = self.text.len();
        } else {
            self.join();
        }
    }
    // Separates messages as `axio sessions export` does, so a chat reads the
    // same once it is reopened.
    fn join(&mut self) {
        self.joined += 1;
        self.text.clear();
        self.said.clear();
        for (id, message) in &self.messages {
            if message.trim().is_empty() {
                continue;
            }
            self.text.truncate(self.text.trim_end().len());
            if let Some((_, last)) = self.said.last_mut() {
                last.end = self.text.len();
                self.text.push_str("\n\n");
            }
            let start = self.text.len();
            self.text.push_str(message);
            self.said.push((*id, start..self.text.len()));
        }
    }
    fn event(&mut self, line: &[u8]) -> Result<(), ()> {
        let v: Value = serde_json::from_slice(line).map_err(|_| ())?;
        let kind = EventName::parse(v["type"].as_str().ok_or(())?);
        if self.other.is_some() && self.outcome.is_none() {
            return self.other_event(&v, kind);
        }
        // Nothing follows an open question but its answer or the end of the
        // turn, which another program can stop.
        if self.outcome.is_some() || (self.review.is_some() && kind != EventName::TurnEnded) {
            return Err(());
        }
        // Whatever comes next, the wait the notice describes is over.
        if !self.notice.is_empty() {
            self.notice.clear();
            self.status = "Thinking";
        }
        match kind {
            EventName::TurnStarted => {
                if v["version"] != VERSION || self.session.is_some() {
                    return Err(());
                }
                self.session = Some(session(&v).ok_or(())?);
                self.status = "Thinking";
            }
            EventName::ItemDelta if v["kind"] == item::MESSAGE => {
                if self.ended.is_some() || self.session.is_none() {
                    return Err(());
                }
                let delta = v["delta"].as_str().ok_or(())?;
                if self.text.len() + delta.len() > LIMIT {
                    return Err(());
                }
                let at = self.message(v["id"].as_u64());
                self.add_text(at, delta);
                self.status = "Responding";
            }
            EventName::ItemCompleted if v["item"]["type"] == item::MESSAGE => {
                if self.ended.is_some() || self.session.is_none() {
                    return Err(());
                }
                let text = v["item"]["text"].as_str().ok_or(())?;
                let at = self.message(v["id"].as_u64());
                if self.messages[at].1 != text {
                    let others = self.text.len().saturating_sub(self.messages[at].1.len());
                    if others + text.len() > LIMIT {
                        return Err(());
                    }
                    self.messages[at].1 = text.into();
                    self.join();
                }
            }
            EventName::ItemStarted if v["item"]["type"] == item::TOOL_CALL => {
                let name = match v["item"]["name"].as_str() {
                    Some(tool::READ_FILE) => "Read file",
                    Some(tool::FIND_FILES) => "Find files",
                    Some(tool::SEARCH_FILES) => "Search files",
                    Some(tool::SHELL) => "Shell requested",
                    Some(tool::EDIT_FILE | tool::WRITE_FILE) => "Write requested",
                    _ => "Tool requested",
                };
                self.status = name;
                let id = v["id"].as_u64().ok_or(())?;
                if self.tools.len() < STEPS {
                    self.tools.push(Step {
                        name,
                        id,
                        ..Default::default()
                    });
                } else {
                    self.unlisted.push(id);
                }
            }
            EventName::ItemStarted if v["item"]["type"] == item::WEB_SEARCH => {
                self.status = "Searching the web";
                let id = v["id"].as_u64().ok_or(())?;
                if self.tools.len() < STEPS {
                    self.tools.push(Step {
                        name: "Web search",
                        id,
                        ..Default::default()
                    });
                } else {
                    self.unlisted.push(id);
                }
            }
            EventName::ItemCompleted if v["item"]["type"] == item::WEB_SEARCH => {
                let (id, item) = (v["id"].as_u64().ok_or(())?, &v["item"]);
                // It runs in the next reply, which has a step for it.
                if item["status"] == status::LATER {
                    self.tools.retain(|s| s.id != id);
                    self.unlisted.retain(|other| *other != id);
                } else if let Some(step) = self.tools.iter_mut().find(|s| s.id == id) {
                    let pages = item["sources"].as_array().map_or(&[][..], Vec::as_slice);
                    step.pages = pages.iter().filter_map(Page::parse).collect();
                    // It left this machine, so all of it shows. The engine
                    // bounds it and marks what it had to cut.
                    step.target = one_line(item["query"].as_str().unwrap_or_default(), LIMIT);
                    if step.target.is_empty() && item["status"] == status::DONE {
                        step.name = "Web page";
                        step.target = match &step.pages[..] {
                            [page] => page.url.split_once("://").map_or("", |(_, rest)| rest),
                            _ => "address not given",
                        }
                        .into();
                    }
                    step.result = match item["status"].as_str() {
                        Some(status::DONE) => "Done",
                        _ => "Failed",
                    };
                }
                self.status = "Thinking";
            }
            // The arguments are complete only once the call is.
            EventName::ItemCompleted if v["item"]["type"] == item::TOOL_CALL => {
                let id = v["id"].as_u64().ok_or(())?;
                let name = v["item"]["name"].as_str().unwrap_or_default();
                let arguments: Value =
                    serde_json::from_str(v["item"]["arguments"].as_str().unwrap_or_default())
                        .unwrap_or_default();
                let field = |key: &str| arguments[key].as_str().unwrap_or_default();
                let (target, path) = match name {
                    tool::READ_FILE | tool::EDIT_FILE | tool::WRITE_FILE => {
                        (field("path").into(), field("path"))
                    }
                    tool::FIND_FILES | tool::SEARCH_FILES if !field("path").is_empty() => {
                        (format!("{} in {}", field("pattern"), field("path")), "")
                    }
                    tool::FIND_FILES | tool::SEARCH_FILES => (field("pattern").into(), ""),
                    tool::SHELL => (field("command").into(), ""),
                    _ => (String::new(), ""),
                };
                if let Some(step) = self.tools.iter_mut().find(|s| s.id == id) {
                    step.call_id = v["item"]["call_id"].as_str().unwrap_or_default().into();
                    step.target = one_line(&target, 80);
                    step.file = match markdown::target(&self.root, path) {
                        markdown::Target::File(file) if !path.is_empty() => Some(file),
                        _ => None,
                    };
                }
            }
            EventName::DesktopReview => {
                if self.session.is_none() || self.ended.is_some() {
                    return Err(());
                }
                let next = self.last_request.checked_add(1).ok_or(())?;
                self.review = Some(Review::parse(&v, next)?);
                if let Some(call) = v["call_id"].as_str()
                    && let Some(step) = self.tools.iter_mut().rev().find(|s| s.call_id == call)
                {
                    step.held = true;
                }
                self.last_request = next;
                self.status = "Needs you";
            }
            EventName::ItemCompleted if v["item"]["type"] == item::TOOL_RESULT => {
                let item = &v["item"];
                let call = item["call_id"].as_str().ok_or(())?;
                if matches!(
                    item["status"].as_str(),
                    Some(status::DONE | status::FAILED | status::NOT_RUN | status::INTERRUPTED)
                ) {
                    self.approved.remove(call);
                }
                // A tool or command that failed can have written something.
                let step = self.tools.iter().rev().find(|s| s.call_id == call);
                self.writes += usize::from(
                    item["status"] != status::NOT_RUN
                        && step.is_none_or(|s| s.name.ends_with(" requested")),
                );
                if let Some(step) = self
                    .tools
                    .iter_mut()
                    .rev()
                    .find(|s| s.call_id == call && s.result.is_empty())
                {
                    step.result = match item["status"].as_str() {
                        Some(status::DONE) => "Done",
                        Some(status::FAILED) => "Failed",
                        Some(status::NOT_RUN) if step.declined => "Declined",
                        Some(status::NOT_RUN) if item["reason"] == cause::REFUSED => "Blocked",
                        Some(status::NOT_RUN) => "Skipped",
                        Some(status::INTERRUPTED) => "Stopped",
                        _ => return Err(()),
                    };
                    // A declined call's output only repeats that to the model.
                    if let Some(why) = step.blocked.take() {
                        step.output = why;
                    } else if !step.declined
                        && (step.name == "Shell requested" || step.result != "Done")
                    {
                        step.output = redact::output(
                            item["output"].as_str().unwrap_or_default(),
                            std::env::home_dir().as_deref(),
                        );
                        step.gap = redact::excerpt(&step.output);
                    }
                    step.name = match step.name {
                        "Shell requested" => "Command",
                        "Write requested" => "File change",
                        name => name,
                    };
                }
                self.status = "Thinking";
            }
            // It comes just before the call's result.
            EventName::ToolRefused => {
                let call = v["call_id"].as_str().ok_or(())?;
                if let Some(step) = self
                    .tools
                    .iter_mut()
                    .rev()
                    .find(|s| s.call_id == call && s.result.is_empty())
                {
                    step.declined = declined(&v["reason"]);
                    step.blocked = (!step.declined).then(|| blocked(&v, self.read_only));
                }
            }
            // A reply that is sent again voids its text and the calls it
            // had started, which never ran. Earlier replies stand.
            EventName::StepRetrying => {
                let void = v["discarded"].as_array().ok_or(())?;
                let gone = |id: u64| void.iter().any(|v| v.as_u64() == Some(id));
                self.tools.retain(|s| !gone(s.id));
                self.unlisted.retain(|id| !gone(*id));
                self.messages.retain(|(id, _)| !id.is_some_and(gone));
                self.join();
                self.status = retrying(v["attempt"].as_u64());
                self.notice = wait(&v, !void.is_empty());
            }
            EventName::CompactionStarted => {
                self.status = "Compacting";
                self.notice = "Summarizing earlier messages to free up context.".into();
            }
            EventName::TurnEnded => {
                if self.ended.is_some() || self.session.is_none() {
                    return Err(());
                }
                let outcome = v["outcome"].as_str().ok_or(())?;
                self.ended = Some(outcome.to_owned());
                self.stop = stop(&v["stop"]);
                if self.review.take().is_some() {
                    self.status = "Thinking";
                }
            }
            EventName::Result => {
                if v["version"] != VERSION
                    || self.ended.is_none()
                    || self.ended.as_deref() != v["turn_outcome"].as_str()
                    || self.session.as_deref() != v["session"].as_str()
                {
                    return Err(());
                }
                self.used = crate::choice::used(&v);
                self.stop = stop(&v["stop"]).or(self.stop);
                if v["cleanup"] == status::COMPLETE {
                    self.receipt = crate::turn_files::digest(&v["desktop_turn"]);
                }
                self.usage = spent(&v["usage"], &v["cost"]);
                self.messages = Vec::new();
                let error = v["error"].as_str().unwrap_or_default();
                let refusals = v["refusals"].as_array().map_or(&[][..], Vec::as_slice);
                let declined = refusals.iter().filter(|r| declined(&r["reason"])).count();
                self.refused = !refusals.is_empty();
                // A refusal explains only a turn that otherwise completed. One
                // that failed, was not recorded or had a tool fail has a cause
                // of its own.
                let outcome = if v["turn_outcome"] == status::INTERRUPTED
                    || v["outcome"] == status::INTERRUPTED
                {
                    "Stopped"
                } else if v["turn_outcome"] != status::COMPLETED || error.starts_with(UNRECORDED) {
                    "Turn failed"
                } else if v["strict"] == true
                    && v["exit_code"] == exit::FAILURE
                    && v["cleanup"] == status::COMPLETE
                    && self.tools.iter().any(|s| s.result == "Failed")
                {
                    "Finished with errors"
                } else if !refusals.is_empty() {
                    "Tool refused"
                } else if v["outcome"] == status::COMPLETED
                    && v["exit_code"] == exit::SUCCESS
                    && v["cleanup"] == status::COMPLETE
                {
                    "Complete"
                } else {
                    "Turn failed"
                };
                self.why = match outcome {
                    "Turn failed" => hint(error),
                    "Tool refused" if declined == refusals.len() => Some(USER_DECLINED),
                    "Tool refused" if declined > 0 => Some(
                        "Some actions did not run. You declined at least one, and Axio blocked another.",
                    ),
                    "Tool refused" => {
                        let why = |refusal: &Value| match unreviewable(&refusal["reason"]) {
                            None if self.read_only && only_reads(refusal) => Some(READ_ONLY),
                            why => why,
                        };
                        let first = why(&refusals[0]);
                        first.filter(|_| refusals.iter().all(|refusal| why(refusal) == first))
                    }
                    _ => None,
                };
                if outcome == "Turn failed" {
                    self.error = redact(error, std::env::home_dir().as_deref());
                    self.status = outcome;
                }
                self.outcome = Some(outcome);
            }
            _ => {}
        }
        Ok(())
    }
    // Settles the steps whose result never arrived, once the engine is gone.
    // Only a call that provably never started counts as not run.
    fn settle(&mut self) {
        let mut acted = !self.approved.is_empty();
        for step in self.tools.iter_mut().filter(|s| s.result.is_empty()) {
            // The engine runs a call only after the model has finished it.
            let unasked = step.call_id.is_empty() && self.outcome.is_some();
            step.result = if step.declined {
                "Declined"
            } else if (step.held && !self.approved.contains(&step.call_id)) || unasked {
                "Not run"
            } else {
                acted |= !step.call_id.is_empty()
                    && !matches!(step.name, "Read file" | "Find files" | "Search files");
                "Outcome unknown"
            };
        }
        if acted {
            self.notice = UNSETTLED.into();
        }
    }
}

// The chat an event names.
fn session(event: &Value) -> Option<String> {
    let id = event["session"].as_str()?;
    let plain = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
    (!id.is_empty() && id.len() <= 128 && id.bytes().all(plain)).then(|| id.to_owned())
}

fn stop(value: &Value) -> Option<&'static str> {
    ["provider", "tool", "step_limit", "output", "input"]
        .into_iter()
        .find(|s| value == s)
}

const USER_DECLINED: &str = "You declined an action, so it did not run.";
const DECLINED_LATE: &str = "You declined an action that may already have run in part. Check its effects before trying again.";
// How the engine's message begins when a finished turn was not saved.
const UNRECORDED: &str = "Could not record the session";

const UNSETTLED: &str = "Axio did not report how an action ended. It may have partly run, so check its effects before trying again.";

/// The cause of a failed turn that a saved key can fix.
pub const NO_KEY: &str = "The provider has no usable API key.";
const SIGNED_OUT: &str = "You are not signed in to ChatGPT. Sign in, then send your message again.";
const REFUSED: &str = "ChatGPT did not accept the saved sign-in. Sign in again.";
const UNLISTED: &str = "This ChatGPT account does not list the chosen model. Choose another, or sign in again to refresh the list.";
/// The causes that signing in to ChatGPT can fix.
pub const NO_SIGN_IN: [&str; 3] = [SIGNED_OUT, REFUSED, UNLISTED];

struct Flight {
    id: u64,
    started: Instant,
    run: run::Run,
    // The engine, when this app started it. Any other turn is followed only
    // through its folder.
    child: Option<Child>,
    lock: run::Lock,
    // Tells the thread that reads the record that nothing more will come.
    over: Arc<AtomicBool>,
    events: Receiver<run::Output>,
    mode: Mode,
    web: bool,
    // When it was sent, if an earlier window sent it.
    sent: Option<SystemTime>,
    // The last question the user had seen when they let the turn work without
    // asking. Up to it, only they answer. Without a number Axio closed and
    // nobody chose, so every question waits for them.
    kept: Option<u64>,
    // How many bytes of its record this window has taken in, and how many it
    // has to before the turn may work on without the app.
    read: u64,
    written: u64,
    // Set when the user lets a held turn go on, to what the engine had
    // written by then. Questions in it were waiting and stay with the user.
    // It lasts until this window has read that far.
    goes_on: Option<u64>,
    stopped: Option<Instant>,
    // How long it may take to stop.
    grace: Duration,
    // Since when nobody could tell whether the engine of a stopped turn lives.
    unsure: Option<Instant>,
    error: Option<&'static str>,
    hint: Option<&'static str>,
    diagnostic: String,
    left: bool,
}
pub type NotStarted = Box<(io::Error, Prepared)>;

/// A turn whose folder is complete and whose engine has not started.
pub struct Prepared {
    cmd: Command,
    run: run::Run,
    about: run::About,
    pictures: Vec<Picture>,
}

// How far a turn that this window did not start had come when it was followed.
#[derive(Default)]
struct Stood {
    // How long its record was, and the last question in it.
    record: u64,
    request: u64,
    ended: bool,
}

#[derive(Default)]
pub struct Agent {
    pub latest_id: u64,
    pub turn_review: Option<std::sync::Arc<crate::turn_files::Review>>,
    elapsed_seconds: u64,
    last_update: u64,
    pub history: Vec<Answer>,
    pub session: Option<String>,
    pub choice: crate::choice::Choice,
    /// What the user last let this chat's turns do.
    pub access: Option<Mode>,
    // The user switched web search on for this chat. Never saved, and never
    // on while its turns work without asking.
    web: bool,
    // Commands the user allowed in this chat, word for word. Never saved.
    allowed: Vec<asks::Allowed>,
    /// The provider the user agreed to send this folder's work to.
    pub consent: Option<String>,
    flight: Option<Flight>,
    stood: Stood,
    // Whether the user is being asked about closing, and the turn that ended
    // since. They may not have seen its end when they answer.
    asked: bool,
    ended: Option<Flight>,
}

impl Agent {
    #[cfg(test)]
    fn last(&self) -> &Answer {
        self.history.last().unwrap()
    }

    pub fn pump(&mut self) -> bool {
        let Some(f) = self.flight.as_mut() else {
            return false;
        };
        if f.stopped.is_some_and(|at| at.elapsed() >= f.grace) {
            f.kill();
        }
        if f.child.is_some() && !f.alive() {
            f.over.store(true, Ordering::Release);
        }
        let seconds = f.started.elapsed().as_secs();
        let mut changed = seconds != self.elapsed_seconds;
        self.elapsed_seconds = seconds;
        let answer = self.history.last_mut().unwrap();
        for _ in 0..128 {
            match f.events.try_recv() {
                // What follows an event that cannot be read is not reliable.
                Ok(run::Output::Line(_)) if f.error.is_some() => {}
                Ok(run::Output::Line(line)) => {
                    f.read += line.len() as u64;
                    self.last_update = seconds;
                    answer.see_answer(&f.run);
                    if answer.event(&line).is_err()
                        || answer.review.as_ref().is_some_and(|review| match f.mode {
                            Mode::ReadOnly => true,
                            // A person only approves what they can see in full.
                            // Another agent's request can still be declined.
                            Mode::Review => review.approvable() && review.missing().is_some(),
                            Mode::Alone => false,
                        })
                        || (self.session.is_some()
                            && answer.session.is_some()
                            && self.session != answer.session)
                    {
                        f.give_up(INVALID, answer);
                    }
                    answer.see_words(&f.run);
                    if f.read <= self.stood.record {
                        self.stood.request = answer.last_request;
                        self.stood.ended |= answer.outcome.is_some() || f.error.is_some();
                    }
                    // Another program can ask for the stop.
                    if answer.review.is_some() || answer.outcome.is_some() {
                        answer.stopped |= f.run.stopping();
                    }
                    if f.goes_on.is_some() {
                        answer.open_review();
                        f.go_on(answer.last_request);
                    }
                    if f.stopped.is_some() {
                        answer.notice.clear();
                        answer.status = "Stopping";
                    }
                    if self.session.is_none() {
                        self.session.clone_from(&answer.session)
                    }
                    changed = true;
                }
                Ok(run::Output::Problem(e)) => f.give_up(e, answer),
                // Raw error output is classified and redacted here and never kept.
                Ok(run::Output::Printed(mut bytes, whole)) => {
                    if !whole {
                        // The cut can fall inside a secret, so drop the partial line.
                        let end = bytes.iter().rposition(|&b| b == b'\n').map_or(0, |n| n + 1);
                        bytes.truncate(end);
                    }
                    let text = without_notes(&String::from_utf8_lossy(&bytes));
                    f.hint = hint(&text);
                    f.diagnostic = redact(&text, std::env::home_dir().as_deref());
                }
                Err(TryRecvError::Empty) => {
                    changed |= answer.see_answer(&f.run);
                    // Nothing in the record says that another program asked
                    // for a stop while the question was open.
                    if answer.review.is_some() {
                        answer.stopped |= f.run.stopping();
                    }
                    break;
                }
                Err(TryRecvError::Disconnected) => {
                    // The result has to speak for an engine that another app started.
                    let status = match f.child.as_mut().map(Child::try_wait) {
                        Some(Ok(None)) => break,
                        Some(Ok(Some(s))) => s.success(),
                        Some(Err(_)) => false,
                        // The record cannot be read to its end.
                        None if f.lock.state() != run::State::Ended => break,
                        None => true,
                    };
                    // The engine may have died after an answer let it act.
                    answer.see_last_answer(&f.run);
                    answer.stopped |= f.run.stopping();
                    answer.review = None;
                    answer.notice.clear();
                    // A turn can finish before Stop reaches it. Any other
                    // result may only describe the interruption.
                    let finished =
                        status && f.error.is_none() && answer.outcome == Some("Complete");
                    if f.error.is_some() || f.mode == Mode::ReadOnly {
                        answer.receipt = None;
                    }
                    answer.status = if f.stopped.is_some() && !finished {
                        "Stopped"
                    } else if let Some(e) = f.error {
                        e
                    } else {
                        match answer.outcome {
                            Some("Complete") if !status => "Engine failed",
                            Some(s) => s,
                            None if answer.session.is_none() => "Could not start",
                            None => "Incomplete reply",
                        }
                    };
                    // Stderr also carries notices and refusals, so it names
                    // the cause only when no result does.
                    let hint = match answer.status {
                        "Could not start" | "Incomplete reply" => f.hint,
                        "Tool refused" | "Turn failed" => answer.why,
                        _ => None,
                    };
                    answer.cause = match &answer.other {
                        Some(other) => other.cause(answer.status, hint).into(),
                        None => cause(answer.status, answer.stop, hint).into(),
                    };
                    answer.settle();
                    if !answer.cause.is_empty() {
                        answer.diagnostic =
                            evidence(&answer.error, std::mem::take(&mut f.diagnostic));
                    }
                    // It may have ended long before this window opened.
                    if let Some(took) = f.sent.and_then(|sent| f.run.lasted(sent)) {
                        self.elapsed_seconds = took.as_secs();
                    }
                    self.ended = self.flight.take().filter(|_| self.asked);
                    self.take_back();
                    return true;
                }
            }
        }
        self.take_back();
        self.give_way() || changed
    }
}
#[cfg(test)]
pub(crate) mod tests;
