//! What worktrees do with the app's own set-up, data folder and Trash. The rest
//! is tested where it is made.
use super::made::Made;
use super::remove::{self, Verdict};
use super::task::{self, fixture::*};
use super::{own_data, setup, trash::Trash};
use crate::drafts::setup::Setup;
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::symlink;
use std::path::Path;

const THERE: &str = "This project’s own Axio settings changed in the new folder.";
const HERE: &str = "This project’s own Axio settings changed after you agreed.";
const HOLDS: &str =
    "This folder also holds the repository itself or Axio's own data, so Axio never removes it.";

/// A project, and a worktree of it that Axio has just made.
fn made() -> (Fixture, Made) {
    let repo = fixture();
    let made = task::create(&task::prepare(&repo.main(), "fix", "").unwrap()).unwrap();
    (repo, made)
}

/// A folder of the test, never the Trash of this computer.
fn trash(repo: &Fixture) -> Trash {
    let folder = repo.0.join("trash");
    fs::create_dir(&folder).unwrap();
    Trash::Folder(folder)
}

#[test]
fn only_what_axio_copied_becomes_a_part_of_the_answer() {
    const RULE: &str = ".axio/project-settings.json";
    const OWN: &str = ".axio/local-settings.json";
    let repo = fixture();
    let main = repo.main();
    fs::write(main.join(".git/info/exclude"), "local*\n").unwrap();
    fs::create_dir(main.join(".axio")).unwrap();
    fs::write(main.join(OWN), "{\"deny\":[]}\r\n").unwrap();
    let chosen = Setup {
        files: vec![OWN.into()],
        command: String::new(),
    };
    let plan = setup::prepare(&main, &chosen).unwrap();
    assert_eq!(plan.files.len(), 1);
    let arrived = |to: &Path, name: &str| plan.arrived(to, name);
    let copied = |name: &str| {
        let made = task::create(&task::prepare(&main, name, "").unwrap()).unwrap();
        setup::copy(&plan, &made.folder, &Default::default()).unwrap();
        made
    };
    let made = copied("same");
    assert_eq!(made.unchanged(), Err(THERE));
    let made = made.copied(arrived);
    assert_eq!(made.unchanged(), Ok(()));
    fs::write(made.folder.join(OWN), "{}\n").unwrap();
    assert_eq!(made.unchanged(), Err(THERE));

    // Something else wrote there while Axio copied.
    let made = copied("edited");
    fs::write(made.folder.join(OWN), "{\"deny\":{}}\r\n").unwrap();
    assert_eq!(made.copied(arrived).unchanged(), Err(THERE));
    let made = copied("added");
    fs::write(made.folder.join(RULE), "{}\n").unwrap();
    assert_eq!(made.copied(arrived).unchanged(), Err(THERE));

    // The answer was given for the rules of the project at the time.
    let made = copied("home").copied(arrived);
    assert_eq!(made.unchanged(), Ok(()));
    fs::write(main.join(RULE), "{}\n").unwrap();
    assert_eq!(made.unchanged(), Err(HERE));
    fs::remove_file(main.join(RULE)).unwrap();
    assert_eq!(made.unchanged(), Ok(()));
}

#[cfg(unix)]
#[test]
fn a_link_to_axio_data_is_checked_again_after_review_and_on_undo() {
    // The child alone gets a different data folder. The link starts outside
    // the worktree and later points into it without changing a file there.
    const CHILD: &str = "AXIO_TEST_DATA_LINK";
    if std::env::var_os(CHILD).is_none() {
        let temp = crate::project::fixture();
        let (_, here) = module_path!().split_once("::").unwrap();
        let test = "a_link_to_axio_data_is_checked_again_after_review_and_on_undo";
        let name = format!("{here}::{test}");
        let run = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &name])
            .env("AXIO_DIR", temp.join("data"))
            .env(CHILD, "1")
            .output()
            .unwrap();
        let out = String::from_utf8_lossy(&run.stdout);
        assert!(run.status.success() && out.contains("1 passed;"), "{run:?}");
        return;
    }
    let (repo, made) = made();
    let trash = trash(&repo);
    let data = crate::places::data_dir().unwrap();
    symlink(repo.main(), &data).unwrap();
    let plan = remove::prepare(&repo.main(), &made.row, &own_data).unwrap();
    assert_eq!(plan.verdict, Verdict::Saved);
    fs::remove_file(&data).unwrap();
    symlink(made.folder.join("folder"), &data).unwrap();
    let before = repo.files();
    let again = remove::prepare(&repo.main(), &made.row, &own_data);
    assert_eq!(again.unwrap_err(), HOLDS);
    let done = remove::remove(&plan, false, &own_data, &|folder, which| {
        trash.take(folder, which)
    });
    assert_eq!(done, Err(HOLDS.into()));
    assert_eq!(
        remove::undo(&made, &own_data, &|folder, which| trash.take(folder, which)),
        None
    );
    assert!(repo.files() == before);
}

/// It opens like any folder, and nothing of it changes.
#[cfg(unix)]
#[test]
fn a_folder_that_git_no_longer_knows_still_opens() {
    let (repo, made) = made();
    let trash = trash(&repo);
    let plan = remove::prepare(&repo.main(), &made.row, &own_data).unwrap();
    assert_eq!(
        remove::remove(&plan, false, &own_data, &|folder, which| trash
            .take(folder, which)),
        Ok(())
    );
    let mut there = fs::read_dir(repo.0.join("trash")).unwrap();
    fs::rename(there.next().unwrap().unwrap().path(), &made.folder).unwrap();
    let before = repo.files();
    let project = crate::project::Project::open(&made.folder).unwrap();
    assert_eq!(project.root, made.folder);
    let looked = crate::changes::inspect(&made.folder);
    assert_eq!(looked.err(), Some(axio_git::changes::link::LOST));
    assert!(repo.files() == before);
}

/// Something else can take its place after the last check, right before the
/// folder moves.
#[test]
fn another_folder_that_took_its_place_is_put_back() {
    let (repo, made) = made();
    let (trash, elsewhere) = (trash(&repo), repo.beside("elsewhere"));
    let plan = remove::prepare(&repo.main(), &made.row, &own_data).unwrap();
    let before = repo.files();
    let done = remove::remove(&plan, false, &own_data, &|folder, which| {
        fs::rename(folder, &elsewhere).unwrap();
        fs::create_dir(folder).unwrap();
        fs::write(folder.join("mine.txt"), "mine\n").unwrap();
        trash.take(folder, which)
    });
    let why = done.unwrap_err();
    assert!(why.contains("Another folder"), "{why}");
    let mine = fs::read_to_string(made.folder.join("mine.txt"));
    assert_eq!(mine.unwrap(), "mine\n");
    fs::remove_dir_all(&made.folder).unwrap();
    fs::rename(&elsewhere, &made.folder).unwrap();
    // The Trash is empty, and Git's record is whole.
    assert!(repo.files() == before);
    assert_eq!(made.stands(), Ok(()));
}

#[test]
fn a_folder_that_cannot_go_to_the_trash_stays() {
    let (repo, made) = made();
    fs::write(made.folder.join("mine.txt"), "mine\n").unwrap();
    let plan = remove::prepare(&repo.main(), &made.row, &own_data).unwrap();
    let before = repo.files();
    let none = Trash::Folder(repo.0.join("no such trash"));
    let take = |folder: &Path, which| none.take(folder, which);
    let why = remove::remove(&plan, true, &own_data, &take).unwrap_err();
    assert!(why.contains("so nothing was removed"), "{why}");
    assert!(repo.files() == before);
    assert_eq!(made.stands(), Ok(()));
}
