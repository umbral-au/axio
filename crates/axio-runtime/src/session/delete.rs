//! Deletes a session with everything that only it uses: its log, its saved
//! output, its files in `blobs/` and the folders of its ended turns.
//!
//! Renaming the log is the one step that counts. Before it, the session is
//! whole. After it, no list has the session, and the renamed log says what
//! is left to remove, so a later run finishes what a killed one began.
//! Nothing outside the store is touched.

use std::collections::{BTreeSet, HashSet};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read};
use std::path::PathBuf;

use super::storage::{self, Access};
use super::{Body, Error, FORMAT, Store, blobs};
use crate::files::{self, Digest};
use crate::runs;

/// The extension of the log of a session that is being deleted.
pub(super) const GONE: &str = "deleting";
/// No session can have this lock's name.
const BLOBS_LOCK: &str = ".blobs.lock";

type Name = [u8; 64];

/// What deleting a session takes, for the question before it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Contents {
    /// Names exactly this state of the session.
    pub version: Digest,
    /// The prompts of the active branch, and the first of them.
    pub turns: usize,
    pub first: Option<String>,
    /// The pictures sent on any branch.
    pub pictures: usize,
    /// The files whose changes the session could still undo, sorted.
    pub changed: Vec<PathBuf>,
    pub outputs: bool,
    /// Whether the log is damaged, so the rest counts only what can be read.
    pub damaged: bool,
}

/// Keeps files in the store. While it lives, no deletion takes a file that
/// is there already, so hold it until a record names the file.
#[derive(Debug)]
pub struct Keep<'a> {
    store: &'a Store,
    _shared: File,
}

impl Keep<'_> {
    /// Stores `bytes` durably under their SHA-256 `digest`.
    pub fn put(&self, digest: Digest, bytes: &[u8]) -> Result<(), Error> {
        blobs::put(&self.store.blobs, digest, bytes, self.store.durable()).map_err(Error::from)
    }
}

