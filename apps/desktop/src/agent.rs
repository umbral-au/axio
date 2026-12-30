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
mod other;
mod questions;
mod run;
pub use asks::{Asks, Review};
pub use other::{Delivery, Helper, LONG_PLAN, Other, Progress, Task};
pub use questions::{CHOICES, Choice, Questions};
pub use run::{expire, left};

pub(crate) mod redact;
pub(super) use axio_protocol::review_text;
pub use redact::redact;
use review_text::{DECLINED, INVISIBLE, NOTED, PREVIEW_LIMIT, TOO_LONG};

// The engine gets two seconds to stop tools and one to write its result.
pub const HISTORY_LIMIT: usize = 100;
const STOP_GRACE: Duration = Duration::from_millis(3500);
// The process of another agent's turn has 5 seconds for all of that.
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

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Mode::ReadOnly => "Read only",
            Mode::Review => "Review actions",
            Mode::Alone => "Work without asking",
        }
    }
}

pub fn command(exe: &Path, root: &Path, model: Option<&str>, mode: Mode) -> Command {
    let mut cmd = Command::new(exe);
    cmd.current_dir(root)
        .args(["--print", "--json", "--strict"]);
    match mode {
        Mode::ReadOnly => cmd.args([
            "--deny",
            tool::SHELL,
            "--deny",
            tool::WRITE_FILE,
            "--deny",
            tool::EDIT_FILE,
        ]),
        Mode::Review | Mode::Alone => &mut cmd,
    };
    if let Some(model) = model {
        cmd.args(["--model", model]);
    }
    cmd
}

/// Whether a decline can carry `note`: one visible line of at most 1024 bytes,
/// with no space around it, that does not look like it holds a credential.
pub fn valid_decline_note(note: &str) -> bool {
    review_text::note(note) && !secret(note)
}

// Whether words for an agent look like they hold a credential.
fn secret(words: &str) -> bool {
    crate::drafts::sensitive("prompt", words)
        || words
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_')
            .any(redact::token::secret)
}

// Whether the user turned the action down, with or without a note. Any other
// reason is a rule's or the engine's own, even one that quotes these words.
fn declined(reason: &Value) -> bool {
    reason.as_str().is_some_and(|reason| {
        reason == DECLINED
            || reason
                .strip_prefix(NOTED)
                .and_then(|note| serde_json::from_str::<String>(note).ok())
                .is_some_and(|note| valid_decline_note(&note))
    })
}

// What a refusal of a change that nobody could review means for the user. The
// engine's own words tell the model what to do.
fn unreviewable(reason: &Value) -> Option<&'static str> {
    match reason.as_str()? {
        TOO_LONG => Some(
            "Axio blocked a change that is too long to review in full. Ask for it in smaller parts, or choose Work without asking for this chat.",
        ),
        INVISIBLE => Some(
            "Axio blocked a change with characters that do not show on screen, such as zero-width spaces. Check the original text before you make this change by hand.",
        ),
        _ => None,
    }
}

const READ_ONLY: &str = "This turn was Read only, so Axio blocked what would change something.";

// Whether the app's own rules for a Read only turn refused the call.
fn only_reads(refusal: &Value) -> bool {
    let tool = refusal["tool"].as_str().unwrap_or_default();
    matches!(tool, tool::SHELL | tool::WRITE_FILE | tool::EDIT_FILE)
        && refusal["reason"].as_str() == Some(&format!("the rule deny {tool} forbids it"))
}

// Why Axio blocked a call, for the user. The call's output tells the model.
fn blocked(refusal: &Value, read_only: bool) -> String {
    if let Some(why) = unreviewable(&refusal["reason"]) {
        return why.into();
    }
    if read_only && only_reads(refusal) {
        return if refusal["tool"] == tool::SHELL {
            "This turn was Read only, so the command did not run."
        } else {
            "This turn was Read only, so the file was not changed."
        }
        .into();
    }
    let reason = refusal["reason"].as_str().unwrap_or_default();
    let more = if refusal["decision"] == "deny" {
        ""
    } else {
        ", and this turn could not ask you"
    };
    redact::output(
        &format!("Axio blocked this: {reason}{more}."),
        std::env::home_dir().as_deref(),
    )
}

// The engine's error output repeats each refusal's reason. The user's note is
// for the model, so it must not be classified or shown as a diagnostic.
fn without_notes(text: &str) -> String {
    text.lines()
        .map(|line| match line.find(NOTED) {
            Some(at) => format!("{}{DECLINED}.\n", &line[..at]),
            None => format!("{line}\n"),
        })
        .collect()
}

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
impl Page {
    // The engine sends only plain web addresses. The host is what the user
    // goes by, so anything else is left out here too.
    fn parse(v: &Value) -> Option<Self> {
        let url = v["url"].as_str()?;
        let rest = (url.strip_prefix("https://")).or_else(|| url.strip_prefix("http://"))?;
        let host = rest.split(['/', '?', '#']).next()?;
        let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | ':');
        if !host.starts_with(|c: char| c.is_ascii_alphanumeric())
            || !host.chars().all(plain)
            || !url.chars().all(|c| c.is_ascii_graphic())
        {
            return None;
        }
        Some(Self {
            url: url.into(),
            title: one_line(v["title"].as_str().unwrap_or_default(), 100),
            host: host.strip_prefix("www.").unwrap_or(host).into(),
        })
    }
}

impl Step {
    /// How many pages a web search shows by itself.
    pub const PAGES: usize = 3;

    /// Whether a web search lists all of its pages.
    pub fn listed(&self) -> bool {
        self.flipped && self.pages.len() > Self::PAGES
    }
    pub fn searched(&self) -> bool {
        matches!(self.name, "Find files" | "Search files")
    }
    // A read or a search that ended well, which says little on its own.
    fn quiet(&self) -> bool {
        self.result == "Done" && (self.name == "Read file" || self.searched())
    }
    /// Whether the output is on screen. By itself only that of a step which
    /// did not end as Done is.
    pub fn open(&self) -> bool {
        !self.output.is_empty()
            && (self.result != "Done") != self.flipped
            && self.helper.as_ref().is_none_or(|helper| helper.open)
    }
}

