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

fn unknown_level(doc: &Value) -> bool {
    doc["reasoning"].is_string() && crate::choice::level(&doc["reasoning"]).is_err()
}

fn unavailable_agent(doc: &Value) -> bool {
    !doc["agent"].is_null()
        && (!crate::agents::offered() || crate::agents::Other::read(&doc["agent"]).is_none())
}

pub(crate) fn read(data: &Path) -> io::Result<Choice> {
    match open(data)? {
        None => Ok(Choice::default()),
        Some((_, mut doc)) => {
            // One that nobody can choose here is passed over. The model beside
            // it still counts.
            if unavailable_agent(&doc) {
                doc["agent"] = Value::Null;
            }
            if unknown_level(&doc) {
                doc["reasoning"] = Value::Null;
            }
            Choice::read(&doc).ok_or_else(reject)
        }
    }
}

/// Following the CLI's settings is what happens without the file.
pub(super) fn save(data: &Path, choice: &Choice) -> io::Result<()> {
    let dir = data.join(FILE.0).join("local");
    let plain = *choice == Choice::default();
    if plain && !dir.join(FILE.1).try_exists()? {
        return Ok(());
    }
    let mut store = Store::acquire(data, None, FILE, dir)?;
    // A damaged file holds nothing to keep. One of a newer Axio does, and
    // nobody knows what is in one that could not be read whole.
    let before = match store.document(CAP) {
        Ok(Some(doc)) => doc,
        Ok(None) => Value::Null,
        Err(e) if damaged(&e) => Value::Null,
        Err(e) => return Err(io::Error::new(io::ErrorKind::Unsupported, e)),
    };
    let mut doc = choice.json();
    let keep_agent = choice.agent.is_none() && unavailable_agent(&before);
    let keep_level = choice.reasoning.is_none() && unknown_level(&before);
    if plain && !keep_agent && !keep_level {
        return store.erase();
    }
    if keep_agent {
        doc["agent"] = before["agent"].clone();
    }
    if keep_level {
        doc["reasoning"] = before["reasoning"].clone();
    }
    doc["project"] = json!(store.id());
    doc["version"] = json!(1);
    store.replace(&doc, CAP).map(drop)
}

/// Forgets the choice, whoever wrote it.
pub(super) fn clear(data: &Path) -> io::Result<()> {
    let dir = data.join(FILE.0).join("local");
    match dir.join(FILE.1).try_exists()? {
        true => Store::acquire(data, None, FILE, dir)?.erase(),
        false => Ok(()),
    }
}

impl crate::Axio {
    pub fn load_last_choice(&mut self) {
        match data_dir().and_then(|data| read(&data)) {
            Ok(choice) => self.agents.last = choice,
            Err(_) => self.fail("Could not read the last model you chose. Using the default."),
        }
    }

    /// Whether nothing of it is left for the next start.
    pub fn forget_choice(&mut self) -> bool {
        self.agents.last = Default::default();
        data_dir().and_then(|data| clear(&data)).is_ok()
    }

