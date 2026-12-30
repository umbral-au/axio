//! A worktree that Axio just made. Its set-up can take minutes, and its prompt
//! can wait for days. By the time the agent starts there, or the folder goes
//! again, something else can stand in its place.
use super::task::{OwnSettings, SETTINGS, differ, number, own_settings, text};
use super::{Place, Worktree, registered, repository, same, scan, setup};
use axio_git::run::TIME;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

const REPLACED: &str = "The new folder was moved or replaced.";
const SWITCHED: &str = "The new folder is on another branch now.";
const COMMITTED: &str = "The new folder is at another commit now.";
const RULES: &str = "This project’s own Axio settings changed in the new folder.";
const HOME_RULES: &str = "This project’s own Axio settings changed after you agreed.";

/// Tells a folder from a later one at the same place. The system can give that
/// one the same number again, but not the same time.
pub(super) type Mark = ((u64, u64), Option<SystemTime>);

pub(super) fn mark(folder: &Path) -> Option<Mark> {
    of(&axio_files::disk::read(folder).ok()?)
}

fn of(folder: &File) -> Option<Mark> {
    Some((number(folder)?, folder.metadata().ok()?.created().ok()))
}

/// The same in words, for a file. The number of a volume is left out, since
/// it can be another one after a restart of the computer.
pub fn tag(folder: &Path) -> Option<String> {
    let ((_, number), born) = mark(folder)?;
    let born = born.and_then(|born| born.duration_since(SystemTime::UNIX_EPOCH).ok());
    Some(format!("{number}-{}", born.unwrap_or_default().as_nanos()))
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Made {
    pub folder: PathBuf,
    pub row: Worktree,
    /// Where Git keeps its records of this worktree.
    records: PathBuf,
    marks: [Mark; 2],
    pub(super) settings: OwnSettings,
    /// The project that it was made from, with its settings at the review.
    project: (PathBuf, OwnSettings),
}

impl Made {
    pub(super) fn find(
        folder: &Path,
        row: &Worktree,
        project: (PathBuf, OwnSettings),
    ) -> Result<Self, &'static str> {
        let folder = registered(folder, row)?;
        let place = Place::find(&folder, Instant::now() + TIME)?.ok_or(REPLACED)?;
        let marks = [&folder, &place.admin].map(|path| mark(path));
        let [Some(one), Some(two)] = marks else {
            return Err(REPLACED);
        };
        Ok(Self {
            settings: own_settings(&folder),
            row: row.clone(),
            records: place.admin,
            marks: [one, two],
            folder,
            project,
        })
    }

    /// Whether it is in the very folder that Axio made for it.
    pub(super) fn stands_in(&self, folder: Mark) -> bool {
        self.marks[0] == folder
    }

    /// Opens the folder, if its path still leads to the one that Axio made.
    pub fn open(&self) -> Result<File, &'static str> {
        let folder = axio_files::disk::read(&self.folder).ok();
        let folder = folder.filter(|there| of(there).is_some_and(|mark| self.stands_in(mark)));
        folder.ok_or(REPLACED)
    }

    /// Whether the folder is still the one that Axio made, on the same branch
    /// and commit, or else why not.
    pub fn stands(&self) -> Result<(), &'static str> {
        let deadline = Instant::now() + TIME;
        let place = repository(&self.folder, deadline).map_err(|_| REPLACED)?;
        let rows = scan(&place, deadline)?.rows;
        let row = rows.iter().find(|row| same(&row.path, &self.row.path));
        let row = row.ok_or(REPLACED)?;
        let now = Self::find(&self.folder, row, self.project.clone()).map_err(|_| REPLACED)?;
        if (&now.records, &now.marks) != (&self.records, &self.marks) {
            return Err(REPLACED);
        }
        if now.row.branch != self.row.branch {
            return Err(SWITCHED);
        }
        if now.row.head != self.row.head {
            return Err(COMMITTED);
        }
        Ok(())
    }

    /// Whether the user's answer still holds for it, or else why not.
    pub fn unchanged(&self) -> Result<(), &'static str> {
        self.stands()?;
        let (project, settings) = &self.project;
        if own_settings(project) != *settings {
            return Err(HOME_RULES);
        }
        match differ(&own_settings(&self.folder), &self.settings) {
            true => Err(RULES),
            false => Ok(()),
        }
    }

    /// The same worktree after Axio copied the files of a plan into it. No
    /// other change to the settings becomes a part of what the user agreed to.
    pub fn copied(&self, plan: &setup::Plan) -> Self {
        let mut made = self.clone();
        for (name, settings) in SETTINGS.iter().zip(&mut made.settings) {
            if let Some(content) = plan.arrived(&self.folder, name) {
                *settings = text(content).map(Some);
            }
        }
        made
    }
}

