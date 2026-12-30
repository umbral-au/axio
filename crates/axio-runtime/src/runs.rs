//! The private folder of a turn that Axio Desktop starts and that can work
//! without it.
//!
//! Desktop makes `runs/ID` in the data folder and then starts the engine,
//! which refuses a folder that others can open. It holds:
//!
//! - `about`: what to do, as JSON: `mode`, `prompt`, `pictures`, `project`,
//!   `session`, `used` and `started`. `format` says how to read the folder:
//!   [`FORMAT`] for a turn of Axio's own agent, [`AGENT_FORMAT`] for one of
//!   another agent, which `agent` then describes.
//!   `needs`, if it is there, names what else a reader has to know, or it
//!   may only name the turn and stop it. No turn asks for anything yet.
//!   `web_search` is `true` when the user switched the provider's search on
//!   for the chat, which a turn that works without asking never has. Another
//!   agent's turn does not have it.
//! - `picture-N`: the prompt's pictures, from 1. `about` lists the
//!   digest and size of each in the same order.
//! - `record` and `errors`: the engine's standard output and error, which
//!   Desktop opens as files, so nothing is lost when nobody is reading.
//! - `lock`: held by the engine while it lives. The system lets go of it
//!   however the process ends, so a dead turn never looks alive. It is
//!   empty until it is first held, which tells a turn that has yet to
//!   start from one that ended. When it cannot be opened or tried, nobody
//!   can tell, so the turn has not ended and its folder stays.
//! - `desktop`: held, shared, by each Desktop that follows the turn. The turn
//!   holds it alone while it allows something itself.
//! - `keep`: the user chose to let the turn work on as they quit. A crash is
//!   not a choice, so without it nothing goes on changing files once every
//!   Desktop is gone: a turn of Axio's own waits at its next change, and one
//!   of an agent that acts without asking [ends](Run::abandoned). The next
//!   Desktop to follow the turn removes it.
//! - `answer-N`: the answer to question N, the first one that is given.
//! - `steer-N`: a word from the user to another agent at work, from 1:
//!   `{"steer":N,"message":"UUID","text":"…"}` and a line break. It gets its
//!   name once it is whole and is never replaced, since one that cannot be
//!   read counts as not arrived. Axio's own turns have none.
//! - `stop`: asks the turn to stop. A turn whose folder is deleted stops too.
//!
//! The file tools stay out of the whole `runs` folder. A command the user
//! let run can still write there, as it can write any of the user's files.
//!
//! # Turns of another agent
//!
//! The process that `axio agent --desktop-run ID` starts holds the folder
//! and drives the other agent, a separate program. `about` then has `message`,
//! the UUID the prompt keeps wherever it waits and however often it is tried,
//! and `agent`:
//!
//! ```json
//! {"id":"example-1","kind":"acp","name":"Example agent",
//!  "program":"/opt/example/bin/example-agent",
//!  "command":["example-agent","--stdio"],"model":"…","effort":"…","anew":true}
//! ```
//!
//! - `id` is the agent the user chose, and the chat belongs to it, whatever
//!   its name becomes. `claude` and `codex` are the ids of the two that Axio
//!   knows, and nothing else has them.
//! - `kind` is `claude`, `codex`, or `acp` for any program that speaks the
//!   Agent Client Protocol. Axio finds the first two by name on `PATH`. Only
//!   `acp` has a `command`: the program and its arguments, as the user
//!   entered them.
//! - `program` is the file the user agreed to run, as an absolute path. If
//!   the search leads to another one now, the turn is refused.
//! - Without `model` or `effort` the agent uses its own default.
//! - `anew` is `true` once the user agreed to a new conversation because the
//!   agent lost the old one. It then starts with the chat's earlier text.
//! - The agent's own id for the conversation is not here but in the session
//!   log, which `session` names, so the two cannot be mixed up.
//!
//! The number is what protects these turns from an Axio that does not know
//! of them. It names such a turn and can stop it, but it takes over no such
//! folder, answers none of its questions and does not delete it while its
//! lock is held.

