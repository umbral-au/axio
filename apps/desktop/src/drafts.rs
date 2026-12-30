// Recovery is a lease for one project and window. Chat organization uses
// a separate opt-in and lease. Nothing here can run an agent or save a project file.
use crate::places::reject;
pub(crate) use crate::places::{data_dir, data_root};
use crate::project::{self, Buffer, Conflict, Project};
#[cfg(test)]
use crate::storage::Location;
#[cfg(all(test, windows))]
use crate::storage::windows;
use crate::storage::{
    Batch, CHAT_FILE, DRAFT_FILE, Draft, Excluded, MAX_DISK, Store, TTL, apart, session_key,
};
pub(crate) use crate::storage::{
    Keep, Layout, Left, MAX_BYTES, MAX_COUNT, Panes, Place, Row, dictionary, notifications, now,
    private, setup, speech, unfinished,
};
pub(crate) use axio_files::digest::fingerprint;
pub(crate) use axio_files::secrets::{readable, sensitive, sensitive_name, sensitive_path};
#[cfg(test)]
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::io;
#[cfg(all(test, unix))]
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::{Arc, Mutex};

mod chats;
pub(crate) use chats::Organization;
mod capture;
mod closing;
mod controls;
mod delete_chat;
mod forget;
mod panes;
mod place;
mod queues;
pub use queues::Queues;
#[cfg(test)]
mod order;
pub mod recent;
mod recovery;
mod reopening;
mod restore;
#[cfg(test)]
mod sealed;
#[cfg(test)]
pub(crate) mod tests;

/// What a file in Axio's folder says once it is opened again, or the bytes
/// themselves if nothing sealed them.
#[cfg(all(windows, feature = "window-trial"))]
pub fn unsealed(raw: Vec<u8>) -> Vec<u8> {
    crate::storage::windows::protect(raw.clone(), false).unwrap_or(raw)
}

pub struct Recovery {
    store: Arc<Mutex<Store>>,
    pub label: &'static str,
    excluded: Excluded,
    // Copies started for every open project, not by a choice for this one.
    shared: bool,
}
