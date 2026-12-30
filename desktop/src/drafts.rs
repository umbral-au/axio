// Recovery is a lease for one project and window. Chat organization uses
// a separate opt-in and lease. Nothing here can run an agent or save a project file.
use crate::project::{self, Buffer, Conflict, Project};
use crate::secrets::{credentials, known_secret, opaque, tokens};
pub(crate) use crate::secrets::{readable, sensitive, sensitive_name, sensitive_path};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
#[cfg(windows)]
mod windows;
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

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
use layout::Layout;
pub use layout::Panes;
#[cfg(test)]
mod tests;

const TTL: u64 = 7 * 24 * 3600;
pub(crate) const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_DISK: u64 = 26 * 1024 * 1024;
pub(crate) const MAX_COUNT: usize = 128;

pub(super) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// What a file in Axio's folder says once it is opened again, or the bytes
/// themselves if nothing sealed them.
#[cfg(all(windows, feature = "window-trial"))]
pub fn unsealed(raw: Vec<u8>) -> Vec<u8> {
    windows::protect(raw.clone(), false).unwrap_or(raw)
}

pub fn fingerprint(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    use std::fmt::Write;
    let mut out = String::with_capacity(64);
    for b in Sha256::digest(bytes) {
        write!(out, "{b:02x}").unwrap();
    }
    out
}

fn session_key(key: &str) -> bool {
    key.len() == 64 && key.bytes().all(|c| c.is_ascii_hexdigit())
}

fn reject() -> io::Error {
    io::Error::other("Cannot use this recovery folder or its contents.")
}

