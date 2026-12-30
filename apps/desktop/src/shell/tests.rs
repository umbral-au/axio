// Fake shells and temporary home folders only. Nothing here reads the
// startup files of the person running the tests.
use super::*;
use crate::project::{Fixture, fixture};
use std::os::unix::fs::PermissionsExt;
use std::time::Instant;

const FINDER: &str = "/usr/bin:/bin:/usr/sbin:/sbin";
const LIMIT: Duration = Duration::from_secs(5);

// A shell that runs `startup`, then the command it was asked to run.
pub fn fake(home: &Fixture, startup: &str) -> Shell {
    let (text, program) = (home.join("text"), home.join("fake"));
    std::fs::write(&text, format!("#!/bin/sh\n{startup}\neval \"$3\"\n")).unwrap();
    std::fs::set_permissions(&text, std::fs::Permissions::from_mode(0o700)).unwrap();
    // Linux refuses to run a file that any process still has open to write.
    // Another test can fork while this one writes, so let cp hold it instead.
    let copied = Command::new("/bin/cp")
        .arg("-p")
        .arg(&text)
        .arg(&program)
        .status();
    assert!(copied.unwrap().success());
    Shell::new(program, &**home)
}

fn ask(shell: &Shell, limit: Duration) -> String {
    choose(Some(OsStr::new(FINDER)), shell, limit)
        .expect("the short PATH was kept")
        .into_string()
        .unwrap()
}

fn is_fallback(home: &Path, path: &str) -> bool {
    let first = home.join(".cargo/bin");
    path.starts_with(first.to_str().unwrap())
}

#[test]
fn a_short_path_is_replaced_by_the_one_the_users_shell_sets() {
    let home = fixture();
    let shell = fake(&home, "PATH=/made/up/tools:$PATH; export PATH");
    let wanted = format!("/made/up/tools:{}", SYSTEM.join(":"));
    assert_eq!(ask(&shell, LIMIT), wanted);
    for unset in [None, Some(OsStr::new(""))] {
        let path = choose(unset, &shell, LIMIT).unwrap();
        assert!(path.to_str().unwrap().starts_with("/made/up/tools:"));
    }
}

#[test]
fn a_path_that_came_from_a_shell_is_kept_without_asking() {
    let home = fixture();
    let shell = fake(&home, "echo asked > \"$HOME/asked\"");
    for path in ["/opt/tools:/usr/bin:/bin", "/usr/bin:", "bin:/usr/bin"] {
        assert_eq!(choose(Some(OsStr::new(path)), &shell, LIMIT), None);
    }
    assert!(!home.join("asked").exists());
}

#[test]
fn startup_output_cannot_be_mistaken_for_the_path() {
    let home = fixture();
    // Echoes the whole command as `set -v` and some prompts do.
    let shell = fake(
        &home,
        "echo '/not/this:/bin'; printf '%s\\n' \"$3\"; echo oops >&2; PATH=/made/up:/bin; export PATH",
    );
    assert_eq!(ask(&shell, LIMIT), "/made/up:/bin");
    // Something that starts in the background may print after the answer.
    let shell = fake(
        &home,
        "(while :; do echo busy; sleep 0.01; done) & PATH=/made/up:/bin; export PATH",
    );
    assert_eq!(ask(&shell, LIMIT), "/made/up:/bin");
}

#[test]
fn relative_and_empty_folders_are_dropped() {
    let home = fixture();
    let shell = fake(&home, "PATH=.::/made/up:bin:../x:/bin:; export PATH");
    assert_eq!(ask(&shell, LIMIT), "/made/up:/bin");
    let shell = fake(&home, "PATH=.:bin; export PATH");
    assert!(is_fallback(&home, &ask(&shell, LIMIT)));
}

#[test]
fn a_shell_that_fails_or_cannot_answer_leaves_the_usual_folders() {
    let home = fixture();
    let endless = "while :; do echo 0123456789012345678901234567890123456789; done";
    for startup in ["exit 3", "exec true", "kill -9 $$", endless] {
        let path = ask(&fake(&home, startup), LIMIT);
        assert!(is_fallback(&home, &path), "{startup}");
    }
    let path = ask(&Shell::new("/no/such/shell", &*home), LIMIT);
    for folder in [
        &*home.join(".cargo/bin").to_string_lossy(),
        &*home.join(".local/bin").to_string_lossy(),
        &*home.join(".local/share/mise/shims").to_string_lossy(),
        "/opt/homebrew/opt/rustup/bin",
        "/opt/homebrew/bin",
        "/usr/local/bin",
        "/usr/bin",
        "/sbin",
    ] {
        assert_eq!(path.split(':').filter(|f| *f == folder).count(), 1);
    }
    // A home folder that PATH cannot hold loses only its own entries.
    let path = ask(&Shell::new("/no/such/shell", "/made:up"), LIMIT);
    assert!(path.contains("/opt/homebrew/bin") && !path.contains("made"));
}

