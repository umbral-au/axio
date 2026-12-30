//! Unsent prompts and unsaved edits of one project, with the layout beside them. What
//! goes in comes as a finished batch.
use super::*;
use axio_files::secrets::sensitive;
use std::collections::BTreeMap;

pub(crate) const MAX_BYTES: usize = 4 * 1024 * 1024;

pub(crate) const MAX_DISK: u64 = 26 * 1024 * 1024;

pub(crate) const MAX_COUNT: usize = 128;

pub(crate) const DRAFT_FILE: Location = Location("desktop/drafts", "drafts.json");

#[derive(Clone, PartialEq)]
pub(crate) struct Draft {
    pub(crate) text: String,
    pub(crate) base: Option<String>,
    // Set on the prompt of the selected chat once the user has chosen to
    // return to their place. Names its saved session, or none with "".
    pub(crate) shown: Option<String>,
}

impl Draft {
    pub(crate) fn valid(&self, key: &str) -> bool {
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
    pub(crate) fn add(&mut self, key: &str, reason: &str) {
        match key.strip_prefix("f:") {
            Some(name) if !layout::allowed(name) => self.unnamed += 1,
            name => {
                let name = name.unwrap_or("an unsent prompt");
                self.named.push(format!("{name} ({reason})"));
            }
        }
    }
    pub(crate) fn count(&self) -> usize {
        self.named.len() + self.unnamed
    }
    pub(crate) fn message(&self) -> String {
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
pub(crate) struct Batch {
    pub(crate) sequence: u64,
    pub(crate) edits: BTreeMap<String, Draft>,
    pub(crate) excluded: Excluded,
    pub(crate) layout: Option<Layout>,
}

impl Store {
    pub(crate) fn available(data: &Path, root: &Path) -> bool {
        DRAFT_FILE.available(data, root)
    }

    pub(crate) fn lock(data: &Path, root: &Path) -> io::Result<Self> {
        Self::lock_at(data, root, DRAFT_FILE)
    }

    pub(crate) fn open(data: &Path, root: &Path, now: u64) -> io::Result<Self> {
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

    pub(crate) fn write(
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

    // A worker may hold a snapshot from before a change to the user's consent.
    pub(crate) fn accepts(&self, batch: &Batch) -> bool {
        !self.closed
            && batch.sequence > self.latest_batch
            && self.layout_enabled == batch.layout.is_some()
    }
    pub(crate) fn update(&mut self, batch: Batch, now: u64) -> io::Result<usize> {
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
}