// Every change on screen hashes every step. An output can be long and comes
// once, together with the result, so its length stands for it.
impl std::hash::Hash for Step {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        (self.name, &self.target, &self.file, self.id).hash(state);
        (self.result, self.output.len(), self.all).hash(state);
        (self.folded, self.flipped, self.unasked).hash(state);
        self.pages.len().hash(state);
        (&self.title, &self.outside, &self.helper).hash(state);
    }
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
    /// What another agent wants to know. Only one of the two waits at once.
    pub questions: Option<Questions>,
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
    pub fn complete(&self) -> bool {
        self.status == "Complete"
    }
    /// Whether the saved chat has this turn, and this window all of it.
    pub fn recorded(&self) -> bool {
        self.session.is_some() && !matches!(self.status, UNREADABLE | UNCHECKED)
    }
    /// Whether the agent got to the end with nothing left for the user to
    /// settle. A tool that failed on the way is the agent's own business.
    pub fn finished(&self) -> bool {
        matches!(self.status, "Complete" | "Finished with errors")
            && !self.refused
            && !self.stopped
            && self.notice.is_empty()
    }
    /// The state in the conversation, which names a refusal as a chat's row does.
    pub fn state(&self) -> &'static str {
        match self.status {
            "Tool refused" => self.label(),
            status => status,
        }
    }
    /// Whether nothing but being Read only kept this turn from its actions.
    pub fn only_read(&self) -> bool {
        self.why == Some(READ_ONLY)
    }
    /// How the turn ended, in the word a chat's row has room for. One of `LABELS`.
    pub fn label(&self) -> &'static str {
        match self.status {
            "Complete" => "Done",
            "Finished with errors" => "Errors",
            "Stopped" => "Stopped",
            "Tool refused" if matches!(self.why, Some(USER_DECLINED | DECLINED_LATE)) => "Declined",
            "Tool refused" => "Blocked",
            UNREADABLE | UNSURE | UNCHECKED => "Unknown",
            _ => "Failed",
        }
    }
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
    /// The turn's text and steps in the order they arrived. The engine's item
    /// ids increase in that order. Text that no message holds comes last.
    pub fn pieces(&self) -> Vec<Piece<'_>> {
        let held = self.said.last().map_or(0, |(_, text)| text.end);
        let rest = (Some(u64::MAX), held..self.text.len());
        let mut out = Vec::new();
        let mut placed = 0;
        let mut unlisted = self.unlisted.first();
        let words = self.other.iter().flat_map(|other| &other.words);
        let mut words = words.filter(|word| !word.text.is_empty()).peekable();
        for (id, text) in self.said.iter().chain([&rest]) {
            while let Some(word) = words.next_if(|word| Some(word.after) < *id) {
                let from = placed;
                placed += self.tools[from..].partition_point(|step| step.id <= word.after);
                if from < placed {
                    out.push(Piece::Steps(from..placed));
                }
                out.push(Piece::Word(word));
            }
            let from = placed;
            placed += self.tools[from..].partition_point(|step| Some(step.id) < *id);
            if from < placed {
                out.push(Piece::Steps(from..placed));
            }
            if unlisted.is_some_and(|first| Some(*first) < *id) {
                unlisted = None;
                out.push(Piece::Unlisted(self.unlisted.len()));
            }
            if !text.is_empty() {
                out.push(Piece::Text(&self.text[text.clone()]));
            }
        }
        out
    }
    /// How many steps `tools` leaves out.
    pub fn unlisted(&self) -> usize {
        self.unlisted.len()
    }
    // The ranges of `tools` with no text between their steps.
    fn runs(&self) -> Vec<Range<usize>> {
        self.pieces()
            .into_iter()
            .filter_map(|piece| match piece {
                Piece::Steps(steps) => Some(steps),
                _ => None,
            })
            .collect()
    }
    // Gives each long run of finished reads and searches one line.
    fn fold(&mut self) {
        if self.tools.len() <= FEW {
            return;
        }
        for steps in self.runs() {
            let quiet = |step: &Step| step.quiet() && step.helper.is_none();
            for run in self.tools[steps].chunk_by_mut(|a, b| quiet(a) && quiet(b)) {
                if run.len() > FEW {
                    run.iter_mut().for_each(|step| step.folded = true);
                }
            }
        }
    }
    /// Shows all of the output of step `id`, or its two ends again. False if
    /// nothing is left out.
    pub fn widen(&mut self, id: u64) -> bool {
        let step = self.tools.iter_mut().find(|step| step.id == id);
        let Some(step) = step.filter(|step| step.gap.is_some()) else {
            return false;
        };
        step.all = !step.all;
        true
    }
    /// Shows or hides what is behind the link of step `id`: the steps folded
    /// into its line, or its output. False without such a link.
    pub fn toggle(&mut self, id: u64) -> bool {
        let Some(at) = self.tools.iter().position(|step| step.id == id) else {
            return false;
        };
        let end = self.runs().into_iter().find(|steps| steps.contains(&at));
        let steps = &mut self.tools[at..end.map_or(at + 1, |steps| steps.end)];
        if steps[0].folded {
            let count = steps.iter().take_while(|step| step.folded).count();
            let open = steps[..count].iter().any(|step| step.flipped);
            steps[..count].iter_mut().for_each(|s| s.flipped = !open);
        } else if steps[0].output.is_empty() && steps[0].pages.len() <= Step::PAGES {
            return false;
        } else {
            steps[0].flipped = !steps[0].flipped;
        }
        true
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
    // Closes the open question, once it has an answer.
    fn answered(&mut self, allow: bool) {
        let Some(review) = self.review.take() else {
            return;
        };
        // Its record does not say who declined a step.
        self.refused |= !allow && self.other.is_some();
        if allow && let Some(asks) = &review.other {
            let agreed = [Some(asks.what), review.command().map(|it| it.mark())];
            self.other_mut().agreed = agreed.into_iter().flatten().collect();
        }
        if !allow && review.tried() {
            self.other_mut().late_no = true;
        }
        if allow && let Some(call) = review.action() {
            if let Some(step) = self.tools.iter_mut().rev().find(|s| s.call_id == call) {
                step.held = false;
            }
            self.approved.insert(call);
        }
        self.status = if allow { "Running action" } else { "Declined" };
    }
    fn waits(&self) -> bool {
        self.review.is_some() || self.questions.is_some()
    }
    // Nobody can answer any more.
    fn unask(&mut self) {
        self.review = None;
        self.questions = None;
    }
    fn open_review(&mut self) {
        if let Some(review) = &mut self.review {
            review.open = true;
        }
    }
    // Another window can answer first, and a turn picked up again may have
    // been answered long ago.
    fn see_answer(&mut self, run: &run::Run) -> bool {
        if let Some(asked) = &self.questions {
            let reply = run.reply(asked.request, self.longest()).ok().flatten();
            return reply.is_some_and(|reply| self.keep_reply(&reply, !run.may_be_stopping()));
        }
        let request = self.review.as_ref().map(|review| review.request);
        let Some(Ok(Some(allow))) = request.map(|n| run.answered(n, self.longest())) else {
            return false;
        };
        self.given(allow, !run.may_be_stopping());
        true
    }
    // The same once the engine is gone. An answer that this window cannot read
    // may have been a yes that the engine could read.
    fn see_last_answer(&mut self, run: &run::Run) {
        let request = self.review.as_ref().map(|review| review.request);
        let longest = self.longest();
        if !self.see_answer(run) && request.is_some_and(|n| run.answered(n, longest).is_err()) {
            self.unsettled();
        }
        if self.outcome.is_none() {
            self.doubt_reply(run.may_be_stopping());
        }
    }
    // How long an answer can be for the process of this turn.
    fn longest(&self) -> usize {
        if self.other.is_some() {
            answer::AGENT_LIMIT
        } else {
            answer::NATIVE_LIMIT
        }
    }
    // The answer is in its place, and `counts` unless a stop may have come
    // first.
    fn given(&mut self, allow: bool, counts: bool) {
        if !allow && self.other.is_some() {
            let command = self.review.as_ref().and_then(Review::command);
            self.other_mut().refused.extend(command);
        }
        if counts {
            self.answered(allow);
        } else if allow {
            // Nothing says that the action runs.
            self.unsettled();
        } else {
            self.review = None;
        }
    }
    // Closes the open question, whose action may run or not.
    fn unsettled(&mut self) {
        let review = self.review.take();
        self.approved.extend(review.and_then(|it| it.action()));
        self.status = "Stopping";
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

// The conversation redraws when the status changes, so each attempt has its
// own. The engine makes at most four.
fn retrying(attempt: Option<u64>) -> &'static str {
    match attempt {
        Some(2) => "Retrying, attempt 2",
        Some(3) => "Retrying, attempt 3",
        Some(4) => "Retrying, attempt 4",
        _ => "Retrying",
    }
}

// Why a request is sent again, how long that waits and which attempt it is.
fn wait(v: &Value, discarded: bool) -> String {
    let mut out = String::new();
    if v["purpose"] == "compaction" {
        out.push_str("Summarizing earlier messages. ");
    }
    out.push_str(match v["reason"].as_str() {
        Some(cause::RATE_LIMIT) => "The provider limited the request rate",
        Some(cause::OVERLOADED) => "The provider is overloaded",
        Some(cause::SERVER_ERROR) => "The provider had a server error",
        Some(cause::NETWORK) => "The connection to the provider failed",
        Some(cause::ENDED_EARLY) => "The reply ended early",
        Some(cause::CONTEXT_LENGTH) => "The request was too long for the model",
        _ => "The request failed",
    });
    // A failure inside a reply comes with status 200, which explains nothing.
    if let Some(status) = v["status"].as_u64().filter(|s| (400..600).contains(s)) {
        out.push_str(&format!(" (status {status})"));
    }
    out.push('.');
    if discarded {
        out.push_str(" The partial reply was discarded.");
    }
    let next = match (v["attempt"].as_u64(), v["attempts"].as_u64()) {
        (Some(attempt), Some(attempts)) => format!("attempt {attempt} of {attempts}"),
        _ => {
            out.push_str(" Trying again.");
            return out;
        }
    };
    out.push_str(&match v["delay_ms"].as_u64().map(|ms| ms.div_ceil(1000)) {
        Some(0) => format!(" Sending {next} now."),
        Some(seconds) => format!(" Waiting {seconds} s before {next}."),
        None => format!(" Waiting before {next}."),
    });
    out
}

// The turn's tokens and estimated cost in the CLI's words. What the engine
// did not report is left out, never added up here or shown as zero.
fn spent(usage: &Value, cost: &Value) -> String {
    let count = |key: &str| usage[key].as_u64();
    let mut parts = Vec::new();
    if let Some(input) = count("input_tokens") {
        let cached = count("cached_tokens")
            .filter(|&n| n > 0)
            .map_or(String::new(), |n| format!(" ({} cached)", grouped(n)));
        parts.push(format!("{} tokens in{cached}", grouped(input)));
    }
    if let Some(output) = count("output_tokens") {
        let unit = if parts.is_empty() { " tokens" } else { "" };
        parts.push(format!("{}{unit} out", grouped(output)));
    }
    match count("web_searches").unwrap_or_default() {
        0 => {}
        1 => parts.push("1 web search".into()),
        n => parts.push(format!("{} web searches", grouped(n))),
    }
    if cost["source"] == "estimate" {
        parts.extend(money(&cost["usd"]));
    }
    parts.join(" · ")
}

fn money(usd: &Value) -> Option<String> {
    let usd = usd.as_f64().filter(|n| (0. ..1e9).contains(n))?;
    let fine = (usd * 1e4).round() as u64;
    let cents = (usd * 100.).round() as u64;
    Some(match fine {
        _ if usd == 0. => "$0".into(),
        0 => "<$0.0001".into(),
        1..10_000 => format!("~$0.{fine:04}"),
        _ => format!("~${}.{:02}", grouped(cents / 100), cents % 100),
    })
}

fn grouped(count: u64) -> String {
    let digits = count.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

// Untrusted text as one line of at most `limit` characters, with nothing
// that could hide, reorder or restyle it.
fn one_line(text: &str, limit: usize) -> String {
    let shows = |c: &char| c.is_whitespace() || !review_text::hidden(*c);
    let flat = markdown::clean(text)
        .chars()
        .filter(shows)
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    match flat.char_indices().nth(limit) {
        Some((end, _)) => format!("{}…", &flat[..end]),
        None => flat,
    }
}

const USER_DECLINED: &str = "You declined an action, so it did not run.";
const DECLINED_LATE: &str = "You declined an action that may already have run in part. Check its effects before trying again.";
// How the engine's message begins when a finished turn was not saved.
const UNRECORDED: &str = "Could not record the session";

const UNSETTLED: &str = "Axio did not report how an action ended. It may have partly run, so check its effects before trying again.";

/// Why a turn that did not complete ended, in plain language.
fn cause(status: &str, stop: Option<&str>, hint: Option<&'static str>) -> &'static str {
    if matches!(status, "Complete" | "Stopped") {
        return "";
    }
    if let Some(hint) = hint {
        return hint;
    }
    match (status, stop) {
        ("Tool refused", _) => {
            "The current permissions or a safety check blocked an action, so it did not run."
        }
        ("Finished with errors", _) => {
            "The agent finished, but at least one tool failed. Check each result, including any retry."
        }
        (INVALID, _) => "The engine sent output that this app could not read.",
        (OVERLONG, _) => {
            "The engine sent an event that is too long for this app to read, so Axio ended the turn. Check the project before you try again."
        }
        (UNREADABLE, _) => {
            "A different version of Axio ran this turn, so this one cannot show its steps."
        }
        (UNCHECKED, _) => {
            "Axio could not check whether this turn has ended, so it may still be at work. Check the project before you send another message."
        }
        (_, Some(cause::PROVIDER)) => {
            "The model provider returned an error or could not be reached."
        }
        (_, Some(cause::STEP_LIMIT)) => {
            "The turn reached its step limit while the model was still using tools."
        }
        (_, Some(cause::TOOL)) => "A tool stopped before it answered.",
        (_, Some(cause::OUTPUT)) => "The engine could not write its reply.",
        (_, Some(cause::INPUT)) => "The engine could not read the answer to its question.",
        ("Could not start", _) => "The engine stopped before the turn began.",
        ("Engine failed", _) => "The engine reported a result but exited with an error.",
        _ => "The engine ended without a complete reply.",
    }
}

/// The cause of a failed turn that a saved key can fix.
pub const NO_KEY: &str = "The provider has no usable API key.";
const SIGNED_OUT: &str = "You are not signed in to ChatGPT. Sign in, then send your message again.";
const REFUSED: &str = "ChatGPT did not accept the saved sign-in. Sign in again.";
const UNLISTED: &str = "This ChatGPT account does not list the chosen model. Choose another, or sign in again to refresh the list.";
/// The causes that signing in to ChatGPT can fix.
pub const NO_SIGN_IN: [&str; 3] = [SIGNED_OUT, REFUSED, UNLISTED];

// Problems the engine names in its result, or on stderr before the turn
// begins, said plainly with what to do. The first match wins: a missing model
// also mentions signing in, and a used-up quota is not a missing key.
fn hint(text: &str) -> Option<&'static str> {
    const HINTS: [(&str, &str); 22] = [
        (
            "It had searched the web",
            "The reply broke off after it searched the web. Axio did not send your message again, because searches cost money or use up your plan. Send it again if you want to.",
        ),
        (
            axio_protocol::words::SEARCH_LIMIT,
            "The model began more than the 5 web searches that one message may use, so Axio stopped the reply. Ask again with a narrower question, or switch web search off for this chat.",
        ),
        (
            "may not offer web search",
            "The provider refused the request. This account or model may not offer web search. Switch it off for this chat, or choose another model.",
        ),
        (
            "open for writing in another process",
            "Another Axio process has this chat open. Finish or close it there, then try again.",
        ),
        (
            "No model is configured",
            "No model is configured. Choose a model for this chat or set a default for Axio.",
        ),
        ("Choose a model from", UNLISTED),
        (
            "unsupported by the ChatGPT plan",
            "The ChatGPT plan does not support the chosen model or a feature it needs. Choose another model.",
        ),
        (
            "plan access",
            "This ChatGPT account or workspace does not allow plan access. Check its permissions.",
        ),
        (
            "usage limit reached",
            "The ChatGPT usage limit was reached. Review it at chatgpt.com/settings/usage.",
        ),
        (
            "app limits",
            "The ChatGPT usage limit may have been reached. Review it at chatgpt.com/settings/usage.",
        ),
        ("ChatGPT authentication failed", REFUSED),
        ("auth login", SIGNED_OUT),
        ("sign in", SIGNED_OUT),
        (
            "no quota left",
            "The provider account has no quota left. Check its billing or choose another model.",
        ),
        (
            "rate limit was reached",
            "The provider limited the request rate. Try again later.",
        ),
        (
            "provider is overloaded",
            "The provider is overloaded. Try again later.",
        ),
        (
            "too long for the model",
            "The conversation is too long for the model. Start a new chat.",
        ),
        (
            "Check that the model id is right",
            "The provider rejected the request. Check that the model id is right.",
        ),
        (
            UNRECORDED,
            "Axio could not save this chat. Check the free disk space and folder permissions.",
        ),
        ("API key", NO_KEY),
        ("auth set", NO_KEY),
        // Whole and last, as a warning can quote any words of a settings file.
        (
            axio_protocol::words::BUSY,
            "Another turn is working in this folder. Wait until it is done or stop it, then send your message again.",
        ),
    ];
    HINTS
        .iter()
        .find(|(said, _)| text.contains(said))
        .map(|(_, hint)| *hint)
}

// The result's error, then what else the engine printed. Both are redacted
// already, and the second pass keeps them within one bound together.
fn evidence(error: &str, printed: String) -> String {
    if error.is_empty() {
        return printed;
    }
    let mut out = error.to_owned();
    for line in printed.lines().filter(|l| !error.lines().any(|e| e == *l)) {
        out.push('\n');
        out.push_str(line);
    }
    redact(&out, None)
}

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
impl Flight {
    // Whether the record has more that decides which questions the user knows.
    fn behind(&self) -> bool {
        self.error.is_none() && self.read < self.written.max(self.goes_on.unwrap_or_default())
    }
    // Works without asking from the question after `last`, the last one read,
    // once every question that was waiting has been read.
    fn go_on(&mut self, last: u64) {
        if self.goes_on.is_some_and(|written| self.read >= written) {
            self.goes_on = None;
            self.kept = Some(last);
        }
    }
    // Also true while nobody can tell, so nothing is deleted then.
    fn alive(&mut self) -> bool {
        match &mut self.child {
            Some(child) => matches!(child.try_wait(), Ok(None)),
            None => self.lock.state() != run::State::Ended,
        }
    }
    // Ends an engine that did not stop in time. One that another app started
    // ends by itself soon after it is asked to.
    fn kill(&mut self) {
        match &mut self.child {
            Some(child) => {
                let _ = child.kill();
            }
            None => {
                let _ = self.run.stop();
            }
        }
    }
    // Ends an engine that cannot be understood. One that this app did not
    // start may be from another version, and only the user can stop that.
    fn give_up(&mut self, error: &'static str, answer: &mut Answer) {
        if self.child.is_some() {
            self.error = Some(error);
            self.kill();
            // It can read no answer from here on.
            answer.see_last_answer(&self.run);
            answer.unask();
            if self.stopped.is_none() {
                answer.status = error;
            }
        } else {
            self.error = Some(UNREADABLE);
            answer.unask();
            answer.notice.clear();
            answer.status = UNREADABLE;
        }
    }
    fn stop(&mut self) {
        if self.run.stop().is_err() {
            self.kill();
        }
    }
    /// Stops following the turn and lets it work on.
    fn leave(mut self) {
        self.run.leave();
        self.left = true;
    }
}
impl Drop for Flight {
    fn drop(&mut self) {
        self.over.store(true, Ordering::Release);
        if self.left {
            return;
        }
        if self.alive() {
            self.stop();
            // Several can have been asked at once, and share that time.
            let deadline = self.stopped.unwrap_or_else(Instant::now) + self.grace;
            while self.alive() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(8));
            }
            if self.alive() {
                self.kill();
            }
            if let Some(child) = &mut self.child {
                let _ = child.wait();
            }
        }
        if !self.alive() {
            self.run.remove();
        }
    }
}
pub type NotStarted = Box<(io::Error, Prepared)>;

