//! Explicitly saved local presentation preferences. No project identity,
//! conversation data, microphone choice, provider or permission is stored.
use super::*;
use crate::writing::{SPELLINGS, Spelling, Style, spelling_name};

const FILE: Location = Location("desktop/preferences", "settings.json");
const CAP: u64 = 8192;

#[derive(PartialEq, Default)]
struct Preferences {
    panes: Panes,
    unwrapped: bool,
    quiet: bool,
    bare: bool,
    muted: bool,
    short: bool,
    wait: bool,
    space: bool,
    symbols: bool,
    new_line: bool,
    spelling: Spelling,
}

impl Preferences {
    fn json(&self) -> Value {
        let mut doc = self.panes.json();
        doc["quiet"] = json!(self.quiet);
        doc["bare_shell"] = json!(self.bare);
        doc["unwrapped"] = json!(self.unwrapped);
        doc["muted"] = json!(self.muted);
        doc["short"] = json!(self.short);
        doc["wait"] = json!(self.wait);
        doc["space_key"] = json!(self.space);
        doc["symbols"] = json!(self.symbols);
        doc["return_new_line"] = json!(self.new_line);
        doc["spelling"] = json!(spelling_name(self.spelling));
        doc
    }
    fn parse(doc: &Value) -> Option<Self> {
        // Settings saved by an earlier build lack the newer choices.
        let newer = |name: &str| match doc.get(name) {
            None => Some(false),
            Some(value) => value.as_bool(),
        };
        Some(Self {
            panes: Panes::parse(doc)?,
            quiet: newer("quiet")?,
            bare: newer("bare_shell")?,
            unwrapped: doc["unwrapped"].as_bool()?,
            muted: doc["muted"].as_bool()?,
            short: doc["short"].as_bool()?,
            wait: doc["wait"].as_bool()?,
            space: newer("space_key")?,
            symbols: newer("symbols")?,
            new_line: newer("return_new_line")?,
            spelling: match doc.get("spelling") {
                None => Spelling::default(),
                Some(name) => SPELLINGS.iter().find(|(_, n)| name == n)?.0,
            },
        })
    }
}

fn read(data: &Path) -> io::Result<Option<Preferences>> {
    let dir = data.join(FILE.0).join("local");
    if !dir.join(FILE.1).try_exists()? {
        return Ok(None);
    }
    let mut store = Store::acquire(data, None, FILE, dir)?;
    store
        .document(CAP)?
        .map(|doc| Preferences::parse(&doc).ok_or_else(reject))
        .transpose()
}

fn save(data: &Path, prefs: Option<&Preferences>) -> io::Result<()> {
    let mut store = Store::acquire(data, None, FILE, data.join(FILE.0).join("local"))?;
    let Some(prefs) = prefs else {
        return store.erase();
    };
    store.document(CAP)?;
    let mut doc = prefs.json();
    doc["project"] = json!(store.id());
    doc["version"] = json!(1);
    store.replace(&doc, CAP)?;
    Ok(())
}

impl crate::Axio {
    pub fn load_preferences(&mut self) {
        let settings = match data_dir().and_then(|d| read(&d)) {
            Ok(Some(settings)) => settings,
            Ok(None) => return,
            Err(_) => {
                self.fail("Could not read Desktop settings. Using defaults.");
                return;
            }
        };
        self.apply_panes(settings.panes);
        self.unwrapped = settings.unwrapped;
        self.quiet = settings.quiet;
        self.bare_shell = settings.bare;
        self.space_key = settings.space;
        self.send_key.new_line = settings.new_line;
        self.writing.spelling = settings.spelling;
        if settings.symbols {
            self.writing.style = Style::Symbols;
        }
        #[cfg(feature = "voice-local")]
        {
            self.replies.muted = settings.muted;
            self.replies.short = settings.short;
            self.voice.wait_for_playback = settings.wait;
        }
    }

    pub fn save_preferences(&mut self, reset: bool) {
        let result = data_dir().and_then(|data| {
            if reset {
                save(&data, None)?;
                self.last_choice = Default::default();
                self.forget_notifications();
                last_choice::save(&data, &self.last_choice)?;
                return notifications::save(None, true).map_err(|_| reject());
            }
            // A build without conversations preserves their saved choices.
            #[cfg(not(feature = "voice-local"))]
            let voice = read(&data)?.unwrap_or_default();
            #[cfg(feature = "voice-local")]
            let voice = Preferences {
                muted: self.replies.muted,
                short: self.replies.short,
                wait: self.voice.wait_for_playback,
                ..Default::default()
            };
            save(
                &data,
                Some(&Preferences {
                    panes: self.current_panes(),
                    unwrapped: self.unwrapped,
                    quiet: self.quiet,
                    bare: self.bare_shell,
                    space: self.space_key,
                    new_line: self.send_key.new_line,
                    symbols: self.writing.style == Style::Symbols,
                    spelling: self.writing.spelling,
                    ..voice
                }),
            )
        });
        match result {
            Ok(()) if reset => self.tell("Saved settings cleared. New windows will use defaults."),
            Ok(()) => self.tell("Preferences saved for new windows."),
            Err(_) => self.fail("Could not update Desktop preferences. Check the data folder."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::fixture;

    #[test]
    fn newer_settings_are_optional_but_never_mistake_text_for_a_boolean() {
        for name in [
            "quiet",
            "bare_shell",
            "space_key",
            "symbols",
            "return_new_line",
        ] {
            let mut doc = Preferences::default().json();
            doc.as_object_mut().unwrap().remove(name);
            let old = Preferences::parse(&doc).unwrap();
            assert_eq!(old.json()[name], false);
            doc[name] = json!(true);
            assert_eq!(Preferences::parse(&doc).unwrap().json()[name], true);
            doc[name] = json!("false");
            assert!(Preferences::parse(&doc).is_none());
        }
    }

    #[test]
    fn an_unknown_spelling_is_refused_and_a_missing_one_is_not() {
        let mut doc = Preferences::default().json();
        assert_eq!(doc["spelling"], "Australian");
        doc["spelling"] = json!("British");
        assert!(Preferences::parse(&doc).unwrap().spelling == Spelling::British);
        for wrong in [json!("Martian"), json!(true), json!(null)] {
            doc["spelling"] = wrong;
            assert!(Preferences::parse(&doc).is_none());
        }
        doc.as_object_mut().unwrap().remove("spelling");
        assert!(Preferences::parse(&doc).unwrap().spelling == Spelling::Australian);
    }

    #[test]
    fn preferences_round_trip_without_workspace_or_device_state() {
        let base = fixture();
        assert!(read(&base).unwrap().is_none());
        assert!(!base.join("desktop").exists());
        let wanted = Preferences {
            panes: Panes::default(),
            unwrapped: true,
            quiet: true,
            bare: true,
            muted: true,
            short: true,
            wait: true,
            space: true,
            symbols: true,
            new_line: true,
            spelling: Spelling::American,
        };
        save(&base, Some(&wanted)).unwrap();
        let got = read(&base).unwrap().unwrap();
        assert!(got == wanted);
        let mut doc = got.json();
        assert!(doc.get("tabs").is_none() && doc.get("microphone").is_none());
        doc["text_percent"] = json!(500);
        assert!(Preferences::parse(&doc).is_none());
        save(&base, None).unwrap();
        assert!(read(&base).unwrap().is_none());
    }
}
