// Where a turn's folder is, who may open it, and how a file in it is made or
// replaced.
use crate::drafts;
use axio_protocol::folder::{DIR_VARIABLE, RUNS};
use std::{
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

/// The data folder `cmd` will use, where the engine looks for its turn.
pub fn data(cmd: &Command) -> io::Result<PathBuf> {
    match cmd.get_envs().find(|(name, _)| *name == DIR_VARIABLE) {
        Some((_, Some(dir))) => Ok(dir.into()),
        // A test must never reach the user's own folder.
        _ if cfg!(test) => Err(io::Error::other("Give this engine an AXIO_DIR.")),
        _ => drafts::data_dir(),
    }
}

pub(super) fn folder(path: &Path, mask: u32) -> io::Result<()> {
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
pub(super) fn runs(data: &Path) -> io::Result<PathBuf> {
    let data = data.canonicalize()?;
    folder(&data, 0o022)?;
    Ok(data.join(RUNS))
}

pub(super) fn make(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::DirBuilderExt::mode(&mut fs::DirBuilder::new(), 0o700).create(path);
    #[cfg(not(unix))]
    fs::create_dir(path)
}

// Takes away whatever is at `path`, which damage can have made a folder.
pub(super) fn clear(path: &Path) -> io::Result<()> {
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
pub(super) fn renew(path: &Path, make: impl FnOnce(&Path) -> io::Result<File>) -> io::Result<File> {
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

pub(super) fn new_id() -> String {
    use std::hash::{BuildHasher, Hasher, RandomState};
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_u32(std::process::id());
    format!("{millis:012x}-{:016x}", hasher.finish())
}