use std::ffi::OsStr;
use std::fs::{self, File, TryLockError};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axio_core::Picture;
use serde_json::Value;

use crate::pictures;
use crate::places::Places;
use crate::session::feature;
use crate::storage::{self, Access};

use axio_protocol::folder::{
    self, ABOUT_LIMIT, ANSWER_PREFIX, PICTURE_PREFIX, RUNS, START, STEER_PREFIX,
};
pub use axio_protocol::folder::{AGENT_FORMAT, FORMAT};

/// How often a turn looks for an answer or a request to stop.
pub const POLL: Duration = Duration::from_millis(100);

const ANOTHER_VERSION: &str =
    "a different version of Axio made this turn, so this one cannot run it";
const KEEP_LIMIT: u64 = 64;
/// The longest name of an agent, a model or a level, in bytes.
const NAME_LIMIT: usize = 100;
/// The most parts of a command the user entered, and the longest part.
const COMMAND_PARTS: usize = 64;
const PART_LIMIT: usize = 4096;

/// Who decides about an action that would change something.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    /// Nobody. The turn's rules refuse every change.
    Read,
    /// The user, for each action.
    Review,
    /// Desktop while it follows the turn, on the user's behalf. Once it is
    /// gone, the turn itself, if the user chose that as they quit.
    Alone,
}

/// The folder that holds every turn's own, which file tools stay out of so
/// that a model cannot read a turn's record or answer its questions.
pub(crate) struct Kept {
    data: Option<PathBuf>,
    runs: Option<(u64, u64)>,
}

/// The device and number of a folder, which stay the same on every path to
/// it. Only Unix has them here.
fn identity(path: &Path) -> Option<(u64, u64)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let metadata = fs::metadata(path).ok()?;
        Some((metadata.dev(), metadata.ino()))
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}

impl Kept {
    /// Finds the user's data folder. Without one there are no turns.
    pub(crate) fn find() -> Kept {
        let data = Places::from_env().ok().and_then(|places| places.data);
        let data = data.and_then(|data| fs::canonicalize(data).ok());
        Kept {
            runs: data.as_deref().and_then(|data| identity(&data.join(RUNS))),
            data,
        }
    }

    /// Whether `path`, with its links resolved, is that folder or inside
    /// it. The case of the name is ignored, as some file systems do. A mount
    /// can give the folder a second path that does not resolve to the first,
    /// so each folder on the way is also compared with it.
    pub(crate) fn holds(&self, path: &Path) -> bool {
        let inside = self
            .data
            .as_deref()
            .and_then(|data| path.strip_prefix(data).ok());
        let named = matches!(
            inside.and_then(|inside| inside.components().next()),
            Some(Component::Normal(name)) if Kept::names(name)
        );
        named || self.runs.is_some() && path.ancestors().any(|folder| identity(folder) == self.runs)
    }

    /// Whether a folder called `name` could be that folder.
    pub(crate) fn names(name: &OsStr) -> bool {
        name.eq_ignore_ascii_case(RUNS)
    }
}

/// The other agent a turn is for, and what the user chose for it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Agent {
    /// The chat belongs to this id.
    pub id: String,
    /// `claude`, `codex` or `acp`.
    pub kind: String,
    pub name: String,
    /// The file the user agreed to run.
    pub program: PathBuf,
    /// The program and its arguments, only for `acp`.
    pub command: Vec<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    /// Start a new conversation in place of the one the agent lost.
    pub anew: bool,
}

