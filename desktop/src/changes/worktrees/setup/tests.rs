use super::*;
use crate::changes::git_command;
#[cfg(unix)]
use std::os::unix::fs::symlink;
use std::sync::atomic::Ordering;

struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Fixture {
    /// A repository that ignores a few names, with a worktree beside it.
    fn new() -> Fixture {
        static ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "axio-setup-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        let f = Fixture(path.canonicalize().unwrap());
        fs::create_dir_all(f.main()).unwrap();
        f.git(&f.main(), &["init", "-q", "-b", "main"]);
        f.write(".gitignore", "*.local\n/config/dev/\n/built/\n");
        f.write("wave.txt", "one\n");
        f.git(&f.main(), &["add", "."]);
        f.git(&f.main(), &["commit", "-q", "-m", "fixture"]);
        let fix = f.fix();
        let add = ["worktree", "add", "-q", "-b", "fix"];
        f.git(&f.main(), &[&add[..], &[fix.to_str().unwrap()]].concat());
        f
    }
    fn main(&self) -> PathBuf {
        self.0.join("two words").join("main")
    }
    fn fix(&self) -> PathBuf {
        self.0.join("two words").join("fix")
    }
    fn write(&self, name: &str, text: &str) {
        let path = self.main().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    fn git(&self, folder: &Path, args: &[&str]) {
        let out = git_command()
            .current_dir(folder)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(["-c", "user.name=Test", "-c", "commit.gpgsign=false"])
            .args(["-c", "user.email=test@example.invalid"])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
    }
    fn plan(&self, files: &[&str]) -> Plan {
        prepare(&self.main(), &setup(files, "")).unwrap()
    }
    /// What copying only this file says, and that the new folder has no more.
    fn refused(&self, name: &str) -> String {
        let there = self.main().join(name);
        let plan = Plan {
            files: vec![Chosen::new(
                name.into(),
                &fs::read(there).unwrap_or_default(),
            )],
            ..self.plan(&[])
        };
        let before = names(&self.fix());
        let why = copy(&plan, &self.fix(), &Run::default()).unwrap_err();
        assert_eq!(names(&self.fix()), before, "{name}");
        why
    }
}

fn setup(files: &[&str], command: &str) -> Setup {
    Setup {
        files: files.iter().map(|name| (*name).to_owned()).collect(),
        command: command.into(),
    }
}

fn names(folder: &Path) -> BTreeSet<PathBuf> {
    let mut found = BTreeSet::new();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.symlink_metadata().unwrap().is_dir() {
            found.append(&mut names(&path));
        }
        found.insert(path);
    }
    found
}

#[test]
fn the_chosen_ignored_files_arrive_and_nothing_else() {
    let f = Fixture::new();
    f.write(".env.local", "KEY=tide\n");
    f.write("config/dev/a b.json", "{}");
    f.write("config/dev/other.json", "not chosen");
    #[cfg(unix)]
    for (name, mode) in [
        (".env.local", 0o600),
        ("config/dev/a b.json", 0o750),
        ("config/dev", 0o700),
    ] {
        fs::set_permissions(f.main().join(name), fs::Permissions::from_mode(mode)).unwrap();
    }
    let chosen = setup(&[".env.local", "config/dev/a b.json"], "make deps");
    let plan = prepare(&f.main(), &chosen).unwrap();
    let review = plan.review().unwrap();
    for part in [
        ".env.local (9 bytes)",
        "config/dev/a b.json (2 bytes)",
        "make deps",
    ] {
        assert!(review.contains(part), "{part} in {review}");
    }
    assert!(!review.contains("tide") && !review.contains("other.json"));
    let before = names(&f.fix());
    copy(&plan, &f.fix(), &Run::default()).unwrap();
    let mut wanted = before;
    for name in [".env.local", "config", "config/dev", "config/dev/a b.json"] {
        wanted.insert(f.fix().join(name));
    }
    assert_eq!(names(&f.fix()), wanted);
    let text = |name: &str| fs::read_to_string(f.fix().join(name)).unwrap();
    assert_eq!(text(".env.local"), "KEY=tide\n");
    assert_eq!(text("config/dev/a b.json"), "{}");
    #[cfg(unix)]
    for (name, mode) in [
        (".env.local", 0o600),
        ("config/dev/a b.json", 0o750),
        ("config/dev", 0o700),
    ] {
        let there = fs::metadata(f.fix().join(name)).unwrap().mode() & 0o777;
        assert_eq!(there, mode, "{name}");
    }
    // Running it again finds the same files there.
    copy(&plan, &f.fix(), &Run::default()).unwrap();
    assert_eq!(names(&f.fix()), wanted);
}

