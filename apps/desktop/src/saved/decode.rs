use super::{Cursor, Hit, Part, Scope, Search, Transcript, valid};

pub(super) const BAD: &str = "Axio's saved chat was not understood.";
pub(super) const CHANGED: &str = "The saved chat changed. Refresh the list.";

pub(super) fn decode_page(
    raw: &str,
    id: &str,
    target: Option<&Cursor>,
    search: Option<&Search>,
) -> Result<Transcript, &'static str> {
    let data: serde_json::Value = serde_json::from_str(raw).map_err(|_| BAD)?;
    let cursor = decode_cursor(&data, target, search.is_some())?;
    let parts = decode_parts(&data, id)?;
    let hit = match (search, data.get("match")) {
        (Some(search), Some(found)) if search.scope == Scope::Messages => {
            Some(Hit::read(found, &parts, &search.query).ok_or(BAD)?)
        }
        _ => None,
    };
    let prompts = data["recall"]
        .as_array()
        .filter(|p| p.len() <= 64)
        .ok_or(BAD)?;
    let mut bytes = 0;
    let mut recall = Vec::new();
    for prompt in prompts {
        let text = prompt.as_str().ok_or(BAD)?;
        bytes += text.len();
        if bytes > 65536 || text.trim().is_empty() {
            return Err(BAD);
        }
        recall.push(text.to_owned());
    }
    Ok(Transcript {
        parts,
        turns: decode_turns(&data),
        cursor,
        recall,
        hit,
    })
}

pub(super) fn decode_cursor(
    data: &serde_json::Value,
    target: Option<&Cursor>,
    search: bool,
) -> Result<Cursor, &'static str> {
    let number = |name: &str| {
        data[name]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|&n| n > 0)
            .ok_or(BAD)
    };
    let page = number("page")?;
    let pages = number("pages")?;
    let snapshot = data["snapshot"].as_str().ok_or(BAD)?;
    let (end, key) = snapshot.split_once('-').ok_or(BAD)?;
    if end.is_empty()
        || end.len() > 20
        || !end.bytes().all(|b| b.is_ascii_digit())
        || key.len() != 64
        || !key
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        || page > pages
    {
        return Err(BAD);
    }
    if let Some(want) = target {
        if snapshot != want.snapshot || pages != want.pages || (!search && page != want.page) {
            return Err(CHANGED);
        }
    } else if !search && page != pages {
        return Err(CHANGED);
    }
    Ok(Cursor {
        page,
        pages,
        snapshot: snapshot.into(),
    })
}

// The turn of each part. What is no name of a turn's folder is none, and the
// page shows all the same.
pub(super) fn decode_turns(data: &serde_json::Value) -> Vec<Option<String>> {
    let rows = data["parts"].as_array().map_or(&[][..], Vec::as_slice);
    if rows.iter().all(|row| row.get("turn").is_none()) {
        return Vec::new();
    }
    let turn = |row: &serde_json::Value| {
        let name = row["turn"].as_str().filter(|name| valid(name));
        name.map(str::to_owned)
    };
    rows.iter().map(turn).collect()
}

#[cfg(test)]
pub(super) fn decode(out: &str, id: &str) -> Result<Vec<Part>, &'static str> {
    decode_parts(&serde_json::from_str(out).map_err(|_| BAD)?, id)
}

// Only the exporter assigns roles. A page boundary never turns a fragment
// into a complete prompt or an actionable Markdown link.
pub(super) fn decode_parts(data: &serde_json::Value, id: &str) -> Result<Vec<Part>, &'static str> {
    if data["version"] != 1 || data["damaged"] != false || data["id"] != id {
        return Err(CHANGED);
    }
    let rows = data["parts"]
        .as_array()
        .filter(|p| p.len() <= 200)
        .ok_or(BAD)?;
    let mut bytes = 0;
    rows.iter()
        .map(|row| {
            let kind = row["kind"].as_str().ok_or(BAD)?;
            let fragment = row.get("continued").is_some() || row.get("continues").is_some();
            if kind == "interrupted" && !fragment && row.get("text").is_none() {
                return Ok(Part::Interrupted);
            }
            let text = row["text"].as_str().ok_or(BAD)?;
            bytes += text.len();
            if bytes > 128 * 1024 || !matches!(kind, "reply" | "question") {
                return Err(BAD);
            }
            if fragment {
                let continued = row["continued"].as_bool().ok_or(BAD)?;
                let continues = row["continues"].as_bool().ok_or(BAD)?;
                if (!continued && !continues) || text.is_empty() {
                    return Err(BAD);
                }
                Ok(Part::Fragment {
                    question: kind == "question",
                    text: text.into(),
                    continued,
                    continues,
                })
            } else if kind == "question" {
                Ok(Part::Question(text.into()))
            } else {
                Ok(Part::Reply(text.into()))
            }
        })
        .collect()
}
