//! Local presentation preferences, each kept as it is chosen. No project
//! identity, conversation data, microphone choice, provider or permission is
//! stored.
use super::notifications::Unsaved;
use super::*;
use crate::saved::delete::list;
use crate::writing::{SPELLINGS, Spelling, Style, spelling_name};
use std::collections::BTreeSet;

const FILE: Location = Location("desktop/preferences", "settings.json");
const CAP: u64 = 8192;
// With this name in the file its sizes are the ones that count. Without it a
// project's own copy still brings its sizes back.
const MARK: &str = "sizes_kept";
const SIZES: [&str; 5] = ["visible", "text_percent", "sidebar", "dock", "terminal"];
const NAMES: [&str; 15] = [
    "visible",
    "text_percent",
    "sidebar",
    "dock",
    "terminal",
    "quiet",
    "bare_shell",
    "unwrapped",
    "muted",
    "short",
    "wait",
    "space_key",
    "symbols",
    "return_new_line",
    "spelling",
];
// The usual value of these sends, signals, speaks, listens or runs something.
// So a value that this version doesn't know counts as the other one.
const CAREFUL: [&str; 5] = ["quiet", "bare_shell", "muted", "wait", "return_new_line"];
// Two windows can write at the same moment.
const PATIENCE: Duration = Duration::from_millis(100);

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

/// What a file says at the start of the app.
struct Kept {
    preferences: Preferences,
    /// These names have a value that this version doesn't know.
    unknown: Vec<&'static str>,
    sizes: bool,
}

/// Takes each value by itself, so one that this version doesn't know costs
/// only its own setting.
fn known(doc: &Value) -> (Preferences, Vec<&'static str>) {
    let mut good = Preferences::default().json();
    let mut unknown = Vec::new();
    for name in NAMES {
        let Some(value) = doc.get(name) else { continue };
        let usual = std::mem::replace(&mut good[name], value.clone());
        if Preferences::parse(&good).is_none() {
            good[name] = if CAREFUL.contains(&name) {
                json!(true)
            } else {
                usual
            };
            unknown.push(name);
        }
    }
    let preferences = Preferences::parse(&good).expect("each value was read");
    (preferences, unknown)
}

fn read(data: &Path) -> io::Result<Option<Kept>> {
    if !data.join(FILE.0).join("local").join(FILE.1).try_exists()? {
        return Ok(None);
    }
    Ok(acquire(data)?.document(CAP)?.map(|doc| {
        let (preferences, unknown) = known(&doc);
        Kept {
            preferences,
            unknown,
            sizes: doc[MARK] == true,
        }
    }))
}

/// Tries again for a moment while another window has the file.
fn acquire(data: &Path) -> io::Result<Store> {
    let end = Instant::now() + PATIENCE;
    loop {
        match Store::acquire(data, None, FILE, data.join(FILE.0).join("local")) {
            Err(e) if e.kind() == io::ErrorKind::Other && Instant::now() < end => {
                std::thread::sleep(Duration::from_millis(5));
            }
            result => return result,
        }
    }
}

/// Text that is no document counts as nothing, because no choice can be missed
/// in it. After any other error the file may still be good.
fn unless_damaged(read: io::Result<Option<Value>>) -> io::Result<Option<Value>> {
    use io::ErrorKind::{InvalidData, UnexpectedEof};
    match read {
        Err(e) if matches!(e.kind(), InvalidData | UnexpectedEof) => Ok(None),
        read => read,
    }
}

