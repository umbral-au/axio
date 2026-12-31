//! The copies of queued follow-ups, in rows of one chat each. They have their own consent,
//! file and lease.
use super::*;
use crate::project::{FollowUp, MAX_FOLLOW_UPS};
use std::sync::{Arc, Weak};

pub(crate) const FILE: Location = Location("desktop/queues", "queues.json");
// A previous window can remove queues.json without reading its version.
const OTHER: Location = Location("desktop/queues", "agent-queues.json");

pub(crate) fn available(data: &Path, root: &Path) -> bool {
    FILE.available(data, root) || OTHER.available(data, root)
}

#[derive(Clone, PartialEq)]
pub(crate) struct Row {
    // A fingerprint of the saved chat's ID. A chat without one is never
    // matched by position or title. Its queue opens in a separate chat.
    pub(crate) chat: Option<String>,
    pub(crate) items: Vec<FollowUp>,
}

pub(crate) fn expired(item: &FollowUp, now: u64) -> bool {
    now.saturating_sub(item.queued) >= TTL
}

fn read(doc: &Value, now: u64) -> io::Result<Vec<Row>> {
    let (mut rows, mut count, mut bytes) = (Vec::<Row>::new(), 0, 0);
    for row in doc["queues"].as_array().ok_or_else(reject)? {
        let chat = match &row["chat"] {
            Value::Null => None,
            Value::String(key)
                if key.len() == 64
                    && key.bytes().all(|b| b.is_ascii_hexdigit())
                    && rows.iter().all(|r| r.chat.as_ref() != Some(key)) =>
            {
                Some(key.clone())
            }
            _ => return Err(reject()),
        };
        let mut items = Vec::new();
        for item in row["items"].as_array().ok_or_else(reject)? {
            let text = item["text"].as_str().ok_or_else(reject)?;
            let queued = item["queued"].as_u64().ok_or_else(reject)?;
            count += 1;
            bytes += text.len();
            if text.trim().is_empty()
                || text.len() > 65536
                || queued > now
                || count > MAX_COUNT
                || bytes > MAX_BYTES
            {
                return Err(reject());
            }
            let mut copy = FollowUp::new(text, queued);
            if let Some(agent) = item.get("agent") {
                let id = agent
                    .as_str()
                    .filter(|id| crate::agents::valid_id(id))
                    .ok_or_else(reject)?;
                copy.agent = Some(id.to_owned());
            }
            items.push(copy);
        }
        if items.is_empty() || items.len() > MAX_FOLLOW_UPS {
            return Err(reject());
        }
        rows.push(Row { chat, items });
    }
    Ok(rows)
}

pub(crate) type HeldCopies = Box<(Copies, Vec<Row>)>;

// Both files live under the same directory lease. Keep a version for each
// so changing a file in another window invalidates the next save.
pub(crate) struct Copies {
    file: Store,
    other: Option<Version>,
    // When the two files together exceed one file's limits, keep each
    // message where it was. Its immutable text survives a clock correction.
    original: Vec<Weak<str>>,
    pub(crate) unreadable: bool,
}

