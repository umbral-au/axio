// The private folder of one turn. The engine's `runs` module says what each
// file is for. Everything the app learns about a turn comes from here, so a
// turn reads the same whether or not this app started it.
use crate::{disk, pictures::Picture};
use axio_protocol::answer::exact;
use axio_protocol::folder::{
    self as names, ABOUT_LIMIT, ANSWER_PREFIX, PICTURE_PREFIX, STEER_PREFIX,
};
use axio_protocol::review_text;
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{self, BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

mod about;
mod folder;
mod left;
mod lock;
mod record;

use about::about;
pub use about::{About, NAME, Who};
pub use folder::data;
use folder::{clear, folder, make, new_id, renew, runs};
pub use left::{expire, left};
pub use lock::{Lock, State};
pub use record::{Output, follow};

const SHOWN: u64 = 16384;
// More than the longest choice.
const KEEP_LIMIT: u64 = 64;

fn choice(seen: u64) -> String {
    format!("{{\"seen\":{seen}}}\n")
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
            write!(disk::create(&run.file(names::ABOUT))?, "{written}")?;
            let present = disk::create(&run.file(names::PRESENCE))?;
            present.lock_shared()?;
            run.present = Some(present);
            Ok((
                disk::create(&run.file(names::RECORD))?,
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
        let path = run.file(names::PRESENCE);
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
        Ok(fs::metadata(self.file(names::RECORD))?.len())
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
    /// one counts, whichever window it comes from. A turn that has to stop
    /// takes none. False if a stop may have come before the answer was there.
    pub fn answer(&self, request: u64, reply: &Value) -> io::Result<bool> {
        self.answer_and(request, reply, || {})
    }

    // Calls `placed` once the answer is there.
    fn answer_and(&self, request: u64, reply: &Value, placed: impl FnOnce()) -> io::Result<bool> {
        if self.may_be_stopping() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let draft = self.file(&format!("answer-{request}.{}", new_id()));
        let sent = disk::create(&draft)
            .and_then(|mut file| writeln!(file, "{reply}"))
            .and_then(|()| disk::move_new(&draft, &self.file(&format!("answer-{request}"))));
        if sent.is_err() {
            let _ = fs::remove_file(&draft);
        }
        sent?;
        placed();
        Ok(!self.may_be_stopping())
    }

    /// The answer to question `request`, if there is one: a yes or a no. The
    /// turn's process allows nothing for anything else in its place, so that is
    /// none.
    pub fn answered(&self, request: u64, limit: usize) -> io::Result<Option<bool>> {
        let Some(reply) = self.reply(request, limit)? else {
            return Ok(None);
        };
        let mut no = json!({"request":request,"allow":false});
        // The process also refuses a note with a secret in it and asks again.
        if let Some(note) = reply["note"].as_str().filter(|it| review_text::note(it)) {
            no["note"] = note.into();
        }
        let yes = reply == json!({"request":request,"allow":true});
        Ok((yes || reply == no).then_some(yes))
    }

    /// What was replied to question `request`, whatever it says, if it is one
    /// line of at most `limit` bytes that says nothing twice. The turn's
    /// process takes nothing else.
    pub fn reply(&self, request: u64, limit: usize) -> io::Result<Option<Value>> {
        let mut bytes = Vec::new();
        let read = disk::read(&self.file(&format!("{ANSWER_PREFIX}{request}")))
            .and_then(|file| file.take(limit as u64 + 1).read_to_end(&mut bytes));
        match read {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            read => read?,
        };
        let reply: Value = serde_json::from_slice(&bytes).unwrap_or_default();
        let whole = bytes.len() <= limit && exact(&bytes, &reply.to_string());
        Ok((whole && reply["request"] == request).then_some(reply))
    }

    /// Hands the agent at work a word from the user, under the next number
    /// that is free, and returns that. The record says what came of it.
    #[cfg_attr(not(test), allow(dead_code, reason = "nothing sends one yet"))]
    pub fn steer(&self, message: &str, text: &str) -> io::Result<u64> {
        for number in 1.. {
            let steer = json!({"steer": number, "message": message, "text": text});
            let draft = self.file(&format!("{STEER_PREFIX}{number}.{}", new_id()));
            let sent = disk::create(&draft)
                .and_then(|mut file| writeln!(file, "{steer}"))
                .and_then(|()| {
                    disk::move_new(&draft, &self.file(&format!("{STEER_PREFIX}{number}")))
                });
            match sent {
                Ok(()) => return Ok(number),
                Err(e) => {
                    let _ = fs::remove_file(&draft);
                    if e.kind() != io::ErrorKind::AlreadyExists {
                        return Err(e);
                    }
                }
            }
        }
        Err(io::ErrorKind::AlreadyExists.into())
    }

    /// The text of the word `number`, whichever window sent it.
    pub fn steered(&self, number: u64) -> Option<String> {
        let file = disk::read(&self.file(&format!("{STEER_PREFIX}{number}"))).ok()?;
        let steer: Value = serde_json::from_reader(file.take(ABOUT_LIMIT)).ok()?;
        Some(steer["text"].as_str()?.to_owned())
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
        self.file(names::STOP).exists()
    }

    /// Whether that may be so. If nobody can tell, a yes is not worth the
    /// risk.
    pub fn may_be_stopping(&self) -> bool {
        self.file(names::STOP).try_exists().unwrap_or(true)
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
            .and_then(|()| fs::rename(&draft, self.file(names::KEEP)));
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
        clear(&self.file(names::KEEP))
    }

    // The engine reads the file just as strictly.
    fn kept(&self) -> Option<u64> {
        let mut text = String::new();
        let file = disk::read(&self.file(names::KEEP)).ok()?;
        file.take(KEEP_LIMIT).read_to_string(&mut text).ok()?;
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
        BufReader::new(disk::read(&self.file(names::RECORD)).ok()?.take(SHOWN))
            .read_until(b'\n', &mut line)
            .ok()?;
        let first: Value = serde_json::from_slice(&line).ok()?;
        (first["type"] == axio_protocol::event::EventName::TurnStarted.name())
            .then(|| super::session(&first))
            .flatten()
    }

    /// How long the turn took, if it has ended.
    pub fn lasted(&self, started: SystemTime) -> Option<Duration> {
        let written = self.file(names::RECORD).metadata().ok()?.modified().ok()?;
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

#[cfg(test)]
mod tests;