impl Agent {
    /// Reads what `about` says, or `None` unless all of it can be used.
    fn read(value: &Value) -> Option<Agent> {
        let text = |value: &Value| {
            let text = value.as_str()?;
            let fits = !text.trim().is_empty()
                && text.len() <= NAME_LIMIT
                && !text.starts_with('-')
                && !text.contains(char::is_control);
            fits.then(|| text.to_owned())
        };
        // Left out means the agent's own. Another agent's program can be a
        // batch file, so these keep to what an id is made of.
        let chosen = |value: &Value| match value {
            Value::Null => Some(None),
            value => {
                let fits = |c: char| c.is_ascii_alphanumeric() || "._:/@-[]".contains(c);
                let id = text(value).filter(|id| id.chars().all(fits));
                id.map(Some)
            }
        };
        let (id, kind) = (value["id"].as_str()?, value["kind"].as_str()?);
        let known = |name: &str| matches!(name, "claude" | "codex");
        if !storage::valid_id(id) || id != kind && (known(id) || known(kind)) {
            return None;
        }
        let program = PathBuf::from(value["program"].as_str()?);
        if !program.is_absolute() {
            return None;
        }
        let command = match (kind, &value["command"]) {
            ("claude" | "codex", Value::Null) => Vec::new(),
            ("acp", Value::Array(parts)) if (1..=COMMAND_PARTS).contains(&parts.len()) => {
                let part = |part: &Value| {
                    let part = part.as_str()?;
                    (part.len() <= PART_LIMIT && !part.contains('\0')).then(|| part.to_owned())
                };
                parts.iter().map(part).collect::<Option<Vec<_>>>()?
            }
            _ => return None,
        };
        if command
            .first()
            .is_some_and(|program| program.trim().is_empty())
        {
            return None;
        }
        Some(Agent {
            id: id.to_owned(),
            kind: kind.to_owned(),
            name: text(&value["name"])?,
            program,
            command,
            model: chosen(&value["model"])?,
            effort: chosen(&value["effort"])?,
            anew: match &value["anew"] {
                Value::Null => false,
                value => value.as_bool()?,
            },
        })
    }
}

/// Whether this version knows all that `about` asks its reader to know.
fn understood(about: &Value) -> bool {
    match &about["needs"] {
        Value::Null => true,
        Value::Array(needs) => needs.iter().all(|need| need.as_str().is_some_and(feature)),
        _ => false,
    }
}

/// The id of a message, in the usual form of a UUID.
fn message(value: &Value) -> Option<String> {
    let id = value.as_str().filter(|id| id.len() == 36)?;
    id.bytes()
        .enumerate()
        .all(|(at, byte)| match at {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
        .then(|| id.to_owned())
}

/// A word from the user to an agent at work.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Steer {
    pub message: String,
    pub text: String,
}

/// The folder of a turn this process runs, with its lock.
pub struct Run {
    dir: PathBuf,
    mode: Mode,
    message: String,
    prompt: String,
    pictures: Vec<Picture>,
    web_search: bool,
    session: Option<String>,
    _lock: File,
}

fn refuse(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.into())
}

fn incomplete() -> io::Error {
    refuse("the turn's folder is not complete")
}

/// Checks that `path` is a real folder that only the user can open.
fn folder(path: &Path) -> io::Result<()> {
    storage::directory(path, false)?;
    let metadata = fs::symlink_metadata(path)?;
    storage::private(path, &metadata)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.mode() & 0o077 != 0 {
            return Err(refuse("other users can open the turn's folder"));
        }
    }
    Ok(())
}

/// At most `limit` bytes of a file only the user can change, or `None`
/// when it does not exist. An [`InvalidInput`](io::ErrorKind::InvalidInput)
/// is about the file itself, and any other error may be about them all.
fn read(path: &Path, limit: u64) -> io::Result<Option<Vec<u8>>> {
    let file = match storage::open(path, Access::Read) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    storage::private(path, &file.metadata()?).map_err(|error| refuse(error.to_string()))?;
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(refuse("a file in the turn's folder is too long"));
    }
    Ok(Some(bytes))
}

/// The pictures that `listed` describes, by their digests. Each has to be the
/// file Desktop listed and one that Axio sends, or the turn does not start.
fn shown(dir: &Path, listed: &Value) -> io::Result<Vec<Picture>> {
    if listed.is_null() {
        return Ok(Vec::new());
    }
    let listed = listed
        .as_array()
        .filter(|listed| listed.len() <= pictures::EACH_PROMPT)
        .ok_or_else(incomplete)?;
    let changed = || refuse("a picture of this turn is missing or damaged");
    let mut found = Vec::with_capacity(listed.len());
    for (index, entry) in listed.iter().enumerate() {
        let path = dir.join(format!("{PICTURE_PREFIX}{}", index + 1));
        let bytes = read(&path, pictures::BYTES as u64)
            .map_err(|_| changed())?
            .ok_or_else(changed)?;
        let picture = pictures::read(&bytes).map_err(|_| changed())?;
        if entry["sha256"] != picture.key {
            return Err(changed());
        }
        found.push(picture);
    }
    Ok(found)
}