#[cfg(unix)]
#[test]
fn odd_names_mean_only_themselves() {
    let f = Fixture::new();
    let odd = [
        ":(top)a.local",
        "-b.local",
        "[cd].local",
        "\"e f.local",
        "*.local",
    ];
    for name in odd {
        f.write(name, name);
    }
    f.write("g.local", "not chosen");
    let plan = f.plan(&odd);
    assert_eq!(plan.files.len(), odd.len(), "{plan:?}");
    copy(&plan, &f.fix(), &Run::default()).unwrap();
    for name in odd {
        assert_eq!(fs::read_to_string(f.fix().join(name)).unwrap(), name);
    }
    assert!(!f.fix().join("g.local").exists());
}

#[test]
fn the_review_says_what_is_not_copied() {
    let f = Fixture::new();
    f.write("new.txt", "not ignored");
    f.write("config/dev/x.json", "{}");
    let plan = f.plan(&["gone.local", "wave.txt", "new.txt", "config/dev"]);
    assert!(plan.files.is_empty() && plan.is_empty());
    let why: Vec<_> = plan
        .left_out
        .iter()
        .map(|(name, why)| (&**name, *why))
        .collect();
    assert_eq!(
        why,
        [
            ("gone.local", MISSING),
            ("config/dev", OTHER),
            ("wave.txt", TRACKED),
            ("new.txt", TRACKED),
        ]
    );
    assert!(plan.review().unwrap().contains("gone.local. It is not in"));
    assert_eq!(f.plan(&[]).review(), None);
}

#[test]
fn a_file_that_git_would_offer_to_commit_there_is_not_copied() {
    let f = Fixture::new();
    f.write("wave.txt", "changed");
    assert!(f.refused("wave.txt").contains(TRACKED));
    f.write(".env.local", "KEY=tide\n");
    fs::write(f.fix().join(".gitignore"), "/built/\n").unwrap();
    assert!(f.refused(".env.local").contains(TRACKED));
}

#[cfg(unix)]
#[test]
fn links_are_never_followed() {
    let f = Fixture::new();
    let private = f.0.join("private");
    fs::create_dir(&private).unwrap();
    fs::write(private.join("key.local"), "secret").unwrap();
    symlink(private.join("key.local"), f.main().join("a.local")).unwrap();
    fs::hard_link(private.join("key.local"), f.main().join("b.local")).unwrap();
    symlink(&private, f.main().join("c")).unwrap();
    let chosen = ["a.local", "b.local", "c/key.local"];
    let plan = f.plan(&chosen);
    assert!(plan.files.is_empty());
    assert!(plan.left_out.iter().all(|(_, why)| *why == LINKED));
    assert_eq!(plan.left_out.len(), 3);
    for name in chosen {
        f.refused(name);
    }
    // A link in the new folder must not take a copy out of it either.
    f.write("config/dev/x.json", "{}");
    symlink(&private, f.fix().join("config")).unwrap();
    f.refused("config/dev/x.json");
    fs::remove_file(f.fix().join("config")).unwrap();
    fs::create_dir(f.fix().join("config")).unwrap();
    symlink(&private, f.fix().join("config/dev")).unwrap();
    let why = f.refused("config/dev/x.json");
    assert!(why.contains("in the way"), "{why}");
    f.write("d.local", "mine");
    symlink(private.join("new"), f.fix().join("d.local")).unwrap();
    assert!(f.refused("d.local").contains("already there"));
    assert_eq!(names(&private).len(), 1);
}

#[test]
fn a_file_that_is_already_there_stays() {
    let f = Fixture::new();
    f.write(".env.local", "KEY=tide\n");
    fs::write(f.fix().join(".env.local"), "KEY=mine\n").unwrap();
    assert!(f.refused(".env.local").contains("already there"));
    let text = fs::read_to_string(f.fix().join(".env.local")).unwrap();
    assert_eq!(text, "KEY=mine\n");
}