#[cfg(test)]
thread_local! {
    static FAIL_CLEANUP: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
pub(crate) fn fail_cleanup(block_retry: bool) {
    FAIL_CLEANUP.set(Some(block_retry));
}

impl Copies {
    pub(crate) fn lock(data: &Path, root: &Path) -> io::Result<Self> {
        Ok(Self {
            file: Store::lock_at(data, root, FILE)?,
            other: None,
            original: Vec::new(),
            unreadable: false,
        })
    }

    fn flip(&mut self) {
        let name = if self.file.path.ends_with(FILE.1) {
            OTHER.1
        } else {
            FILE.1
        };
        self.file.path.set_file_name(name);
        std::mem::swap(&mut self.file.version, &mut self.other);
    }

    pub(crate) fn can_save_agents(&self) -> bool {
        !self.unreadable || self.file.path.ends_with(OTHER.1)
    }

    pub(crate) fn unchanged(&mut self) -> io::Result<()> {
        self.file.unchanged()?;
        if self.unreadable {
            return Ok(());
        }
        self.flip();
        let result = self.file.unchanged();
        self.flip();
        result
    }

    pub(crate) fn preflight_erase(&mut self) -> io::Result<()> {
        self.file.preflight_erase()?;
        self.flip();
        let result = self.file.preflight_erase();
        self.flip();
        result
    }

    pub(crate) fn erase(&mut self) -> io::Result<()> {
        self.preflight_erase()?;
        self.file.remove(OTHER.1)?;
        self.file.remove(FILE.1)?;
        self.close();
        Ok(())
    }

    pub(crate) fn close(&mut self) {
        self.file.closed = true;
    }
    pub(crate) fn closed(&self) -> bool {
        self.file.closed
    }

    fn rows(&mut self, now: u64) -> io::Result<Option<Vec<Row>>> {
        self.file
            .document(MAX_DISK)?
            .as_ref()
            .map(|doc| read(doc, now))
            .transpose()
    }
}

pub(crate) fn write(copies: &mut Copies, rows: &[Row]) -> io::Result<()> {
    copies.unchanged()?;
    if too_many(rows) {
        // Only previously saved items can be over the limit. Never move one
        // between files while they are both needed.
        let mut own = Vec::new();
        let mut other = Vec::new();
        for row in rows {
            let (a, b): (Vec<_>, Vec<_>) = row.items.iter().cloned().partition(|item| {
                let text = Arc::downgrade(&item.text);
                copies.original.iter().any(|old| old.ptr_eq(&text))
            });
            for (part, items) in [(&mut own, a), (&mut other, b)] {
                if !items.is_empty() {
                    part.push(Row {
                        chat: row.chat.clone(),
                        items,
                    });
                }
            }
        }
        if copies.unreadable || too_many(&own) || too_many(&other) {
            return Err(reject());
        }
        if copies.file.path.ends_with(FILE.1) {
            copies.flip();
        }
        put(&mut copies.file, &other)?;
        copies.flip();
        let saved = put(&mut copies.file, &own);
        copies.flip();
        return saved;
    }
    let needs_other = rows
        .iter()
        .flat_map(|r| &r.items)
        .any(|i| i.agent.is_some());
    if copies.file.path.ends_with(FILE.1) == needs_other {
        if !copies.unreadable {
            copies.flip();
        } else if needs_other {
            return Err(reject());
        }
    }
    put(&mut copies.file, rows)?;
    if !copies.unreadable && copies.other.is_some() {
        #[cfg(test)]
        if let Some(block_retry) = FAIL_CLEANUP.take() {
            if block_retry {
                std::fs::create_dir(copies.file.path.with_file_name("pending")).unwrap();
            }
            return Err(reject());
        }
        copies.flip();
        let saved = put(&mut copies.file, &[]);
        copies.flip();
        saved?;
    }
    // A failed chat deletion can still bring back the same messages.
    copies.original.retain(|text| text.strong_count() > 0);
    Ok(())
}

pub(crate) fn too_many(rows: &[Row]) -> bool {
    let items = rows.iter().flat_map(|r| &r.items);
    rows.iter().any(|r| r.items.len() > MAX_FOLLOW_UPS)
        || items.clone().count() > MAX_COUNT
        || items.map(|i| i.text.len()).sum::<usize>() > MAX_BYTES
}

fn put(store: &mut Store, rows: &[Row]) -> io::Result<()> {
    if !rows.is_empty() {
        let rows: Vec<_> = rows
            .iter()
            .map(|row| {
                let items: Vec<_> = row
                    .items
                    .iter()
                    .map(|i| {
                        let mut item = json!({"text":&*i.text, "queued":i.queued});
                        if let Some(agent) = &i.agent {
                            item["agent"] = json!(agent);
                        }
                        item
                    })
                    .collect();
                json!({"chat":row.chat,"items":items})
            })
            .collect();
        let doc = json!({"version":1,"project":store.id(),"queues":rows});
        // A failed write must leave the previous file intact.
        read(&doc, u64::MAX)?;
        store.version = store.replace(&doc, MAX_DISK)?;
    } else if store.version.is_some() {
        store.unchanged()?;
        store.remove(
            store
                .path
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or_else(reject)?,
        )?;
        store.version = None;
    }
    Ok(())
}

// The older window may have saved a queue after the newer window closed,
// or a crash may have left both copies. Never match chats by their position.
fn merge(mut old: Vec<Row>, current: Vec<Row>) -> Vec<Row> {
    fn includes(copy: &Row, original: &Row) -> bool {
        let mut left: Vec<_> = copy.items.iter().collect();
        for item in &original.items {
            let Some(at) = left.iter().position(|&other| other == item) else {
                return false;
            };
            left.swap_remove(at);
        }
        true
    }

    // A crash can leave an unsaved chat in both files. Count only a
    // whole row in the newer file, once, including repeated messages.
    let mut unsaved: Vec<_> = current.iter().filter(|row| row.chat.is_none()).collect();
    old.retain(|row| {
        if row.chat.is_some() {
            return true;
        }
        let Some(at) = unsaved.iter().position(|copy| includes(copy, row)) else {
            return true;
        };
        unsaved.remove(at);
        false
    });
    for row in current {
        let Some(same) = old
            .iter_mut()
            .find(|other| row.chat.is_some() && other.chat == row.chat)
        else {
            old.push(row);
            continue;
        };
        let mut before = std::mem::take(&mut same.items);
        for item in row.items {
            if let Some(i) = before.iter().position(|old| *old == item) {
                before.remove(i);
            }
            same.items.push(item);
        }
        same.items.extend(before);
        same.items.sort_by_key(|item| item.queued);
    }
    old
}

pub(crate) fn open(data: &Path, root: &Path, now: u64) -> io::Result<(Copies, Vec<Row>)> {
    let mut copies = Copies::lock(data, root)?;
    let old = copies.rows(now);
    copies.flip();
    let current = copies.rows(now);
    let both = matches!((&old, &current), (Ok(Some(_)), Ok(Some(_))));
    let all = match (old, current) {
        (Ok(Some(a)), Ok(Some(b))) => {
            copies.original = a
                .iter()
                .flat_map(|r| &r.items)
                .map(|i| Arc::downgrade(&i.text))
                .collect();
            merge(a, b)
        }
        (Ok(None), Ok(Some(rows))) => rows,
        (Ok(rows), Ok(None)) => {
            copies.flip();
            rows.unwrap_or_default()
        }
        (Err(_), Ok(Some(rows))) => {
            copies.unreadable = true;
            rows
        }
        (Ok(rows), Err(_)) => {
            copies.flip();
            copies.unreadable = true;
            rows.unwrap_or_default()
        }
        (Err(e), _) => return Err(e),
    };
    let mut rows = all.clone();
    for row in &mut rows {
        row.items.retain(|i| !i.private && !expired(i, now));
    }
    rows.retain(|row| !row.items.is_empty());
    if both && !too_many(&rows) || rows != all || rows.is_empty() && copies.file.version.is_some() {
        write(&mut copies, &rows)?;
    }
    Ok((copies, rows))
}
