//! The private folder of a turn that Axio Desktop starts and that can work
//! without it.
//!
//! Desktop makes `runs/ID` in the data folder and then starts the engine,
//! which refuses a folder that others can open. It holds:
//!
//! - `about`: what to do, as JSON. [`FORMAT`] says how to read the folder.
//!   `web_search` is `true` when the user switched the provider's search on
//!   for the chat, which a turn that works without asking never has.
//! - `picture-N`: the prompt's pictures, from 1. `about` lists the
//!   digest and size of each in the same order.
//! - `record` and `errors`: the engine's standard output and error, which
//!   Desktop opens as files, so nothing is lost when nobody is reading.
//! - `lock`: held by the engine while it lives. The system lets go of it
//!   however the process ends, so a dead turn never looks alive. It is
//!   empty until it is first held, which tells a turn that has yet to
//!   start from one that ended. When it cannot be opened or tried, nobody
//!   can tell, so the turn has not ended and its folder stays.
//! - `desktop`: held, shared, by each Desktop that follows the turn.
//! - `keep`: the user chose to let the turn work on as they quit. Without
//!   it, a turn whose Desktop is gone makes no change of its own, so a
//!   crash is not a choice. The next Desktop to follow the turn removes it.
//! - `answer-N`: the answer to question N, the first one that is given.
//! - `stop`: asks the turn to stop. A turn whose folder is deleted stops too.
//!
//! The file tools stay out of the whole `runs` folder. A command the user
//! let run can still write there, as it can write any of the user's files.

use std::ffi::OsStr;
use std::fs::{self, File, TryLockError};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axio_core::Picture;
use serde_json::Value;

use crate::pictures;
use crate::places::Places;
use crate::session::storage::{self, Access};

/// The layout of the folder this version reads.
pub const FORMAT: u64 = 1;
/// How often a turn looks for an answer or a request to stop.
pub const POLL: Duration = Duration::from_millis(100);

/// Room for the longest prompt with every byte escaped.
const ABOUT_LIMIT: u64 = 1024 * 1024;
/// Reading a lock takes a moment. Only another engine holds it longer.
const LOCK_TRIES: u32 = 100;
const KEEP_LIMIT: u64 = 64;
/// Far longer than an engine takes to start.
const START: Duration = Duration::from_secs(60);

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

/// The name of the folder that holds every turn's own.
const RUNS: &str = "runs";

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

/// The folder of a turn this process runs, with its lock.
pub struct Run {
    dir: PathBuf,
    mode: Mode,
    prompt: String,
    pictures: Vec<Picture>,
    web_search: bool,
    _lock: File,
}