/// Another program can write there while Axio does.
#[test]
fn a_copy_takes_away_only_what_it_wrote_itself() {
    let f = Fixture::new();
    let path = f.fix().join("a.local");
    let mine = |_: &mut File| {
        let _ = fs::remove_file(&path);
        fs::write(&path, "mine")
    };
    let full = |made: &mut File| {
        mine(made)?;
        Err(ErrorKind::StorageFull.into())
    };
    // Windows can refuse to remove a file with this mark.
    let marked = |made: &mut File| {
        mine(made)?;
        let mut mode = made.metadata()?.permissions();
        mode.set_readonly(true);
        made.set_permissions(mode)
    };
    let before = names(&f.fix()).len();
    for (done, why) in [
        (arrive(&path, full), ErrorKind::StorageFull),
        (arrive(&path, mine), ErrorKind::AlreadyExists),
        (arrive(&path, marked), ErrorKind::AlreadyExists),
    ] {
        assert_eq!(done.unwrap_err().kind(), why);
        assert_eq!(fs::read_to_string(&path).unwrap(), "mine");
        assert_eq!(names(&f.fix()).len(), before + 1);
    }
    fs::remove_file(&path).unwrap();
    // Until it is complete nobody finds it under its name.
    let slow = |made: &mut File| {
        assert!(!path.exists());
        made.write_all(b"tide")
    };
    arrive(&path, slow).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "tide");
    assert_eq!(names(&f.fix()).len(), before + 1);
}

#[test]
fn too_much_is_refused_before_copying() {
    let f = Fixture::new();
    let sized = |name: &str, bytes| {
        let file = File::create(f.main().join(name)).unwrap();
        file.set_len(bytes).unwrap();
    };
    sized("a.local", BYTES / 2);
    sized("b.local", BYTES / 2);
    let chosen = setup(&["a.local", "b.local"], "");
    prepare(&f.main(), &chosen).unwrap();
    sized("b.local", BYTES / 2 + 1);
    assert_eq!(prepare(&f.main(), &chosen), Err(LARGE));
}

#[test]
fn only_what_the_user_saw_is_copied() {
    let f = Fixture::new();
    f.write("a.local", "KEY=tide\n");
    f.write("b.local", "KEY=tide\n");
    let plan = f.plan(&["a.local", "b.local"]);
    // The first has the same size, and the second starts the same.
    for text in ["KEY=reef\n", "KEY=tide\nMORE=1\n", ""] {
        f.write("b.local", text);
        let why = copy(&plan, &f.fix(), &Run::default()).unwrap_err();
        assert_eq!(why, format!("Could not copy b.local. {CHANGED}"));
        assert!(!f.fix().join("b.local").exists(), "{text}");
    }
    // The first one had arrived. Changed there, it is another file as well.
    fs::write(f.fix().join("a.local"), "KEY=mine\n").unwrap();
    assert!(plan.arrived(&f.fix(), "a.local").is_none());
    assert!(f.refused("a.local").contains("already there"));
}

#[test]
fn a_cancelled_copy_stops() {
    let f = Fixture::new();
    f.write(".env.local", "KEY=tide\n");
    let run = Run::default();
    run.cancel();
    let done = copy(&f.plan(&[".env.local"]), &f.fix(), &run);
    assert_eq!(done, Err(CANCELLED.into()));
    assert!(!f.fix().join(".env.local").exists());
}

#[test]
fn single_ignored_files_are_offered() {
    let f = Fixture::new();
    f.write(".env.local", "x");
    f.write("sub/b.local", "x");
    f.write("built/one", "x");
    f.write("built/two", "x");
    let (names, more) = offered(&f.main()).unwrap();
    assert_eq!(names, [".env.local", "sub/b.local"]);
    assert!(!more);
}

#[test]
fn every_worktree_has_the_same_main_folder() {
    let f = Fixture::new();
    assert_eq!(main_folder(&f.main()).unwrap(), f.main());
    assert_eq!(main_folder(&f.fix()).unwrap(), f.main());
}

#[test]
fn a_flood_of_output_keeps_whole_lines_and_ends() {
    let run = Run::default();
    let said = |text: &str| {
        for part in text.as_bytes().chunks(1000) {
            run.said().add(part);
        }
    };
    for n in 0..60_000 {
        said(&format!("line {n}\n"));
    }
    assert!(run.said().text.len() <= OUTPUT);
    assert!(run.said().text.starts_with(b"line "));
    assert_eq!(run.last_lines(2), "line 59998\nline 59999");
    said(&format!("token={}", "x".repeat(2 * OUTPUT)));
    assert!(run.said().text.len() <= OUTPUT);
    assert!(!run.last_lines(20).contains("xxx"));
    said("\nafter\n");
    assert_eq!(run.last_lines(1), "after");
}

