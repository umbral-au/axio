// Whether a turn's engine is alive, by the lock it holds.
use crate::disk;
use std::{
    fs::{File, TryLockError},
    io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

// Far longer than an engine takes to start.
pub(super) const START: Duration = Duration::from_secs(60);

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
    pub(super) file: Option<File>,
    // When the turn was sent, if another app was to start its engine. That
    // app can have gone before it did.
    sent: Option<SystemTime>,
}

impl Lock {
    pub fn of(dir: &Path, sent: Option<SystemTime>) -> Self {
        Self {
            path: dir.join("lock"),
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