/// Takes the lock of a folder no engine has used.
fn lock(path: &Path) -> io::Result<File> {
    let mut file = storage::open(path, Access::Lock)?;
    // Only another engine holds it for longer than a moment.
    if !storage::hold(|| file.try_lock())? || file.metadata()?.len() > 0 {
        return Err(refuse("this turn has already run"));
    }
    file.write_all(b"held\n")?;
    Ok(file)
}

impl Run {
    /// Takes over the folder that Desktop made for the turn `id` of Axio's
    /// own agent in the data folder `data`.
    pub fn open(data: &Path, id: &str) -> io::Result<Run> {
        let (dir, about) = Run::find(data, id)?;
        if about["format"] == AGENT_FORMAT
            && let Some(agent) = Agent::read(&about["agent"])
        {
            return Err(refuse(format!("this turn is for {}", agent.name)));
        }
        if about["format"] != FORMAT || !understood(&about) {
            return Err(refuse(ANOTHER_VERSION));
        }
        // No Axio writes this. The prompt was not meant for Axio's own model.
        if !about["agent"].is_null() {
            return Err(incomplete());
        }
        Run::take(dir, &about)
    }

    /// Takes over the folder of a turn that another agent runs.
    pub fn open_for_agent(data: &Path, id: &str) -> io::Result<(Run, Agent)> {
        let (dir, about) = Run::find(data, id)?;
        if about["format"] == FORMAT {
            return Err(refuse("this turn is for Axio's own agent"));
        }
        if about["format"] != AGENT_FORMAT || !understood(&about) {
            return Err(refuse(ANOTHER_VERSION));
        }
        let agent = Agent::read(&about["agent"])
            .filter(|_| about["web_search"].is_null() && message(&about["message"]).is_some())
            .ok_or_else(incomplete)?;
        Ok((Run::take(dir, &about)?, agent))
    }

    /// The turn's folder and what its `about` says.
    fn find(data: &Path, id: &str) -> io::Result<(PathBuf, Value)> {
        if !storage::valid_id(id) {
            return Err(refuse("the turn's id is not valid"));
        }
        storage::private_if_present(data)?;
        let runs = data.join(RUNS);
        let dir = runs.join(id);
        folder(&runs)?;
        folder(&dir)?;
        let about = read(&dir.join(folder::ABOUT), ABOUT_LIMIT)?.ok_or_else(incomplete)?;
        let about = serde_json::from_slice(&about).map_err(|_| incomplete())?;
        Ok((dir, about))
    }

    fn take(dir: PathBuf, about: &Value) -> io::Result<Run> {
        let mode = match about["mode"].as_str() {
            Some(folder::READ) => Mode::Read,
            Some(folder::REVIEW) => Mode::Review,
            Some(folder::ALONE) => Mode::Alone,
            _ => return Err(incomplete()),
        };
        let web_search = match &about["web_search"] {
            Value::Null => false,
            Value::Bool(on) => *on,
            _ => return Err(incomplete()),
        };
        if web_search && mode == Mode::Alone {
            return Err(refuse(
                "a turn that works without asking cannot search the web",
            ));
        }
        let prompt = about["prompt"].as_str().ok_or_else(incomplete)?.to_owned();
        // Before anything slow, or a window that attaches now could take
        // the turn for one that never started.
        let lock = lock(&dir.join(folder::LOCK))?;
        Ok(Run {
            _lock: lock,
            pictures: shown(&dir, &about["pictures"])?,
            dir,
            mode,
            message: message(&about["message"]).unwrap_or_default(),
            prompt,
            web_search,
            session: about["session"].as_str().map(str::to_owned),
        })
    }

