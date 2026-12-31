use super::*;
use changes::worktrees::task;

fn chosen(files: &[&str], command: &str) -> Setup {
    Setup {
        files: files.iter().map(|name| (*name).to_owned()).collect(),
        command: command.into(),
    }
}

/// A project that ignores two of its files, and its main folder.
fn project() -> (task::fixture::Fixture, PathBuf) {
    let repo = task::fixture::fixture();
    let main = repo
        .0
        .join("two words")
        .join("main")
        .canonicalize()
        .unwrap();
    std::fs::write(main.join(".git/info/exclude"), "*.local\n").unwrap();
    for name in [".env.local", "notes.local"] {
        std::fs::write(main.join(name), "KEY=tide").unwrap();
    }
    (repo, main)
}

fn list(chooser: Chooser) -> Picker {
    let mut rows = Rows::default();
    chooser.search(&mut rows, "");
    Picker::with(chooser, rows)
}

fn search(picker: &mut Picker, text: &str) {
    let (chooser, rows) = picker.shown_mut::<Chooser>().unwrap();
    chooser.search(rows, text);
}

fn labels(picker: &Picker) -> Vec<&str> {
    let entries = picker.matches.iter().map(|&i| &picker.entries[i]);
    entries.map(|e| e.label.as_str()).collect()
}

#[test]
fn each_row_says_what_return_does_to_new_worktrees() {
    let (_repo, main) = project();
    let mut picker = list(Chooser {
        main,
        chosen: chosen(&[".env.local"], "npm ci"),
        damaged: false,
        offered: vec![".env.local".into(), "notes.local".into()],
    });
    let all = [
        "Don’t run npm ci",
        "Don’t copy .env.local",
        "Copy notes.local",
    ];
    assert_eq!(labels(&picker), all);
    assert!(matches!(
        picker.choice(),
        Some(Command::Worktrees(crate::worktrees::Command::ChangeSetUp(
            Change::RunNothing
        )))
    ));
    search(&mut picker, "notes");
    let run = |command: &str| format!("Run {command} in each new worktree");
    let mut wanted = vec!["Copy notes.local".to_owned()];
    wanted.extend(cfg!(unix).then(|| run("notes")));
    assert_eq!(labels(&picker), wanted);
    // What is typed in full is not offered a second time.
    search(&mut picker, ".env.local");
    assert_eq!(labels(&picker), ["Don’t copy .env.local"]);
    search(&mut picker, "npm ci");
    assert_eq!(labels(&picker), ["Don’t run npm ci"]);
    search(&mut picker, "npm install");
    let wanted: Vec<_> = cfg!(unix).then(|| run("npm install")).into_iter().collect();
    assert_eq!(labels(&picker), wanted);
}

#[test]
fn a_typed_path_is_offered_only_if_the_file_is_in_the_project() {
    let (repo, main) = project();
    std::fs::write(repo.0.join("outside.local"), "tide").unwrap();
    std::fs::create_dir(main.join("built")).unwrap();
    std::fs::write(main.join("built/deep.local"), "tide").unwrap();
    let mut picker = list(Chooser {
        main,
        ..Chooser::default()
    });
    search(&mut picker, "built/deep.local");
    assert_eq!(labels(&picker)[0], "Copy built/deep.local");
    for name in ["../../outside.local", "/etc/hosts", "built", "gone.local"] {
        search(&mut picker, name);
        assert!(
            !labels(&picker).iter().any(|l| l.starts_with("Copy")),
            "{name}"
        );
    }
}

