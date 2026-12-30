// Recovery is a lease for one project and window. Chat organization uses
// a separate opt-in and lease. Nothing here can run an agent or save a project file.
use crate::places::reject;
pub(crate) use crate::places::{data_dir, data_root};
use crate::project::{self, Buffer, Conflict, Project};
#[cfg(all(test, windows))]
use crate::storage::windows;
use crate::storage::{Location, Store, TTL, Version, apart, session_key};
pub(crate) use crate::storage::{now, private};
pub(crate) use axio_files::digest::fingerprint;
use axio_files::secrets::{credentials, known_secret, opaque, tokens};
pub(crate) use axio_files::secrets::{readable, sensitive, sensitive_name, sensitive_path};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::io;
#[cfg(all(test, unix))]
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

mod chats;
pub use chats::Organization;
mod controls;
pub mod dictionary;
mod forget;
mod last_choice;
mod layout;
pub mod notifications;
mod place;
mod preferences;
pub use place::{Keep, Left, Place, Row};
mod queues;
pub use queues::Queues;
pub mod recent;
pub mod setup;
pub mod speech;
pub mod unfinished;
pub(crate) use layout::Layout;
pub use layout::Panes;
#[cfg(test)]
mod order;
#[cfg(test)]
mod sealed;
#[cfg(test)]
mod tests;

pub(crate) const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_DISK: u64 = 26 * 1024 * 1024;
pub(crate) const MAX_COUNT: usize = 128;

/// What a file in Axio's folder says once it is opened again, or the bytes
/// themselves if nothing sealed them.
#[cfg(all(windows, feature = "window-trial"))]
pub fn unsealed(raw: Vec<u8>) -> Vec<u8> {
    crate::storage::windows::protect(raw.clone(), false).unwrap_or(raw)
}

const DRAFT_FILE: Location = Location("desktop/drafts", "drafts.json");
const CHAT_FILE: Location = Location("desktop/chats", "chats.json");

#[derive(Clone, PartialEq)]
pub(crate) struct Draft {
    text: String,
    base: Option<String>,
    // Set on the prompt of the selected chat once the user has chosen to
    // return to their place. Names its saved session, or none with "".
    shown: Option<String>,
}
impl Draft {
    fn valid(&self, key: &str) -> bool {
        if self
            .shown
            .as_deref()
            .is_some_and(|s| !key.starts_with("p:") || !(s.is_empty() || session_key(s)))
        {
            return false;
        }
        match &self.base {
            None => {
                key.strip_prefix("p:")
                    .and_then(|n| n.parse::<usize>().ok())
                    .is_some()
                    && !self.text.is_empty()
                    && self.text.len() <= 65536
            }
            Some(base) => {
                key.strip_prefix("f:").is_some_and(|name| {
                    name.len() <= 4096
                        && project::visible(Path::new(name))
                        && project::relative_name(Path::new(name)) == name
                }) && self.text.len() <= 1024 * 1024
                    && base.len() == 64
                    && base.bytes().all(|b| b.is_ascii_hexdigit())
            }
        }
    }
}

// Drafts left out of a save. Names that look sensitive are only counted.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct Excluded {
    named: Vec<String>,
    unnamed: usize,
}
impl Excluded {
    fn add(&mut self, key: &str, reason: &str) {
        match key.strip_prefix("f:") {
            Some(name) if !layout::allowed(name) => self.unnamed += 1,
            name => {
                let name = name.unwrap_or("an unsent prompt");
                self.named.push(format!("{name} ({reason})"));
            }
        }
    }
    fn count(&self) -> usize {
        self.named.len() + self.unnamed
    }
    fn message(&self) -> String {
        let mut parts: Vec<_> = self.named.iter().take(3).cloned().collect();
        let more = self.count() - parts.len();
        if more > 0 {
            parts.push(format!("{more} more"));
        }
        format!(
            "Recovery skipped {}. Save a copy if needed.",
            parts.join(", ")
        )
    }
}