/// Keeps one choice, which is what the window has `now` under these names. The
/// rest of the file stays as it is, also what this version doesn't know, but
/// the first choice writes the sizes too.
/// Returns every name for which the file has the same as the window.
fn change(data: &Path, now: &Preferences, names: &[&str]) -> Result<Vec<&'static str>, Unsaved> {
    let mut store = acquire(data)?;
    let now = now.json();
    let read = unless_damaged(store.contents(CAP))?;
    let mut doc = match read.clone().filter(Value::is_object) {
        Some(doc) if doc.get("version").is_some_and(|version| *version != 1) => {
            return Err(Unsaved::Newer);
        }
        Some(doc) if doc["version"] == 1 && doc["project"] == store.id() => doc,
        // Nothing is there, or it is damaged. Earlier versions need each name,
        // and the window has what it read at its start. That may include a
        // choice that failed before, but the file has nobody else's to lose.
        _ => {
            let mut doc = now.clone();
            doc["project"] = json!(store.id());
            doc["version"] = json!(1);
            doc
        }
    };
    if doc[MARK] != true {
        // The first choice takes every size as it is on screen. Those are the
        // defaults if the file couldn't be read at the start.
        let (_, unknown) = known(&doc);
        for name in SIZES.into_iter().filter(|name| !unknown.contains(name)) {
            doc[name] = now[name].clone();
        }
        doc[MARK] = json!(true);
    }
    for name in names {
        doc[*name] = now[*name].clone();
    }
    if read.as_ref() != Some(&doc) {
        store.replace(&doc, CAP)?;
    }
    Ok(NAMES.into_iter().filter(|n| doc[*n] == now[*n]).collect())
}

/// What this window knows about the choices in the file.
#[derive(Default)]
pub(crate) struct Choices {
    /// Somebody chose, so a project's own copy no longer brings its sizes back.
    sizes: bool,
    /// The file has something else for these, because writing them failed.
    failed: BTreeSet<&'static str>,
    /// What Axio said after a reset that did not reach every file.
    pub reset_failed: Option<String>,
    /// The size whose edge somebody is dragging.
    pub dragged: Option<&'static str>,
}

/// Whether this build has the setting. The file always has all of them.
fn is_here(name: &str) -> bool {
    match name {
        "muted" | "short" | "wait" => cfg!(feature = "voice-local"),
        "bare_shell" => cfg!(unix),
        "space_key" => crate::voice::dictation_key::ALONE,
        _ => true,
    }
}

/// What holds for a setting whose value this version doesn't know.
fn holds_meanwhile(name: &str) -> String {
    match name {
        "visible" => "the sidebar is open".into(),
        "text_percent" => "text is 100%".into(),
        "sidebar" => "the sidebar has its usual width".into(),
        "dock" => "the side pane has its usual width".into(),
        "terminal" => "the terminal has its usual height".into(),
        "quiet" => "background signals are off".into(),
        "bare_shell" => "new terminals skip your startup files".into(),
        "unwrapped" => "line wrapping is on".into(),
        "muted" => "spoken replies are muted".into(),
        "short" => "spoken replies have their standard length".into(),
        "wait" => "speaking doesn’t interrupt a reply".into(),
        "space_key" => format!(
            "you dictate with {}",
            crate::keys::hint("right Option", "right Ctrl")
        ),
        "symbols" => "dictation writes sentences".into(),
        "return_new_line" => crate::prompt::send_key::makes_a_new_line(),
        "spelling" => "dictation uses Australian spelling".into(),
        _ => unreachable!("{name} is no setting"),
    }
}

fn unknown_values(names: &[&str]) -> Option<String> {
    let here = names.iter().filter(|name| is_here(name));
    let all: Vec<_> = here.map(|name| holds_meanwhile(name)).collect();
    let which = match all.len() {
        0 => return None,
        1 => "a setting",
        _ => "some settings",
    };
    Some(format!(
        "Axio doesn’t know what is saved for {which}, so {} until you choose again in Settings.",
        list(&all)
    ))
}

