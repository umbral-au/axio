// The folders of turns that no window follows, and how long they stay.
use super::lock::{Lock, State};
use super::{about, folder, free, runs};
use crate::disk;
use axio_protocol::folder::{PRESENCE, RECORD, RUNS, START};
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

// How long a folder stays that this version cannot read.
pub(super) const WEEK: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// The folders of the turns that no window follows, oldest first.
pub fn left(data: &Path) -> io::Result<Vec<PathBuf>> {
    if !data.join(RUNS).try_exists()? {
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
        let followed = disk::read(&dir.join(PRESENCE)).is_ok_and(|file| !free(&file));
        !followed && !discard(dir)
    });
    Ok(dirs)
}

// Whether a folder has nothing to show. That is one whose turn was never
// sent, and a week later also one that this version cannot read.
fn discard(dir: &Path) -> bool {
    let about = about(dir).ok();
    let record = dir.join(RECORD).try_exists().unwrap_or(true);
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