#[test]
fn choices_are_kept_for_every_worktree_of_the_project() {
    let ((repo, main), data) = (project(), project::fixture());
    let change = |change| apply(&data, &main, change);
    assert_eq!(planned(Some(&data), &main).unwrap().review(), None);
    change(Change::Copy("notes.local".into())).unwrap();
    change(Change::Copy(".env.local".into())).unwrap();
    let now = change(Change::Run("npm ci".into())).unwrap();
    assert_eq!(now, chosen(&[".env.local", "notes.local"], "npm ci"));
    assert_eq!(load(&data, &main).unwrap(), now);
    // Another worktree of the project gets the same from the main folder.
    let made = task::create(&task::prepare(&main, "tide", "").unwrap()).unwrap();
    let made = made.folder;
    assert!(!made.join(".env.local").exists());
    assert_eq!(planned(Some(&data), &made), planned(Some(&data), &main));
    let plan = planned(Some(&data), &made).unwrap();
    assert_eq!(plan.files.len(), 2);
    assert!(plan.left_out.is_empty() && plan.command == "npm ci");
    change(Change::Skip(".env.local".into())).unwrap();
    change(Change::RunNothing).unwrap();
    assert_eq!(load(&data, &main).unwrap(), chosen(&["notes.local"], ""));
    change(Change::Forget).unwrap();
    assert!(planned(Some(&data), &main).unwrap().is_empty());
    drop(repo);
}

#[test]
fn two_windows_never_lose_a_choice_of_each_other() {
    let ((_repo, main), data) = (project(), project::fixture());
    let all: Vec<_> = (0..8).map(|n| format!("{n}.local")).collect();
    for name in &all {
        std::fs::write(main.join(name), "KEY=tide").unwrap();
    }
    let (data, main) = (&*data, &main);
    std::thread::scope(|scope| {
        for names in all.chunks(4) {
            scope.spawn(move || {
                for name in names {
                    apply(data, main, Change::Copy(name.clone())).unwrap();
                }
            });
        }
    });
    assert_eq!(load(data, main).unwrap().files, all);
}

#[test]
fn a_file_that_git_tracks_or_lacks_is_not_kept() {
    let ((_repo, main), data) = (project(), project::fixture());
    let tracked = std::fs::read_dir(&main).unwrap();
    let tracked = tracked
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .find(|name| !name.starts_with(".git") && !name.ends_with(".local"))
        .unwrap();
    for name in [&tracked, "gone.local"] {
        let why = apply(&data, &main, Change::Copy(name.into())).unwrap_err();
        assert!(why.starts_with(&format!("{name} was not added.")), "{why}");
    }
    assert!(load(&data, &main).unwrap().is_empty());
    let full: Vec<_> = (0..FILES).map(|n| format!("{n}.local")).collect();
    let full = Setup {
        files: full,
        command: String::new(),
    };
    let choices = Choices::open(&data, &main).unwrap();
    choices.write(&full).unwrap();
    let why = apply(&data, &main, Change::Copy("notes.local".into())).unwrap_err();
    assert!(why.contains("at most 64"), "{why}");
    assert_eq!(load(&data, &main).unwrap(), full);
}

#[test]
fn unreadable_choices_stop_a_new_worktree_until_they_are_forgotten() {
    let ((_repo, main), data) = (project(), project::fixture());
    apply(&data, &main, Change::Run("npm ci".into())).unwrap();
    let folder = std::fs::read_dir(data.join("desktop/worktrees")).unwrap();
    let folder = folder.last().unwrap().unwrap().path();
    std::fs::write(folder.join("setup.json"), "{}").unwrap();
    assert_eq!(planned(Some(&data), &main), Err(UNREAD));
    let change = Change::Copy("notes.local".into());
    assert_eq!(apply(&data, &main, change), Err(UNREAD.into()));
    let picker = list(Chooser {
        main: main.clone(),
        damaged: true,
        offered: vec!["notes.local".into()],
        ..Chooser::default()
    });
    assert_eq!(labels(&picker), ["Forget what was chosen before"]);
    apply(&data, &main, Change::Forget).unwrap();
    assert!(planned(Some(&data), &main).unwrap().is_empty());
}

fn set_up(files: &[&str], command: &str) -> SetUp {
    let (_repo, main) = project();
    let plan = setup::prepare(&main, &chosen(files, command)).unwrap();
    let made = task::create(&task::prepare(&main, "tide", "").unwrap()).unwrap();
    SetUp::new(made, plan, None)
}