    /// The turn's id, which names its folder.
    pub fn id(&self) -> &str {
        let name = self.dir.file_name();
        name.and_then(OsStr::to_str).unwrap_or_default()
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn prompt(&self) -> &str {
        &self.prompt
    }

    /// The prompt's id, which is empty in a turn of Axio's own agent.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The prompt's pictures with their files.
    pub fn pictures(&self) -> &[Picture] {
        &self.pictures
    }

    /// Whether the user switched web search on for the chat.
    pub fn web_search(&self) -> bool {
        self.web_search
    }

    /// The session the turn continues, for a turn of another agent. Axio's
    /// own agent gets it as an argument.
    pub fn session(&self) -> Option<&str> {
        self.session.as_deref()
    }

    /// Whether the turn has to stop, because someone asked for that or
    /// because its folder is gone and nobody could ask any more.
    pub fn stopping(&self) -> bool {
        let gone = |path: &Path| {
            fs::symlink_metadata(path).is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
        };
        fs::symlink_metadata(self.dir.join(folder::STOP)).is_ok() || gone(&self.dir)
    }

    /// Whether a Desktop follows the turn. When that cannot be told, the
    /// answer is yes, so an action waits rather than runs.
    pub fn attended(&self) -> bool {
        let file = match storage::open(&self.dir.join(folder::PRESENCE), Access::Existing) {
            Ok(file) => file,
            Err(error) => return error.kind() != io::ErrorKind::NotFound,
        };
        file.try_lock().is_err()
    }

    /// Whether the turn is left to itself: no Desktop follows it, and none
    /// said what is to become of it, with `keep` or with `stop`. When that
    /// cannot be told, the answer is yes, so an agent that nobody could hold
    /// back does not go on.
    pub fn abandoned(&self) -> bool {
        // A Desktop that leaves says so before it lets go of its place, and one
        // that comes waits for the place before it removes `keep`. So this
        // holds it until the end.
        let place = storage::open(&self.dir.join(folder::PRESENCE), Access::Lock);
        if let Ok(place) = &place
            && matches!(place.try_lock(), Err(TryLockError::WouldBlock))
        {
            return false;
        }
        let kept = self.mode == Mode::Alone && self.kept().is_some();
        !kept && !self.stopping()
    }

    /// Whether the turn may allow the action in question `request` itself.
    /// It may only when the user chose to let it work on, no Desktop follows
    /// it, and Desktop had not shown them this question.
    pub fn decides(&self, request: u64) -> bool {
        self.chosen(request) && !self.attended()
    }

    /// Whether the user let the turn work on before question `request` was
    /// shown to them.
    fn chosen(&self, request: u64) -> bool {
        self.mode == Mode::Alone && self.kept().is_some_and(|seen| seen < request)
    }

    /// The last question Desktop had seen when the user let the turn work
    /// on. A choice that cannot be read is no choice.
    fn kept(&self) -> Option<u64> {
        let bytes = read(&self.dir.join(folder::KEEP), KEEP_LIMIT).ok()??;
        let text = std::str::from_utf8(&bytes).ok()?;
        let seen = text.strip_prefix("{\"seen\":")?.strip_suffix("}\n")?;
        let seen: u64 = seen.parse().ok()?;
        (text == format!("{{\"seen\":{seen}}}\n")).then_some(seen)
    }

    /// Allows the action in question `request` if the turn [may](Run::decides),
    /// it has no answer yet and the turn does not have to
    /// [stop](Run::stopping), and returns whether it did. A Desktop that comes
    /// meanwhile waits until the answer is there.
    pub fn allow(&self, request: u64) -> io::Result<bool> {
        self.allow_and(request, || {})
    }

    /// Calls `written` once the answer is there and may still be taken back.
    fn allow_and(&self, request: u64, written: impl FnOnce()) -> io::Result<bool> {
        if !self.chosen(request) {
            return Ok(false);
        }
        let Ok(place) = storage::open(&self.dir.join(folder::PRESENCE), Access::Lock) else {
            return Ok(false);
        };
        // One may have come and gone since.
        if place.try_lock().is_err() || !self.chosen(request) || self.stopping() {
            return Ok(false);
        }
        let path = self.dir.join(format!("{ANSWER_PREFIX}{request}"));
        let mut answer = match storage::open(&path, Access::New) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => return Ok(false),
            answer => answer?,
        };
        writeln!(answer, "{{\"request\":{request},\"allow\":true}}")?;
        drop(answer);
        written();
        if self.stopping() {
            // The action does not run, so nothing may say that it could.
            let _ = fs::remove_file(&path);
            return Ok(false);
        }
        Ok(true)
    }