// What a turn's record says, from a thread that ends once the flag is set.
type Reading = (Receiver<run::Output>, Arc<AtomicBool>);
type Reader = std::thread::JoinHandle<()>;

fn reading(run: &run::Run, sent: Option<SystemTime>) -> io::Result<(Reading, Reader)> {
    let (tx, events) = mpsc::sync_channel(64);
    let over = Arc::new(AtomicBool::new(false));
    let (dir, ended) = (run.dir().to_owned(), over.clone());
    let lock = run::Lock::of(&dir, sent);
    let reader = std::thread::Builder::new()
        .name("axio-stream".into())
        .spawn(move || run::follow(lock, &dir, ended, &tx))?;
    Ok(((events, over), reader))
}

/// A turn whose folder is complete and whose engine has not started.
pub struct Prepared {
    cmd: Command,
    run: run::Run,
    about: run::About,
    pictures: Vec<Picture>,
}
impl Prepared {
    pub fn discard(self) {
        let Self { cmd, mut run, .. } = self;
        // Windows can keep a folder while a file in it is open, and the command
        // holds two.
        drop(cmd);
        run.remove();
    }
    /// For a message that is still somewhere else.
    pub fn discarded(failed: NotStarted) -> io::Error {
        failed.1.discard();
        failed.0
    }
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
fn elapsed(seconds: u64) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

impl Agent {
    pub fn turn_files(&self) -> Option<crate::turn_files::Target> {
        if self.latest_id == 0 || self.running() {
            return None;
        }
        let last = self.history.last()?;
        Some(crate::turn_files::Target {
            run: self.latest_id,
            root: last.root.clone(),
            session: last.session.clone()?,
            receipt: last.receipt.clone()?,
        })
    }

