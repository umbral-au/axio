// The private folder of one turn. The engine's `runs` module says what each
// file is for. Everything the app learns about a turn comes from here, so a
// turn reads the same whether or not this app started it.
use super::{LIMIT, Mode};
use crate::{disk, drafts, pictures::Picture};
use serde_json::{Value, json};
use std::{
    fs::{self, File, TryLockError},
    io::{self, BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::SyncSender,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use axio_protocol::answer::OBSERVATION_LIMIT as ANSWER_LIMIT;
use axio_protocol::folder::{self, ABOUT_LIMIT, ANSWER_PREFIX, FORMAT, PICTURE_PREFIX, START};
const SHOWN: u64 = 16384;
// How long a folder stays that this version cannot read.
const WEEK: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// What the folder says about its turn.
pub struct About {
    pub mode: Mode,
    pub prompt: String,
    /// The sizes of its pictures.
    pub shown: Vec<(u32, u32)>,
    pub project: PathBuf,
    /// The chat it continues. The record names the chat of a first turn.
    pub session: Option<String>,
    /// The model and level it was sent with.
    pub used: String,
    pub started: SystemTime,
    /// Whether the user switched web search on for the chat.
    pub web_search: bool,
    /// Whether this version knows how to read and answer the turn. One that
    /// it does not know can only be named and stopped.
    pub known: bool,
}

impl About {
    fn write(&self, pictures: &[Picture]) -> Value {
        let started = self.started.duration_since(UNIX_EPOCH).unwrap_or_default();
        json!({
            "format": FORMAT,
            "mode": match self.mode {
                Mode::ReadOnly => folder::READ,
                Mode::Review => folder::REVIEW,
                Mode::Alone => folder::ALONE,
            },
            "prompt": self.prompt,
            "pictures": pictures.iter().map(|p| json!({
                "sha256": p.digest,
                "width": p.width,
                "height": p.height,
            })).collect::<Vec<_>>(),
            "web_search": self.web_search,
            "project": self.project.to_string_lossy(),
            "session": self.session,
            "used": self.used,
            "started": started.as_millis() as u64,
        })
    }

    fn read(bytes: &[u8]) -> io::Result<Self> {
        let damaged = || io::Error::other("This turn's folder is damaged, so Axio cannot show it.");
        let v: Value = serde_json::from_slice(bytes).map_err(|_| damaged())?;
        let text = |key: &str| v[key].as_str().map(str::to_owned);
        let known = v["format"] == FORMAT;
        Ok(Self {
            mode: match v["mode"].as_str() {
                Some(folder::READ) => Mode::ReadOnly,
                Some(folder::REVIEW) => Mode::Review,
                Some(folder::ALONE) => Mode::Alone,
                _ if known => return Err(damaged()),
                _ => Mode::Review,
            },
            prompt: match text("prompt") {
                None if known => return Err(damaged()),
                prompt => prompt.unwrap_or_default(),
            },
            shown: v["pictures"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| {
                    let side = |key: &str| u32::try_from(p[key].as_u64()?).ok();
                    Some((side("width")?, side("height")?))
                })
                .collect(),
            web_search: v["web_search"] == true,
            project: text("project").ok_or_else(damaged)?.into(),
            session: text("session"),
            used: text("used").unwrap_or_default(),
            started: UNIX_EPOCH + Duration::from_millis(v["started"].as_u64().unwrap_or_default()),
            known,
        })
    }
}

fn about(dir: &Path) -> io::Result<About> {
    let mut bytes = Vec::new();
    disk::read(&dir.join(folder::ABOUT))?
        .take(ABOUT_LIMIT)
        .read_to_end(&mut bytes)?;
    About::read(&bytes)
}

fn choice(seen: u64) -> String {
    format!("{{\"seen\":{seen}}}\n")
}

/// The data folder `cmd` will use, where the engine looks for its turn.
pub fn data(cmd: &Command) -> io::Result<PathBuf> {
    match cmd
        .get_envs()
        .find(|(name, _)| *name == axio_protocol::folder::DIR_VARIABLE)
    {
        Some((_, Some(dir))) => Ok(dir.into()),
        // A test must never reach the user's own folder.
        _ if cfg!(test) => Err(io::Error::other("Give this engine an AXIO_DIR.")),
        _ => drafts::data_dir(),
    }
}

fn folder(path: &Path, mask: u32) -> io::Result<()> {
    let meta = path.symlink_metadata()?;
    if !meta.is_dir() {
        let shown = path.display();
        return Err(io::Error::other(format!(
            "{shown} is a link or not a folder, so Axio does not use it."
        )));
    }
    if drafts::private(&meta, mask) {
        return Ok(());
    }
    Err(io::Error::other("Other users can open Axio's data folder."))
}

/// Where the turns are kept. The user may have moved the data folder and
/// left a link, which the engine follows too. Nothing below it may be one.
fn runs(data: &Path) -> io::Result<PathBuf> {
    let data = data.canonicalize()?;
    folder(&data, 0o022)?;
    Ok(data.join(folder::RUNS))
}

fn make(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::DirBuilderExt::mode(&mut fs::DirBuilder::new(), 0o700).create(path);
    #[cfg(not(unix))]
    fs::create_dir(path)
}

// Takes away whatever is at `path`, which damage can have made a folder.
fn clear(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => {
            fs::rename(path, path.with_extension(new_id()))
        }
        _ => Ok(()),
    }
}

// Replaces a damaged file by which an engine sees that an app is there. The
// engine looks for it by name. The new one is made first, so the old one stays
// if that fails.
//
// Two apps that do this at once each hold a file, and only the later one has
// the name, so the engine sees only that app. A folder in the way is moved
// aside, and goes with the turn. Both are rare enough to leave.
fn renew(path: &Path, make: impl FnOnce(&Path) -> io::Result<File>) -> io::Result<File> {
    let draft = path.with_extension(new_id());
    let made = make(&draft).and_then(|file| {
        clear(path)?;
        fs::rename(&draft, path)?;
        Ok(file)
    });
    if made.is_err() {
        let _ = fs::remove_file(&draft);
    }
    made
}

fn new_id() -> String {
    use std::hash::{BuildHasher, Hasher, RandomState};
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_u32(std::process::id());
    format!("{millis:012x}-{:016x}", hasher.finish())
}

/// A turn's folder, which this app follows while it holds this.
pub struct Run {
    dir: PathBuf,
    // Whether this version made the folder, or could have.
    known: bool,
    // Tells the engine that an app is here to answer it.
    present: Option<File>,
}

impl Run {
    /// Makes the folder, with the prompt's `pictures` in it, and the files
    /// that take the engine's output.
    pub fn create(
        data: &Path,
        about: &About,
        pictures: &[Picture],
    ) -> io::Result<(Self, File, File)> {
        if !data.try_exists()? {
            let mut builder = fs::DirBuilder::new();
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
            builder.recursive(true).create(data)?;
        }
        let runs = runs(data)?;
        if !runs.try_exists()? {
            match make(&runs) {
                Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
                _ => {}
            }
        }
        folder(&runs, 0o077)?;
        let dir = runs.join(new_id());
        make(&dir)?;
        // Removes what was made if a later step fails.
        let mut run = Self {
            dir,
            known: true,
            present: None,
        };
        let fill = |run: &mut Self| {
            for (picture, number) in pictures.iter().zip(1..) {
                disk::create(&run.file(&format!("{PICTURE_PREFIX}{number}")))?
                    .write_all(&picture.bytes)?;
            }
            let written = about.write(pictures);
            write!(disk::create(&run.file(folder::ABOUT))?, "{written}")?;
            let present = disk::create(&run.file(folder::PRESENCE))?;
            present.lock_shared()?;
            run.present = Some(present);
            Ok((
                disk::create(&run.file(folder::RECORD))?,
                disk::create(&run.file("errors"))?,
            ))
        };
        match fill(&mut run) {
            Ok((record, errors)) => Ok((run, record, errors)),
            Err(e) => {
                run.remove();
                Err(e)
            }
        }
    }

    /// Follows a turn that another window, or an earlier one, started. If the
    /// user had let it work on without an app, also returns the last question
    /// they had seen by then. That choice ends here, so quitting asks again.
    pub fn attach(dir: &Path) -> io::Result<(Self, About, Option<u64>)> {
        folder(dir, 0o077)?;
        let about = about(dir)?;
        let mut run = Self {
            dir: dir.to_owned(),
            known: about.known,
            present: None,
        };
        if !about.known {
            // Its other files may mean something else.
            return Ok((run, about, Some(0)));
        }
        let path = run.file(folder::PRESENCE);
        let lock = |file: File| file.lock_shared().map(|()| file);
        let present = disk::read(&path)
            .and_then(lock)
            .or_else(|_| renew(&path, |draft| disk::create(draft).and_then(lock)))?;
        run.present = Some(present);
        let kept = run.kept();
        run.forget_choice()?;
        Ok((run, about, kept))
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// How many bytes the engine has written to the record.
    pub fn recorded(&self) -> io::Result<u64> {
        Ok(fs::metadata(self.file(folder::RECORD))?.len())
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn id(&self) -> &str {
        self.dir
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
    }

    /// Answers a question once. The answer appears whole, and only the first
    /// one counts, whichever window it comes from.
    pub fn answer(&self, request: u64, reply: &Value) -> io::Result<()> {
        let draft = self.file(&format!("answer-{request}.{}", new_id()));
        let sent = disk::create(&draft)
            .and_then(|mut file| writeln!(file, "{reply}"))
            .and_then(|()| disk::move_new(&draft, &self.file(&format!("answer-{request}"))));
        if sent.is_err() {
            let _ = fs::remove_file(&draft);
        }
        sent
    }

    /// Whether question `request` was answered, and if so whether the action
    /// may run. An answer that cannot be read may have been a yes.
    pub fn answered(&self, request: u64) -> Option<bool> {
        let file = match disk::read(&self.file(&format!("{ANSWER_PREFIX}{request}"))) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return None,
            Err(_) => return Some(true),
            Ok(file) => file,
        };
        let reply: Value = serde_json::from_reader(file.take(ANSWER_LIMIT)).unwrap_or_default();
        Some(reply["allow"] != false)
    }

    /// Asks the turn to stop. Its engine ends commands, saves the chat and
    /// writes its result.
    pub fn stop(&self) -> io::Result<()> {
        match disk::create(&self.file("stop")) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
            made => made.map(drop),
        }
    }

    /// Whether anybody asked for that.
    pub fn stopping(&self) -> bool {
        self.file(folder::STOP).exists()
    }

    /// Records that the user lets the turn work on without an app. It may
    /// then allow its own actions, if it works without asking, except in
    /// questions up to `seen`, which this window had already read.
    pub fn keep(&self, seen: u64) -> io::Result<()> {
        // A turn this version does not know keeps what its own app recorded.
        if self.present.is_none() {
            return Ok(());
        }
        let draft = self.file(&format!("keep.{}", new_id()));
        let kept = disk::create(&draft)
            .and_then(|mut file| write!(file, "{}", choice(seen)))
            .and_then(|()| fs::rename(&draft, self.file(folder::KEEP)));
        if kept.is_err() {
            let _ = fs::remove_file(&draft);
        }
        kept
    }

    /// Takes the user's choice back.
    pub fn forget_choice(&self) -> io::Result<()> {
        if self.present.is_none() {
            return Ok(());
        }
        clear(&self.file(folder::KEEP))
    }

    // The engine reads the file just as strictly.
    fn kept(&self) -> Option<u64> {
        let mut text = String::new();
        let file = disk::read(&self.file(folder::KEEP)).ok()?;
        file.take(ANSWER_LIMIT).read_to_string(&mut text).ok()?;
        let seen = text.strip_prefix("{\"seen\":")?.strip_suffix("}\n")?;
        let seen = seen.parse().ok()?;
        (text == choice(seen)).then_some(seen)
    }

    /// Stops following the turn. What it may do then is what `keep` recorded.
    pub fn leave(&mut self) {
        let Some(present) = &self.present else {
            return;
        };
        // A child being started can hold a copy of an open file for a moment,
        // so closing it would not be enough.
        let _ = present.unlock();
        // Another window follows the turn, and asks for itself when it closes.
        if !free(present) {
            let _ = self.forget_choice();
        }
        self.present = None;
    }

    /// The chat that the turn began, once its engine has named it.
    pub fn session(&self) -> Option<String> {
        let mut line = Vec::new();
        BufReader::new(disk::read(&self.file(folder::RECORD)).ok()?.take(SHOWN))
            .read_until(b'\n', &mut line)
            .ok()?;
        let first: Value = serde_json::from_slice(&line).ok()?;
        (first["type"] == axio_protocol::event::EventName::TurnStarted.name())
            .then(|| super::session(&first))
            .flatten()
    }

    /// How long the turn took, if it has ended.
    pub fn lasted(&self, started: SystemTime) -> Option<Duration> {
        let written = self.file(folder::RECORD).metadata().ok()?.modified().ok()?;
        written.duration_since(started).ok()
    }

    /// Deletes the folder of a turn that has ended, unless another window is
    /// still reading it. The last one to finish deletes it. The version that
    /// made a folder this one does not know can still read it.
    pub fn remove(&mut self) {
        if !self.known {
            return;
        }
        // Windows keeps a folder while a file in it is open.
        let last = self
            .present
            .take()
            .is_none_or(|file| file.unlock().is_ok() && file.try_lock().is_ok());
        if last {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }
}

// Whether no window holds this `desktop` file. The engine takes the lock for
// a moment whenever it looks for one, so only a lock that stays counts.
fn free(present: &File) -> bool {
    for _ in 0..20 {
        if present.try_lock().is_ok() {
            let _ = present.unlock();
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

/// The folders of the turns that no window follows, oldest first.
pub fn left(data: &Path) -> io::Result<Vec<PathBuf>> {
    if !data.join(folder::RUNS).try_exists()? {
        return Ok(Vec::new());
    }
    let runs = runs(data)?;
    folder(&runs, 0o077)?;
    let id = |name: &str| {
        name.split_once('-').is_some_and(|(time, rest)| {
            (time.len(), rest.len()) == (12, 16)
                && name.bytes().all(|b| b == b'-' || b.is_ascii_hexdigit())
        })
    };
    let mut dirs = Vec::new();
    for entry in fs::read_dir(&runs)? {
        let entry = entry?;
        if entry.file_name().to_str().is_some_and(id) {
            dirs.push(entry.path());
        }
    }
    dirs.sort();
    dirs.retain(|dir| {
        let followed = disk::read(&dir.join(folder::PRESENCE)).is_ok_and(|file| !free(&file));
        !followed && !discard(dir)
    });
    Ok(dirs)
}

// Whether a folder has nothing to show. That is one whose turn was never
// sent, and a week later also one that this version cannot read.
fn discard(dir: &Path) -> bool {
    let about = about(dir).ok();
    let record = dir.join(folder::RECORD).try_exists().unwrap_or(true);
    let sent = record || about.as_ref().is_some_and(|a| !a.known);
    if sent && about.is_some_and(|a| a.known) {
        return false;
    }
    delete(dir, if sent { WEEK } else { START }) || !sent
}

/// Deletes the folder of a turn that could not be followed, once it has
/// stayed a week. Returns whether it did.
pub fn expire(dir: &Path) -> bool {
    delete(dir, WEEK)
}

// Deletes a folder older than `age` that no engine holds. If nobody can tell,
// it stays.
fn delete(dir: &Path, age: Duration) -> bool {
    let state = Lock::of(dir, None).state();
    let made = dir.symlink_metadata().and_then(|meta| meta.modified());
    matches!(state, State::Starting | State::Ended)
        && made.is_ok_and(|made| made.elapsed().is_ok_and(|old| old > age))
        && fs::remove_dir_all(dir).is_ok()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Starting,
    Working,
    Ended,
    /// The lock could not be checked, so the engine may live or not.
    Unknown,
}

/// The engine's lock. The system lets go of it however the engine ends, so
/// only a turn that is still alive can look alive.
pub struct Lock {
    path: PathBuf,
    // Kept open, so another window can delete the folder of an ended turn.
    file: Option<File>,
    // When the turn was sent, if another app was to start its engine. That
    // app can have gone before it did.
    sent: Option<SystemTime>,
}

impl Lock {
    pub fn of(dir: &Path, sent: Option<SystemTime>) -> Self {
        Self {
            path: dir.join(folder::LOCK),
            file: None,
            sent,
        }
    }

    // What a lock that nobody has held yet means.
    fn unused(&self) -> State {
        let late = |sent: SystemTime| sent.elapsed().is_ok_and(|age| age > START);
        if self.sent.is_some_and(late) {
            State::Ended
        } else {
            State::Starting
        }
    }

    pub fn state(&mut self) -> State {
        let file = match self.file.take().map_or_else(|| disk::read(&self.path), Ok) {
            Ok(file) => self.file.insert(file),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return self.unused(),
            Err(_) => return State::Unknown,
        };
        match file.try_lock_shared() {
            Err(TryLockError::WouldBlock) => State::Working,
            Err(TryLockError::Error(_)) => State::Unknown,
            Ok(()) => {
                // The engine writes to it as soon as it holds it. So look before
                // letting go, or one that starts now would seem to have ended.
                let written = file.metadata().map(|meta| meta.len());
                let _ = file.unlock();
                match written {
                    Ok(0) => self.unused(),
                    Ok(_) => State::Ended,
                    Err(_) => State::Unknown,
                }
            }
        }
    }
}

pub enum Output {
    Line(Vec<u8>),
    Problem(&'static str),
    // What the engine printed to its error output, and whether all of it.
    Printed(Vec<u8>, bool),
}

/// Sends each line of the record, from its start until the engine has ended
/// or `over` says that it has.
pub fn follow(mut lock: Lock, dir: &Path, over: Arc<AtomicBool>, tx: &SyncSender<Output>) {
    let Ok(record) = disk::read(&dir.join(folder::RECORD)) else {
        let _ = tx.send(Output::Problem(super::INVALID));
        return;
    };
    let mut record = BufReader::new(record);
    let mut line = Vec::new();
    let mut ended = false;
    let mut wait = 4;
    loop {
        let room = LIMIT + 1 - line.len();
        let read = record
            .by_ref()
            .take(room as u64)
            .read_until(b'\n', &mut line);
        if read.is_err() || line.len() > LIMIT {
            let problem = if read.is_err() {
                super::INVALID
            } else {
                super::OVERLONG
            };
            let _ = tx.send(Output::Problem(problem));
            break;
        }
        if line.last() == Some(&b'\n') {
            if tx.send(Output::Line(std::mem::take(&mut line))).is_err() {
                return;
            }
            wait = 4;
        } else if ended {
            // The engine died while it wrote what is left.
            break;
        } else {
            // Look once more after it ended, since it wrote before that.
            ended = over.load(Ordering::Acquire) || lock.state() == State::Ended;
            if !ended {
                std::thread::sleep(Duration::from_millis(wait));
                wait = (wait * 2).min(50);
            }
        }
    }
    if let Ok(errors) = disk::read(&dir.join("errors")) {
        let whole = errors.metadata().is_ok_and(|meta| meta.len() <= SHOWN);
        let mut bytes = Vec::new();
        let _ = errors.take(SHOWN).read_to_end(&mut bytes);
        let _ = tx.send(Output::Printed(bytes, whole));
    }
}

#[cfg(test)]
mod tests;