fn refuse(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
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
/// when it does not exist.
fn read(path: &Path, limit: u64) -> io::Result<Option<Vec<u8>>> {
    let file = match storage::open(path, Access::Read) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    storage::private(path, &file.metadata()?)?;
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
        .ok_or_else(|| refuse("the turn's folder is not complete"))?;
    let changed = || refuse("a picture of this turn is missing or damaged");
    let mut found = Vec::with_capacity(listed.len());
    for (index, entry) in listed.iter().enumerate() {
        let path = dir.join(format!("picture-{}", index + 1));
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
    let used = || refuse("this turn has already run");
    let mut file = storage::open(path, Access::Lock)?;
    for _ in 0..LOCK_TRIES {
        match file.try_lock() {
            Ok(()) => {
                if file.metadata()?.len() > 0 {
                    return Err(used());
                }
                file.write_all(b"held\n")?;
                return Ok(file);
            }
            Err(TryLockError::WouldBlock) => thread::sleep(Duration::from_millis(10)),
            Err(TryLockError::Error(error)) => return Err(error),
        }
    }
    Err(used())
}

impl Run {
    /// Takes over the folder that Desktop made for the turn `id` in the
    /// data folder `data`.
    pub fn open(data: &Path, id: &str) -> io::Result<Run> {
        if !storage::valid_id(id) {
            return Err(refuse("the turn's id is not valid"));
        }
        storage::private_if_present(data)?;
        let runs = data.join(RUNS);
        let dir = runs.join(id);
        folder(&runs)?;
        folder(&dir)?;
        let about = read(&dir.join("about"), ABOUT_LIMIT)?
            .ok_or_else(|| refuse("the turn's folder is not complete"))?;
        let about: Value = serde_json::from_slice(&about)
            .map_err(|_| refuse("the turn's folder is not complete"))?;
        if about["format"] != FORMAT {
            return Err(refuse(
                "a different version of Axio made this turn, so this one cannot run it",
            ));
        }
        let mode = match about["mode"].as_str() {
            Some("read") => Mode::Read,
            Some("review") => Mode::Review,
            Some("alone") => Mode::Alone,
            _ => return Err(refuse("the turn's folder is not complete")),
        };
        let web_search = match &about["web_search"] {
            Value::Null => false,
            Value::Bool(on) => *on,
            _ => return Err(refuse("the turn's folder is not complete")),
        };
        if web_search && mode == Mode::Alone {
            return Err(refuse(
                "a turn that works without asking cannot search the web",
            ));
        }
        let prompt = about["prompt"]
            .as_str()
            .ok_or_else(|| refuse("the turn's folder is not complete"))?
            .to_owned();
        let pictures = shown(&dir, &about["pictures"])?;
        Ok(Run {
            _lock: lock(&dir.join("lock"))?,
            dir,
            mode,
            prompt,
            pictures,
            web_search,
        })
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn prompt(&self) -> &str {
        &self.prompt
    }

    /// The prompt's pictures with their files.
    pub fn pictures(&self) -> &[Picture] {
        &self.pictures
    }

    /// Whether the user switched web search on for the chat.
    pub fn web_search(&self) -> bool {
        self.web_search
    }

    /// Whether the turn has to stop, because someone asked for that or
    /// because its folder is gone and nobody could ask any more.
    pub fn stopping(&self) -> bool {
        let gone = |path: &Path| {
            fs::symlink_metadata(path).is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
        };
        fs::symlink_metadata(self.dir.join("stop")).is_ok() || gone(&self.dir)
    }

    /// Whether a Desktop follows the turn. When that cannot be told, the
    /// answer is yes, so an action waits rather than runs.
    pub fn attended(&self) -> bool {
        let file = match storage::open(&self.dir.join("desktop"), Access::Existing) {
            Ok(file) => file,
            Err(error) => return error.kind() != io::ErrorKind::NotFound,
        };
        file.try_lock().is_err()
    }

    /// Whether the turn may allow the action in question `request` itself.
    /// It may only when the user chose to let it work on, no Desktop follows
    /// it, and Desktop had not shown them this question.
    pub fn decides(&self, request: u64) -> bool {
        self.mode == Mode::Alone
            && !self.attended()
            && self.kept().is_some_and(|seen| seen < request)
    }

    /// The last question Desktop had seen when the user let the turn work
    /// on. A choice that cannot be read is no choice.
    fn kept(&self) -> Option<u64> {
        let bytes = read(&self.dir.join("keep"), KEEP_LIMIT).ok()??;
        let text = std::str::from_utf8(&bytes).ok()?;
        let seen = text.strip_prefix("{\"seen\":")?.strip_suffix("}\n")?;
        let seen: u64 = seen.parse().ok()?;
        (text == format!("{{\"seen\":{seen}}}\n")).then_some(seen)
    }

    /// Allows the action in question `request`, unless it has an answer.
    pub fn allow(&self, request: u64) -> io::Result<()> {
        let path = self.dir.join(format!("answer-{request}"));
        let mut answer = storage::open(&path, Access::New)?;
        writeln!(answer, "{{\"request\":{request},\"allow\":true}}")
    }

    /// The answer to question `request`, of at most `limit` bytes, or
    /// `None` while there is none.
    pub fn answer(&self, request: u64, limit: usize) -> io::Result<Option<Vec<u8>>> {
        read(&self.dir.join(format!("answer-{request}")), limit as u64)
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
    let about = read(&dir.join("about"), ABOUT_LIMIT).ok()??;
    let about: Value = serde_json::from_slice(&about).ok()?;
    let at = about["started"].as_u64().map(Duration::from_millis);
    Some(Sent {
        known: about["format"] == FORMAT,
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
        match storage::open(&self.dir.join("lock"), Access::Read) {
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
        storage::open(&self.dir.join("record"), Access::Read)
    }

    /// Whether question `request` has an answer, of whatever kind.
    pub fn answered(&self, request: u64) -> bool {
        fs::symlink_metadata(self.dir.join(format!("answer-{request}"))).is_ok()
    }

    /// Whether the turn was asked to stop.
    pub fn stopping(&self) -> bool {
        fs::symlink_metadata(self.dir.join("stop")).is_ok()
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

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
mod tests {
    use super::*;

    #[test]
    fn a_lock_that_cannot_be_tried_says_nothing_about_its_turn() {
        // Neither system locks these.
        #[cfg(target_os = "linux")]
        let odd = {
            use std::os::unix::fs::OpenOptionsExt;
            let mut options = fs::OpenOptions::new();
            options.read(true).custom_flags(libc::O_PATH);
            options.open("/").unwrap()
        };
        #[cfg(target_os = "macos")]
        let odd = File::from(std::os::fd::OwnedFd::from(io::pipe().unwrap().0));
        let turn = Seen {
            id: "one".into(),
            sent: None,
            dir: PathBuf::new(),
        };
        assert_eq!(turn.held(&odd), State::Unknown);
    }
}