    pub fn forget_turn_files(&mut self) {
        self.turn_review = None;
        if let Some(answer) = self.history.last_mut() {
            answer.receipt = None;
        }
    }

    /// Grows with each step of the latest turn that may have changed a file.
    pub fn writes(&self) -> usize {
        self.history.last().map_or(0, |answer| answer.writes)
    }

    pub fn changes_link(&self) -> Option<String> {
        if self.latest_id == 0 || self.running() {
            return None;
        }
        self.history
            .last()?
            .tools
            .iter()
            .any(|step| step.name == "File change" && step.result == "Done")
            .then(|| format!("axio:changes/{}", self.latest_id))
    }

    /// Folds what the turns looked at, once nobody reads there.
    pub fn fold(&mut self) {
        self.history.iter_mut().for_each(Answer::fold);
    }

    pub fn elapsed(&self) -> String {
        elapsed(self.elapsed_seconds)
    }
    /// What the latest turn is doing or how it failed, and its time.
    pub fn activity(&self) -> String {
        self.facts(true).join(" · ")
    }

    /// The same in parts, with or without the time. The word for its state
    /// stands beside this, so it is not repeated here.
    pub fn facts(&self, time: bool) -> Vec<String> {
        let mut parts = Vec::new();
        let Some(last) = self.history.last() else {
            return parts;
        };
        let works =
            self.running() && self.asks().is_none() && !self.unreadable() && !self.failing();
        if works || matches!(last.label(), "Failed" | "Unknown") {
            parts.push(last.state().to_owned());
        }
        if works && self.held().is_some() {
            parts.push("waits before its next change".into());
        } else if last.notice == UNSETTLED {
            parts.push("an action may have partly run".into());
        }
        if time {
            parts.push(self.elapsed());
        }
        let quiet = self.elapsed_seconds.saturating_sub(self.last_update);
        if works && quiet >= 15 {
            parts.push(format!("quiet {}", elapsed(quiet)));
        }
        parts
    }

