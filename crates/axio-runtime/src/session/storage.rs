//! The start of a saved log and the default location.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use super::DIR_VARIABLE;
pub(super) use crate::storage::{
    Access, directory, new_id, now_millis, open, private_if_present, sync_directory, valid_id,
};

/// The verified header of the log at `path` and when the log was last
/// written, reading only its first line.
pub(super) fn header(path: &Path) -> Option<(super::Header, std::time::SystemTime)> {
    use std::io::{BufRead, BufReader, Read};
    let file = open(path, Access::Read).ok()?;
    let modified = file.metadata().ok()?.modified().ok()?;
    let mut line = Vec::new();
    BufReader::new(file.take(64 * 1024))
        .read_until(b'\n', &mut line)
        .ok()?;
    super::format::parse(&line)
        .header
        .map(|header| (header, modified))
}

/// At most `limit` bytes from the start of the log at `path`, and the
/// log's length.
pub(super) fn head(path: &Path, limit: u64) -> Option<(Vec<u8>, u64)> {
    use std::io::Read;
    let file = open(path, Access::Read).ok()?;
    let size = file.metadata().ok()?.len();
    let mut bytes = Vec::with_capacity(size.min(limit) as usize);
    file.take(limit).read_to_end(&mut bytes).ok()?;
    Some((bytes, size))
}

/// The sessions directory for the given environment: `sessions` in the
/// data folder that [`Places`](crate::places::Places) resolves.
pub(super) fn locate(var: &dyn Fn(&str) -> Option<OsString>) -> io::Result<PathBuf> {
    crate::places::Places::from_lookup(var)?
        .data
        .map(|data| data.join(axio_protocol::folder::SESSIONS))
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("no data directory was found; set {DIR_VARIABLE} to an absolute path"),
            )
        })
}