fn acts(set_up: &SetUp) -> Vec<Act> {
    set_up
        .actions()
        .into_iter()
        .map(|(_, _, act)| act)
        .collect()
}

#[test]
fn the_steps_say_how_far_a_set_up_is() {
    let words = |s: &SetUp| {
        s.steps()
            .into_iter()
            .map(|(_, word)| word)
            .collect::<Vec<_>>()
    };
    let mut both = set_up(&[".env.local", "notes.local"], "npm ci");
    let texts: Vec<_> = both.steps().into_iter().map(|(text, _)| text).collect();
    assert_eq!(
        texts,
        [
            "Create branch and folder",
            "Copy 2 ignored files",
            "Run npm ci"
        ]
    );
    assert_eq!(words(&both), ["Done", "Now…", "Waiting"]);
    assert_eq!(
        both.progress(),
        "Setting up tide, step 2 of 3. Copy 2 ignored files…"
    );
    both.step = Step::Run;
    assert_eq!(words(&both), ["Done", "Done", "Now…"]);
    both.run.cancel();
    assert_eq!(words(&both), ["Done", "Done", "Stopping…"]);
    both.state = State::Failed(CANCELLED.into());
    assert_eq!(words(&both), ["Done", "Done", "Cancelled"]);
    both.state = State::Failed("The command ended with exit code 1.".into());
    assert_eq!(words(&both), ["Done", "Done", "Failed"]);
    assert_eq!(both.title(), "Set-up of tide");
    let one = set_up(&[".env.local"], "");
    assert_eq!(one.steps().len(), 2);
    let run = set_up(&[], "npm ci");
    assert_eq!(run.progress(), "Setting up tide, step 2 of 2. Run npm ci…");
}

// The rows change when a step ends, perhaps right under a key press.
#[test]
fn the_first_action_never_changes_anything() {
    let mut one = set_up(&[], "npm ci");
    assert_eq!(acts(&one), [Act::Hide, Act::Cancel]);
    one.run.cancel();
    assert_eq!(acts(&one), [Act::Hide]);
    one.state = State::Failed(CANCELLED.into());
    // No prompt waits for this one, so there is none to send.
    assert_eq!(acts(&one), [Act::Hide, Act::Again, Act::Leave]);
    one.state = State::Ready;
    assert_eq!(acts(&one), [Act::Hide, Act::Leave]);
    let mut panel = Picker::with(Steps, one.panel());
    panel.search("");
    assert!(matches!(
        panel.choice(),
        Some(Command::Worktrees(crate::worktrees::Command::SetUpAct(
            Act::Hide
        )))
    ));
}

/// What a restart in the middle would find.
#[test]
fn a_set_up_that_was_begun_is_noted_until_it_worked() {
    let ((_repo, main), data) = (project(), project::fixture());
    let made = task::create(&task::prepare(&main, "tide", "").unwrap()).unwrap();
    let made = Arc::new(made);
    let noted = || !unfinished::among(&data, &main, &[&made.folder]).is_empty();
    let go = |step, plan: &Plan| carry(step, plan, made.clone(), &Run::default(), &data).0;
    let both = setup::prepare(&main, &chosen(&["notes.local"], "exit 3")).unwrap();
    std::fs::write(main.join("notes.local"), "changed").unwrap();
    go(Step::Copy, &both).unwrap_err();
    assert!(noted(), "before the first copy");
    std::fs::write(main.join("notes.local"), "KEY=tide").unwrap();
    for step in [Step::Copy, Step::Run] {
        assert_eq!(go(step, &both).is_ok(), step == Step::Copy);
        assert!(noted());
    }
    let copies = setup::prepare(&main, &chosen(&["notes.local"], "")).unwrap();
    go(Step::Copy, &copies).unwrap();
    assert!(!noted());
    // Nothing starts that a restart would not know about.
    std::fs::remove_file(made.folder.join("notes.local")).unwrap();
    let (kept, none) = (data.join("desktop"), data.join("moved"));
    std::fs::rename(&kept, none).unwrap();
    std::fs::write(kept, "").unwrap();
    assert_eq!(go(Step::Copy, &copies), Err(UNNOTED.into()));
    assert!(!made.folder.join("notes.local").exists());
}