    /// Whether Axio cannot read the latest turn, whatever its engine does.
    pub fn unreadable(&self) -> bool {
        match &self.flight {
            Some(flight) => flight.error == Some(UNREADABLE),
            None => self.history.last().is_some_and(|a| a.status == UNREADABLE),
        }
    }

    /// Whether the turn has failed although its engine is not gone yet.
    pub fn failing(&self) -> bool {
        let Some(flight) = self.flight.as_ref().filter(|f| f.stopped.is_none()) else {
            return false;
        };
        let failed = |a: &Answer| a.outcome == Some("Turn failed");
        flight.error.is_some_and(|error| error != UNREADABLE)
            || self.history.last().is_some_and(failed)
    }

    pub fn running(&self) -> bool {
        self.flight.is_some()
    }
    /// Whether the engine said that the newest turn began. A program that runs
    /// has not said so yet, and then this is `None`.
    pub fn began(&self) -> Option<bool> {
        let said = self.history.last().is_some_and(|a| a.session.is_some());
        (said || !self.running()).then_some(said)
    }

    /// Whether somebody asked the latest turn to stop, even if it completed
    /// first.
    pub fn stopped(&self) -> bool {
        self.history.last().is_some_and(|answer| answer.stopped)
    }

    /// Whether the latest turn had asked `request`, or without one had ended,
    /// before this window followed it.
    pub fn stood(&self, request: Option<u64>) -> bool {
        request.map_or(self.stood.ended, |n| n <= self.stood.request)
    }
    pub fn pending_prompt(&self) -> Option<&str> {
        let answer = self.history.last()?;
        (answer.session.is_none() && (self.running() || answer.status == "Could not start"))
            .then_some(answer.prompt.as_str())
    }
    #[cfg(test)]
    fn last(&self) -> &Answer {
        self.history.last().unwrap()
    }
    #[cfg(any(test, feature = "window-trial"))]
    pub fn start(
        &mut self,
        cmd: Command,
        mode: Mode,
        used: String,
        message: impl Into<Message>,
    ) -> io::Result<()> {
        let turn = self.prepare(cmd, mode, used, message)?;
        self.launch(turn).map_err(Prepared::discarded)
    }