/// Names each setting that the next start will have in another way.
fn not_kept(failed: &BTreeSet<&str>) -> Option<String> {
    let twice = failed.contains("visible") && failed.contains("sidebar");
    let all: Vec<_> = NAMES
        .into_iter()
        .filter(|name| failed.contains(name) && !(twice && *name == "visible"))
        .map(|name| match name {
            "visible" | "sidebar" => "the sidebar",
            "text_percent" => "the text size",
            "dock" => "the side pane’s width",
            "terminal" => "the terminal’s height",
            "quiet" => "background signals",
            "bare_shell" => "terminal startup files",
            "unwrapped" => "line wrapping",
            "muted" => "spoken replies",
            "short" => "the length of spoken replies",
            "wait" => "speaking to interrupt replies",
            "space_key" => "the dictation key",
            "symbols" => "the dictation style",
            "return_new_line" => "what Return does",
            "spelling" => "the dictation spelling",
            _ => unreachable!("{name} is no setting"),
        })
        .map(str::to_owned)
        .collect();
    (!all.is_empty()).then(|| {
        format!(
            "Axio couldn’t keep {}. What you chose counts until you close Axio. Check the data folder, then choose again.",
            list(&all)
        )
    })
}

impl crate::Axio {
    pub fn load_preferences(&mut self) {
        let kept = match data_dir().and_then(|d| read(&d)) {
            Ok(Some(kept)) => kept,
            Ok(None) => return,
            Err(_) => {
                self.fail(crate::prompt::send_key::defaults_used());
                return;
            }
        };
        self.choices.sizes = kept.sizes;
        self.apply_preferences(kept.preferences);
        if let Some(said) = unknown_values(&kept.unknown) {
            self.fail(said);
        }
    }

    fn apply_preferences(&mut self, preferences: Preferences) {
        self.apply_panes(preferences.panes);
        self.unwrapped = preferences.unwrapped;
        self.quiet = preferences.quiet;
        self.bare_shell = preferences.bare;
        self.space_key = preferences.space;
        self.send_key.new_line = preferences.new_line;
        self.writing.spelling = preferences.spelling;
        self.writing.style = if preferences.symbols {
            Style::Symbols
        } else {
            Style::Sentences
        };
        #[cfg(feature = "voice-local")]
        {
            self.replies.muted = preferences.muted;
            self.replies.short = preferences.short;
            self.voice.wait_for_playback = preferences.wait;
        }
    }

    fn current_preferences(&self) -> Preferences {
        let spoken = Preferences {
            #[cfg(feature = "voice-local")]
            muted: self.replies.muted,
            #[cfg(feature = "voice-local")]
            short: self.replies.short,
            #[cfg(feature = "voice-local")]
            wait: self.voice.wait_for_playback,
            ..Default::default()
        };
        Preferences {
            panes: Panes {
                visible: self.layout.sidebar_chosen,
                ..self.current_panes()
            },
            unwrapped: self.unwrapped,
            quiet: self.quiet,
            bare: self.bare_shell,
            space: self.space_key,
            new_line: self.send_key.new_line,
            symbols: self.writing.style == Style::Symbols,
            spelling: self.writing.spelling,
            ..spoken
        }
    }

