//! What the app keeps in Axio's data folder. Here is where each file lies and who may
//! open it.
use crate::places::{data_dir, reject};
use crate::project;
use axio_files::digest::fingerprint;
use axio_files::secrets::{credentials, known_secret, opaque, readable, sensitive_name, tokens};
use serde_json::{Value, json};
use std::fs;
use std::io;
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub(crate) mod chats;
pub(crate) mod dictionary;
mod drafts;
pub(crate) mod last_choice;
pub(crate) mod layout;
pub(crate) mod notifications;
pub(crate) mod place;
pub(crate) mod preferences;
pub(crate) mod queues;
pub(crate) mod recent;
pub(crate) mod setup;
pub(crate) mod speech;
mod store;
#[cfg(test)]
pub(crate) mod tests;
pub(crate) mod unfinished;
#[cfg(windows)]
pub(crate) mod windows;
pub(crate) use chats::CHAT_FILE;
pub(crate) use drafts::{Batch, DRAFT_FILE, Draft, Excluded, MAX_BYTES, MAX_COUNT, MAX_DISK};
pub(crate) use layout::{Layout, Panes};
pub(crate) use place::{Keep, Left, Place, Row};
pub(crate) use store::{Store, Version, damaged};

pub(crate) const TTL: u64 = 7 * 24 * 3600;

pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub(crate) fn session_key(key: &str) -> bool {
    key.len() == 64 && key.bytes().all(|c| c.is_ascii_hexdigit())
}

#[cfg(windows)]
pub(crate) fn private(meta: &fs::Metadata, _mask: u32) -> bool {
    crate::disk::plain(meta)
}

#[cfg(unix)]
pub(crate) fn private(meta: &fs::Metadata, mask: u32) -> bool {
    meta.uid() == unsafe { libc::geteuid() } && meta.mode() & mask == 0
}

// Copies never go inside the project they describe.
pub(crate) fn apart(data: &Path, root: &Path) -> io::Result<()> {
    let nearest = data
        .ancestors()
        .find(|p| p.symlink_metadata().is_ok())
        .ok_or_else(reject)?;
    let resolved = nearest
        .canonicalize()?
        .join(data.strip_prefix(nearest).map_err(|_| reject())?);
    if resolved.starts_with(root) || root.starts_with(resolved.join("desktop")) {
        return Err(reject());
    }
    Ok(())
}

fn safe_file(path: &Path, meta: &fs::Metadata) -> bool {
    crate::disk::single(path, meta) && private(meta, 0o077)
}

#[derive(Clone, Copy)]
pub(crate) struct Location(pub(crate) &'static str, pub(crate) &'static str);

impl Location {
    pub(crate) fn path(self, data: &Path, root: &Path) -> PathBuf {
        data.join(self.0)
            .join(fingerprint(root.as_os_str().as_encoded_bytes()))
            .join(self.1)
    }
    pub(crate) fn available(self, data: &Path, root: &Path) -> bool {
        let path = self.path(data, root);
        path.symlink_metadata().is_ok() || path.with_file_name("pending").symlink_metadata().is_ok()
    }
}