#[test]
fn the_shown_lines_hold_no_secret_and_no_control_character() {
    let run = Run::default();
    let key = format!("ghp_{}", "a1".repeat(20));
    run.said()
        .add(b"10%\r50%\r100%\r\n\x1b[31mred\x1b[0m\x07\n");
    run.said()
        .add(format!("password: tide\n{key}\n").as_bytes());
    // The rest of this line could still turn it into a secret.
    run.said().add(b"tok");
    let shown = run.last_lines(20);
    assert!(shown.starts_with("100%\nred\n"), "{shown:?}");
    assert!(!shown.contains(&key) && !shown.contains("tide") && !shown.contains("tok"));
    run.said().add(b"-free");
    run.said().ended = true;
    assert_eq!(run.last_lines(1), "tok-free");
    run.said().add("\n".as_bytes());
    run.said().add("wide ".repeat(200).as_bytes());
    assert_eq!(run.last_lines(1).chars().count(), WIDTH + 1);
}

#[cfg(unix)]
mod commands {
    use super::*;
    use crate::project::fixture;
    use crate::shell::Shell;

    fn started(command: &str, folder: &Path, run: &Run, limit: Duration) -> Result<(), String> {
        let there = File::open(folder).unwrap();
        group::run(&Shell::new("/bin/sh", folder), command, &there, run, limit)
    }
    fn alive(pid: &str) -> bool {
        // SAFETY: signal 0 only asks whether the process is there.
        unsafe { libc::kill(pid.trim().parse().unwrap(), 0) == 0 }
    }
    fn gone(pid: &str) {
        let end = Instant::now() + Duration::from_secs(5);
        while alive(pid) {
            assert!(Instant::now() < end, "{pid} is left");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    fn text(path: PathBuf) -> String {
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            match fs::read_to_string(&path) {
                Ok(text) if text.ends_with('\n') => return text,
                _ => assert!(Instant::now() < end, "{path:?} was not written"),
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn it_runs_in_the_new_folder_without_a_terminal() {
        let folder = fixture();
        let run = Run::default();
        let command = "pwd -P > where; cat; tty; echo oops >&2; echo \"$TERM\"; ls README.md";
        started(command, &folder, &run, LIMIT).unwrap();
        let there = text(folder.join("where"));
        assert_eq!(Path::new(there.trim_end()), folder.canonicalize().unwrap());
        let shown = run.last_lines(20);
        for part in ["not a tty", "oops", "dumb", "README.md"] {
            assert!(shown.contains(part), "{part} in {shown}");
        }
    }

    #[test]
    fn it_runs_in_the_folder_that_was_checked() {
        let folder = fixture();
        let (path, away) = (folder.join("new"), folder.join("away"));
        fs::create_dir(&path).unwrap();
        let there = File::open(&path).unwrap();
        fs::rename(&path, &away).unwrap();
        fs::create_dir(&path).unwrap();
        let shell = Shell::new("/bin/sh", &*folder);
        group::run(&shell, "touch ran", &there, &Run::default(), LIMIT).unwrap();
        assert!(away.join("ran").exists() && !path.join("ran").exists());
    }

    #[test]
    fn a_run_that_was_cancelled_before_it_began_never_starts_its_command() {
        let folder = fixture();
        let run = Run::default();
        run.cancel();
        let done = started("echo ran > ran", &folder, &run, LIMIT);
        assert_eq!(done, Err(CANCELLED.into()));
        assert!(!folder.join("ran").exists());
        // Trying to start this one would say so.
        let shell = Shell::new("/no/such/shell", &*folder);
        let there = File::open(&*folder).unwrap();
        let done = group::run(&shell, "true", &there, &run, LIMIT);
        assert_eq!(done, Err(CANCELLED.into()));
    }

    /// The command starts only once nothing else is being started, so the
    /// moment before that can last as long as this test wants.
    #[test]
    fn a_cancel_waits_for_a_command_that_is_just_starting() {
        let folder = fixture();
        let run = Run::default();
        let (cancelled, done) = std::thread::scope(|scope| {
            let others = crate::shell::asking();
            let command = "echo ran > ran; while :; do sleep 0.1; done";
            let runs = scope.spawn(|| started(command, &folder, &run, LIMIT));
            let end = Instant::now() + Duration::from_secs(5);
            while run.cancelled.try_lock().is_ok() && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(5));
            }
            let cancel = scope.spawn(|| run.cancel());
            std::thread::sleep(Duration::from_millis(100));
            let cancelled = cancel.is_finished();
            drop(others);
            (cancelled, runs.join().unwrap())
        });
        assert!(!cancelled, "cancelled before a command that then started");
        assert_eq!(done, Err(CANCELLED.into()));
    }

    /// The other Axio is this test again in a process of its own.
    #[test]
    fn the_command_ends_when_axio_is_killed() {
        const FOLDER: &str = "AXIO_TEST_SET_UP_FOLDER";
        if let Some(folder) = std::env::var_os(FOLDER) {
            let command = "sh -c 'echo $$ > child; while :; do sleep 0.1; done' & \
                           echo $$ > own; while :; do sleep 0.1; done";
            let _ = started(command, Path::new(&folder), &Run::default(), LIMIT);
            return;
        }
        let folder = fixture();
        let name = "worktrees::setup::tests::commands::the_command_ends_when_axio_is_killed";
        let mut axio = std::process::Command::new(std::env::current_exe().unwrap())
            .args([name, "--test-threads=1"])
            .env(FOLDER, &*folder)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let pids = ["child", "own"].map(|name| text(folder.join(name)));
        axio.kill().unwrap();
        axio.wait().unwrap();
        let end = Instant::now() + Duration::from_secs(5);
        while pids.iter().any(|pid| alive(pid)) && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
        }
        let left: Vec<_> = pids.iter().filter(|pid| alive(pid)).collect();
        for pid in &left {
            // SAFETY: this test started the process, and it is still there.
            unsafe { libc::kill(pid.trim().parse().unwrap(), libc::SIGKILL) };
        }
        assert!(left.is_empty(), "{left:?} went on");
    }

    #[test]
    fn a_command_that_asks_on_the_terminal_gets_no_answer_and_goes_on() {
        let folder = fixture();
        let run = Run::default();
        let command = "read -r silent < /dev/tty; echo \"silent $?\"; \
                       printf 'Which one? ' > /dev/tty; stty -echo < /dev/tty; \
                       read -r answer < /dev/tty; echo \"asked $?\"; stty echo < /dev/tty";
        let since = Instant::now();
        let done = started(command, &folder, &run, Duration::from_secs(5));
        let shown = run.last_lines(20);
        assert_eq!(done, Ok(()), "{shown}");
        assert!(since.elapsed() < Duration::from_secs(4), "{shown}");
        for part in ["silent 1", "Which one?", "asked 1"] {
            assert!(shown.contains(part), "{part} in {shown}");
        }
    }

    #[test]
    fn it_says_how_the_command_ended() {
        let folder = fixture();
        let run = Run::default();
        let done = started("echo last words; exit 7", &folder, &run, LIMIT);
        assert_eq!(done, Err("The command ended with exit code 7.".into()));
        assert_eq!(run.last_lines(1), "last words");
        let done = started("kill -9 $$", &folder, &run, LIMIT);
        assert_eq!(done, Err("Something else ended the command.".into()));
        let shell = Shell::new("/no/such/shell", &*folder);
        let there = File::open(&*folder).unwrap();
        let done = group::run(&shell, "true", &there, &run, LIMIT);
        assert_eq!(done, Err("Your shell did not start.".into()));
    }

    #[test]
    fn a_command_that_ignores_being_stopped_ends_with_its_children() {
        let folder = fixture();
        let command = "trap '' TERM INT HUP; sh -c 'trap \"\" TERM; echo $$ > child; \
                       while :; do sleep 0.1; done' & echo $$ > own; while :; do sleep 0.1; done";
        for cancelled in [true, false] {
            let _ = fs::remove_file(folder.join("child"));
            let _ = fs::remove_file(folder.join("own"));
            let run = Run::default();
            let since = Instant::now();
            let limit = if cancelled {
                LIMIT
            } else {
                Duration::from_millis(700)
            };
            let done = std::thread::scope(|scope| {
                let done = scope.spawn(|| started(command, &folder, &run, limit));
                text(folder.join("child"));
                text(folder.join("own"));
                if cancelled {
                    run.cancel();
                }
                done.join().unwrap()
            });
            let why = done.unwrap_err();
            assert_eq!(why == CANCELLED, cancelled, "{why}");
            assert!(since.elapsed() < Duration::from_secs(8));
            gone(&text(folder.join("child")));
            gone(&text(folder.join("own")));
        }
    }

    #[test]
    fn what_a_finished_command_left_behind_ends_too() {
        let folder = fixture();
        let run = Run::default();
        let since = Instant::now();
        let command = "sh -c 'trap \"\" TERM; echo $$ > child; while :; do sleep 0.1; done' & \
                       while [ ! -s child ]; do sleep 0.01; done; echo ready";
        started(command, &folder, &run, LIMIT).unwrap();
        assert!(since.elapsed() < Duration::from_secs(5));
        assert_eq!(run.last_lines(1), "ready");
        gone(&text(folder.join("child")));
    }
}