fn gone(home: &Fixture, name: &str) {
    let pid: i32 = std::fs::read_to_string(home.join(name))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let end = Instant::now() + Duration::from_secs(3);
    // An orphan stays visible until the system reaps it.
    while unsafe { libc::kill(pid, 0) } == 0 {
        assert!(Instant::now() < end, "{name} survived");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_shell_that_hangs_is_stopped_with_everything_it_started() {
    let home = fixture();
    let shell = fake(
        &home,
        "trap '' HUP TERM INT; echo $$ > \"$HOME/shell\"; sleep 60 & echo $! > \"$HOME/job\"; wait; sleep 60",
    );
    // On a busy machine the shell needs a while to start and hang.
    let limit = Duration::from_secs(3);
    let start = Instant::now();
    assert!(is_fallback(&home, &ask(&shell, limit)));
    assert!(start.elapsed() < limit + Duration::from_secs(2));
    gone(&home, "shell");
    gone(&home, "job");
    // A job left behind by a shell that did answer goes too.
    let shell = fake(
        &home,
        "sleep 60 & echo $! > \"$HOME/left\"; PATH=/made/up; export PATH",
    );
    assert_eq!(ask(&shell, LIMIT), "/made/up");
    gone(&home, "left");
}

#[test]
fn a_question_at_startup_gets_no_input_or_terminal() {
    let home = fixture();
    let shell = fake(
        &home,
        "read answer && exit 1; (: < /dev/tty) 2>/dev/null && exit 1; PATH=/made/up:/bin; export PATH",
    );
    let start = Instant::now();
    assert_eq!(ask(&shell, LIMIT), "/made/up:/bin");
    assert!(start.elapsed() < LIMIT);
}

#[test]
fn startup_files_see_none_of_the_apps_other_variables() {
    let home = fixture();
    let shell = fake(
        &home,
        "/usr/bin/env | /usr/bin/cut -d= -f1 | /usr/bin/sort > \"$HOME/names\"; PATH=/made/up; export PATH",
    );
    ask(&shell, LIMIT);
    let names = std::fs::read_to_string(home.join("names")).unwrap();
    for name in names.lines() {
        assert!(
            [
                "HOME", "LANG", "PATH", "PWD", "SHELL", "SHLVL", "TERM", "_", "OLDPWD"
            ]
            .contains(&name),
            "{name} reached the startup files"
        );
    }
}

#[test]
fn only_named_variables_and_a_usable_shell_come_from_the_app() {
    let set = |name: &str| match name {
        "SHELL" => Some("/bin/sh".into()),
        "USER" | "ZDOTDIR" => Some(name.into()),
        _ => Some("synthetic-secret".into()),
    };
    let shell = Shell::of(set, Some("/made/up".into()));
    assert_eq!(
        (&*shell.program, shell.name()),
        (Path::new("/bin/sh"), "sh".into())
    );
    assert_eq!(shell.agent, Some("synthetic-secret".into()));
    // The lookup runs unasked, so its startup files do not get the agent.
    let cmd = shell.login("/bin");
    let names: Vec<_> = cmd
        .get_envs()
        .filter_map(|(name, _)| name.to_str())
        .collect();
    assert_eq!(
        names,
        [
            "HOME",
            "LANG",
            "LOGNAME",
            "PATH",
            "SHELL",
            "TERM",
            "TMPDIR",
            "USER",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "ZDOTDIR"
        ]
    );
    for unusable in [None, Some("zsh"), Some("/no/such/shell")] {
        let shell = Shell::of(|_| unusable.map(OsString::from), None);
        assert_eq!(shell.program, Path::new(DEFAULT));
    }
}

#[test]
fn login_and_interactive_startup_files_of_real_shells_are_both_read() {
    for (program, files) in [
        ("/bin/zsh", [".zprofile", ".zshrc"]),
        ("/bin/bash", [".bash_profile", ".bashrc"]),
    ] {
        if !Path::new(program).exists() {
            continue;
        }
        let home = fixture();
        std::fs::write(home.join(files[0]), "PATH=/from/login:$PATH\n").unwrap();
        let mut rc = "PATH=/from/rc:$PATH\necho welcome\n".to_owned();
        if program == "/bin/bash" {
            // A login Bash reads this file only when the profile asks for it.
            std::fs::write(home.join(files[0]), "PATH=/from/login:$PATH\n. ~/.bashrc\n").unwrap();
            rc.insert_str(0, "case $- in *i*) ;; *) return ;; esac\n");
        }
        std::fs::write(home.join(files[1]), rc).unwrap();
        let path = ask(&Shell::new(program, &*home), LIMIT);
        assert!(
            path.starts_with("/from/rc:/from/login:"),
            "{program}: {path}"
        );
    }
}

#[test]
fn fish_and_other_shells_answer_when_they_are_installed() {
    let home = fixture();
    let config = home.join(".config/fish");
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(
        config.join("config.fish"),
        "set -gx PATH /made/up $PATH\necho hello\n",
    )
    .unwrap();
    std::fs::write(
        home.join(".tcshrc"),
        "setenv PATH /made/up:$PATH\necho hello\n",
    )
    .unwrap();
    for program in [
        "/opt/homebrew/bin/fish",
        "/usr/local/bin/fish",
        "/usr/bin/fish",
        "/bin/tcsh",
        "/usr/bin/tcsh",
    ] {
        if Path::new(program).exists() {
            let path = ask(&Shell::new(program, &*home), LIMIT);
            assert!(
                path.split(':').any(|f| f == "/made/up"),
                "{program}: {path}"
            );
        }
    }
}

/// Quitting is for the whole program, so this test runs again in one of its
/// own.
#[test]
fn no_program_starts_once_axio_quits() {
    const QUITS: &str = "AXIO_TEST_QUITS";
    if std::env::var_os(QUITS).is_some() {
        cancel();
        assert!(start_group(&mut Command::new("/usr/bin/true")).is_err());
        return;
    }
    let mut again = Command::new(std::env::current_exe().unwrap());
    let out = again
        .args(["shell::tests::no_program_starts_once_axio_quits", "--exact"])
        .env(QUITS, "1")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && said.contains("1 passed"), "{said}");
}