pub(super) fn data_dir() -> io::Result<PathBuf> {
    let from_env = |s: &str| {
        std::env::var_os(s)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    if let Some(path) = from_env("AXIO_DIR") {
        return path.is_absolute().then_some(path).ok_or_else(reject);
    }
    #[cfg(windows)]
    {
        Ok(from_env("LOCALAPPDATA")
            .filter(|v| v.is_absolute())
            .ok_or_else(reject)?
            .join("axio"))
    }
    #[cfg(unix)]
    {
        Ok(from_env("XDG_DATA_HOME")
            .filter(|p| p.is_absolute())
            .or_else(|| {
                from_env("HOME")
                    .filter(|p| p.is_absolute())
                    .map(|p| p.join(".local/share"))
            })
            .ok_or_else(reject)?
            .join("axio"))
    }
}

#[cfg(windows)]
pub(super) fn private(meta: &fs::Metadata, _mask: u32) -> bool {
    crate::disk::plain(meta)
}
#[cfg(unix)]
pub(super) fn private(meta: &fs::Metadata, mask: u32) -> bool {
    meta.uid() == unsafe { libc::geteuid() } && meta.mode() & mask == 0
}

// Copies never go inside the project they describe.
fn apart(data: &Path, root: &Path) -> io::Result<()> {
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
struct Location(&'static str, &'static str);
const DRAFT_FILE: Location = Location("desktop/drafts", "drafts.json");
const CHAT_FILE: Location = Location("desktop/chats", "chats.json");

impl Location {
    fn path(self, data: &Path, root: &Path) -> PathBuf {
        data.join(self.0)
            .join(fingerprint(root.as_os_str().as_encoded_bytes()))
            .join(self.1)
    }
    fn available(self, data: &Path, root: &Path) -> bool {
        let path = self.path(data, root);
        path.symlink_metadata().is_ok() || path.with_file_name("pending").symlink_metadata().is_ok()
    }
}

pub(super) fn data_root() -> Option<PathBuf> {
    data_dir()
        .ok()
        .map(|path| path.canonicalize().unwrap_or(path))
}

#[derive(Clone, PartialEq)]
struct Draft {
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
struct Excluded {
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

#[derive(PartialEq)]
struct Version {
    dev: u64,
    inode: u64,
    modified: SystemTime,
    size: u64,
}
impl Version {
    fn read(path: &Path, meta: &fs::Metadata) -> io::Result<Self> {
        if !safe_file(path, meta) {
            return Err(reject());
        }
        #[cfg(unix)]
        let (dev, inode) = (meta.dev(), meta.ino());
        #[cfg(windows)]
        let (dev, inode, _) = crate::disk::info(&crate::disk::read(path)?)?;
        Ok(Self {
            dev,
            inode,
            modified: meta.modified()?,
            size: meta.len(),
        })
    }
}

struct Store {
    version: Option<Version>,
    layout: Option<(Layout, u64)>,
    expired_layout: Option<Layout>,
    layout_enabled: bool,
    latest_batch: u64,
    path: PathBuf,
    directory: File,
    #[cfg(windows)]
    _lease: File,
    entries: BTreeMap<String, (Draft, u64)>,
    // A still-open draft must not come back to life on the tick after expiry.
    expired: BTreeMap<String, String>,
    excluded: Excluded,
    closed: bool,
}

#[cfg(unix)]
impl Drop for Store {
    fn drop(&mut self) {
        // A concurrently starting child can keep a duplicate until exec.
        // Release our flock now so an immediate reopen can take the lease.
        let _ = self.directory.unlock();
    }
}

impl Store {
    fn available(data: &Path, root: &Path) -> bool {
        DRAFT_FILE.available(data, root)
    }

    fn lock(data: &Path, root: &Path) -> io::Result<Self> {
        Self::lock_at(data, root, DRAFT_FILE)
    }

    fn lock_at(data: &Path, root: &Path, location: Location) -> io::Result<Self> {
        let mut dir = location.path(data, root);
        dir.pop();
        Self::acquire(data, Some(root), location, dir)
    }

    fn acquire(
        data: &Path,
        root: Option<&Path>,
        location: Location,
        dir: PathBuf,
    ) -> io::Result<Self> {
        if !data.is_absolute()
            || root.is_some_and(|r| !r.is_absolute())
            || data
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err(reject());
        }
        if let Some(root) = root {
            apart(data, root)?;
        }
        for p in [data, &data.join("desktop"), &data.join(location.0), &dir] {
            if !p.try_exists()? {
                let mut b = fs::DirBuilder::new();
                #[cfg(unix)]
                b.mode(0o700);
                b.recursive(p == data).create(p)?;
            }
            let meta = p.symlink_metadata()?;
            let canonical = p.canonicalize()?;
            if !meta.is_dir()
                || !private(&meta, if p == data { 0o022 } else { 0o077 })
                || root.is_some_and(|r| canonical.starts_with(r))
            {
                return Err(reject());
            }
        }
        #[cfg(windows)]
        let (lock, lease) = windows::lock(&dir)?;
        #[cfg(unix)]
        let lock = File::open(&dir)?;
        #[cfg(unix)]
        lock.try_lock()
            .map_err(|_| io::Error::other("Another window is using these drafts."))?;
        let path = dir.canonicalize()?.join(location.1);
        let store = Self {
            path,
            directory: lock,
            #[cfg(windows)]
            _lease: lease,
            version: None,
            layout: None,
            expired_layout: None,
            layout_enabled: false,
            latest_batch: 0,
            entries: BTreeMap::new(),
            expired: BTreeMap::new(),
            excluded: Excluded::default(),
            closed: false,
        };
        store.remove("pending")?;
        Ok(store)
    }

    fn document(&mut self, cap: u64) -> io::Result<Option<Value>> {
        let doc = self.contents(cap)?;
        if let Some(doc) = &doc
            && (doc["version"] != 1 || doc["project"] != self.id())
        {
            return Err(reject());
        }
        Ok(doc)
    }

    // The same from any version of Axio.
    fn contents(&mut self, cap: u64) -> io::Result<Option<Value>> {
        let file = match crate::disk::read(&self.path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            result => result?,
        };
        let meta = file.metadata()?;
        if !safe_file(&self.path, &meta) || meta.len() > cap {
            return Err(reject());
        }
        self.version = Some(Version::read(&self.path, &meta)?);
        let mut raw = Vec::with_capacity(meta.len() as usize);
        file.take(cap + 1).read_to_end(&mut raw)?;
        if raw.len() as u64 != meta.len() {
            return Err(reject());
        }
        #[cfg(windows)]
        let raw = windows::protect(raw, false)?;
        Ok(Some(serde_json::from_slice(&raw)?))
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
    fn id(&self) -> &str {
        self.path
            .parent()
            .unwrap()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
    }

    fn sync_directory(&self) -> io::Result<()> {
        #[cfg(unix)]
        {
            self.directory.sync_all()
        }
        #[cfg(windows)]
        {
            self.validate()
        }
    }
    fn validate(&self) -> io::Result<()> {
        let dir = self.path.parent().unwrap();
        let meta = dir.symlink_metadata()?;
        #[cfg(unix)]
        let same = {
            let lock = self.directory.metadata()?;
            meta.ino() == lock.ino() && meta.dev() == lock.dev()
        };
        #[cfg(windows)]
        let same =
            crate::disk::info(&self.directory)? == crate::disk::info(&crate::disk::read(dir)?)?;
        if self.closed
            || !meta.is_dir()
            || !private(&meta, 0o077)
            || !same
            || dir.canonicalize()? != dir
        {
            return Err(reject());
        }
        Ok(())
    }
    fn remove(&self, name: &str) -> io::Result<()> {
        self.validate()?;
        let path = self.path.with_file_name(name);
        match path.symlink_metadata() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Ok(meta) if safe_file(&path, &meta) => {
                fs::remove_file(path)?;
                self.sync_directory()
            }
            _ => Err(reject()),
        }
    }
    fn preflight_erase(&self) -> io::Result<()> {
        self.validate()?;
        match self.path.symlink_metadata() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Ok(m) if safe_file(&self.path, &m) => Ok(()),
            _ => Err(reject()),
        }
    }
    fn erase(&mut self) -> io::Result<()> {
        self.remove(
            self.path
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or_else(reject)?,
        )?;
        self.closed = true;
        self.entries.clear();
        Ok(())
    }
    fn unchanged(&self) -> io::Result<()> {
        self.validate()?;
        let disk = match self.path.symlink_metadata() {
            Ok(m) => Some(Version::read(&self.path, &m)?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            _ => return Err(reject()),
        };
        if self.version != disk {
            return Err(reject());
        }
        Ok(())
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
    fn replace(&self, doc: &Value, cap: u64) -> io::Result<Option<Version>> {
        self.unchanged()?;
        let bytes = serde_json::to_vec(doc)?;
        #[cfg(windows)]
        let bytes = windows::protect(bytes, true)?;
        if bytes.len() as u64 > cap {
            return Err(reject());
        }
        let temp = self.path.with_file_name("pending");
        let mut out = crate::disk::create(&temp)?;
        let result = (|| {
            out.write_all(&bytes)?;
            out.sync_all()?;
            self.unchanged()?;
            fs::rename(&temp, &self.path)?;
            self.sync_directory()?;
            Ok(Some(Version::read(&self.path, &out.metadata()?)?))
        })();
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result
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
