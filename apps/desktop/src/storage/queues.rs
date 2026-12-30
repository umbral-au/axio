//! The copies of queued follow-ups, in rows of one chat each. They have their own consent,
//! file and lease.
use super::*;
use crate::project::{FollowUp, MAX_FOLLOW_UPS};

pub(crate) const FILE: Location = Location("desktop/queues", "queues.json");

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
            items.push(FollowUp::new(text, queued));
        }
        if items.is_empty() || items.len() > MAX_FOLLOW_UPS {
            return Err(reject());
        }
        rows.push(Row { chat, items });
    }
    Ok(rows)
}

pub(crate) fn write(store: &mut Store, rows: &[Row]) -> io::Result<()> {
    store.unchanged()?;
    if rows.is_empty() {
        store.remove(FILE.1)?;
        store.version = None;
        return Ok(());
    }
    let rows: Vec<_> = rows
        .iter()
        .map(|row| {
            let items: Vec<_> = row
                .items
                .iter()
                .map(|i| json!({"text":&*i.text,"queued":i.queued}))
                .collect();
            json!({"chat":row.chat,"items":items})
        })
        .collect();
    let doc = json!({"version":1,"project":store.id(),"queues":rows});
    store.version = store.replace(&doc, MAX_DISK)?;
    Ok(())
}

pub(crate) fn open(data: &Path, root: &Path, now: u64) -> io::Result<(Store, Vec<Row>)> {
    let mut store = Store::lock_at(data, root, FILE)?;
    let Some(doc) = store.document(MAX_DISK)? else {
        return Ok((store, Vec::new()));
    };
    let all = read(&doc, now)?;
    let mut rows = all.clone();
    for row in &mut rows {
        row.items.retain(|i| !i.private && !expired(i, now));
    }
    rows.retain(|row| !row.items.is_empty());
    if rows != all || rows.is_empty() {
        write(&mut store, &rows)?;
    }
    Ok((store, rows))
}