    /// The answer to question `request`, of at most `limit` bytes, or
    /// `None` while there is none. Once the turn has to
    /// [stop](Run::stopping) there is none any more, whatever was said.
    pub fn answer(&self, request: u64, limit: usize) -> io::Result<Option<Vec<u8>>> {
        let answer = read(&self.dir.join(format!("answer-{request}")), limit as u64);
        // Only in this order does a stop that was there first always win. The
        // thread that waits for it can be late.
        if self.stopping() {
            return Ok(None);
        }
        answer
    }

    /// Word `number` from the user to the agent at work, or `None` while
    /// there is none. An [`InvalidInput`](io::ErrorKind::InvalidInput) means
    /// that this one can never be used. Any other error says nothing about it,
    /// and the next one would have the same.
    pub fn steer(&self, number: u64) -> io::Result<Option<Steer>> {
        let Some(bytes) = read(
            &self.dir.join(format!("{STEER_PREFIX}{number}")),
            ABOUT_LIMIT,
        )?
        else {
            return Ok(None);
        };
        let unusable = || refuse("the word to the agent cannot be read");
        let steer: Value = serde_json::from_slice(&bytes).map_err(|_| unusable())?;
        let text = steer["text"]
            .as_str()
            .filter(|text| !text.trim().is_empty());
        let text = text.ok_or_else(unusable)?.to_owned();
        let message = message(&steer["message"]).ok_or_else(unusable)?;
        let exact = serde_json::json!({"steer":number,"message":message,"text":text});
        if !bytes.ends_with(b"\n") || steer != exact {
            return Err(unusable());
        }
        Ok(Some(Steer { message, text }))
    }
}

/// Whether a turn lives, which only its lock can tell.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum State {
    Starting,
    Working,
    Ended,
    /// The lock could not be checked, so the turn may live or not.
    Unknown,
}

/// What Desktop wrote about a turn, as far as another process needs it.
pub struct Sent {
    /// Whether this version can read the rest of the folder. Any version
    /// can tell whether the turn lives, and stop it.
    pub known: bool,
    /// The name of the other agent that runs the turn, if one does.
    pub agent: Option<String>,
    pub project: Option<String>,
    pub at: Option<SystemTime>,
    /// The session the turn continues.
    session: Option<String>,
}

/// A turn as a process that does not run it sees it.
pub struct Seen {
    pub id: String,
    /// `None` when `about` is damaged.
    pub sent: Option<Sent>,
    dir: PathBuf,
}

/// Every turn in the data folder `data`, oldest first, also those that have
/// ended and that Desktop has yet to show.
pub fn all(data: &Path) -> io::Result<Vec<Seen>> {
    storage::private_if_present(data)?;
    let runs = data.join(RUNS);
    match folder(&runs) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        checked => checked?,
    }
    let mut turns = Vec::new();
    for entry in fs::read_dir(&runs)? {
        let entry = entry?;
        let Ok(id) = entry.file_name().into_string() else {
            continue;
        };
        let dir = entry.path();
        // No engine runs in a folder that fails these checks.
        if storage::valid_id(&id) && folder(&dir).is_ok() {
            let sent = sent(&dir);
            turns.push(Seen { id, sent, dir });
        }
    }
    turns.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(turns)
}

