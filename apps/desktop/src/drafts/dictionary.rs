//! The user's own words for dictation, on this device only.
use super::*;
use dictation::text::Entry;

const FILE: Location = Location("desktop/dictionary", "words.json");
const CAP: u64 = 512 * 1024;
pub const LIMIT: usize = 500;

/// What the user typed in the list of words: a name the way it is written, or
/// what is heard and what to write for it.
pub fn typed(line: &str) -> Option<Entry> {
    let (heard, written) = line.split_once('=').unwrap_or((line, line));
    let entry = Entry {
        heard: heard.split_whitespace().collect::<Vec<_>>().join(" "),
        written: written.trim().to_owned(),
    };
    usable(&entry).then_some(entry)
}

pub fn shown(entry: &Entry) -> String {
    if entry.heard == entry.written {
        entry.written.clone()
    } else {
        format!("{} = {}", entry.heard, entry.written)
    }
}

pub fn same_phrase(one: &Entry, other: &Entry) -> bool {
    one.heard.to_lowercase() == other.heard.to_lowercase()
}

fn usable(entry: &Entry) -> bool {
    [&entry.heard, &entry.written].into_iter().all(|text| {
        text.len() <= 200
            && !text.chars().any(char::is_control)
            && crate::markdown::clean(text) == text.as_str()
            && text.contains(char::is_alphanumeric)
    })
}

fn update(data: &Path, change: Option<(&Entry, bool)>) -> io::Result<Vec<Entry>> {
    let dir = data.join(FILE.0).join("local");
    if !matches!(change, Some((_, true))) && !dir.join(FILE.1).try_exists()? {
        return Ok(Vec::new());
    }
    let mut store = Store::acquire(data, None, FILE, dir)?;
    let mut words = Vec::new();
    if let Some(doc) = store.document(CAP)? {
        for row in doc["words"].as_array().ok_or_else(reject)? {
            let text = |name: &str| row[name].as_str().map(str::to_owned).ok_or_else(reject);
            let entry = Entry {
                heard: text("heard")?,
                written: text("written")?,
            };
            if !usable(&entry) || words.len() == LIMIT {
                return Err(reject());
            }
            words.push(entry);
        }
    }
    let Some((entry, add)) = change else {
        return Ok(words);
    };
    // One way to write each phrase that is heard.
    words.retain(|e| !same_phrase(e, entry));
    if add {
        if !usable(entry) || words.len() == LIMIT {
            return Err(reject());
        }
        words.push(entry.clone());
        words.sort_by_cached_key(|e| (e.written.to_lowercase(), e.heard.to_lowercase()));
    }
    if words.is_empty() {
        store.erase()?;
    } else {
        let rows: Vec<_> = words
            .iter()
            .map(|e| json!({"heard":e.heard,"written":e.written}))
            .collect();
        store.replace(&json!({"project":store.id(),"version":1,"words":rows}), CAP)?;
    }
    Ok(words)
}

pub fn load(data: &Path) -> io::Result<Vec<Entry>> {
    update(data, None)
}

pub fn add(data: &Path, entry: &Entry) -> io::Result<Vec<Entry>> {
    update(data, Some((entry, true)))
}

pub fn remove(data: &Path, entry: &Entry) -> io::Result<Vec<Entry>> {
    update(data, Some((entry, false)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::fixture;

    fn word(line: &str) -> Entry {
        typed(line).unwrap()
    }

    #[test]
    fn a_typed_word_is_a_name_or_a_pair() {
        let pair = |line| typed(line).map(|e| (e.heard, e.written));
        let some = |heard: &str, written: &str| Some((heard.to_owned(), written.to_owned()));
        assert_eq!(pair(" Seabreeze "), some("Seabreeze", "Seabreeze"));
        assert_eq!(
            pair("sea   breeze = Seabreeze"),
            some("sea breeze", "Seabreeze")
        );
        for line in ["", " ", "=", "tide =", "= Tide", "!?", "a\u{202e}b", "a\nb"] {
            assert_eq!(pair(line), None, "{line:?}");
        }
        assert_eq!(pair(&"a".repeat(201)), None);
        for line in ["Seabreeze", "sea breeze = Seabreeze"] {
            assert_eq!(shown(&typed(line).unwrap()), line);
        }
    }

    #[test]
    fn words_stay_until_they_are_removed() {
        let base = fixture();
        assert!(load(&base).unwrap().is_empty());
        remove(&base, &word("tide")).unwrap();
        assert!(!base.join("desktop").exists(), "looking created a folder");
        add(&base, &word("tide = Tidal")).unwrap();
        add(&base, &word("Reef")).unwrap();
        assert_eq!(load(&base).unwrap(), [word("Reef"), word("tide = Tidal")]);
        // The same phrase again changes how it is written.
        let words = add(&base, &word("TIDE = Tide")).unwrap();
        assert_eq!(words, [word("Reef"), word("TIDE = Tide")]);
        remove(&base, &word("reef = anything")).unwrap();
        remove(&base, &word("tide")).unwrap();
        assert!(load(&base).unwrap().is_empty());
        assert!(!base.join("desktop/dictionary/local/words.json").exists());
    }

    #[test]
    fn a_full_or_damaged_list_changes_nothing() {
        let base = fixture();
        let mut store = Store::acquire(&base, None, FILE, base.join(FILE.0).join("local")).unwrap();
        let rows: Vec<_> = (0..LIMIT)
            .map(|n| json!({"heard":format!("reef {n}"),"written":"Reef"}))
            .collect();
        store.document(CAP).unwrap();
        store
            .replace(&json!({"project":store.id(),"version":1,"words":rows}), CAP)
            .unwrap();
        drop(store);
        assert_eq!(load(&base).unwrap().len(), LIMIT);
        assert!(add(&base, &word("one more")).is_err());
        // Another way to write a listed phrase still fits.
        assert_eq!(add(&base, &word("reef 7 = Seven")).unwrap().len(), LIMIT);

        let path = base.join("desktop/dictionary/local/words.json");
        let mut store = Store::acquire(&base, None, FILE, base.join(FILE.0).join("local")).unwrap();
        store.document(CAP).unwrap();
        store
            .replace(
                &json!({"project":store.id(),"version":1,"words":[{"heard":"a\nb","written":"c"}]}),
                CAP,
            )
            .unwrap();
        drop(store);
        let damaged = fs::read(&path).unwrap();
        assert!(load(&base).is_err() && add(&base, &word("tide")).is_err());
        assert_eq!(fs::read(&path).unwrap(), damaged);
    }
}
