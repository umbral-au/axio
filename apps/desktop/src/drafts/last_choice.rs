//! The model and reasoning level the user chose last, for the first chat of
//! the next project they open. No project, chat or key is stored.
use super::*;
use crate::choice::Choice;

const FILE: Location = Location("desktop/model", "last.json");
const CAP: u64 = 4096;

fn open(data: &Path) -> io::Result<Option<(Store, Value)>> {
    let dir = data.join(FILE.0).join("local");
    if !dir.join(FILE.1).try_exists()? {
        return Ok(None);
    }
    let mut store = Store::acquire(data, None, FILE, dir)?;
    let doc = store.document(CAP)?;
    Ok(doc.map(|doc| (store, doc)))
}

pub(super) fn read(data: &Path) -> io::Result<Choice> {
    match open(data)? {
        None => Ok(Choice::default()),
        Some((_, doc)) => Choice::read(&doc).ok_or_else(reject),
    }
}

/// Following the CLI's settings is what happens without the file.
pub(super) fn save(data: &Path, choice: &Choice) -> io::Result<()> {
    let dir = data.join(FILE.0).join("local");
    if *choice == Choice::default() {
        return match dir.join(FILE.1).try_exists()? {
            true => Store::acquire(data, None, FILE, dir)?.erase(),
            false => Ok(()),
        };
    }
    let mut store = Store::acquire(data, None, FILE, dir)?;
    // A damaged file holds nothing to keep. Reading it only says which file
    // this one replaces.
    let _ = store.document(CAP);
    let mut doc = choice.json();
    doc["project"] = json!(store.id());
    doc["version"] = json!(1);
    store.replace(&doc, CAP).map(drop)
}

impl crate::Axio {
    pub fn load_last_choice(&mut self) {
        match data_dir().and_then(|data| read(&data)) {
            Ok(choice) => self.last_choice = choice,
            Err(_) => self.fail("Could not read the last model you chose. Using the default."),
        }
    }

    /// Whether the choice is also kept for the next time Axio starts.
    pub fn remember_choice(&mut self, choice: &Choice) -> bool {
        self.last_choice = choice.clone();
        data_dir().and_then(|data| save(&data, choice)).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::fixture;

    #[test]
    fn the_last_choice_stays_until_the_user_goes_back_to_the_default() {
        let base = fixture();
        let last = |model: Option<&str>, reasoning| Choice {
            model: model.map(str::to_owned),
            reasoning,
        };
        assert_eq!(read(&base).unwrap(), Choice::default());
        save(&base, &Choice::default()).unwrap();
        assert!(!base.join("desktop").exists(), "looking created a folder");
        for choice in [
            last(Some("chatgpt:gpt-tide"), Some("high")),
            last(Some("openai:gpt-tide"), None),
            last(None, Some("low")),
        ] {
            save(&base, &choice).unwrap();
            assert_eq!(read(&base).unwrap(), choice);
        }
        save(&base, &Choice::default()).unwrap();
        assert_eq!(read(&base).unwrap(), Choice::default());
        assert!(!base.join("desktop/model/local/last.json").exists());
    }

    #[test]
    fn the_next_choice_replaces_a_damaged_file() {
        let base = fixture();
        let choice = Choice {
            model: Some("chatgpt:gpt-tide".into()),
            reasoning: None,
        };
        save(&base, &choice).unwrap();
        fs::write(base.join("desktop/model/local/last.json"), "{").unwrap();
        assert!(read(&base).is_err());
        save(&base, &choice).unwrap();
        assert_eq!(read(&base).unwrap(), choice);
    }

    #[test]
    fn a_model_that_no_list_could_hold_is_refused() {
        for wrong in [
            json!({"model":"-x:y","reasoning":null}),
            json!({"model":"nothing","reasoning":null}),
            json!({"model":"openai:a b","reasoning":null}),
            json!({"model":7,"reasoning":null}),
            json!({"model":null,"reasoning":"enormous"}),
        ] {
            assert!(Choice::read(&wrong).is_none(), "{wrong}");
        }
    }
}