fn sent(dir: &Path) -> Option<Sent> {
    let about = read(&dir.join(folder::ABOUT), ABOUT_LIMIT).ok()??;
    let about: Value = serde_json::from_slice(&about).ok()?;
    let at = about["started"].as_u64().map(Duration::from_millis);
    let understood = understood(&about);
    let agent =
        Agent::read(&about["agent"]).filter(|_| understood && about["format"] == AGENT_FORMAT);
    Some(Sent {
        known: understood && about["format"] == FORMAT || agent.is_some(),
        agent: agent.map(|agent| agent.name),
        project: about["project"].as_str().map(str::to_owned),
        session: about["session"].as_str().map(str::to_owned),
        at: at.and_then(|at| UNIX_EPOCH.checked_add(at)),
    })
}

/// Deletes the folders of a session's ended turns, which hold its prompts,
/// pictures and replies until Desktop has shown them. `step` comes before
/// each. Fails at one that cannot be checked, so that a later run can try
/// again.
pub(crate) fn forget(
    data: &Path,
    session: &str,
    step: &mut dyn FnMut() -> io::Result<()>,
) -> io::Result<()> {
    for turn in all(data)? {
        if turn.session().as_deref() != Some(session) {
            continue;
        }
        match turn.state() {
            State::Starting | State::Working => continue,
            State::Unknown => return Err(refuse("a turn of this chat may still be working")),
            State::Ended => {}
        }
        step()?;
        match fs::remove_dir_all(&turn.dir) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            removed => removed?,
        }
    }
    Ok(())
}

impl Seen {
    fn session(&self) -> Option<String> {
        if let Some(session) = self.sent.as_ref().and_then(|sent| sent.session.clone()) {
            return Some(session);
        }
        // The engine says first which session it began.
        let mut line = String::new();
        let record = self.record().ok()?.take(ABOUT_LIMIT);
        BufReader::new(record).read_line(&mut line).ok()?;
        let started: Value = serde_json::from_str(&line).ok()?;
        started["session"].as_str().map(str::to_owned)
    }

    pub fn state(&self) -> State {
        match storage::open(&self.dir.join(folder::LOCK), Access::Read) {
            Ok(file) => self.held(&file),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                // Desktop deletes the folder once it has read how a turn ended.
                match self.dir.try_exists() {
                    Ok(true) => self.unused(),
                    Ok(false) => State::Ended,
                    Err(_) => State::Unknown,
                }
            }
            Err(_) => State::Unknown,
        }
    }

    /// What a lock that no engine has held yet means. Desktop starts the
    /// engine at once, unless it died before that.
    fn unused(&self) -> State {
        let sent = self.sent.as_ref().and_then(|sent| sent.at);
        match sent.map(|at| at.elapsed()) {
            Some(Ok(age)) if age > START => State::Ended,
            Some(_) => State::Starting,
            None => State::Ended,
        }
    }

    fn held(&self, lock: &File) -> State {
        match lock.try_lock_shared() {
            Err(TryLockError::WouldBlock) => State::Working,
            Err(TryLockError::Error(_)) => State::Unknown,
            Ok(()) => {
                // An engine writes to it as soon as it holds it.
                let written = lock.metadata().map(|file| file.len());
                let _ = lock.unlock();
                match written {
                    Ok(0) => self.unused(),
                    Ok(_) => State::Ended,
                    Err(_) => State::Unknown,
                }
            }
        }
    }

    /// What the engine has printed so far.
    pub fn record(&self) -> io::Result<File> {
        storage::open(&self.dir.join(folder::RECORD), Access::Read)
    }

    /// Whether question `request` has an answer, of whatever kind.
    pub fn answered(&self, request: u64) -> bool {
        fs::symlink_metadata(self.dir.join(format!("{ANSWER_PREFIX}{request}"))).is_ok()
    }

    /// Whether the turn was asked to stop.
    pub fn stopping(&self) -> bool {
        fs::symlink_metadata(self.dir.join(folder::STOP)).is_ok()
    }

    /// Asks the turn to stop, as Desktop does. Its engine ends its commands,
    /// saves the chat and writes its result.
    pub fn stop(&self) -> io::Result<()> {
        match storage::open(&self.dir.join("stop"), Access::New) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
            made => made.map(drop),
        }
    }
}

#[cfg(test)]
mod tests;
