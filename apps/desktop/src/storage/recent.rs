//! Explicit project shortcuts. Listing names never probes the saved paths.
use super::*;

const FILE: Location = Location("desktop/recent", "projects.json");

const CAP: u64 = 256 * 1024;

const LIMIT: usize = 8;

#[derive(Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: PathBuf,
    pub chat: Option<String>,
    time: u64,
}

#[cfg(test)]
impl Entry {
    pub fn sample() -> Self {
        Self {
            path: "tide".into(),
            chat: None,
            time: 0,
        }
    }
}

pub(crate) fn eligible(path: &Path) -> bool {
    path.is_absolute()
        && path.file_name().is_some()
        && path.to_str().is_some_and(|s| {
            s.len() <= 4096 && !s.chars().any(char::is_control) && crate::markdown::clean(s) == s
        })
        && !path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
}

pub(crate) fn chat(row: &Value) -> io::Result<Option<String>> {
    match &row["chat"] {
        Value::Null => Ok(None),
        Value::String(id) if session_key(id) => Ok(Some(id.clone())),
        _ => Err(reject()),
    }
}

fn update(
    data: &Path,
    change: Option<(&Path, bool, Option<String>)>,
    // Returns whether it changed the entry.
    edit: impl Fn(&mut Entry) -> bool,
    now: u64,
) -> io::Result<Vec<Entry>> {
    let dir = data.join(FILE.0).join("index");
    let adding = change
        .as_ref()
        .filter(|(_, add, _)| *add)
        .map(|(p, _, _)| *p);
    if let Some(root) = adding {
        if !eligible(root) || root.canonicalize()? != root || !root.is_dir() {
            return Err(reject());
        }
    } else if !dir.join(FILE.1).try_exists()? {
        return Ok(Vec::new());
    }
    let mut store = Store::acquire(data, adding, FILE, dir)?;
    let mut entries = Vec::new();
    let mut changed = false;
    if let Some(doc) = store.document(CAP)? {
        let rows = doc["entries"]
            .as_array()
            .filter(|v| v.len() <= LIMIT)
            .ok_or_else(reject)?;
        for row in rows {
            let path = PathBuf::from(row["path"].as_str().ok_or_else(reject)?);
            let time = row["time"].as_u64().ok_or_else(reject)?;
            let chat = chat(row)?;
            if !eligible(&path) || entries.iter().any(|e: &Entry| e.path == path) {
                return Err(reject());
            }
            if time > now || now - time >= TTL {
                changed = true;
                continue;
            }
            let mut entry = Entry { path, chat, time };
            changed |= edit(&mut entry);
            entries.push(entry);
        }
    }
    if let Some((path, add, chat)) = change {
        let count = entries.len();
        entries.retain(|e| e.path != path);
        changed |= add || count != entries.len();
        if add {
            entries.insert(
                0,
                Entry {
                    path: path.to_owned(),
                    time: now,
                    chat,
                },
            );
            entries.truncate(LIMIT);
        }
    }
    if changed {
        if entries.is_empty() {
            store.erase()?;
        } else {
            let rows: Vec<_> = entries
                .iter()
                .map(|e| json!({"path":e.path,"time":e.time,"chat":e.chat}))
                .collect();
            store.replace(
                &json!({"project":store.id(),"version":1,"entries":rows}),
                CAP,
            )?;
        }
    }
    Ok(entries)
}

pub fn load(data: &Path, now: u64) -> io::Result<Vec<Entry>> {
    update(data, None, |_| false, now)
}

pub fn remember(
    data: &Path,
    path: &Path,
    session: Option<&str>,
    now: u64,
) -> io::Result<Vec<Entry>> {
    update(
        data,
        Some((path, true, session.map(|id| fingerprint(id.as_bytes())))),
        |_| false,
        now,
    )
}

/// Lets go of a chat that is being deleted, and keeps its project's shortcut.
/// Returns whether one led to the chat.
pub(crate) fn leave_chat(data: &Path, key: &str, now: u64) -> io::Result<bool> {
    let left = std::cell::Cell::new(false);
    let leave = |entry: &mut Entry| {
        let own = entry.chat.take_if(|chat| chat == key).is_some();
        left.set(left.get() || own);
        own
    };
    update(data, None, leave, now).map(|_| left.get())
}

/// Leads the project's shortcut to a chat again that was not deleted.
pub(crate) fn return_to(data: &Path, root: &Path, key: &str, now: u64) -> io::Result<()> {
    let lead = |entry: &mut Entry| {
        let own = entry.path == root && entry.chat.is_none();
        if own {
            entry.chat = Some(key.to_owned());
        }
        own
    };
    update(data, None, lead, now).map(drop)
}

pub fn forget(data: &Path, path: &Path, now: u64) -> io::Result<Vec<Entry>> {
    update(data, Some((path, false, None)), |_| false, now)
}
