//! What the user wants in each new worktree of a project: the names of files
//! that Git ignores, and one command. The user chooses both in Axio. A project
//! cannot, since its command would be somebody else's program.
use super::*;
use std::time::{Duration, Instant};

const FILE: Location = Location("desktop/worktrees", "setup.json");
const CAP: u64 = 512 * 1024;
pub const FILES: usize = 64;
const NAME: usize = 1024;
const COMMAND: usize = 1024;
const WAIT: Duration = Duration::from_secs(1);

/// Names only. What the files hold is never kept here.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Setup {
    pub files: Vec<String>,
    pub command: String,
}

impl Setup {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.command.is_empty()
    }
}

/// A path below the project, written with slashes, that no system or display
/// could take for another one.
pub fn named(name: &str) -> bool {
    name.len() <= NAME
        && crate::agent::review_text::visible(name, false)
        && !name.contains('\\')
        && name.split('/').all(|part| {
            !matches!(part, "" | "." | "..")
                && !part.eq_ignore_ascii_case(".git")
                && (!cfg!(windows) || crate::disk::windows_name(part))
        })
}

/// Why a command cannot be kept.
pub fn refused(command: &str) -> Option<&'static str> {
    if command.trim() != command
        || command.is_empty()
        || command.len() > COMMAND
        || !crate::agent::review_text::visible(command, false)
    {
        return Some("Use one line of up to 1,024 bytes for the command.");
    }
    let secret = known_secret(command)
        || credentials(command, &[])
        || tokens(command).any(|(_, token)| opaque(token) && !readable(token));
    secret.then_some(
        "This command seems to hold a password or a key. Axio does not keep one. Let the command read it from a file.",
    )
}

fn usable(setup: &Setup) -> bool {
    setup.files.len() <= FILES
        && setup.files.iter().all(|name| named(name))
        && (setup.command.is_empty() || refused(&setup.command).is_none())
}

/// Another window holds the file only while it reads or changes it.
pub(crate) fn wait(data: &Path, main: &Path, file: Location) -> io::Result<Store> {
    let end = Instant::now() + WAIT;
    loop {
        match Store::lock_at(data, main, file) {
            Err(_) if Instant::now() < end => std::thread::sleep(Duration::from_millis(10)),
            done => return done,
        }
    }
}

/// The choices of a project. No other window can change them until this goes.
pub struct Choices(Store);

impl Choices {
    pub fn open(data: &Path, main: &Path) -> io::Result<Self> {
        wait(data, main, FILE).map(Self)
    }

    pub fn read(&mut self) -> io::Result<Setup> {
        let Some(doc) = self.0.document(CAP)? else {
            return Ok(Setup::default());
        };
        let files = doc["files"].as_array().ok_or_else(reject)?.iter();
        let setup = Setup {
            files: files
                .map(|name| name.as_str().map(str::to_owned).ok_or_else(reject))
                .collect::<io::Result<_>>()?,
            command: doc["command"].as_str().ok_or_else(reject)?.to_owned(),
        };
        usable(&setup).then_some(setup).ok_or_else(reject)
    }

    pub fn write(mut self, setup: &Setup) -> io::Result<()> {
        if !usable(setup) {
            return Err(reject());
        }
        // Reading says which file this one replaces, also if it is damaged.
        let _ = self.0.document(CAP);
        if setup.is_empty() {
            return self.0.erase();
        }
        let doc = json!({
            "project": self.0.id(), "version": 1, "files": setup.files, "command": setup.command,
        });
        self.0.replace(&doc, CAP).map(drop)
    }
}

