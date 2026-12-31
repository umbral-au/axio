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
    collections::{BTreeMap, BTreeSet},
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
mod events;
mod fullness;
mod lifetime;
mod news;
mod other;
mod pump;
mod questions;
mod report;
mod run;
mod start;
pub use asks::{Asks, Review};
pub use decisions::valid_decline_note;
use events::{session, stop};
pub(crate) use fullness::Fullness;
pub use lifetime::{UNHEARD, unheard};
pub use news::{Named, News, Note};
pub use other::{Delivery, Helper, LONG_PLAN, Other, Progress, Task};
pub use questions::{CHOICES, Choice, Questions};
pub(crate) use report::one_line;
use report::{
    blocked, cause, declined, evidence, grouped, hint, money, only_reads, retrying, spent,
    unreviewable, wait, without_notes,
};
pub use run::{Who, expire, left};
pub use start::{command, other_command};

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

#[derive(Clone, Copy, Debug, PartialEq)]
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
    /// What the engine did between two steps.
    Note(&'a Note),
}

/// Every word that `Answer::label` has. The list of open projects keeps them
/// in its file, and `state` turns them into what the window shows.
pub const LABELS: [&str; 7] = [
    "Done", "Errors", "Stopped", "Declined", "Blocked", "Unknown", "Failed",
];

#[derive(Default)]
pub struct Answer {
    /// The turn it belongs to. Its place in the chat changes once that is full.
    pub id: u64,
    // Finished steps that may have changed a file, also past the cap below.
    writes: usize,
    // The visible step list is capped. Approvals beyond it still need a result.
    // Actions that may have run and have no result yet.
    approved: BTreeSet<String>,
    /// The name of the folder the turn ran in, which its prompt in the saved
    /// chat has as well.
    pub run: String,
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
    // The items of the record by id, and whether each has its start and its
    // end there.
    items: BTreeMap<u64, bool>,
    // How many there were by the result, which the turn's process counted.
    numbered: Option<u64>,
    // The same for what the user said to another agent meanwhile.
    steered: Option<u64>,
    pub review: Option<Review>,
    /// What another agent wants to know. Only one of the two waits at once.
    pub questions: Option<Questions>,
    // The question that was open when the user stopped the turn. Another window
    // can have answered it, which this one looks up once the engine is gone.
    aside: (Option<Review>, Option<Questions>),
    last_request: u64,
    receipt: Option<String>,
    // The app started it with rules that only let it read.
    read_only: bool,
    // An action was refused, by the user or by a rule.
    refused: bool,
    // Somebody asked for a stop, even if the turn completed first.
    stopped: bool,
    // The user tried to stop it, and it goes on. The queue does not, and Axio
    // answers nothing by itself.
    unstopped: bool,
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
    /// What the engine said beside the work.
    pub news: News,
    known: news::Known,
    // How full the last report says that the model's window is.
    context: Option<Fullness>,
    // Whether this turn has sent a report, also one that says nothing.
    counted: bool,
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
    // The turn's folder says so, or this app ended the engine. Otherwise nobody
    // could tell whether the turn still runs.
    told: bool,
    // Closing the window could not stop the turn.
    unclosed: bool,
    // Why the last try to reach it failed, and whether the user has read that.
    unheard: Option<(&'static str, bool)>,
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

/// What the user agreed to in a chat.
#[derive(PartialEq)]
pub struct Rights {
    access: Option<Mode>,
    consent: Option<String>,
    web: bool,
    allowed: Vec<asks::Allowed>,
}

#[derive(Default)]
pub struct Agent {
    pub latest_id: u64,
    pub turn_review: Option<std::sync::Arc<crate::turn_files::Review>>,
    elapsed_seconds: u64,
    last_update: u64,
    pub history: Vec<Answer>,
    /// Only this window can return a message that it took from its draft.
    pub undelivered: bool,
    pub session: Option<String>,
    // Choices made in this chat count even when they match what it inherited.
    pub configured: bool,
    pub choice: crate::choice::Choice,
    // The model that the default stands for, once Axio has looked. Another
    // program can change the settings, so it is never saved.
    default: Option<String>,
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
}
#[cfg(test)]
pub(crate) mod tests;