    /// Starts a turn of another agent, whose own turn `cmd` runs.
    #[cfg_attr(
        not(all(test, unix)),
        allow(dead_code, reason = "nothing starts one yet")
    )]
    pub fn start_other(
        &mut self,
        cmd: Command,
        mode: Mode,
        agent: run::Who,
        message: impl Into<Message>,
    ) -> io::Result<()> {
        let used = match &agent.model {
            Some(model) => format!("{} · {model}", agent.name),
            None => agent.name.clone(),
        };
        let turn = self.prepare_for(Some(agent), cmd, mode, used, message.into())?;
        self.launch(turn).map_err(Prepared::discarded)
    }

    /// Makes the folder of a turn, message included, and starts nothing.
    /// `used` names the model and level it is sent with.
    pub fn prepare(
        &self,
        cmd: Command,
        mode: Mode,
        used: String,
        message: impl Into<Message>,
    ) -> io::Result<Prepared> {
        self.prepare_for(None, cmd, mode, used, message.into())
    }

    fn prepare_for(
        &self,
        agent: Option<run::Who>,
        mut cmd: Command,
        mode: Mode,
        used: String,
        Message { text, pictures }: Message,
    ) -> io::Result<Prepared> {
        if self.running() || text.trim().is_empty() || text.len() > 65536 || text.contains('\0') {
            return Err(io::Error::other(
                "Use a non-empty prompt up to 64 KiB and wait for the current turn.",
            ));
        }
        let about = run::About {
            mode,
            prompt: text,
            shown: pictures.iter().map(|p| (p.width, p.height)).collect(),
            project: cmd
                .get_current_dir()
                .map(Path::to_owned)
                .unwrap_or_default(),
            session: self.session.clone(),
            used,
            started: SystemTime::now(),
            web_search: self.web && mode != Mode::Alone && agent.is_none(),
            agent,
            known: true,
        };
        let (run, record, errors) = run::Run::create(&run::data(&cmd)?, &about, &pictures)?;
        cmd.args(["--desktop-run", run.id()]);
        // The folder of another agent's turn names the chat.
        if let Some(id) = self.session.as_ref().filter(|_| about.agent.is_none()) {
            cmd.args(["--session", id]);
        }
        crate::work::default_interrupt(&mut cmd);
        crate::work::own_session(&mut cmd);
        cmd.stdin(Stdio::null()).stdout(record).stderr(errors);
        Ok(Prepared {
            cmd,
            run,
            about,
            pictures,
        })
    }

    /// Starts the engine. If that fails, nothing was sent, and the turn comes
    /// back with its folder, which still has the message.
    pub fn launch(&mut self, mut turn: Prepared) -> Result<(), NotStarted> {
        // An engine that has started may have sent the message. So all else
        // that can fail comes before it.
        let (reading, reader) = match reading(&turn.run, None) {
            Ok(both) => both,
            Err(e) => return Err(Box::new((e, turn))),
        };
        match turn.cmd.spawn() {
            Ok(child) => {
                self.follow(turn.run, Some(child), turn.about, Some(0), reading);
                if let Some(answer) = self.history.last_mut() {
                    answer.pictures = turn.pictures;
                }
                Ok(())
            }
            Err(e) => {
                // It looks at the flag at least every 50 ms, and holds a file of
                // the folder until then.
                reading.1.store(true, Ordering::Release);
                let _ = reader.join();
                Err(Box::new((e, turn)))
            }
        }
    }

    /// Follows a turn that this app did not start, from its first event.
    /// Returns the turn's project and whether its chat has earlier messages.
    pub fn attach(&mut self, dir: &Path) -> io::Result<(PathBuf, bool)> {
        if self.running() {
            return Err(io::Error::other("Wait for the current turn."));
        }
        let (run, about, kept) = run::Run::attach(dir)?;
        if self.session.is_some() && self.session != about.session {
            return Err(io::Error::other("This turn belongs to another chat."));
        }
        let continues = about.session.is_some();
        if self.session.is_none() {
            self.session = about.session.clone().or_else(|| run.session());
        }
        let project = about.project.clone();
        // Before anything is read. The engine first, as it ends after its
        // last line.
        let ended = run::Lock::of(dir, Some(about.started)).state() == run::State::Ended;
        let record = run.recorded().unwrap_or_default();
        let reading = if about.known {
            reading(&run, Some(about.started))?.0
        } else {
            (mpsc::sync_channel(0).1, Arc::default())
        };
        self.follow(run, None, about, kept, reading);
        self.stood = Stood {
            record,
            ended,
            ..Default::default()
        };
        Ok((project, continues))
    }

    /// Takes over what `other` shows and follows. Both belong to one chat.
    pub fn adopt(&mut self, other: Self) {
        self.forget_turn_files();
        self.history.extend(other.history);
        if self.session.is_none() {
            self.session = other.session;
        }
        self.latest_id = other.latest_id;
        self.elapsed_seconds = other.elapsed_seconds;
        self.last_update = other.last_update;
        self.flight = other.flight;
        self.stood = other.stood;
    }

    fn follow(
        &mut self,
        run: run::Run,
        child: Option<Child>,
        about: run::About,
        kept: Option<u64>,
        (events, over): Reading,
    ) {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let age = about.started.elapsed().unwrap_or_default();
        let sent = child.is_none().then_some(about.started);
        // If nobody can tell, there is always more to read.
        let written = run.recorded().unwrap_or(u64::MAX);
        let flight = Flight {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            started: Instant::now().checked_sub(age).unwrap_or_else(Instant::now),
            lock: run::Lock::of(run.dir(), sent),
            run,
            child,
            over,
            events,
            mode: about.mode,
            web: about.web_search,
            sent,
            kept,
            read: 0,
            written,
            goes_on: None,
            stopped: None,
            grace: if about.agent.is_some() {
                OTHER_GRACE
            } else {
                STOP_GRACE
            },
            unsure: None,
            error: (!about.known).then_some(UNREADABLE),
            hint: None,
            diagnostic: String::new(),
            left: false,
        };
        self.forget_turn_files();
        if let Some(answer) = self.history.last_mut() {
            answer.pictures = Vec::new();
        }
        self.latest_id = flight.id;
        self.elapsed_seconds = 0;
        self.last_update = 0;
        self.flight = Some(flight);
        self.stood = Stood::default();
        self.history.push(Answer {
            prompt: about.prompt,
            shown: about.shown,
            used: about.used,
            status: if about.known { "Starting" } else { UNREADABLE },
            root: about.project,
            read_only: about.mode == Mode::ReadOnly,
            other: about.agent.map(|agent| Other::new(&agent)),
            ..Default::default()
        });
        if self.history.len() > HISTORY_LIMIT {
            self.history.remove(0);
        }
    }
    // The child PID can be recycled while a confirmation is on screen.
    pub fn target(&self) -> Option<u64> {
        self.flight
            .as_ref()
            .filter(|f| f.stopped.is_none())
            .map(|f| f.id)
    }
    pub fn reviewing(&self) -> bool {
        self.flight
            .as_ref()
            .is_some_and(|f| f.mode != Mode::ReadOnly)
    }

    /// What a turn may do without asking again, for the same provider only.
    pub fn agreed(&self, provider: &str) -> Option<Mode> {
        self.access
            .filter(|_| self.consent.as_deref() == Some(provider))
    }

    /// Whether Axio approves the running turn's actions as they arrive.
    pub fn alone(&self) -> bool {
        self.flight
            .as_ref()
            .is_some_and(|f| f.mode == Mode::Alone && (f.kept.is_some() || f.goes_on.is_some()))
    }

    // Whether only the user may answer `request`.
    fn waits(&self, request: u64) -> bool {
        let kept = self.flight.as_ref().and_then(|f| f.kept);
        kept.is_none_or(|seen| request <= seen)
    }

    /// The running turn, if it works without asking and yet waits for the
    /// user. Either Axio closed without asking them about it, or its question
    /// was already waiting when they let it work on.
    pub fn held(&self) -> Option<u64> {
        // Nobody could tell what one that cannot be read does next.
        let mode = self.flight.as_ref().filter(|f| f.error.is_none())?.mode;
        let asked = self.pending_review().map(|(_, review)| review.request);
        let waits = !self.alone() || asked.is_some_and(|n| self.waits(n));
        self.target().filter(|_| mode == Mode::Alone && waits)
    }

    /// Lets a held turn work without asking from its next question on. One
    /// that is waiting already stays with the user, who may not have read it,
    /// and comes to the front. Fails if nobody can tell what is waiting.
    pub fn go_on(&mut self, id: u64) -> io::Result<bool> {
        if self.held() != Some(id) || self.alone() {
            return Ok(false);
        }
        let flight = self.flight.as_mut().unwrap();
        flight.goes_on = Some(flight.run.recorded()?);
        let mut last = 0;
        if let Some(answer) = self.history.last_mut() {
            last = answer.last_request;
            answer.open_review();
        }
        flight.go_on(last);
        Ok(true)
    }

    /// Reads all that the turn has written by now, but not past `end`. If
    /// that was too short, `keep` fails.
    pub fn catch_up(&mut self, end: Instant) {
        if let Some(f) = &mut self.flight {
            // If nobody can tell, there is always more to read.
            f.written = f.run.recorded().unwrap_or(u64::MAX);
        }
        loop {
            self.pump();
            if !self.flight.as_ref().is_some_and(Flight::behind) || Instant::now() >= end {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Records that the user lets the running turn work on without the app.
    /// Fails until this window has read what was there before it, and what
    /// `catch_up` found, since a question in it may need the user.
    pub fn keep(&self) -> io::Result<()> {
        let (Some(flight), Some(answer)) = (&self.flight, self.history.last()) else {
            return Ok(());
        };
        // An earlier window may have shown a question this one has not read.
        if flight.behind() {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        // Nobody knows what a turn that cannot be read has asked. Without a
        // number every question waits.
        if flight.error.is_some() {
            return Ok(());
        }
        flight
            .run
            .keep(flight.kept.unwrap_or_default().max(answer.last_request))
    }

    /// Takes that back while the app stays open after all.
    pub fn forget_choice(&self) {
        if let Some(flight) = &self.flight {
            let _ = flight.run.forget_choice();
        }
    }

    /// Keeps the folder of a turn that ends while the user is asked about
    /// closing. If Axio stays open after all, they can see how it ended.
    pub fn ask(&mut self, asked: bool) {
        self.asked = asked;
        if !asked {
            self.ended = None;
        }
    }

    /// Leaves a turn that ended while the user was asked for the next launch
    /// to show.
    pub fn leave_ended(&mut self) {
        self.ended.take().into_iter().for_each(Flight::leave);
    }

    /// Stops following the running turn, which works on as `keep` recorded.
    pub fn leave(&mut self) {
        self.flight.take().into_iter().for_each(Flight::leave);
        self.leave_ended();
    }

    /// Asks the running turn to stop and does not wait for it. Its folder
    /// stays for the next launch to read.
    pub fn quit(&mut self) {
        if let Some(flight) = &mut self.flight
            && flight.stopped.is_none()
        {
            flight.stop();
        }
        self.leave();
    }

    /// What the running turn does about its next action, in a few words.
    pub fn stance(&self) -> &'static str {
        if self.asks().is_some() {
            "waiting for your answer"
        } else if self.held().is_some() {
            "waits before its next change"
        } else if self.alone() {
            "works without asking"
        } else if self.reviewing() {
            "asks before each action"
        } else {
            "reads only"
        }
    }

    /// Records what the user lets this chat's turns do. Commands they allowed
    /// before belong to the earlier choice. True if that switched web search
    /// off: a page could try to make the model act, and nobody would be asked.
    #[must_use]
    pub fn agree(&mut self, mode: Mode) -> bool {
        self.access = Some(mode);
        self.allowed.clear();
        mode == Mode::Alone && std::mem::take(&mut self.web)
    }

    /// Whether the running turn may search the web, or else the next one.
    pub fn web_search(&self) -> bool {
        self.flight.as_ref().map_or(self.web, |f| f.web)
    }

    /// Whether the user can switch it on or off. A chat whose model has no
    /// such search only gets to switch it off.
    pub fn offers_web_search(&self) -> bool {
        let model = self.choice.model.as_deref();
        self.access != Some(Mode::Alone)
            && !self.running()
            && (self.web || model.is_none_or(crate::choice::searches))
    }

    pub fn set_web_search(&mut self, on: bool) {
        self.web = on && self.access != Some(Mode::Alone);
    }

    /// Switches web search off when the model the user chose after `before`
    /// pays for it in another way than the one they agreed to. True if so.
    #[must_use]
    pub fn search_ends(&mut self, before: &crate::choice::Choice) -> bool {
        let plan = before.on_plan();
        plan.is_some() && plan != self.choice.on_plan() && std::mem::take(&mut self.web)
    }

    /// How many commands run in this chat without a question, in words.
    pub fn allowed(&self) -> Option<String> {
        match self.allowed.len() {
            0 => None,
            1 => Some("1 command allowed".into()),
            n => Some(format!("{n} commands allowed")),
        }
    }

    /// Asks about every command again.
    pub fn forget_allowed(&mut self) {
        self.allowed.clear();
    }

    /// Takes back all the user agreed to in this chat.
    pub fn forget_rights(&mut self) {
        self.access = None;
        self.consent = None;
        self.web = false;
        self.allowed.clear();
    }

    /// The agent of a new chat that starts from this one. What the user agreed
    /// to holds for one folder, so in another one only the model goes along.
    pub fn next(&self, same_folder: bool) -> Self {
        Self {
            choice: self.choice.clone(),
            access: self.access.filter(|_| same_folder),
            consent: self.consent.clone().filter(|_| same_folder),
            ..Self::default()
        }
    }

    /// Approves the waiting command like `decide`, and the same command in
    /// this chat from now on.
    pub fn allow_command(&mut self, id: u64, request: u64) -> bool {
        let Some(command) = self.pending_review().and_then(|(_, it)| it.allowed()) else {
            return false;
        };
        let approved = self.decide(id, request, true);
        if approved {
            self.allowed.push(command);
        }
        approved
    }

    /// Approves the waiting action if the user needs no question about it. The
    /// turn works alone, or they allowed this command in this chat and the
    /// turn cannot search the web. A question
    /// they were told would wait stays with them, and so does a change to a
    /// file with unsaved edits, which they can lose.
    pub fn approve_unasked(&mut self, unsaved: impl Fn(&Review) -> bool) -> bool {
        let Some((run, review)) = self.pending_review() else {
            return false;
        };
        let request = review.request;
        let alone = self.alone();
        let agreed = if alone {
            !self.waits(request) && !review.again() && !(review.changes() && unsaved(review))
        } else {
            // A web page can try to make the model run one of them.
            !review.doubted()
                && !self.web_search()
                && self.held().is_none()
                && !self.allowed.is_empty()
                && review
                    .allowed()
                    .is_some_and(|it| self.allowed.contains(&it))
        };
        if !agreed {
            return false;
        }
        let call = review.call.clone();
        self.show_review(run, request, true);
        let approved = self.answer(run, request, true, None);
        if approved && !alone {
            let steps = self
                .history
                .last_mut()
                .into_iter()
                .flat_map(|a| &mut a.tools);
            for step in steps.filter(|s| call.as_ref() == Some(&s.call_id)) {
                step.unasked = true;
            }
        }
        approved
    }

    pub fn pending_review(&self) -> Option<(u64, &Review)> {
        let id = self.target().filter(|_| self.reviewing())?;
        Some((id, self.history.last()?.review.as_ref()?))
    }

    /// The turn and the number of what waits for the user.
    pub fn asks(&self) -> Option<(u64, u64)> {
        self.pending_review()
            .map(|(run, review)| (run, review.request))
            .or_else(|| self.questions().map(|(run, it)| (run, it.request)))
    }

    pub fn show_review(&mut self, id: u64, request: u64, open: bool) {
        if self
            .pending_review()
            .is_some_and(|(run, r)| run == id && r.request == request)
        {
            self.history
                .last_mut()
                .unwrap()
                .review
                .as_mut()
                .unwrap()
                .open = open;
        }
    }

    pub fn decide(&mut self, id: u64, request: u64, allow: bool) -> bool {
        let shown = |(_, review): (u64, &Review)| review.approvable();
        (!allow || self.pending_review().is_some_and(shown))
            && self.answer(id, request, allow, None)
    }

    /// Declines like `decide` and tells the model `note`. A note that is not
    /// valid sends nothing and leaves the review waiting.
    pub fn decline_with_note(&mut self, id: u64, request: u64, note: &str) -> bool {
        valid_decline_note(note) && self.answer(id, request, false, Some(note))
    }

    fn answer(&mut self, id: u64, request: u64, allow: bool, note: Option<&str>) -> bool {
        if !self
            .pending_review()
            .is_some_and(|(run, r)| run == id && r.request == request && (!allow || r.open))
        {
            return false;
        }
        let (Some(flight), Some(answer)) = (&self.flight, self.history.last_mut()) else {
            return false;
        };
        let mut reply = serde_json::json!({"request":request,"allow":allow});
        if let Some(note) = note {
            reply["note"] = note.into();
        }
        match flight.run.answer(request, &reply) {
            Ok(counts) => {
                answer.given(allow, counts);
                self.take_back();
                counts
            }
            // The first answer counts, and this one came second.
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                answer.see_answer(&flight.run);
                self.take_back();
                false
            }
            Err(_) => {
                self.stop();
                false
            }
        }
    }

    pub fn stop_target(&mut self, id: u64) -> bool {
        if self.target() != Some(id) {
            return false;
        }
        self.stop();
        true
    }
    fn stop(&mut self) {
        if let Some(f) = &mut self.flight
            && f.stopped.is_none()
        {
            // Lets the engine end its commands and save the chat first.
            f.stop();
            f.stopped = Some(Instant::now());
            let answer = self.history.last_mut().unwrap();
            answer.unask();
            answer.notice.clear();
            answer.status = "Stopping";
            answer.stopped = true;
        }
    }
    // Lets go of a turn that the user stopped, once nobody could tell for as
    // long as an engine has to stop whether it did. Its folder stays for the
    // next launch.
    fn give_way(&mut self) -> bool {
        let Some(f) = self.flight.as_mut().filter(|f| f.stopped.is_some()) else {
            return false;
        };
        if f.child.is_some() || f.lock.state() != run::State::Unknown {
            f.unsure = None;
            return false;
        }
        if f.unsure.get_or_insert_with(Instant::now).elapsed() < f.grace {
            return false;
        }
        let answer = self.history.last_mut().unwrap();
        answer.receipt = None;
        answer.status = UNCHECKED;
        answer.cause = cause(UNCHECKED, None, None).into();
        // An answer this window has not seen may yet let a step run.
        for step in &mut answer.tools {
            step.held = false;
        }
        answer.settle();
        self.flight.take().into_iter().for_each(Flight::leave);
        true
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
                    if answer.waits() || answer.outcome.is_some() {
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
                    if answer.waits() {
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
                    answer.unask();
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
    // A no to a command ends that it is allowed in this chat.
    fn take_back(&mut self) {
        let other = self.history.last_mut().and_then(|it| it.other.as_mut());
        for command in other.map_or_else(Vec::new, |it| std::mem::take(&mut it.refused)) {
            self.allowed.retain(|it| *it != command);
        }
    }
}
#[cfg(test)]
pub(crate) mod tests;