/// Reads the choices. It changes nothing.
pub fn load(data: &Path, main: &Path) -> io::Result<Setup> {
    match FILE.available(data, main) {
        true => Choices::open(data, main)?.read(),
        false => Ok(Setup::default()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::fixture;

    fn setup(files: &[&str], command: &str) -> Setup {
        Setup {
            files: files.iter().map(|name| (*name).to_owned()).collect(),
            command: command.into(),
        }
    }

    fn save(data: &Path, main: &Path, setup: &Setup) -> io::Result<()> {
        Choices::open(data, main)?.write(setup)
    }

    #[test]
    fn each_project_keeps_its_own_until_it_is_empty() {
        let (data, one, two) = (fixture(), fixture(), fixture());
        assert_eq!(load(&data, &one).unwrap(), Setup::default());
        assert!(!data.join("desktop").exists(), "looking created a folder");
        let wanted = setup(&[".env.local", "config/dev settings.json"], "npm ci");
        save(&data, &one, &wanted).unwrap();
        assert_eq!(load(&data, &one).unwrap(), wanted);
        assert_eq!(load(&data, &two).unwrap(), Setup::default());
        let path = FILE.path(&data, &one);
        #[cfg(unix)]
        assert_eq!(path.metadata().unwrap().mode() & 0o777, 0o600);
        save(&data, &one, &Setup::default()).unwrap();
        assert!(!path.exists());
        assert_eq!(load(&data, &one).unwrap(), Setup::default());
    }

    #[test]
    fn one_window_changes_it_at_a_time() {
        let (data, main) = (fixture(), fixture());
        save(&data, &main, &setup(&[], "make")).unwrap();
        let held = Store::lock_at(&data, &main, FILE).unwrap();
        assert!(load(&data, &main).is_err());
        assert!(save(&data, &main, &setup(&[], "other")).is_err());
        drop(held);
        assert_eq!(load(&data, &main).unwrap(), setup(&[], "make"));
    }

    #[test]
    fn names_stay_inside_the_project() {
        for name in [".env.local", "a b/c", "-x", "config/dev.json", "tide 🌊"] {
            assert!(named(name), "{name}");
        }
        for name in [
            "",
            "/etc/hosts",
            "../other",
            "a/../b",
            "a//b",
            "a/",
            "./a",
            ".git/config",
            "sub/.GIT/hooks",
            "a\nb",
            "a\u{202e}b",
            "a\\b",
        ] {
            assert!(!named(name), "{name:?}");
        }
        assert!(!named(&"a".repeat(NAME + 1)));
    }

    #[test]
    fn a_command_is_one_line_without_a_secret() {
        for command in [
            "npm ci",
            "cargo fetch --locked && ./scripts/prepare-development-database.sh",
            "make deps CC=clang",
        ] {
            assert_eq!(refused(command), None, "{command}");
        }
        for command in ["", " ", "a\nb", " a", "a\u{1b}[1m", &"a ".repeat(COMMAND)] {
            assert!(refused(command).unwrap().contains("one line"), "{command}");
        }
        for command in [
            "API_KEY=tide npm ci",
            "login --password=tide",
            "npm ci --token ghp_abcdefghij0123456789",
        ] {
            assert!(refused(command).unwrap().contains("password"), "{command}");
        }
    }

    #[test]
    fn what_axio_could_not_have_written_is_refused() {
        let (data, main) = (fixture(), fixture());
        let many: Vec<_> = (0..=FILES).map(|n| format!("f{n}")).collect();
        for (files, command) in [
            (json!(["../x"]), json!("")),
            (json!(many), json!("")),
            (json!([7]), json!("")),
            (json!("x"), json!("")),
            (json!([]), json!("a\nb")),
            (json!([]), json!(null)),
        ] {
            let mut store = Store::lock_at(&data, &main, FILE).unwrap();
            let _ = store.document(CAP);
            let doc = json!({"project":store.id(),"version":1,"files":files,"command":command});
            store.replace(&doc, CAP).unwrap();
            drop(store);
            assert!(load(&data, &main).is_err(), "{files} {command}");
        }
        assert!(save(&data, &main, &setup(&["/x"], "")).is_err());
        // The next choice replaces it.
        save(&data, &main, &setup(&["x"], "")).unwrap();
        assert_eq!(load(&data, &main).unwrap(), setup(&["x"], ""));
    }
}