#[derive(Default, PartialEq)]
struct Batch {
    sequence: u64,
    edits: BTreeMap<String, Draft>,
    excluded: Excluded,
    layout: Option<Layout>,
}
impl Batch {
    fn collect(project: &Project) -> Self {
        // Order snapshots at capture time. A scheduled worker can acquire
        // the store lock after a newer, synchronous save in the UI.
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let mut batch = Self {
            sequence: NEXT.fetch_add(1, Ordering::Relaxed),
            layout: Layout::collect(project),
            ..Self::default()
        };
        let mut budget = MAX_BYTES;
        let mut add = |key: String, text: &str, base: Option<String>, shown: Option<String>| {
            if text.len() > budget || batch.edits.len() >= MAX_COUNT {
                batch.excluded.add(&key, "over the project limit");
                return;
            }
            let draft = Draft {
                text: text.to_owned(),
                base,
                shown,
            };
            if !draft.valid(&key) {
                batch.excluded.add(&key, "too large");
                return;
            }
            budget -= text.len();
            batch.edits.insert(key, draft);
        };
        for (i, chat) in project.work.chats.iter().enumerate() {
            // Prompt slots follow moved text. Pending turns stay with their chat.
            let owner = project.prompt_order.get(i).copied().unwrap_or(i);
            let note = &project.work.chats[owner].note;
            if !note.is_empty() {
                let shown = (project.keep.is_some() && owner == project.selected)
                    .then(|| project.chat_key().unwrap_or_default());
                add(format!("p:{i}"), note, None, shown);
            }
            if let Some(text) = chat.agent.pending_prompt()
                && text != chat.note
            {
                // Keep a stable, separate prompt slot while the engine has
                // no session. A real chat index cannot reach the upper half
                // of usize. Restore still opens each copy as an unsent draft.
                add(format!("p:{}", usize::MAX - i), text, None, None);
            }
        }
        for (name, b) in &project.buffers {
            if b.dirty() {
                add(
                    format!("f:{name}"),
                    &b.text,
                    Some(
                        b.recovered_base
                            .clone()
                            .unwrap_or_else(|| fingerprint(b.original.as_bytes())),
                    ),
                    None,
                );
            }
        }
        batch
    }
}

pub struct Recovery {
    store: Arc<Mutex<Store>>,
    pub label: &'static str,
    excluded: Excluded,
    // Copies started for every open project, not by a choice for this one.
    shared: bool,
}

impl Store {
    fn available(data: &Path, root: &Path) -> bool {
        DRAFT_FILE.available(data, root)
    }

    fn lock(data: &Path, root: &Path) -> io::Result<Self> {
        Self::lock_at(data, root, DRAFT_FILE)
    }

    fn open(data: &Path, root: &Path, now: u64) -> io::Result<Self> {
        let mut s = Self::lock(data, root)?;
        let Some(doc) = s.document(MAX_DISK)? else {
            return Ok(s);
        };
        let rows = doc["edits"].as_object().ok_or_else(reject)?;
        if rows.len() > MAX_COUNT {
            return Err(reject());
        }
        let mut total = 0;
        for (key, row) in rows {
            let text = row["text"].as_str().ok_or_else(reject)?.to_owned();
            total += text.len();
            let time = row["changed"].as_u64().ok_or_else(reject)?;
            let base = if row["base"].is_null() {
                None
            } else {
                Some(row["base"].as_str().ok_or_else(reject)?.to_owned())
            };
            let shown = match &row["shown"] {
                Value::Null => None,
                value => Some(value.as_str().ok_or_else(reject)?.to_owned()),
            };
            let edit = Draft { text, base, shown };
            if !edit.valid(key) || total > MAX_BYTES || time > now {
                return Err(reject());
            }
            if now - time < TTL && !sensitive(key, &edit.text) {
                s.entries.insert(key.clone(), (edit, time));
            }
        }
        s.layout = Layout::read(&doc["layout"], now);
        let drafts_only = doc["drafts_only"]
            .as_u64()
            .is_some_and(|t| t <= now && now - t < TTL);
        if rows.len() != s.entries.len()
            || (s.layout.is_none()
                && ((rows.is_empty() && !drafts_only) || !doc["layout"].is_null()))
        {
            s.version = s.write(&s.entries, s.layout.as_ref())?;
        }
        Ok(s)
    }

    fn write(
        &self,
        entries: &BTreeMap<String, (Draft, u64)>,
        layout: Option<&(Layout, u64)>,
    ) -> io::Result<Option<Version>> {
        self.unchanged()?;
        if entries.is_empty() && layout.is_none() {
            if self.version.is_some() {
                fs::remove_file(&self.path)?;
                self.sync_directory()?;
            }
            return Ok(None);
        }
        let edits: serde_json::Map<_, _> = entries
            .iter()
            .map(|(k, (d, t))| {
                let mut row = json!({"changed":t,"text":d.text,"base":d.base});
                if let Some(shown) = &d.shown {
                    row["shown"] = json!(shown);
                }
                (k.clone(), row)
            })
            .collect();
        let mut doc = json!({"version":1,"project":self.id(),"edits":edits});
        if let Some((state, time)) = layout {
            doc["layout"] = json!({"state":state.json(),"changed":time});
        }
        self.replace(&doc, MAX_DISK)
    }