#[test]
fn no_step_goes_on_in_a_worktree_that_changed_meanwhile() {
    let ((_repo, main), data) = (project(), project::fixture());
    std::fs::create_dir(main.join(".axio")).unwrap();
    std::fs::write(main.join(".axio/local-settings.json"), "{}").unwrap();
    std::fs::write(main.join(".git/info/exclude"), "local*\n*.local\n").unwrap();
    let files = [".axio/local-settings.json", "notes.local"];
    let plan = setup::prepare(&main, &chosen(&files, "echo ran > ran")).unwrap();
    assert_eq!(plan.files.len(), 2, "{:?}", plan.left_out);
    let make =
        |name: &str| Arc::new(task::create(&task::prepare(&main, name, "").unwrap()).unwrap());
    // What Axio copies there itself changes nothing about the answer.
    let (copied, made) = carry(Step::Copy, &plan, make("tide"), &Run::default(), &data);
    assert_eq!(copied, Ok(()));
    assert_eq!(made.unchanged(), Ok(()));
    std::fs::write(made.folder.join("notes.local"), "mine").unwrap();
    let (copied, made) = carry(Step::Copy, &plan, made, &Run::default(), &data);
    assert!(copied.unwrap_err().contains("notes.local"));
    assert_eq!(made.unchanged(), Ok(()));
    // Something else is another matter.
    std::fs::write(made.folder.join(".axio/local-settings.json"), "{ }").unwrap();
    let other = make("other");
    let away = other.folder.with_file_name("away");
    std::fs::rename(&other.folder, &away).unwrap();
    std::fs::create_dir(&other.folder).unwrap();
    for made in [made, other] {
        let folder = made.folder.clone();
        for step in [Step::Copy, Step::Run] {
            let before = std::fs::read_dir(&folder).unwrap().count();
            let (done, _) = carry(step, &plan, made.clone(), &Run::default(), &data);
            assert!(done.is_err());
            assert_eq!(std::fs::read_dir(&folder).unwrap().count(), before);
        }
    }
}

#[test]
fn a_new_set_up_waits_until_the_one_before_is_decided() {
    let (_repo, main) = project();
    let plan = |command| setup::prepare(&main, &chosen(&[], command)).unwrap();
    let mut one = set_up(&[], "npm ci");
    assert_eq!(undecided(None, &plan("npm ci")), None);
    for state in [State::Failed(CANCELLED.into()), State::Ready] {
        one.state = state;
        assert_eq!(undecided(Some(&one), &plan("npm ci")), Some(UNDECIDED));
        // Without anything to set up it stays as it is.
        assert_eq!(undecided(Some(&one), &plan("")), None);
    }
}

#[test]
fn nothing_else_goes_on_while_the_agent_is_about_to_start() {
    let mut one = set_up(&[], "npm ci");
    one.state = State::Ready;
    one.starting = true;
    one.turn = Some(7);
    assert!(one.awaits(7) && !one.awaits(8));
    one.turn = None;
    assert!(!one.awaits(7));
    assert!(one.running());
    assert_eq!(acts(&one), [Act::Hide]);
    one.starting = false;
    assert!(!one.running());
    assert_eq!(acts(&one), [Act::Hide, Act::Leave]);
}

#[test]
fn a_stop_says_that_the_worktree_stays() {
    let one = set_up(&[], "npm ci");
    assert_eq!(
        one.stopped(CANCELLED),
        "Cancelled. The worktree on tide stays, because it may be in use, something was written there or it could not go to the Trash."
    );
    assert_eq!(
        one.stopped("The command ended with exit code 1."),
        "The set-up stopped. The command ended with exit code 1. The worktree on tide stays."
    );
}