    /// Keeps what somebody just chose for the next start. These are the names
    /// that the choice has in the file.
    pub(crate) fn keep(&mut self, names: &[&'static str]) {
        match self.write_choice(names) {
            Ok(()) => {}
            Err(Unsaved::Newer) => self.fail("A newer version of Axio saved your settings, and Axio leaves them as they are. What you choose here lasts until you close Axio."),
            Err(Unsaved::Failed) => {
                if let Some(said) = not_kept(&self.choices.failed) {
                    self.fail(said);
                }
            }
        }
    }

    /// Writes these once. Trying again later could undo what another window
    /// kept in the meantime. Only a new or damaged file gets everything that
    /// the window has.
    fn write_choice(&mut self, names: &[&'static str]) -> Result<(), Unsaved> {
        self.choices.sizes = true;
        let before = not_kept(&self.choices.failed);
        let written = data_dir()
            .map_err(Unsaved::from)
            .and_then(|data| change(&data, &self.current_preferences(), names));
        match written {
            Ok(same) => {
                self.choices.failed.retain(|name| !same.contains(name));
                // Until then it stays, whatever else was kept.
                if before.is_some() && self.notice.problem == before {
                    self.notice.problem = not_kept(&self.choices.failed);
                }
                Ok(())
            }
            Err(e) => {
                self.choices.failed.extend(names);
                Err(e)
            }
        }
    }

    pub(crate) fn keep_sizes(&mut self) {
        self.keep(&SIZES);
    }

    /// The edge that somebody dragged has its new place.
    pub(crate) fn keep_dragged(&mut self) {
        if let Some(name) = self.choices.dragged.take() {
            self.keep(&[name]);
        }
    }

    /// Whether a project's own copy may still bring its sizes back.
    pub(crate) fn takes_copied_sizes(&self) -> bool {
        !self.choices.sizes
    }

    /// The sizes that a project starts with.
    pub(crate) fn start_sizes(&mut self) {
        if !self.takes_copied_sizes() {
            // Opening the project showed it.
            self.layout.sidebar = self.layout.sidebar_chosen;
        } else if let Some(panes) = self.project().panes {
            self.apply_panes(panes);
        }
    }

    /// Leaves alone what the file has for a setting that this build lacks.
    pub(crate) fn reset_preferences(&mut self) -> Result<(), Unsaved> {
        self.apply_preferences(Preferences::default());
        let here: Vec<_> = NAMES.into_iter().filter(|name| is_here(name)).collect();
        self.write_choice(&here)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::fixture;
    use crate::storage::tests::{store, stored};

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

    fn file(base: &Path) -> PathBuf {
        base.join("desktop/preferences/local/settings.json")
    }

    fn on_disk(base: &Path) -> Value {
        serde_json::from_str(&stored(&file(base))).unwrap()
    }

    #[test]
    fn a_choice_changes_its_own_names_and_nothing_else_in_the_file() {
        let base = fixture();
        change(&base, &Preferences::default(), &["quiet"]).unwrap();
        // Another version may keep more, and in ways that this one doesn't know.
        let mut before = on_disk(&base);
        before["theme"] = json!({"name": "Reef", "contrast": [1.5, null]});
        before["spelling"] = json!("Martian");
        before["dock"] = json!("half");
        before["zoom"] = json!(18446744073709551615u64);
        store(&file(&base), &before.to_string());
        let now = Preferences {
            unwrapped: true,
            bare: true,
            ..Default::default()
        };
        change(&base, &now, &["unwrapped"]).unwrap();
        before["unwrapped"] = json!(true);
        assert_eq!(on_disk(&base), before);
    }

    #[test]
    fn the_first_choice_writes_every_size_down_and_later_ones_only_their_own() {
        let base = fixture();
        let mut now = Preferences::default();
        now.panes.sidebar = 300;
        // What an earlier version saved has no mark.
        change(&base, &Preferences::default(), &NAMES).unwrap();
        let mut earlier = on_disk(&base);
        earlier.as_object_mut().unwrap().remove(MARK);
        store(&file(&base), &earlier.to_string());
        assert!(!read(&base).unwrap().unwrap().sizes);
        now.quiet = true;
        change(&base, &now, &["quiet"]).unwrap();
        let first = on_disk(&base);
        assert_eq!(
            (&first["sidebar"], &first["quiet"]),
            (&json!(300), &json!(true))
        );
        assert_eq!(first[MARK], true);
        now.panes.sidebar = 400;
        now.muted = true;
        change(&base, &now, &["muted"]).unwrap();
        let mut second = first;
        second["muted"] = json!(true);
        assert_eq!(on_disk(&base), second);
    }

    #[test]
    fn a_choice_replaces_a_damaged_file_and_never_one_from_a_newer_version() {
        let base = fixture();
        let now = Preferences {
            quiet: true,
            bare: true,
            ..Default::default()
        };
        let whole = |base: &Path| {
            let doc = on_disk(base);
            // An earlier version needs each of these.
            for name in Preferences::default().json().as_object().unwrap().keys() {
                assert!(doc.get(name).is_some(), "{name} is missing");
            }
            // The window still knows what the file had.
            assert_eq!(
                (&doc["quiet"], &doc["bare_shell"]),
                (&json!(true), &json!(true))
            );
        };
        change(&base, &now, &["quiet"]).unwrap();
        whole(&base);
        let good = stored(&file(&base));
        for damaged in ["{", "[]", "7", "tide", &good[..good.len() / 2]] {
            store(&file(&base), damaged);
            change(&base, &now, &["quiet"]).unwrap();
            whole(&base);
        }
        let newer = good.replace("\"version\":1", "\"version\":2");
        assert_ne!(newer, good);
        let bytes = store(&file(&base), &newer);
        let result = change(&base, &now, &["quiet"]);
        assert!(matches!(result, Err(Unsaved::Newer)));
        assert!(fs::read(file(&base)).unwrap() == bytes);
    }

    #[test]
    fn only_text_that_is_no_document_counts_as_damaged() {
        for text in ["{", "tide", ""] {
            let read = serde_json::from_str(text).map_err(io::Error::from);
            assert!(unless_damaged(read).unwrap().is_none(), "{text}");
        }
        // Such as a disk that fails in the middle of the file.
        for e in [
            io::Error::from_raw_os_error(5),
            io::ErrorKind::PermissionDenied.into(),
            io::ErrorKind::TimedOut.into(),
            reject(),
        ] {
            let said = e.to_string();
            assert!(unless_damaged(Err(e)).is_err(), "{said}");
        }
    }

    #[test]
    fn a_file_that_cannot_be_read_stays_as_it_is() {
        let base = fixture();
        let now = Preferences::default();
        change(&base, &now, &["quiet"]).unwrap();
        let mut doc = on_disk(&base);
        doc["quiet"] = json!(true);
        let good = doc.to_string();
        doc["theme"] = json!("reef".repeat(CAP as usize));
        let long = store(&file(&base), &doc.to_string());
        let refused = |base: &Path| {
            let result = change(base, &now, &["unwrapped"]);
            assert!(matches!(result, Err(Unsaved::Failed)));
        };
        refused(&base);
        assert!(fs::read(file(&base)).unwrap() == long);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let bytes = store(&file(&base), &good);
            let allow = |mode| {
                fs::set_permissions(file(&base), PermissionsExt::from_mode(mode)).unwrap();
            };
            allow(0o000);
            refused(&base);
            allow(0o600);
            assert!(fs::read(file(&base)).unwrap() == bytes);
        }
        // Once it can be read again, only the choice changes.
        store(&file(&base), &good);
        let now = Preferences {
            unwrapped: true,
            ..now
        };
        change(&base, &now, &["unwrapped"]).unwrap();
        let kept = on_disk(&base);
        assert_eq!(
            (&kept["quiet"], &kept["unwrapped"]),
            (&json!(true), &json!(true))
        );
    }

    #[test]
    fn a_choice_tells_which_names_the_file_has_like_the_window() {
        let base = fixture();
        let mut now = Preferences::default();
        now.panes.sidebar = 300;
        // The first choice writes them all.
        assert_eq!(change(&base, &now, &["quiet"]).unwrap(), NAMES);
        let other = Preferences {
            new_line: true,
            ..Default::default()
        };
        change(&base, &other, &["return_new_line", "sidebar"]).unwrap();
        let same = change(&base, &now, &["unwrapped"]).unwrap();
        let differs: Vec<_> = NAMES.into_iter().filter(|n| !same.contains(n)).collect();
        assert_eq!(differs, ["sidebar", "return_new_line"]);
    }

    #[test]
    fn a_failure_names_each_setting_once() {
        let said = |names: &[&'static str]| not_kept(&names.iter().copied().collect());
        assert_eq!(said(&[]), None);
        assert_eq!(
            said(&["text_percent"]).unwrap(),
            "Axio couldn’t keep the text size. What you chose counts until you close Axio. Check the data folder, then choose again."
        );
        for one in [&["visible"][..], &["sidebar"], &["visible", "sidebar"]] {
            assert!(said(one).unwrap().contains(" keep the sidebar. "));
        }
        assert!(said(&SIZES).unwrap().contains(
            " keep the text size, the sidebar, the side pane’s width and the terminal’s height. "
        ));
        let all = said(&NAMES).unwrap();
        assert_eq!(all.matches(',').count(), NAMES.len() - 2);
    }

    #[test]
    fn a_choice_waits_a_moment_for_another_window_and_then_says_so() {
        let base = fixture();
        let now = Preferences::default();
        change(&base, &now, &["quiet"]).unwrap();
        let dir = file(&base).parent().unwrap().to_owned();
        let hold = || Store::acquire(&base, None, FILE, dir.clone()).unwrap();
        // On a busy machine the other window can let go too late. The choice may
        // give up then, but never before its time is over.
        let came_through = (0..20).any(|_| {
            let held = hold();
            let (begin, begun) = std::sync::mpsc::channel();
            std::thread::scope(|s| {
                s.spawn(move || {
                    begun.recv().unwrap();
                    std::thread::sleep(PATIENCE / 4);
                    drop(held);
                });
                let start = Instant::now();
                begin.send(()).unwrap();
                let result = change(&base, &now, &["quiet"]);
                let took = start.elapsed();
                assert!(result.is_ok() || took >= PATIENCE, "{took:?}");
                result.is_ok()
            })
        });
        assert!(came_through);
        let _held = hold();
        assert!(matches!(
            change(&base, &now, &["quiet"]),
            Err(Unsaved::Failed)
        ));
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
        change(&base, &wanted, &NAMES).unwrap();
        let got = read(&base).unwrap().unwrap();
        assert!(got.preferences == wanted && got.unknown.is_empty() && got.sizes);
        let mut doc = got.preferences.json();
        assert!(doc.get("tabs").is_none() && doc.get("microphone").is_none());
        let written = doc.as_object().unwrap();
        assert!(written.len() == NAMES.len() && NAMES.iter().all(|n| written.contains_key(*n)));
        doc["text_percent"] = json!(500);
        assert!(Preferences::parse(&doc).is_none());
        change(&base, &Preferences::default(), &NAMES).unwrap();
        let reset = read(&base).unwrap().unwrap();
        assert!(reset.preferences == Preferences::default() && reset.sizes);
    }

    #[test]
    fn a_value_that_this_version_does_not_know_costs_only_its_own_setting() {
        let base = fixture();
        // Nothing here is what the setting has without a choice.
        let wanted = || {
            let panes = Panes {
                visible: false,
                text_size: crate::theme::TextSize::read(120).unwrap(),
                sidebar: 300,
                dock: 500,
                terminal: Some(200),
            };
            Preferences {
                panes,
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
            }
        };
        change(&base, &wanted(), &NAMES).unwrap();
        let good = on_disk(&base);
        let usual = Preferences::default().json();
        for name in NAMES {
            for value in [json!(125), json!("125"), json!([true]), json!({"on": 1})] {
                if name == "sidebar" || name == "dock" || name == "terminal" {
                    // A number is a width that this version knows.
                    if value == json!(125) {
                        continue;
                    }
                }
                let mut doc = good.clone();
                doc[name] = value;
                store(&file(&base), &doc.to_string());
                let kept = read(&base).unwrap().unwrap();
                assert_eq!(kept.unknown, [name]);
                let mut expected = wanted().json();
                expected[name] = match name {
                    "quiet" | "bare_shell" | "muted" | "wait" | "return_new_line" => json!(true),
                    _ => usual[name].clone(),
                };
                assert_eq!(kept.preferences.json(), expected);

                // Another choice leaves it as it was, and only its own ends it.
                let other = if name == "short" { "symbols" } else { "short" };
                let now = Preferences {
                    short: false,
                    symbols: false,
                    ..kept.preferences
                };
                change(&base, &now, &[other]).unwrap();
                doc[other] = json!(false);
                assert_eq!(on_disk(&base), doc);
                change(&base, &now, &[name]).unwrap();
                assert!(read(&base).unwrap().unwrap().unknown.is_empty());
            }
        }
    }

    #[test]
    fn writing_every_size_down_leaves_one_that_this_version_does_not_know() {
        let base = fixture();
        change(&base, &Preferences::default(), &["quiet"]).unwrap();
        let mut doc = on_disk(&base);
        doc.as_object_mut().unwrap().remove(MARK);
        doc["text_percent"] = json!(125);
        store(&file(&base), &doc.to_string());
        let mut now = Preferences::default();
        now.panes.sidebar = 300;
        change(&base, &now, &["quiet"]).unwrap();
        (doc["sidebar"], doc[MARK]) = (json!(300), json!(true));
        assert_eq!(on_disk(&base), doc);
    }

    #[test]
    fn the_start_names_what_holds_for_each_unknown_value_in_one_message() {
        for name in NAMES {
            let here = match name {
                "muted" | "short" | "wait" => cfg!(feature = "voice-local"),
                "bare_shell" => cfg!(unix),
                // Every other build always dictates with Ctrl+Space.
                "space_key" => cfg!(any(axio_apple_voice, windows)),
                _ => true,
            };
            assert_eq!(unknown_values(&[name]).is_some(), here, "{name}");
        }
        assert_eq!(unknown_values(&[]), None);
        let text = "Axio doesn’t know what is saved for a setting, so text is 100% until you choose again in Settings.";
        assert_eq!(unknown_values(&["text_percent"]).unwrap(), text);
        let several = unknown_values(&["text_percent", "quiet", "return_new_line"]).unwrap();
        assert!(
            several.contains("some settings, so text is 100%, background signals are off and ")
        );
        assert!(
            several.contains(" makes a new line until you choose"),
            "{several}"
        );
    }

    /// What Axio 0.1.0-alpha.3 needs in this file. It takes defaults for all
    /// of them if one is missing or has another kind of value.
    #[test]
    fn an_earlier_version_can_read_what_a_choice_writes() {
        let base = fixture();
        for name in NAMES {
            change(&base, &Preferences::default(), &[name]).unwrap();
        }
        let doc = on_disk(&base);
        assert_eq!(
            (&doc["version"], &doc["project"]),
            (&json!(1), &json!("local"))
        );
        for name in [
            "visible",
            "unwrapped",
            "quiet",
            "bare_shell",
            "muted",
            "short",
            "wait",
            "space_key",
            "symbols",
        ] {
            assert!(doc[name].is_boolean(), "{name}");
        }
        for name in ["text_percent", "sidebar", "dock"] {
            assert!(doc[name].is_u64(), "{name}");
        }
        assert!(doc["terminal"].is_null() && doc["spelling"] == "Australian");
    }

    #[test]
    fn choosing_what_the_file_has_already_writes_nothing() {
        let base = fixture();
        change(&base, &Preferences::default(), &["quiet"]).unwrap();
        let long_ago = UNIX_EPOCH + Duration::from_secs(1_000_000_000);
        fs::File::options()
            .write(true)
            .open(file(&base))
            .unwrap()
            .set_modified(long_ago)
            .unwrap();
        change(&base, &Preferences::default(), &["quiet", "sidebar"]).unwrap();
        let written = fs::metadata(file(&base)).unwrap().modified().unwrap();
        assert_eq!(written, long_ago);
    }
}