#[cfg(test)]
mod tests {
    use super::super::task::{create, fixture, prepare};
    use super::*;
    use std::fs;

    #[test]
    fn an_answer_holds_until_the_folder_the_branch_or_the_settings_change() {
        const RULE: &str = ".axio/project-settings.json";
        const OWN: &str = ".axio/local-settings.json";
        let repo = fixture();
        let main = repo.0.join("two words").join("main");
        let make = |name: &str| create(&prepare(&main, name, "").unwrap()).unwrap();
        let git = |folder: &Path, args: &[&str]| {
            let mut git = axio_git::run::git_command();
            let id = [
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
            ];
            let out = git.current_dir(folder).args(id).args(args).output();
            assert!(out.unwrap().status.success(), "{args:?}");
        };

        let made = make("same");
        assert_eq!(made.unchanged(), Ok(()));
        // What the set-up command leaves there is what it is for.
        fs::write(made.folder.join("built.txt"), "built\n").unwrap();
        assert_eq!(made.unchanged(), Ok(()));

        let made = make("switched");
        git(&made.folder, &["switch", "-q", "-c", "other"]);
        assert_eq!(made.unchanged(), Err(SWITCHED));

        let made = make("committed");
        git(
            &made.folder,
            &["commit", "-q", "--allow-empty", "-m", "more"],
        );
        assert_eq!(made.unchanged(), Err(COMMITTED));

        let made = make("moved");
        assert!(made.open().is_ok());
        let there = made.folder.with_file_name("elsewhere");
        fs::rename(&made.folder, &there).unwrap();
        assert_eq!(made.unchanged(), Err(REPLACED));
        assert_eq!(made.open().unwrap_err(), REPLACED);
        fs::create_dir(&made.folder).unwrap();
        assert_eq!(made.open().unwrap_err(), REPLACED);
        fs::copy(there.join(".git"), made.folder.join(".git")).unwrap();
        fs::copy(there.join("a file.txt"), made.folder.join("a file.txt")).unwrap();
        assert_eq!(made.unchanged(), Err(REPLACED));

        for name in [RULE, OWN] {
            let made = make(if name == RULE { "shared" } else { "local" });
            fs::create_dir_all(made.folder.join(".axio")).unwrap();
            fs::write(made.folder.join(name), "{}\n").unwrap();
            assert_eq!(made.stands(), Ok(()));
            assert_eq!(made.unchanged(), Err(RULES), "{name}");
        }
    }

    #[test]
    fn only_what_axio_copied_becomes_a_part_of_the_answer() {
        const RULE: &str = ".axio/project-settings.json";
        const OWN: &str = ".axio/local-settings.json";
        let repo = fixture();
        let main = repo.0.join("two words").join("main");
        fs::write(main.join(".git/info/exclude"), "local*\n").unwrap();
        fs::create_dir(main.join(".axio")).unwrap();
        fs::write(main.join(OWN), "{\"deny\":[]}\r\n").unwrap();
        let chosen = crate::drafts::setup::Setup {
            files: vec![OWN.into()],
            command: String::new(),
        };
        let plan = setup::prepare(&main, &chosen).unwrap();
        assert_eq!(plan.files.len(), 1);
        let copied = |name: &str| {
            let made = create(&prepare(&main, name, "").unwrap()).unwrap();
            setup::copy(&plan, &made.folder, &Default::default()).unwrap();
            made
        };
        let made = copied("same");
        assert_eq!(made.unchanged(), Err(RULES));
        let made = made.copied(&plan);
        assert_eq!(made.unchanged(), Ok(()));
        fs::write(made.folder.join(OWN), "{}\n").unwrap();
        assert_eq!(made.unchanged(), Err(RULES));

        // Something else wrote there while Axio copied.
        let made = copied("edited");
        fs::write(made.folder.join(OWN), "{\"deny\":{}}\r\n").unwrap();
        assert_eq!(made.copied(&plan).unchanged(), Err(RULES));
        let made = copied("added");
        fs::write(made.folder.join(RULE), "{}\n").unwrap();
        assert_eq!(made.copied(&plan).unchanged(), Err(RULES));

        // The answer was given for the rules of the project at the time.
        let made = copied("home").copied(&plan);
        assert_eq!(made.unchanged(), Ok(()));
        fs::write(main.join(RULE), "{}\n").unwrap();
        assert_eq!(made.unchanged(), Err(HOME_RULES));
        fs::remove_file(main.join(RULE)).unwrap();
        assert_eq!(made.unchanged(), Ok(()));
    }
}
