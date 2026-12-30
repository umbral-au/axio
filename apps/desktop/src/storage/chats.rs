//! The names, pins and archive choices of one project's chats. Session logs and generated
//! chat labels never enter this file.
use super::*;
use axio_files::secrets::sensitive;
use std::collections::{BTreeMap, HashSet};

pub(crate) const CHAT_FILE: Location = Location("desktop/chats", "chats.json");

const CAP: usize = 1024;

// A row takes at most about 470 bytes.
const LIMIT: u64 = 512 * 1024;

#[derive(Clone, Default)]
pub(crate) struct Preference {
    pub(crate) pinned: bool,
    pub(crate) archived: bool,
    pub(crate) title: String,
    pub(crate) changed: u64,
}

impl Preference {
    fn read(row: &Value, now: u64) -> io::Result<Self> {
        let title = row["title"].as_str().ok_or_else(reject)?;
        let changed = row["changed"].as_u64().ok_or_else(reject)?;
        if !valid_title(title) || row.as_object().is_none_or(|o| o.len() != 4) {
            return Err(reject());
        }
        Ok(Self {
            title: title.into(),
            pinned: row["pinned"].as_bool().ok_or_else(reject)?,
            archived: row["archived"].as_bool().ok_or_else(reject)?,
            // The clock can move back, so a later time counts as now.
            changed: changed.min(now),
        })
    }
}

pub(crate) fn valid_title(title: &str) -> bool {
    title == title.trim()
        && title.chars().count() <= 80
        && !title
            .chars()
            .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
        && !sensitive("", title)
}

pub(crate) type Preferences = BTreeMap<String, Preference>;

pub struct Organization {
    pub(crate) store: Store,
    pub(crate) rows: Preferences,
    // Chats that the engine did not find when it was last asked for them.
    pub(crate) missing: HashSet<String>,
}

impl Organization {
    pub(crate) fn save(&mut self, rows: Preferences, time: u64) -> io::Result<()> {
        if rows.len() > CAP {
            return Err(reject());
        }
        // Older versions refuse a choice that is later than this.
        let updated = rows.values().map(|row| row.changed).fold(time, u64::max);
        let chats: serde_json::Map<_, _> = rows
            .iter()
            .map(|(key, row)| {
                (
                    key.clone(),
                    json!({
                        "pinned":row.pinned,"archived":row.archived,
                        "title":row.title,"changed":row.changed,
                    }),
                )
            })
            .collect();
        let doc = json!({"version":1,"project":self.store.id(),"updated":updated,"chats":chats});
        self.store.version = self.store.replace(&doc, LIMIT)?;
        self.rows = rows;
        Ok(())
    }

    // A missing chat gives up its place first, then one that is only archived.
    // Names and pins of the other chats are never dropped.
    pub(crate) fn make_room(&self, rows: &mut Preferences, chat: &str) {
        if rows.len() <= CAP {
            return;
        }
        let first = rows
            .iter()
            .filter(|(key, _)| *key != chat)
            .map(|(key, row)| (!self.missing.contains(key), row, key))
            .filter(|(found, row, _)| !found || !row.pinned && row.title.is_empty())
            .min_by_key(|(found, row, _)| (*found, row.changed))
            .map(|(_, _, key)| key.clone());
        if let Some(key) = first {
            rows.remove(&key);
        }
    }

    pub(crate) fn preflight(&self) -> io::Result<()> {
        self.store.unchanged()
    }
    pub(crate) fn erase(&mut self) -> io::Result<()> {
        self.store.unchanged()?;
        self.store.erase()
    }

    pub(crate) fn open(data: &Path, root: &Path, time: u64) -> io::Result<Option<Self>> {
        let mut store = Store::lock_at(data, root, CHAT_FILE)?;
        let Some(doc) = store.document(LIMIT)? else {
            return Ok(None);
        };
        let all = doc["chats"].as_object().ok_or_else(reject)?;
        if !doc["updated"].is_u64()
            || all.len() > CAP
            || doc.as_object().is_none_or(|o| o.len() != 4)
        {
            return Err(reject());
        }
        let mut rows = Preferences::new();
        for (key, row) in all {
            if key.len() != 64
                || !key
                    .bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
            {
                return Err(reject());
            }
            rows.insert(key.clone(), Preference::read(row, time)?);
        }
        Ok(Some(Self {
            store,
            rows,
            missing: HashSet::new(),
        }))
    }
}