    #[cfg(test)]
    fn save(&mut self, p: &Project, now: u64) -> io::Result<usize> {
        self.update(Batch::collect(p), now)
    }
    // A worker may hold a snapshot from before a change to the user's consent.
    fn accepts(&self, batch: &Batch) -> bool {
        !self.closed
            && batch.sequence > self.latest_batch
            && self.layout_enabled == batch.layout.is_some()
    }
    fn update(&mut self, batch: Batch, now: u64) -> io::Result<usize> {
        if batch.sequence <= self.latest_batch {
            return Err(reject());
        }
        self.latest_batch = batch.sequence;
        self.unchanged()?;
        let mut excluded = batch.excluded;
        let mut entries = BTreeMap::new();
        self.expired.retain(|k, _| batch.edits.contains_key(k));
        for (key, edit) in batch.edits {
            let prior = self
                .entries
                .get(&key)
                .filter(|(old, _)| old.text == edit.text && old.base == edit.base);
            let time = prior.map_or(now, |(_, t)| *t);
            if now.saturating_sub(time) >= TTL
                || self
                    .expired
                    .get(&key)
                    .is_some_and(|f| *f == fingerprint(edit.text.as_bytes()))
            {
                excluded.add(&key, "expired");
                self.expired.insert(key, fingerprint(edit.text.as_bytes()));
            } else if prior.is_none() && sensitive(&key, &edit.text) {
                excluded.add(&key, "may contain a secret");
            } else {
                self.expired.remove(&key);
                entries.insert(key, (edit, time));
            }
        }
        let layout = batch.layout.and_then(|state| {
            let time = self
                .layout
                .as_ref()
                .filter(|(old, _)| *old == state)
                .map_or(now, |(_, t)| *t);
            if now.saturating_sub(time) >= TTL || self.expired_layout.as_ref() == Some(&state) {
                self.expired_layout = Some(state);
                None
            } else {
                self.expired_layout = None;
                Some((state, time))
            }
        });
        if entries != self.entries || layout != self.layout {
            self.version = self.write(&entries, layout.as_ref())?;
            self.layout = layout;
            self.entries = entries;
        }
        self.excluded = excluded;
        Ok(self.excluded.count())
    }
    fn restore(&mut self, p: &mut Project) -> io::Result<usize> {
        let mut blocked = fingerprint(p.root.as_os_str().as_encoded_bytes()) != self.id();
        for name in self.entries.keys().filter_map(|k| k.strip_prefix("f:")) {
            if let Some(b) = p.buffers.get_mut(name) {
                // An unmodified buffer can hold the last copy of a missing file.
                b.observe_disk(
                    project::regular(&p.root, name).and_then(|path| project::read_text(&path)),
                );
                blocked |= b.dirty() || b.conflict == Some(Conflict::Unavailable);
            }
        }
        if blocked {
            return Err(io::Error::other(
                "Save conflicting edits before recovering this project.",
            ));
        }
        let mut chats = Vec::new();
        for (key, (edit, _)) in &self.entries {
            if let Some(name) = key.strip_prefix("f:") {
                if !p.tabs.iter().any(|n| n == name) {
                    p.tabs.push(name.into());
                }
                p.closed.retain(|tab| tab.path != name);
                p.buffers.insert(
                    name.into(),
                    Buffer {
                        keep_history: false,
                        original: String::new(),
                        recovered_base: edit.base.clone(),
                        text: edit.text.clone(),
                        conflict: None,
                    },
                );
                p.active = Some(name.into());
                p.check_disk();
                // The app can stop after a save but before the next check. The
                // stale base would then refuse every later save of this file.
                if let Some(b) = p.buffers.get_mut(name)
                    && matches!(&b.conflict, Some(Conflict::Changed(disk)) if *disk == b.text)
                {
                    b.original.clone_from(&b.text);
                    b.recovered_base = None;
                    b.conflict = None;
                }
                p.dock = Some(project::Dock::Editor);
                p.review = false;
            } else {
                chats.push(key.clone());
            }
        }
        chats.sort_by_key(|k| k[2..].parse::<usize>().unwrap());
        let records: Vec<_> = chats
            .iter()
            .map(|k| self.entries.remove(k).unwrap())
            .collect();
        let mut shown = None;
        for (edit, time) in records {
            p.new_chat();
            if let Some(key) = &edit.shown {
                shown = Some(p.selected);
                p.returning = shown.zip(Some(key.clone()));
            }
            let chat = p.chat_mut();
            chat.note = edit.text.clone();
            chat.cursor = chat.note.encode_utf16().count();
            chat.title = format!("Recovered · {}", chat.label());
            self.entries
                .insert(format!("p:{}", p.selected), (edit, time));
        }
        if let Some(shown) = shown {
            p.choose_chat(shown);
        }
        Ok(self.entries.len())
    }
}
