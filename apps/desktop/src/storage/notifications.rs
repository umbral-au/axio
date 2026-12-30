//! When Axio may notify the user, and whether it has offered to. It is kept
//! at once, as the system keeps its permission too.
use super::*;
use crate::notify::Choice;

const FILE: Location = Location("desktop/notifications", "choice.json");
const CAP: u64 = 4096;
// In the order of `notify::KINDS`.
const NAMES: [&str; 3] = ["needs", "failed", "done"];

/// Why the choice is not in its file.
#[derive(Debug)]
pub enum Unsaved {
    /// A newer version of Axio wrote the file.
    Newer,
    Failed,
}

impl From<io::Error> for Unsaved {
    fn from(_: io::Error) -> Self {
        Self::Failed
    }
}

fn parse(doc: &Value) -> Option<Choice> {
    let [needs, failed, done] = NAMES.map(|name| doc[name].as_bool());
    Some(Choice {
        on: [needs?, failed?, done?],
        offered: doc.get("offered").map_or(Some(false), Value::as_bool)?,
    })
}

// Fails if the file is damaged or from a newer Axio.
fn kept(store: &mut Store) -> Result<Option<Choice>, Unsaved> {
    let Some(doc) = store.contents(CAP)? else {
        return Ok(None);
    };
    if doc.get("version").is_some_and(|version| *version != 1) {
        return Err(Unsaved::Newer);
    }
    let ours = doc["version"] == 1 && doc["project"] == store.id();
    let choice = parse(&doc).filter(|_| ours);
    choice.map(Some).ok_or(Unsaved::Failed)
}

fn read(data: &Path) -> Result<Choice, Unsaved> {
    let dir = data.join(FILE.0).join("local");
    if !dir.join(FILE.1).try_exists()? {
        return Ok(Choice::default());
    }
    let choice = kept(&mut Store::acquire(data, None, FILE, dir)?)?;
    Ok(choice.unwrap_or_default())
}

fn write(data: &Path, choice: Option<Choice>, pressed: bool) -> Result<(), Unsaved> {
    let dir = data.join(FILE.0).join("local");
    if choice.is_none() && !dir.join(FILE.1).try_exists()? {
        return Ok(());
    }
    let mut store = Store::acquire(data, None, FILE, dir)?;
    match kept(&mut store) {
        // A damaged file holds nothing that the user would miss.
        Err(Unsaved::Failed) if pressed => {}
        read => drop(read?),
    }
    let Some(choice) = choice else {
        return Ok(store.erase()?);
    };
    put(&mut store, choice)
}

fn put(store: &mut Store, choice: Choice) -> Result<(), Unsaved> {
    let mut doc = json!({"project": store.id(), "version": 1, "offered": choice.offered});
    for (name, on) in NAMES.into_iter().zip(choice.on) {
        doc[name] = json!(on);
    }
    store.replace(&doc, CAP)?;
    Ok(())
}

// Another window may have saved something since this one started, so only the
// offer is added to what is there.
fn offer(data: &Path) -> Result<bool, Unsaved> {
    let dir = data.join(FILE.0).join("local");
    let mut store = Store::acquire(data, None, FILE, dir)?;
    let mut choice = kept(&mut store)?.unwrap_or_default();
    if choice.any() || choice.offered {
        return Ok(false);
    }
    choice.offered = true;
    put(&mut store, choice)?;
    Ok(true)
}

pub fn load() -> Result<Choice, Unsaved> {
    read(&data_dir()?)
}

/// Nothing goes back to the start. Only what the user `pressed` replaces a
/// damaged file, and nothing one from a newer Axio.
pub fn save(choice: Option<Choice>, pressed: bool) -> Result<(), Unsaved> {
    write(&data_dir()?, choice, pressed)
}

/// Whether to offer notifications now, which is then kept. Not if they are on
/// or were offered already, also by another window.
pub fn offers() -> bool {
    data_dir().is_ok_and(|data| offer(&data).unwrap_or(false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::fixture;
    use crate::storage::tests::{store, stored};

    #[test]
    fn the_choice_stays_until_it_is_cleared() {
        let base = fixture();
        assert_eq!(read(&base).unwrap(), Choice::default());
        write(&base, None, true).unwrap();
        assert!(!base.join("desktop").exists(), "looking created a folder");
        for (on, offered) in [([true, false, false], false), ([false, true, true], true)] {
            let choice = Choice { on, offered };
            write(&base, Some(choice), false).unwrap();
            assert_eq!(read(&base).unwrap(), choice);
        }
        write(&base, None, true).unwrap();
        assert_eq!(read(&base).unwrap(), Choice::default());
    }

    #[test]
    fn an_offer_never_changes_what_another_window_saved() {
        let base = fixture();
        assert!(offer(&base).unwrap());
        let offered = Choice {
            offered: true,
            ..Default::default()
        };
        assert_eq!(read(&base).unwrap(), offered);
        assert!(!offer(&base).unwrap(), "offered twice");
        // One window switches a kind on while another still knows of none.
        let on = Choice::from([true, false, true]);
        write(&base, Some(on), true).unwrap();
        assert!(!offer(&base).unwrap(), "offered to somebody who has it");
        assert_eq!(read(&base).unwrap(), on);
        let file = base.join("desktop/notifications/local/choice.json");
        let bytes = store(&file, "{");
        assert!(offer(&base).is_err());
        assert!(fs::read(&file).unwrap() == bytes);
    }

    #[test]
    fn only_a_press_replaces_a_damaged_file_and_nothing_a_newer_one() {
        let base = fixture();
        write(&base, Some([true; 3].into()), true).unwrap();
        let file = base.join("desktop/notifications/local/choice.json");
        let text = stored(&file);
        let good: Value = serde_json::from_str(&text).unwrap();
        for name in ["needs", "failed", "done", "offered"] {
            for wrong in [json!("true"), json!(1), json!(null)] {
                let mut doc = good.clone();
                doc[name] = wrong;
                assert!(parse(&doc).is_none(), "{doc}");
            }
        }
        // A build before the offer saved nothing about it.
        let mut old = good.clone();
        old.as_object_mut().unwrap().remove("offered");
        assert_eq!(parse(&old).unwrap(), [true; 3].into());
        let untyped = text.replace("true", "\"yes\"");
        let newer = text.replace("\"version\":1", "\"version\":2");
        assert!(newer != text && untyped != text);
        let long = " ".repeat(CAP as usize + 1);
        let choice = Some([false, true, false].into());
        for (text, replaced) in [
            ("{", true),
            (&text[..text.len() / 2], true),
            (&untyped, true),
            (&newer, false),
            (&long, false),
        ] {
            let bytes = store(&file, text);
            assert!(read(&base).is_err());
            assert!(write(&base, choice, false).is_err());
            assert!(fs::read(&file).unwrap() == bytes, "replaced by itself");
            assert_eq!(write(&base, choice, true).is_ok(), replaced);
            if replaced {
                assert_eq!(read(&base).unwrap().on, [false, true, false]);
            } else {
                assert!(fs::read(&file).unwrap() == bytes, "replaced after a press");
            }
        }
        // Nor does clearing the preferences delete what a newer Axio keeps.
        let bytes = store(&file, &newer);
        for choice in [choice, None] {
            assert!(matches!(write(&base, choice, true), Err(Unsaved::Newer)));
            assert!(fs::read(&file).unwrap() == bytes);
        }
    }
}
