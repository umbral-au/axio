//! What worktrees do with the app's own set-up, data folder and Trash. The rest
//! is tested where it is made.
use super::setup;
use super::task::{self, fixture::fixture};
use crate::drafts::setup::Setup;
use std::fs;
use std::path::Path;

const THERE: &str = "This project’s own Axio settings changed in the new folder.";
const HERE: &str = "This project’s own Axio settings changed after you agreed.";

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
