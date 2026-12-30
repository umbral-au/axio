//! The files of published versions, sealed as those versions sealed them. On
//! Windows the bytes on disk belong to one account, so no file from elsewhere
//! can stand in for them: each test seals its own.
use super::*;
use crate::project::{Fixture, fixture};
use crate::storage::last_choice;
use std::io::Write;
use std::path::PathBuf;

const NOW: u64 = 1_798_620_000;
const CHAT: &str = "b30ac6db381a7fe32fd0c47250a6f81593d3df8bbcddecc61cae3e77b8cb7d73";

/// What sealed and opened files in 0.1.0-alpha.2 and 0.1.0-alpha.3, copied
/// from there. Both have the same. It stays as it is when today's changes.
#[cfg(windows)]
mod published {
    use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};

    pub fn protect(mut bytes: Vec<u8>, encrypt: bool) -> Option<Vec<u8>> {
        use std::ptr::{null, null_mut};
        let input = CRYPT_INTEGER_BLOB {
            cbData: bytes.len().try_into().ok()?,
            pbData: bytes.as_mut_ptr(),
        };
        let mut out = CRYPT_INTEGER_BLOB::default();
        // SAFETY: input borrows bytes for this call, output is LocalAlloc-owned.
        unsafe {
            let ok = if encrypt {
                CryptProtectData(
                    &input,
                    null(),
                    null(),
                    null(),
                    null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut out,
                )
            } else {
                CryptUnprotectData(
                    &input,
                    null_mut(),
                    null(),
                    null(),
                    null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut out,
                )
            };
            if ok == 0 || out.pbData.is_null() {
                return None;
            }
            let result = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
            LocalFree(out.pbData.cast());
            Some(result)
        }
    }
}
/// Elsewhere the files are plain text for their owner only.
#[cfg(unix)]
mod published {
    pub fn protect(bytes: Vec<u8>, _: bool) -> Option<Vec<u8>> {
        Some(bytes)
    }
}

/// Folder, the folder in it (`P` is the project's), file, and what the version
/// wrote. `@P` is the project's number and `@R` its path.
type Written = (&'static str, &'static str, &'static str, &'static str);

const ALPHA_2: &[Written] = &[
    (
        "desktop/preferences",
        "local",
        "settings.json",
        r#"{"visible":true,"text_percent":110,"sidebar":290,"dock":400,"terminal":367,"quiet":true,"bare_shell":false,"unwrapped":true,"muted":false,"short":false,"wait":false,"project":"local","version":1}"#,
    ),
    (
        "desktop/drafts",
        "P",
        "drafts.json",
        r#"{"version":1,"project":"@P","edits":{"f:gezeiten-übersicht.txt":{"changed":1798616925,"text":"Ungespeichert: Nebel über der Bucht\nEbbe und Flut\n","base":"bae904af1e09ec6838cca1cb8de455d2973cdd97cd7225d0d8af17c720cfb7c2"},"p:2":{"changed":1798616909,"text":"Noch nicht gesendet: Ebbe prüfen","base":null},"p:6":{"changed":1798616911,"text":"Entwurf: Möwen zählen 🐦","base":null,"shown":""}},"layout":{"state":{"visible":true,"text_percent":110,"sidebar":290,"dock":400,"terminal":367,"version":1,"tabs":[["notes.txt",0],["gezeiten-übersicht.txt",36]],"active":"gezeiten-übersicht.txt"},"changed":1798616931}}"#,
    ),
    (
        "desktop/recent",
        "index",
        "projects.json",
        r#"{"project":"index","version":1,"entries":[{"path":"@R","time":1798616903,"chat":"b30ac6db381a7fe32fd0c47250a6f81593d3df8bbcddecc61cae3e77b8cb7d73"}]}"#,
    ),
    (
        "desktop/recent",
        "open",
        "projects.json",
        r#"{"version":1,"project":"open","opening":false,"projects":[{"path":"@R","chat":null,"keep":"layout","shown":true,"time":1798616749}]}"#,
    ),
    (
        "desktop/queues",
        "P",
        "queues.json",
        r#"{"version":1,"project":"@P","queues":[{"chat":"b30ac6db381a7fe32fd0c47250a6f81593d3df8bbcddecc61cae3e77b8cb7d73","items":[{"text":"Zuerst: wann ist Ebbe?","queued":1798616894},{"text":"Danach: und übermorgen?","queued":1798616898}]}]}"#,
    ),
    (
        "desktop/chats",
        "P",
        "chats.json",
        r#"{"version":1,"project":"@P","updated":1798616871,"chats":{"aa886a66ce784a29b9271189e759d5903f1eaa7de9db82ace8780b040c8988f4":{"pinned":false,"archived":true,"title":"","changed":1798616871},"b30ac6db381a7fe32fd0c47250a6f81593d3df8bbcddecc61cae3e77b8cb7d73":{"pinned":true,"archived":false,"title":"Gezeiten für Zoë","changed":1798616829}}}"#,
    ),
];
const ALPHA_3: &[Written] = &[
    (
        "desktop/dictionary",
        "local",
        "words.json",
        r#"{"project":"local","version":1,"words":[{"heard":"Sankt Pölten","written":"St. Pölten"}]}"#,
    ),
    (
        "desktop/preferences",
        "local",
        "settings.json",
        r#"{"visible":true,"text_percent":110,"sidebar":290,"dock":400,"terminal":367,"quiet":true,"bare_shell":false,"unwrapped":true,"muted":false,"short":false,"wait":false,"space_key":false,"symbols":false,"spelling":"British","project":"local","version":1}"#,
    ),
    (
        "desktop/notifications",
        "local",
        "choice.json",
        r#"{"project":"local","version":1,"offered":false,"needs":false,"failed":true,"done":true}"#,
    ),
    (
        "desktop/model",
        "local",
        "last.json",
        r#"{"model":"anthropic:claude-fable-5-2","reasoning":null,"project":"local","version":1}"#,
    ),
    (
        "desktop/recent",
        "open",
        "projects.json",
        r#"{"version":1,"project":"open","opening":false,"projects":[{"path":"@R","chat":null,"chats":[{"key":"b30ac6db381a7fe32fd0c47250a6f81593d3df8bbcddecc61cae3e77b8cb7d73","state":"Done","unread":false,"time":1798615629}],"keep":"layout","shown":true,"time":1798615542}]}"#,
    ),
];
/// Not in a published version yet.
const NEWER: &[Written] = &[
    (
        "desktop/worktrees",
        "P",
        "setup.json",
        r#"{"project":"@P","version":1,"files":["dev.local"],"command":"make ready"}"#,
    ),
    (
        "desktop/worktrees",
        "P",
        "unfinished.json",
        r#"{"project":"@P","version":1,"folders":["45832-1798617751052274701"]}"#,
    ),
];