    /// Keep the choice in this window even if the saved choice must stay.
    pub fn remember_choice(&mut self, choice: &Choice) -> Result<(), &'static str> {
        self.agents.last = choice.clone();
        data_dir().and_then(|data| save(&data, choice)).map_err(|e| {
            if e.kind()==io::ErrorKind::Unsupported {
                "Axio left a newer or unreadable choice file alone. “Reset settings…” in Settings removes it."
            } else {
                "Axio could not keep that for its next start. Check the data folder."
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::Other;
    use crate::project::fixture;

    #[test]
    fn the_last_choice_stays_until_the_user_goes_back_to_the_default() {
        let base = fixture();
        let last = |model: Option<&str>, reasoning| Choice {
            model: model.map(str::to_owned),
            reasoning,
            agent: None,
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
            ..Choice::default()
        };
        save(&base, &choice).unwrap();
        fs::write(base.join("desktop/model/local/last.json"), "{").unwrap();
        assert!(read(&base).is_err());
        save(&base, &choice).unwrap();
        assert_eq!(read(&base).unwrap(), choice);
    }

    #[test]
    fn a_file_that_does_not_say_whose_it_is_counts_as_damaged() {
        let base = fixture();
        let path = base.join("desktop/model/local/last.json");
        let choice = Choice {
            model: Some("chatgpt:gpt-tide".into()),
            ..Choice::default()
        };
        for damaged in [
            json!({}),
            json!([]),
            json!({"project":"local"}),
            json!({"project":"local","version":"2"}),
            json!({"project":"local","version":0}),
            json!({"project":null,"version":1}),
        ] {
            save(&base, &choice).unwrap();
            crate::storage::tests::store(&path, &damaged.to_string());
            assert!(read(&base).is_err(), "{damaged}");
            save(&base, &choice).unwrap();
            assert_eq!(read(&base).unwrap(), choice);
        }
        // The same missing owner on a newer document does not allow
        // the window to replace it as damaged.
        let newer = crate::storage::tests::store(&path, r#"{"version":2}"#);
        assert!(save(&base, &choice).is_err());
        assert_eq!(fs::read(&path).unwrap(), newer);
    }

    #[test]
    fn a_file_that_could_not_be_read_whole_stays_until_the_user_clears_it() {
        let base = fixture();
        let path = base.join("desktop/model/local/last.json");
        let choice = Choice {
            model: Some("chatgpt:gpt-tide".into()),
            ..Choice::default()
        };
        let long = format!("{}{{}}", " ".repeat(CAP as usize));
        let stays = |what: &str| {
            assert!(read(&base).is_err(), "{what}");
            for choice in [&choice, &Choice::default()] {
                assert!(save(&base, choice).is_err(), "{what}");
                assert!(path.exists(), "{what}");
            }
        };
        save(&base, &choice).unwrap();
        fs::write(&path, &long).unwrap();
        stays("too long");
        assert_eq!(fs::read_to_string(&path).unwrap(), long);
        clear(&base).unwrap();
        assert!(!path.exists());

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            save(&base, &choice).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
            // Whoever may read everything finds a whole file here.
            if fs::read(&path).is_err() {
                stays("unreadable");
                clear(&base).unwrap();
                assert!(!path.exists());
            }
        }
    }

    #[test]
    fn a_file_of_a_newer_axio_stays_as_it_is() {
        let base = fixture();
        let path = base.join("desktop/model/local/last.json");
        let choice = Choice {
            model: Some("chatgpt:gpt-tide".into()),
            ..Choice::default()
        };
        save(&base, &choice).unwrap();
        for (field, other) in [
            ("version", json!(2)),
            ("version", json!(1.5)),
            ("project", json!("elsewhere")),
        ] {
            let mut doc: Value =
                serde_json::from_str(&crate::storage::tests::stored(&path)).unwrap();
            doc[field] = other;
            let before = fs::read(&path).unwrap();
            let newer = crate::storage::tests::store(&path, &doc.to_string());
            assert!(read(&base).is_err());
            assert!(save(&base, &choice).is_err(), "{field}");
            assert!(save(&base, &Choice::default()).is_err(), "{field}");
            assert_eq!(fs::read(&path).unwrap(), newer);
            fs::write(&path, before).unwrap();
        }
        // Whoever clears the saved settings means this one as well.
        fs::write(&path, r#"{"version":2}"#).unwrap();
        clear(&base).unwrap();
        assert!(!path.exists());
        clear(&base).unwrap();
    }

    // What an Axio that knows of no other agent does with the file: it takes
    // the two fields it knows and leaves the rest alone.
    fn read_as_before(doc: &Value) -> (Option<&str>, Option<&str>) {
        assert_eq!(doc["version"], 1);
        (doc["model"].as_str(), doc["reasoning"].as_str())
    }

    #[test]
    fn a_level_this_window_does_not_know_leaves_the_model_usable() {
        let base = fixture();
        let path = base.join("desktop/model/local/last.json");
        let mut choice = Choice {
            model: Some("chatgpt:gpt-tide".into()),
            ..Default::default()
        };
        save(&base, &choice).unwrap();
        let original =
            json!({"project":"local","version":1,"model":choice.model,"reasoning":"tidal"});
        crate::storage::tests::store(&path, &original.to_string());
        assert_eq!(read(&base).unwrap(), choice);
        choice.model = Some("chatgpt:gpt-bay".into());
        save(&base, &choice).unwrap();
        let kept: Value = serde_json::from_str(&crate::storage::tests::stored(&path)).unwrap();
        assert_eq!(kept["reasoning"], "tidal");
        assert_eq!(read(&base).unwrap(), choice);
        choice.reasoning = Some("high");
        save(&base, &choice).unwrap();
        assert_eq!(read(&base).unwrap(), choice);
    }

    #[test]
    fn an_agent_that_cannot_be_chosen_here_is_passed_over_and_its_file_stays() {
        let base = fixture();
        let path = base.join("desktop/model/local/last.json");
        let mut choice = Choice {
            model: Some("chatgpt:gpt-tide".into()),
            reasoning: Some("high"),
            agent: Some(Other {
                id: "reef-1".into(),
                name: "Reef agent".into(),
            }),
        };
        save(&base, &choice).unwrap();
        let before = fs::read(&path).unwrap();
        choice.agent = None;
        assert_eq!(read(&base).unwrap(), choice);
        assert_eq!(fs::read(&path).unwrap(), before);
        for next in [
            Choice {
                model: Some("openai:reef".into()),
                ..Choice::default()
            },
            Choice::default(),
        ] {
            save(&base, &next).unwrap();
            let kept: Value = serde_json::from_str(&crate::storage::tests::stored(&path)).unwrap();
            assert_eq!(kept["agent"], json!({"id":"reef-1","name":"Reef agent"}));
            assert_eq!(read(&base).unwrap(), next);
        }
        clear(&base).unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn another_agent_is_kept_beside_the_model_that_an_older_axio_goes_on_with() {
        crate::agents::tests::OFFERED.set(true);
        let base = fixture();
        let path = base.join("desktop/model/local/last.json");
        let stored =
            || serde_json::from_str::<Value>(&crate::storage::tests::stored(&path)).unwrap();
        let mut choice = Choice {
            model: Some("chatgpt:gpt-tide".into()),
            reasoning: Some("high"),
            agent: None,
        };
        save(&base, &choice).unwrap();
        // Axio's own agent is written as it always was.
        let fields: Vec<_> = stored().as_object().unwrap().keys().cloned().collect();
        assert_eq!(fields, ["model", "reasoning", "project", "version"]);

        choice.agent = Some(Other {
            id: "reef-1".into(),
            name: "Reef agent".into(),
        });
        save(&base, &choice).unwrap();
        assert_eq!(read(&base).unwrap(), choice);
        let doc = stored();
        assert_eq!(
            read_as_before(&doc),
            (Some("chatgpt:gpt-tide"), Some("high"))
        );

        // The agent alone is worth keeping too.
        let alone = Choice {
            agent: choice.agent.clone(),
            ..Choice::default()
        };
        save(&base, &alone).unwrap();
        assert_eq!(read(&base).unwrap(), alone);
        assert_eq!(read_as_before(&stored()), (None, None));

        // A choice made in the older one has no agent, and it is the newest.
        choice.agent = None;
        save(&base, &choice).unwrap();
        assert_eq!(read(&base).unwrap(), choice);
    }

    #[test]
    fn an_agent_that_no_list_could_hold_is_refused() {
        let named = |id: &str, name: &str| json!({"model":null,"reasoning":null,"agent":{"id":id,"name":name}});
        assert!(Choice::read(&named("claude", "Claude Code")).is_some());
        for wrong in [
            named("", "Reef"),
            named("-reef", "Reef"),
            named("a/b", "Reef"),
            named(&"a".repeat(65), "Reef"),
            named("reef", " "),
            named("reef", "-Reef"),
            named("reef", "Re\u{202e}ef"),
            named("reef", "Re\nef"),
            named("reef", &"a".repeat(101)),
            json!({"model":null,"reasoning":null,"agent":"reef"}),
        ] {
            assert!(Choice::read(&wrong).is_none(), "{wrong}");
        }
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