impl Store {
    /// Starts keeping files for a record that will name them.
    pub fn keep(&self) -> Result<Keep<'_>, Error> {
        storage::directory(&self.dir, true)?;
        let lock = self.blobs_lock()?;
        lock.lock_shared()?;
        Ok(Keep {
            store: self,
            _shared: lock,
        })
    }

    fn blobs_lock(&self) -> io::Result<File> {
        storage::open(&self.dir.join(BLOBS_LOCK), Access::Lock)
    }

    /// Reads what [`Store::delete`] would take. It changes nothing.
    pub fn contents(&self, id: &str) -> Result<Contents, Error> {
        let bytes = self.whole(id)?;
        let (log, _) = Self::log(&bytes)?;
        if log.header.format > FORMAT {
            // It may keep files this version does not know about.
            return Err(Error::ReadOnly {
                format: log.header.format,
            });
        }
        let pictures: HashSet<_> = log
            .records
            .iter()
            .filter_map(|record| match &record.body {
                Body::Prompt { pictures, .. } => Some(pictures),
                _ => None,
            })
            .flatten()
            .map(|picture| &picture.key)
            .collect();
        let first = log.records.iter().find_map(|record| match &record.body {
            Body::Prompt { text, .. } => Some(text.clone()),
            _ => None,
        });
        let branch = log.branch();
        let changed: BTreeSet<_> = branch
            .changes
            .iter()
            .flat_map(|turn| &turn.files)
            .map(|edit| edit.path.clone())
            .collect();
        Ok(Contents {
            version: files::digest(&bytes),
            turns: branch.prompts.len(),
            first,
            pictures: pictures.len(),
            changed: changed.into_iter().collect(),
            outputs: self.path(id, "outputs")?.is_dir(),
            damaged: log.damage.is_some(),
        })
    }

    fn whole(&self, id: &str) -> Result<Vec<u8>, Error> {
        let path = self.path(id, "jsonl")?;
        storage::directory(&self.dir, false)?;
        let mut bytes = Vec::new();
        storage::open(&path, Access::Read)?.read_to_end(&mut bytes)?;
        Ok(bytes)
    }

    /// Deletes a session if it is still as `version` names it and nobody
    /// writes to it. Any error but [`Error::Unfinished`] leaves it whole.
    pub fn delete(&self, id: &str, version: Digest) -> Result<(), Error> {
        self.delete_step_by_step(id, version, &mut || Ok(()))
    }

    /// `step` comes before each change on disk and can end the deletion.
    pub(super) fn delete_step_by_step(
        &self,
        id: &str,
        version: Digest,
        step: &mut dyn FnMut() -> io::Result<()>,
    ) -> Result<(), Error> {
        // A session that is not there gets no lock file.
        self.contents(id)?;
        let lock = self.lock(id)?;
        if self.contents(id)?.version != version {
            return Err(Error::Changed);
        }
        step()?;
        fs::rename(self.path(id, "jsonl")?, self.path(id, GONE)?)?;
        let done = storage::sync_directory(&self.dir).and_then(|()| self.finish(id, step));
        drop(lock);
        done.map_err(Error::Unfinished)
    }

    /// Removes what deletions that stopped on the way left behind. One that
    /// another process is working on is passed over.
    pub fn finish_deletions(&self) -> Result<(), Error> {
        let entries = match fs::read_dir(&self.dir) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            entries => entries?,
        };
        let mut result = Ok(());
        for entry in entries {
            let name = entry?.file_name();
            let Some(id) = name
                .to_str()
                .and_then(|name| name.strip_suffix(GONE)?.strip_suffix('.'))
                .filter(|id| storage::valid_id(id))
            else {
                continue;
            };
            let lock = match self.lock(id) {
                Err(Error::Locked) => continue,
                lock => lock?,
            };
            if let Err(error) = self.finish(id, &mut || Ok(())) {
                result = Err(Error::Unfinished(error));
            }
            drop(lock);
        }
        result
    }

    /// Removes what the renamed log says is left. The caller has the lock.
    pub(super) fn finish(
        &self,
        id: &str,
        step: &mut dyn FnMut() -> io::Result<()>,
    ) -> io::Result<()> {
        storage::directory(&self.dir, false)?;
        let gone = self.path(id, GONE)?;
        let log = match storage::open(&gone, Access::Read) {
            // Another process has just finished it.
            Err(error) if error.kind() == io::ErrorKind::NotFound => return self.remove_lock(id),
            log => log?,
        };
        let mut unused = HashSet::new();
        names(log, |name| {
            unused.insert(*name);
        })?;
        if let Some(data) = self.dir.parent() {
            runs::forget(data, id, step)?;
        }
        self.sweep(unused, step)?;
        let outputs = self.path(id, "outputs")?;
        match outputs.symlink_metadata() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
            Ok(_) => {
                storage::directory(&outputs, false)?;
                step()?;
                fs::remove_dir_all(&outputs)?;
            }
        }
        step()?;
        self.remove_lock(id)?;
        // The last to go, since it tells a later run what else is left.
        step()?;
        absent(fs::remove_file(gone))?;
        storage::sync_directory(&self.dir)
    }

    /// Removes the lock file of a session that is gone. The caller has the
    /// lock.
    pub(super) fn remove_lock(&self, id: &str) -> io::Result<()> {
        // A new session can have taken the id, and needs it.
        if self.path(id, "jsonl")?.symlink_metadata().is_ok() {
            return Ok(());
        }
        absent(fs::remove_file(self.path(id, "lock")?))
    }

    /// Removes each of the kept files that no session names. A damaged log
    /// or one in a newer format counts as well, since any 64 digits do.
    fn sweep(
        &self,
        mut unused: HashSet<Name>,
        step: &mut dyn FnMut() -> io::Result<()>,
    ) -> io::Result<()> {
        let path = |name: &Name| self.blobs.join(String::from_utf8_lossy(name).as_ref());
        match storage::directory(&self.blobs, false) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            checked => checked?,
        }
        let lock = self.blobs_lock()?;
        lock.lock()?;
        unused.retain(|name| path(name).symlink_metadata().is_ok());
        for id in self.ids()? {
            if unused.is_empty() {
                return Ok(());
            }
            match storage::open(&self.path(&id, "jsonl")?, Access::Read) {
                Ok(log) => names(log, |name| {
                    unused.remove(name);
                })?,
                // Deleted just now, or a link, which no session is.
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::InvalidInput
                    ) => {}
                Err(error) => return Err(error),
            }
        }
        for name in &unused {
            step()?;
            fs::remove_file(path(name))?;
        }
        storage::sync_directory(&self.blobs)
    }
}

/// Without the lock file, another process can finish the same deletion.
fn absent(removed: io::Result<()>) -> io::Result<()> {
    match removed {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        removed => removed,
    }
}

/// Finds every run of exactly 64 lowercase hexadecimal digits, which is how
/// a record of any format names a kept file.
fn names(log: File, mut found: impl FnMut(&Name)) -> io::Result<()> {
    let mut log = BufReader::with_capacity(64 << 10, log);
    let (mut run, mut length) = ([0; 64], 0);
    loop {
        let part = log.fill_buf()?;
        if part.is_empty() {
            break;
        }
        for &byte in part {
            if matches!(byte, b'0'..=b'9' | b'a'..=b'f') {
                if let Some(place) = run.get_mut(length) {
                    *place = byte;
                }
                length += 1;
            } else {
                if length == run.len() {
                    found(&run);
                }
                length = 0;
            }
        }
        let used = part.len();
        log.consume(used);
    }
    if length == run.len() {
        found(&run);
    }
    Ok(())
}