struct Spot {
    data: PathBuf,
    root: PathBuf,
    // They remove their folders when they go.
    _folders: [Fixture; 2],
}

impl Spot {
    fn new() -> Self {
        let folders = [fixture(), fixture()];
        Self {
            data: folders[0].canonicalize().unwrap(),
            root: folders[1].canonicalize().unwrap(),
            _folders: folders,
        }
    }

    fn store(&self, (folder, within, name, _): &Written) -> io::Result<Store> {
        let within = match *within {
            "P" => fingerprint(self.root.as_os_str().as_encoded_bytes()),
            other => other.into(),
        };
        let dir = self.data.join(folder).join(within);
        Store::acquire(&self.data, None, Location(folder, name), dir)
    }

    fn text(&self, written: &Written) -> String {
        let path = json!(self.root).to_string();
        let project = fingerprint(self.root.as_os_str().as_encoded_bytes());
        written
            .3
            .replace("@P", &project)
            .replace("@R", path.trim_matches('"'))
    }

    /// Puts bytes where the version kept them, with the rights it gave them.
    fn put(&self, written: &Written, bytes: &[u8]) -> PathBuf {
        let path = self.store(written).unwrap().path.clone();
        let _ = fs::remove_file(&path);
        let mut file = crate::disk::create(&path).unwrap();
        file.write_all(bytes).unwrap();
        path
    }

    /// How much Axio takes from one file, by the way it takes in the app.
    fn taken(&self, written: &Written) -> io::Result<usize> {
        let (data, root) = (&*self.data, &*self.root);
        let mut project = Project::open(root).unwrap();
        Ok(match (written.0, written.1) {
            ("desktop/drafts", _) => Store::open(data, root, NOW)?.entries.len(),
            ("desktop/queues", _) => project.unrecovered(data, CHAT, NOW)?,
            ("desktop/chats", _) => {
                project.open_organization(data, NOW)?;
                project.organization.iter().count()
            }
            ("desktop/recent", "index") => recent::load(data, NOW)?.len(),
            ("desktop/recent", _) => Place::load(data, NOW)?.iter().count(),
            ("desktop/model", _) => {
                usize::from(last_choice::read(data)? != crate::choice::Choice::default())
            }
            ("desktop/dictionary", _) => dictionary::load(data)?.len(),
            ("desktop/worktrees", _) if written.2 == "setup.json" => {
                setup::load(data, root)?.files.len()
            }
            _ => self.store(written)?.document(MAX_DISK)?.iter().count(),
        })
    }
}

#[test]
fn what_published_versions_sealed_opens_and_they_can_open_it_again() {
    for version in [ALPHA_2, ALPHA_3, NEWER] {
        let spot = Spot::new();
        for written in version {
            let text = spot.text(written);
            let sealed = published::protect(text.clone().into_bytes(), true).unwrap();
            let path = spot.put(written, &sealed);
            assert!(spot.taken(written).unwrap() > 0, "{written:?}");
            assert_eq!(fs::read(&path).unwrap(), sealed, "reading changed it");

            let mut store = spot.store(written).unwrap();
            let doc = store.document(MAX_DISK).unwrap().unwrap();
            store.replace(&doc, MAX_DISK).unwrap();
            drop(store);
            let again = fs::read(&path).unwrap();
            #[cfg(windows)]
            assert!(!again.windows(10).any(|part| part == b"\"version\":"));
            let again = published::protect(again, false).unwrap();
            assert_eq!(String::from_utf8(again).unwrap(), text);
        }
    }
}

/// Such as another account's file, a copy from another system or half a file.
/// None is read as if it were Axio's own, and reading replaces none.
#[cfg(windows)]
#[test]
fn no_way_in_takes_bytes_that_this_account_did_not_seal() {
    for version in [ALPHA_2, ALPHA_3, NEWER] {
        let spot = Spot::new();
        for written in version {
            let text = spot.text(written).into_bytes();
            let mut touched = published::protect(text.clone(), true).unwrap();
            let last = touched.len() - 1;
            touched[last] ^= 1;
            let cut = touched[..last / 2].to_vec();
            for bytes in [text, touched, cut] {
                let path = spot.put(written, &bytes);
                assert!(spot.taken(written).is_err(), "{written:?}");
                assert_eq!(fs::read(&path).unwrap(), bytes, "reading changed it");
            }
        }
    }
}
