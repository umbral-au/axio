//! One choice that lets the next launch open where this window stopped. Only
//! the list of open projects lives here. Drafts and layouts stay in the draft
//! store, under its own lease, limits and expiry.
use super::*;
use crate::storage::place::{CHATS, DAY, LIMIT};

// Long enough to be away for a weekend.
const SOON: u64 = 4 * DAY;

// The open chats, and those from the last window that nobody opened since.
fn chats(p: &Project, now: u64) -> Vec<Left> {
    let open: Vec<_> = p
        .work
        .chats
        .iter()
        .filter_map(|c| Left::of(c, now))
        .collect();
    let mut all: Vec<_> = p.left.clone();
    all.retain(|left| !open.iter().any(|c| c.key == left.key));
    all.extend(open);
    all.drain(..all.len().saturating_sub(CHATS));
    all
}

/// Whether the next window opens no more projects than these.
pub(super) fn full(projects: &[Project]) -> bool {
    let kept = |p: &&Project| p.absent.is_some() || p.keep.is_some();
    projects.iter().filter(kept).count() >= LIMIT
}

pub(super) fn rows(projects: &[Project], index: usize, now: u64) -> Vec<Row> {
    let mut rows: Vec<_> = projects
        .iter()
        .enumerate()
        .filter_map(|(i, p)| match (&p.absent, p.keep) {
            (Some(row), _) => Some(Row {
                shown: row.shown && index == 0,
                ..row.clone()
            }),
            (None, Some(keep)) => Some(Row {
                path: p.root.clone(),
                chat: p.chat_key(),
                chats: chats(p, now),
                keep,
                shown: i == index,
                time: now,
            }),
            _ => None,
        })
        .collect();
    rows.truncate(LIMIT);
    rows
}

pub(super) type Found = (crate::project::Files, Option<crate::group::Linked>);

// Runs on its own thread, because a dead network share can block a read for
// minutes. Reading the kept files here first means the window later finds
// them in the system's cache, or never opens a folder that is too slow.
pub(super) fn probe(data: &Path, root: &Path) -> io::Result<Found> {
    if root.canonicalize()? != root {
        return Err(reject());
    }
    let files = Project::list(root)?;
    let mut names = Vec::new();
    if Store::available(data, root)
        && let Ok(store) = Store::open(data, root, now())
    {
        names.extend(
            store
                .entries
                .keys()
                .filter_map(|k| k.strip_prefix("f:"))
                .map(str::to_owned),
        );
        names.extend(
            store
                .layout
                .iter()
                .flat_map(|(state, _)| state.names().cloned()),
        );
    }
    for name in names {
        let _ = project::regular(root, &name).and_then(|path| project::read_text(&path));
    }
    Ok((files, crate::group::Linked::read(root)))
}

// Copies of projects that aren't open have no path here, only a folder named
// by a hash. A copy that another window holds stays and is reported.
pub(super) fn erase_copies(data: &Path) -> io::Result<()> {
    let folder = data.join(DRAFT_FILE.0);
    let list = match fs::read_dir(&folder) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        list => list?,
    };
    let mut result = Ok(());
    for item in list {
        let item = item?;
        let dir = item.path();
        let kept = |name| dir.join(name).symlink_metadata().is_ok();
        if item.file_name().to_str().is_some_and(session_key)
            && (kept(DRAFT_FILE.1) || kept("pending"))
            && let Err(e) =
                Store::acquire(data, None, DRAFT_FILE, dir.clone()).and_then(|mut s| s.erase())
        {
            result = Err(e);
        }
    }
    result
}

impl Project {
    pub(super) fn keep_only(&mut self, keep: Keep) {
        self.keep = self.keep.map(|_| keep);
    }

    // Whether a copy could expire before the person comes back to it.
    pub fn expires_soon(&self) -> bool {
        let now = now();
        let soon = |time: u64| now.saturating_sub(time) >= TTL - SOON;
        let mut queues = self.work.chats.iter().map(|c| &c.follow_ups);
        let store = self.drafts.as_ref().and_then(|d| d.store.lock().ok());
        queues.any(|items| items.iter().any(|i| soon(i.queued)))
            || store.is_some_and(|s| s.entries.values().any(|(_, time)| soon(*time)))
    }

    pub(super) fn chat_key(&self) -> Option<String> {
        let session = self.chat().agent.session.as_ref();
        session.map(|id| fingerprint(id.as_bytes())).or_else(|| {
            self.returning
                .as_ref()
                .filter(|(chat, key)| *chat == self.selected && !key.is_empty())
                .map(|(_, key)| key.clone())
        })
    }
}

impl Project {
    /// The saved chat to load, from the draft kept with it or from the list.
    pub(super) fn left_in(&mut self, row: Option<Row>) -> Option<String> {
        if let Some(row) = row.filter(|_| self.returning.is_none()) {
            // The selected chat had no draft. Others may have. A prompt
            // written here before the saved chat loads goes with it.
            self.selected = 0;
            self.returning = row.chat.map(|key| (0, key));
        }
        let (_, key) = self.returning.clone()?;
        Some(key).filter(|key| !key.is_empty())
    }
}

impl Place {
    /// Whether projects from the last launch are still being opened.
    pub fn reopening(&self) -> bool {
        self.restoring
    }
}

#[cfg(test)]
mod tests;
