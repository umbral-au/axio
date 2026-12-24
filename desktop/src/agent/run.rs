// The private folder of one turn. The engine's `runs` module says what each
// file is for. Everything the app learns about a turn comes from here, so a
// turn reads the same whether or not this app started it.
use super::{LIMIT, Mode};
use crate::{disk, drafts};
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

const FORMAT: u64 = 1;
// Room for the longest prompt with every byte escaped.
const ABOUT_LIMIT: u64 = 1024 * 1024;
const ANSWER_LIMIT: u64 = 4096;
const SHOWN: u64 = 16384;

/// What the folder says about its turn.
pub struct About {
    pub mode: Mode,
    pub prompt: String,
    pub project: PathBuf,
    /// The chat it continues. The record names the chat of a first turn.
    pub session: Option<String>,
    /// The model and level it was sent with.
    pub used: String,
    pub started: SystemTime,
}

impl About {
    fn write(&self) -> Value {
        let started = self.started.duration_since(UNIX_EPOCH).unwrap_or_default();
        json!({
            "format": FORMAT,
            "mode": match self.mode {
                Mode::ReadOnly => "read",
                Mode::Review => "review",
                Mode::Alone => "alone",
            },
            "prompt": self.prompt,
            "project": self.project.to_string_lossy(),
            "session": self.session,
            "used": self.used,
            "started": started.as_millis() as u64,
        })
    }

    fn read(bytes: &[u8]) -> io::Result<Self> {
        let damaged = || io::Error::other("This turn's folder is damaged, so Axio cannot show it.");
        let v: Value = serde_json::from_slice(bytes).map_err(|_| damaged())?;
        if v["format"] != FORMAT {
            return Err(io::Error::other(
                "A different version of Axio started this turn, so this one cannot show it.",
            ));
        }
        let text = |key: &str| v[key].as_str().map(str::to_owned);
        Ok(Self {
            mode: match v["mode"].as_str() {
                Some("read") => Mode::ReadOnly,
                Some("review") => Mode::Review,
                Some("alone") => Mode::Alone,
                _ => return Err(damaged()),
            },
            prompt: text("prompt").ok_or_else(damaged)?,
            project: text("project").ok_or_else(damaged)?.into(),
            session: text("session"),
            used: text("used").unwrap_or_default(),
            started: UNIX_EPOCH + Duration::from_millis(v["started"].as_u64().unwrap_or_default()),
        })
    }
}

/// The data folder `cmd` will use, where the engine looks for its turn.
pub fn data(cmd: &Command) -> io::Result<PathBuf> {
    match cmd.get_envs().find(|(name, _)| *name == "AXIO_DIR") {
        Some((_, Some(dir))) => Ok(dir.into()),
        // A test must never reach the user's own folder.
        _ if cfg!(test) => Err(io::Error::other("Give this engine an AXIO_DIR.")),
        _ => drafts::data_dir(),
    }
}

fn folder(path: &Path, mask: u32) -> io::Result<()> {
    let meta = path.symlink_metadata()?;
    if meta.is_dir() && drafts::private(&meta, mask) {
        return Ok(());
    }
    Err(io::Error::other("Other users can open Axio's data folder."))
}

fn make(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::DirBuilderExt::mode(&mut fs::DirBuilder::new(), 0o700).create(path);
    #[cfg(not(unix))]
    fs::create_dir(path)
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
    // Tells the engine that an app is here to answer it.
    present: Option<File>,
}

impl Run {
    /// Makes the folder and the files that take the engine's output.
    pub fn create(data: &Path, about: &About) -> io::Result<(Self, File, File)> {
        let runs = data.join("runs");
        if !data.try_exists()? {
            let mut builder = fs::DirBuilder::new();
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
            builder.recursive(true).create(data)?;
        }
        folder(data, 0o022)?;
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
        let mut run = Self { dir, present: None };
        let fill = |run: &mut Self| {
            write!(disk::create(&run.file("about"))?, "{}", about.write())?;
            let present = disk::create(&run.file("desktop"))?;
            present.lock_shared()?;
            run.present = Some(present);
            Ok((
                disk::create(&run.file("record"))?,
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

    /// Follows a turn that another window, or an earlier one, started.
    pub fn attach(dir: &Path) -> io::Result<(Self, About)> {
        folder(dir, 0o077)?;
        let mut bytes = Vec::new();
        disk::read(&dir.join("about"))?
            .take(ABOUT_LIMIT)
            .read_to_end(&mut bytes)?;
        let about = About::read(&bytes)?;
        let present = disk::read(&dir.join("desktop"))?;
        present.lock_shared()?;
        let run = Self {
            dir: dir.to_owned(),
            present: Some(present),
        };
        Ok((run, about))
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.join(name)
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
        let file = match disk::read(&self.file(&format!("answer-{request}"))) {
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

    /// Lets the turn decide for itself, if it may, from its next question on.
    pub fn leave(&mut self) {
        // A child being started can hold a copy of an open file for a moment,
        // so closing it would not be enough.
        if let Some(present) = self.present.take() {
            let _ = present.unlock();
        }
    }

    /// Deletes the folder of a turn that has ended, unless another window is
    /// still reading it. The last one to finish deletes it.
    pub fn remove(&mut self) {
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Starting,
    Working,
    Ended,
}

/// The engine's lock. The system lets go of it however the engine ends, so
/// only a turn that is still alive can look alive.
pub struct Lock {
    path: PathBuf,
    // Kept open, so another window can delete the folder of an ended turn.
    file: Option<File>,
}

impl Lock {
    pub fn of(dir: &Path) -> Self {
        Self {
            path: dir.join("lock"),
            file: None,
        }
    }

    pub fn state(&mut self) -> State {
        if self.file.is_none() {
            self.file = disk::read(&self.path).ok();
        }
        let Some(file) = &self.file else {
            return State::Starting;
        };
        match file.try_lock_shared() {
            Err(TryLockError::WouldBlock) => State::Working,
            Err(TryLockError::Error(_)) => State::Ended,
            Ok(()) => {
                let _ = file.unlock();
                // The engine writes to it as soon as it holds it.
                match file.metadata() {
                    Ok(meta) if meta.len() == 0 => State::Starting,
                    _ => State::Ended,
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
pub fn follow(dir: &Path, over: Arc<AtomicBool>, tx: &SyncSender<Output>) {
    let mut lock = Lock::of(dir);
    let Ok(record) = disk::read(&dir.join("record")) else {
        let _ = tx.send(Output::Problem("Invalid engine stream"));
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
            let _ = tx.send(Output::Problem("Invalid engine stream"));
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
