use super::{input::key_bytes, *};
use crate::project::fixture;
use std::time::{Duration, Instant};

fn until(t: &mut Terminal, expected: &str) {
    let start = Instant::now();
    loop {
        t.pump();
        let screen = t.parser.screen().contents();
        if screen.contains(expected) {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(4),
            "missing {expected:?} on {screen:?}, shell exit {:?}",
            t.exit
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
#[cfg(unix)]
fn real_shell_owns_a_tty_in_project_and_handles_resize_interrupt_and_exit() {
    let dir = fixture();
    let mut t = Terminal::launch(&dir, &dir, 16, 86).unwrap();
    until(&mut t, "❯");
    t.send(b"test -t 0 && test -t 1 && cat README.md; stty size\r")
        .unwrap();
    until(&mut t, "read me");
    until(&mut t, "16 86");
    t.resize(19, 76);
    // The interactive shell can reclaim the terminal between two jobs.
    // Keep the resize probe and the sleep in one foreground process group
    // so Ctrl+C cannot land between them. The probe must end before its
    // output shows, or sh can ignore a Ctrl+C that arrives as it exits.
    t.send(b"cd src; /bin/sh -c 'size=$(stty size); echo $size; exec sleep 20'\r")
        .unwrap();
    until(&mut t, "19 76");
    assert!(!t.idle(), "the foreground job must still own the terminal");
    t.send(&[3]).unwrap();
    t.send(b"cat clock.rs\r").unwrap();
    until(&mut t, "before");
    t.send(b"exit 7\r").unwrap();
    let stop = Instant::now() + Duration::from_secs(3);
    while t.running() && Instant::now() < stop {
        t.pump();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!t.running());
    assert_eq!(t.exit, Some(7));
}

#[test]
#[cfg(unix)]
fn a_shell_started_while_the_app_ignores_interrupts_can_interrupt_its_commands() {
    let dir = fixture();
    let mut t = crate::work::ignoring_interrupts(|| Terminal::launch(&dir, &dir, 16, 86)).unwrap();
    until(&mut t, "❯");
    // Only the shell itself runs this loop, so only its own handler can end
    // it. The quotes keep the echoed command line from matching the output.
    t.send(b"echo sta\"\"rted; while :; do :; done; echo un\"\"reached\r")
        .unwrap();
    until(&mut t, "started");
    t.send(&[3]).unwrap();
    t.send(b"echo al\"\"ive\r").unwrap();
    until(&mut t, "alive");
    assert!(!t.parser.screen().contents().contains("unreached"));
}

#[test]
#[cfg(unix)]
fn setup_check_is_typed_at_an_idle_prompt_and_left_for_the_user_to_run() {
    let dir = fixture();
    let mut t = Terminal::launch(&dir, &dir, 16, 86).unwrap();
    until(&mut t, "❯");
    assert!(t.idle());
    t.send(b"sleep 1\r").unwrap();
    until_idle(&mut t, false);
    until_idle(&mut t, true);
    let typed = crate::terminal::doctor(Path::new("/opt/axio"), None).unwrap();
    t.send(&typed).unwrap();
    until(&mut t, "❯ /opt/axio doctor");
    // Long enough for anything that ran to print or end the prompt.
    let end = Instant::now() + Duration::from_millis(500);
    while Instant::now() < end {
        t.pump();
        std::thread::sleep(Duration::from_millis(10));
    }
    let screen = t.parser.screen().contents();
    assert!(
        screen.trim_end().ends_with("❯ /opt/axio doctor"),
        "{screen}"
    );
    assert!(t.idle());
}

#[test]
#[cfg(unix)]
fn a_login_shell_reads_the_users_startup_files() {
    for (program, files) in [
        ("/bin/zsh", [".zprofile", ".zshrc"]),
        ("/bin/bash", [".bash_profile", ".bashrc"]),
    ] {
        if !Path::new(program).exists() {
            continue;
        }
        let (dir, home) = (fixture(), fixture());
        std::fs::write(
            home.join(files[0]),
            "export FROM_LOGIN=lagoon\n[ -z \"$BASH\" ] || . ~/.bashrc\n",
        )
        .unwrap();
        std::fs::write(
            home.join(files[1]),
            "PS1='reef> '\nalias tide='echo $FROM_LOGIN-high'\n",
        )
        .unwrap();
        let shell = Shell::new(program, &*home);
        let mut t = Terminal::launch_login(&dir, &shell, 16, 86).unwrap();
        assert_eq!(t.name(), &program[5..]);
        until(&mut t, "reef>");
        t.send(b"tide; cat README.md; echo $HOME\r").unwrap();
        until(&mut t, "lagoon-high");
        until(&mut t, "read me");
        until(&mut t, home.file_name().unwrap().to_str().unwrap());
        until_idle(&mut t, true);
        t.send(b"exit 4\r").unwrap();
        let end = Instant::now() + Duration::from_secs(4);
        while t.running() && Instant::now() < end {
            t.pump();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(t.exit, Some(4), "{program}");
    }
}

#[test]
#[cfg(unix)]
fn a_clean_shell_still_skips_startup_files() {
    let dir = fixture();
    for file in [".zshenv", ".zshrc", ".bashrc", ".bash_profile", ".profile"] {
        std::fs::write(dir.join(file), "echo star\"\"ted\nPS1='reef> '\n").unwrap();
    }
    let mut t = Terminal::launch(&dir, &dir, 16, 86).unwrap();
    until(&mut t, "❯");
    t.send(b"echo agent=${SSH_AUTH_SOCK-none}\r").unwrap();
    until(&mut t, "agent=none");
    let screen = t.parser.screen().contents();
    assert!(
        !screen.contains("started") && !screen.contains("reef"),
        "{screen}"
    );
    assert_eq!(t.name(), SHELL);
}

#[test]
#[cfg(unix)]
fn a_login_shell_gets_the_ssh_agent_and_none_of_the_apps_other_variables() {
    let (dir, home) = (fixture(), fixture());
    // A real login shell also reads the system's startup files, which can set
    // a variable that the app has too. This one adds nothing of its own.
    let mut shell = crate::shell::tests::fake(
        &home,
        "/usr/bin/env | /usr/bin/cut -d= -f1 > ~/names; mv ~/names ~/done",
    );
    shell.agent = Some("/made/up/agent".into());
    let mut t = Terminal::launch_login(&dir, &shell, 16, 86).unwrap();
    let end = Instant::now() + Duration::from_secs(4);
    while !home.join("done").exists() {
        assert!(Instant::now() < end, "the shell did not run");
        t.pump();
        std::thread::sleep(Duration::from_millis(10));
    }
    let set = std::fs::read_to_string(home.join("done")).unwrap();
    assert!(set.lines().any(|name| name == "SSH_AUTH_SOCK"), "{set}");
    for name in set.lines() {
        assert!(
            [
                "HOME",
                "LANG",
                "PATH",
                "PWD",
                "OLDPWD",
                "SHELL",
                "SHLVL",
                "TERM",
                "_",
                "SSH_AUTH_SOCK"
            ]
            .contains(&name),
            "{name} reached the terminal"
        );
    }
}

#[test]
#[cfg(unix)]
fn the_setup_check_runs_the_bundled_engine_whatever_startup_files_put_first() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, home) = (fixture(), fixture());
    let program = |folder: &str, says: &str| {
        std::fs::create_dir(home.join(folder)).unwrap();
        let file = home.join(folder).join("axio");
        std::fs::write(&file, format!("#!/bin/sh\necho {says} \"$1\"\n")).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o700)).unwrap();
        file
    };
    program("installed", "another");
    // Folders people drop apps into have spaces and apostrophes.
    let bundled = program("a friend's $HOME", "bundled");
    let startup = "PATH=~/installed:$PATH\nalias axio='echo alias'\nPS1='reef> '\n";
    for file in [".zshrc", ".bash_profile"] {
        std::fs::write(home.join(file), startup).unwrap();
    }
    let typed = crate::terminal::doctor(&bundled, None).unwrap();
    assert!(!typed.iter().any(|b| b.is_ascii_control()), "it would run");
    for shell in ["/bin/zsh", "/bin/bash"] {
        if !Path::new(shell).exists() {
            continue;
        }
        let mut t = Terminal::launch_login(&dir, &Shell::new(shell, &*home), 16, 86).unwrap();
        until(&mut t, "reef>");
        t.send(&typed).unwrap();
        t.send(b"\r").unwrap();
        until(&mut t, "bundled doctor");
        t.send(b"axio doctor\r").unwrap();
        until(&mut t, "alias doctor");
    }
}

// The shell only reads on while its output is read, so wait by pumping.
#[cfg(unix)]
fn until_idle(t: &mut Terminal, idle: bool) {
    let end = Instant::now() + Duration::from_secs(4);
    while t.idle() != idle {
        assert!(Instant::now() < end, "the shell never became idle={idle}");
        t.pump();
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn typed(key: &'static str, reader: Reader) -> Option<String> {
    let parser = vt100::Parser::default();
    let bytes = key_bytes(&Keystroke::parse(key).unwrap(), parser.screen(), reader)?;
    Some(String::from_utf8(bytes).unwrap())
}

#[test]
fn terminal_key_translation_respects_modes_and_does_not_swallow_app_shortcuts() {
    let mut term = vt100::Parser::default();
    let up = Keystroke::parse("up").unwrap();
    let bytes = |term: &vt100::Parser| key_bytes(&up, term.screen(), Reader::Program).unwrap();
    assert_eq!(bytes(&term), b"\x1b[A");
    term.process(b"\x1b[?1h\x1b[?2004h");
    assert_eq!(bytes(&term), b"\x1bOA");
    for reader in [Reader::Shell, Reader::Program, Reader::Kitty] {
        // One byte in every mode, so that it can overtake a pending paste.
        assert_eq!(typed("ctrl-c", reader).unwrap(), "\x03");
        for key in ["cmd-s", "cmd-left", "cmd-enter", "f13", "shift"] {
            assert_eq!(typed(key, reader), None, "{key} for {reader:?}");
        }
    }
}

#[test]
fn bracketed_paste_normalizes_crlf_and_refuses_lone_returns_and_controls() {
    let mut term = vt100::Parser::default();
    term.process(b"\x1b[?2004h");
    let paste = |text: &str| paste_bytes(text, false, term.screen());
    for (text, sent) in [
        ("one\ntwo", "one\ntwo"),
        ("one\r\ntwo\r\n", "one\ntwo\n"),
        ("one\ntwo\r\n\tthree", "one\ntwo\n\tthree"),
        ("λ 東京🪸\r\n", "λ 東京🪸\n"),
    ] {
        assert_eq!(
            paste(text),
            Ok(format!("\x1b[200~{sent}\x1b[201~").into_bytes()),
            "{text:?}"
        );
    }
    for text in [
        "\r",
        "one\rtwo",
        "one\r\ntwo\r",
        "one\r\r\n",
        "one\n\rtwo",
        "a\x1b[201~\r",
        "a\r\n\x1b[201~b\r\n",
        "a\u{9b}201~",
        "a\0",
        "a\x03",
        "a\x7f",
    ] {
        assert!(
            paste(text).unwrap_err().contains("control characters"),
            "{text:?}"
        );
    }
}

#[test]
fn paste_limit_counts_clipboard_bytes_before_line_breaks_are_normalized() {
    let mut term = vt100::Parser::default();
    term.process(b"\x1b[?2004h");
    let paste = |text: String| paste_bytes(&text, false, term.screen());
    assert_eq!(paste("x".repeat(65520)).unwrap().len(), 65532);
    assert_eq!(paste("\r\n".repeat(32760)).unwrap().len(), 32772);
    for text in ["x".repeat(65521), "\r\n".repeat(32761)] {
        assert!(paste(text).unwrap_err().contains("64 KiB"));
    }
}

#[test]
fn paste_without_brackets_sends_one_line_and_says_why_it_refuses_more() {
    let term = vt100::Parser::default();
    let paste = |text: &str| paste_bytes(text, false, term.screen());
    assert_eq!(paste("echo λ"), Ok("echo λ".into()));
    for text in ["one\ntwo", "one\r\ntwo", "one\n", "one\r\n", "one\ttwo"] {
        assert!(paste(text).unwrap_err().contains("one line"), "{text:?}");
    }
    for text in ["one\r", "one\rtwo", "\x1b[201~"] {
        assert!(
            paste(text).unwrap_err().contains("control characters"),
            "{text:?}"
        );
    }
}

#[test]
fn paste_never_overtakes_text_an_input_method_has_yet_to_commit() {
    let mut term = vt100::Parser::default();
    for mode in [b"\x1b[?2004l", b"\x1b[?2004h"] {
        term.process(mode);
        assert!(
            paste_bytes("one", true, term.screen())
                .unwrap_err()
                .contains("composing")
        );
    }
}

// The encodings in crates/axio-term/tests/fixtures/keys/legacy.tape.
#[test]
fn programs_receive_modified_navigation_and_function_keys() {
    for (key, bytes) in [
        ("enter", "\r"),
        ("alt-enter", "\x1b\r"),
        // Only the kitty protocol can tell this from Enter.
        ("shift-enter", "\r"),
        ("backspace", "\x7f"),
        ("alt-backspace", "\x1b\x7f"),
        ("tab", "\t"),
        ("shift-tab", "\x1b[Z"),
        ("escape", "\x1b"),
        ("ctrl-space", "\0"),
        ("ctrl-j", "\n"),
        ("ctrl-_", "\x1f"),
        ("ctrl-/", "\x1f"),
        ("ctrl-alt-b", "\x1b\x02"),
        ("shift-up", "\x1b[1;2A"),
        ("alt-down", "\x1b[1;3B"),
        ("ctrl-right", "\x1b[1;5C"),
        ("ctrl-left", "\x1b[1;5D"),
        ("home", "\x1b[H"),
        ("end", "\x1b[F"),
        ("ctrl-home", "\x1b[1;5H"),
        ("ctrl-end", "\x1b[1;5F"),
        ("insert", "\x1b[2~"),
        ("delete", "\x1b[3~"),
        ("alt-delete", "\x1b[3;3~"),
        ("pageup", "\x1b[5~"),
        ("ctrl-pagedown", "\x1b[6;5~"),
        ("f1", "\x1bOP"),
        ("f2", "\x1bOQ"),
        ("f3", "\x1bOR"),
        ("f4", "\x1bOS"),
        ("f5", "\x1b[15~"),
        ("f6", "\x1b[17~"),
        ("f7", "\x1b[18~"),
        ("f8", "\x1b[19~"),
        ("f9", "\x1b[20~"),
        ("f10", "\x1b[21~"),
        ("f11", "\x1b[23~"),
        ("f12", "\x1b[24~"),
        ("shift-f1", "\x1b[1;2P"),
        ("shift-f3", "\x1b[13;2~"),
        ("ctrl-f5", "\x1b[15;5~"),
    ] {
        assert_eq!(typed(key, Reader::Program).as_deref(), Some(bytes), "{key}");
    }
}

// The encodings in crates/axio-term/tests/fixtures/keys/kitty.tape.
#[test]
fn programs_that_ask_can_tell_shift_enter_and_escape_apart() {
    for (key, bytes) in [
        ("enter", "\r"),
        ("shift-enter", "\x1b[13;2u"),
        ("alt-enter", "\x1b[13;3u"),
        ("ctrl-enter", "\x1b[13;5u"),
        ("escape", "\x1b[27u"),
        ("ctrl-d", "\x1b[100;5u"),
        ("ctrl-j", "\x1b[106;5u"),
        ("ctrl-/", "\x1b[47;5u"),
        ("ctrl-space", "\x1b[32;5u"),
        ("tab", "\t"),
        ("shift-tab", "\x1b[9;2u"),
        ("backspace", "\x7f"),
        ("alt-backspace", "\x1b[127;3u"),
        ("ctrl-backspace", "\x1b[127;5u"),
        ("alt-b->b", "\x1b[98;3u"),
        ("ctrl-left", "\x1b[1;5D"),
        ("alt-delete", "\x1b[3;3~"),
        ("up", "\x1b[A"),
        ("f3", "\x1bOR"),
        ("shift-a->A", "A"),
        ("space-> ", " "),
    ] {
        assert_eq!(typed(key, Reader::Kitty).as_deref(), Some(bytes), "{key}");
    }
}

#[test]
fn typed_characters_survive_altgr_option_and_other_layouts() {
    for reader in [Reader::Shell, Reader::Program, Reader::Kitty] {
        for (key, text) in [
            ("a->a", "a"),
            ("shift-a->A", "A"),
            // AltGr on Windows, on layouts that type @, € and ą with it.
            ("ctrl-alt-q->@", "@"),
            ("ctrl-alt-e->€", "€"),
            ("ctrl-alt-a->ą", "ą"),
            ("ctrl-alt-shift-a->Ą", "Ą"),
            // Option on macOS.
            ("alt-s->ß", "ß"),
            ("alt-7->|", "|"),
            ("alt-/->\\", "\\"),
            ("alt-space-> ", " "),
            // AltGr on Linux has no modifier. The key names a Latin position.
            ("q->@", "@"),
            ("b->и", "и"),
        ] {
            assert_eq!(
                typed(key, reader).as_deref(),
                Some(text),
                "{key} {reader:?}"
            );
        }
        // Alt alone types nothing on Windows and Linux, so it is Meta.
        let meta = typed("alt-shift-b->B", reader).unwrap();
        assert!(meta.starts_with('\x1b'), "{meta:?} for {reader:?}");
    }
}

#[test]
#[cfg(unix)]
fn keys_at_the_prompt_edit_the_command_without_leaving_text_in_it() {
    let dir = fixture();
    let mut shell = Terminal::launch(&dir, &dir, 16, 86).unwrap();
    until(&mut shell, "❯");
    until_idle(&mut shell, true);
    let press = |shell: &mut Terminal, key: &'static str| {
        let key = Keystroke::parse(key).unwrap();
        assert_eq!(shell.reader(), Reader::Shell);
        if let Some(bytes) = shell.key_bytes(&key) {
            shell.send(&bytes).unwrap();
        }
    };
    shell.send(b"echo one two").unwrap();
    for key in [
        "f1",
        "f3",
        "f5",
        "f6",
        "f12",
        "shift-f3",
        "insert",
        "shift-left",
        "ctrl-right",
        "alt-right",
        "ctrl-end",
    ] {
        press(&mut shell, key);
    }
    press(&mut shell, "ctrl-left");
    shell.send(b"1").unwrap();
    press(&mut shell, "alt-left");
    press(&mut shell, "alt-left");
    shell.send(b"2").unwrap();
    press(&mut shell, "shift-enter");
    until(&mut shell, "\n2one 1two");
    // Option may still be down from the last character typed.
    shell.send(b"echo do\"\"ne").unwrap();
    until_idle(&mut shell, true);
    press(&mut shell, "alt-enter");
    until(&mut shell, "\ndone");
}

#[test]
#[cfg(unix)]
fn a_program_can_ask_for_unambiguous_keys_and_the_prompt_ends_them() {
    let dir = fixture();
    let mut shell = Terminal::launch(&dir, &dir, 16, 86).unwrap();
    until(&mut shell, "❯");
    // What `axio` writes on entry. The answers come back as input.
    let ask = r"stty raw -echo; printf '\033[?u\033[c'; head -c 14 | od -An -c; \
        printf '\033[>1u\033[?u'; head -c 5 | od -An -c; printf re''ady; \
        head -c 7 | od -An -c; stty sane";
    std::fs::write(dir.join("ask.sh"), ask).unwrap();
    shell.send(b"/bin/sh ask.sh\r").unwrap();
    until(&mut shell, "ready");
    assert_eq!(shell.reader(), Reader::Kitty);
    let shift_enter = Keystroke::parse("shift-enter").unwrap();
    let bytes = shell.key_bytes(&shift_enter).unwrap();
    shell.send(&bytes).unwrap();
    until(&mut shell, "1   3   ;   2   u");
    until_idle(&mut shell, true);
    let screen = shell.parser.screen().contents();
    let seen: String = screen.split_whitespace().collect();
    for answer in ["033[?0u033[?62;22c", "033[?1u", "033[13;2u"] {
        assert!(seen.contains(answer), "{answer} missing from {screen}");
    }
    // The program left the mode on. The next one starts without it.
    assert_eq!(shell.reader(), Reader::Shell);
    shell.send(b"sleep 1\r").unwrap();
    until_idle(&mut shell, false);
    assert_eq!(shell.reader(), Reader::Program);
}

#[test]
#[cfg(unix)]
fn keyboard_modes_nest_and_answers_are_bounded() {
    let mut parser = vt100::Parser::new_with_callbacks(
        vt100::Parser::DEFAULT_ROWS,
        vt100::Parser::DEFAULT_COLS,
        0,
        input::Callbacks::default(),
    );
    for (output, on) in [
        (&b"\x1b[>1u"[..], true),
        (b"\x1b[>0u", false),
        (b"\x1b[<u", true),
        (b"\x1b[=1;3u", false),
        (b"\x1b[=1;2u", true),
        (b"\x1b[=0;1u\x1b[>31u", true),
        (b"\x1b[<9u", false),
        (b"\x1b[<u", false),
    ] {
        parser.process(output);
        assert_eq!(parser.callbacks().disambiguates(), on, "{output:?}");
    }
    assert!(parser.callbacks().reply.is_empty());
    parser.process(&b"\x1b[c\x1b[>1u".repeat(5000));
    assert!(parser.callbacks().reply.len() < 300);
    // Other device queries are not ours to answer.
    parser.callbacks_mut().reply.clear();
    parser.process(b"\x1b[>c\x1b[=c\x1b[u");
    assert!(parser.callbacks().reply.is_empty());
}

#[test]
#[cfg(unix)]
fn project_shells_are_independent_and_drop_reaps_the_child() {
    let one = fixture();
    let two = fixture();
    let mut left = Terminal::launch(&one, &one, 14, 76).unwrap();
    let mut right = Terminal::launch(&two, &two, 14, 76).unwrap();
    let pid = left.child.id();
    until(&mut left, "❯");
    until(&mut right, "❯");
    left.send(b"export AXIO_MARK=left; echo one > left.txt\r")
        .unwrap();
    right
        .send(b"echo two > right.txt; cat README.md\r")
        .unwrap();
    until(&mut right, "read me");
    left.send(b"echo $AXIO_MARK-side\r").unwrap();
    until(&mut left, "left-side");
    drop(left);
    assert_eq!(unsafe { libc::kill(pid as i32, 0) }, -1);
    assert_eq!(
        std::fs::read_to_string(one.join("left.txt")).unwrap(),
        "one\n"
    );
    assert!(!one.join("right.txt").exists());
    assert!(!two.join("left.txt").exists());
    assert_eq!(
        std::fs::read_to_string(two.join("right.txt")).unwrap(),
        "two\n"
    );
}

#[test]
#[cfg(unix)]
fn interrupt_takes_priority_over_pending_paste() {
    let dir = fixture();
    let mut shell = Terminal::launch(&dir, &dir, 14, 72).unwrap();
    until(&mut shell, "❯");
    shell.pending.resize(65536, b'x');
    shell.send(&[3]).unwrap();
    assert!(shell.pending.is_empty() || shell.pending == [3]);
}

// The background job whose ID the shell wrote to `job.pid`.
#[cfg(unix)]
fn job(shell: &mut Terminal, dir: &Path) -> i32 {
    let end = Instant::now() + Duration::from_secs(4);
    loop {
        shell.pump();
        if let Ok(s) = std::fs::read_to_string(dir.join("job.pid"))
            && let Ok(pid) = s.trim().parse()
        {
            return pid;
        }
        assert!(Instant::now() < end, "background job did not start");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
#[cfg(unix)]
fn closing_shell_hangs_up_its_managed_background_job() {
    let dir = fixture();
    let mut shell = Terminal::launch(&dir, &dir, 16, 78).unwrap();
    until(&mut shell, "❯");
    // The job reports itself. Until it runs its own program, it is a copy of
    // the shell that can miss the hangup.
    shell
        .send(b"sh -c 'echo $$ > job.pid; exec sleep 3' &\r")
        .unwrap();
    let pid = job(&mut shell, &dir);
    drop(shell);
    let end = Instant::now() + Duration::from_millis(800);
    while Instant::now() < end && unsafe { libc::kill(pid, 0) } == 0 {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(unsafe { libc::kill(pid, 0) }, -1, "background job survived");
}

// Closing runs on the window thread, so it has to stay short.
#[cfg(unix)]
fn close(shell: Terminal) {
    let pid = shell.child.id() as i32;
    let start = Instant::now();
    drop(shell);
    let took = start.elapsed();
    assert!(took < Duration::from_millis(900), "closing took {took:?}");
    ends(pid);
}

#[cfg(unix)]
fn ends(pid: i32) {
    let end = Instant::now() + Duration::from_secs(3);
    while unsafe { libc::kill(pid, 0) } == 0 {
        if Instant::now() >= end {
            // The job, the shell or a zombie: each has another cause.
            let ps = std::process::Command::new("ps")
                .args(["-o", "pid,ppid,stat,args", "-p", &pid.to_string()])
                .output()
                .unwrap();
            panic!("survived: {}", String::from_utf8_lossy(&ps.stdout));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
#[cfg(unix)]
fn closing_reads_the_output_an_exiting_shell_waits_for() {
    for command in [
        "while :; do echo unread; done",
        "yes unread",
        "trap '' HUP; while :; do echo unread; done",
    ] {
        let dir = fixture();
        let mut shell = Terminal::launch(&dir, &dir, 16, 78).unwrap();
        until(&mut shell, "❯");
        shell
            .send(format!("sleep 30 & echo $! > job.pid; {command}\r").as_bytes())
            .unwrap();
        let job = job(&mut shell, &dir);
        // Let the output fill the terminal without reading any more of it.
        std::thread::sleep(Duration::from_millis(400));
        close(shell);
        if command.starts_with("trap") {
            // A shell that ignores hangup is killed and cannot pass it on.
            unsafe { libc::kill(job, libc::SIGKILL) };
        }
        ends(job);
    }
}

#[test]
#[cfg(unix)]
fn closing_a_paused_terminal_is_bounded_and_still_reaps_the_shell() {
    let dir = fixture();
    let mut shell = Terminal::launch(&dir, &dir, 16, 78).unwrap();
    until(&mut shell, "❯");
    shell.send(b"yes unread\r").unwrap();
    std::thread::sleep(Duration::from_millis(200));
    // Ctrl+S stops output, so there is nothing to read while it closes.
    shell.send(b"\x13").unwrap();
    std::thread::sleep(Duration::from_millis(100));
    close(shell);
}

#[test]
#[cfg(unix)]
fn only_groups_of_this_shell_are_signalled() {
    let dir = fixture();
    let mut shell = Terminal::launch(&dir, &dir, 16, 78).unwrap();
    until(&mut shell, "❯");
    until_idle(&mut shell, true);
    assert_eq!(shell.foreground(), Some(shell.child.id() as i32));
    shell.send(b"sleep 30\r").unwrap();
    until_idle(&mut shell, false);
    let job = shell.foreground().unwrap();
    assert_ne!(job, shell.child.id() as i32);
    // Give the terminal to another session, as a reused number would look.
    let mut other = Terminal::launch(&dir, &dir, 16, 78).unwrap();
    until(&mut other, "❯");
    std::mem::swap(&mut shell.child, &mut other.child);
    assert_eq!(shell.foreground(), None);
    std::mem::swap(&mut shell.child, &mut other.child);
    close(shell);
    ends(job);
    assert!(other.idle());
}

#[test]
fn output_keeps_logical_lines_across_pages_without_moving_the_shell() {
    let mut parser = vt100::Parser::new(3u16.try_into().unwrap(), 8u16.try_into().unwrap(), 2000);
    parser.process("top\r\n12345678λ界\r\n\r\nline 4\r\nline 5\r\nend".as_bytes());
    parser.screen_mut().set_scrollback(1);
    assert_eq!(
        retained_text(parser.screen()),
        "top\n12345678λ界\n\nline 4\nline 5\nend"
    );
    assert_eq!(parser.screen().scrollback(), 1);
    for n in 0..2100 {
        parser.process(format!("\r\n{n}").as_bytes());
    }
    let copy = retained_text(parser.screen());
    assert_eq!(copy.lines().count(), 2003);
    assert_eq!(copy.lines().next(), Some("97"));
    assert_eq!(copy.lines().last(), Some("2099"));
}

#[test]
fn local_scrolling_leaves_application_keys_and_paste_alone() {
    let mut parser = vt100::Parser::new(4u16.try_into().unwrap(), 24u16.try_into().unwrap(), 2000);
    for n in 0..24 {
        parser.process(format!("{n}\r\n").as_bytes());
    }
    for (key, consumed, offset) in [
        ("shift-pageup", true, 3),
        ("cmd-up", true, 21),
        ("shift-pagedown", true, 18),
        ("pageup", false, 18),
        ("cmd-v", false, 18),
        ("cmd-down", true, 0),
    ] {
        assert_eq!(
            scroll_key(&Keystroke::parse(key).unwrap(), parser.screen_mut()),
            consumed
        );
        assert_eq!(parser.screen().scrollback(), offset);
    }
}

impl Selection {
    fn text(self, screen: &vt100::Screen) -> String {
        self.read(&mut screen.clone()).unwrap()
    }
}

#[test]
fn selection_joins_soft_wraps_and_preserves_wide_characters_in_either_direction() {
    let mut parser = vt100::Parser::new(5u16.try_into().unwrap(), 8u16.try_into().unwrap(), 8);
    parser.process("xy 12345λ界\r\nend here".as_bytes());
    let screen = parser.screen();
    for (a, b) in [((0, 3), (2, 2)), ((2, 2), (0, 3))] {
        assert_eq!(
            Selection::between(screen, a, b).text(screen),
            "12345λ界\nend"
        );
    }
    assert_eq!(
        Selection::between(screen, (1, 2), (1, 2)).text(screen),
        "界"
    );
    assert_eq!(Selection::word(screen, (2, 6)).text(screen), "here");
    assert_eq!(Selection::word(screen, (0, 5)).text(screen), "12345λ界");
    assert_eq!(Selection::word(screen, (1, 1)).text(screen), "12345λ界");
}

#[cfg(unix)]
fn select(t: &mut Terminal, from: Position, to: Position) {
    t.selected.press(t.parser.screen(), from, false);
    t.selected.drag(t.parser.screen(), to);
    t.selected.release();
}

#[cfg(unix)]
fn copied(t: &mut Terminal) -> Option<String> {
    t.selected.copy(t.parser.screen_mut()).ok()
}

#[test]
#[cfg(unix)]
fn a_selection_survives_output_that_scrolls_it_into_history() {
    let dir = fixture();
    let mut t = Terminal::launch(&dir, &dir, 16, 24).unwrap();
    until(&mut t, "❯");
    // The command waits, so that its output arrives after the selection.
    // The echoed command line never matches what it prints.
    t.send(
        "printf 'pick λ%s wraps at the edge\\n' 東京; until [ -e go ]; do sleep 0.05; done; seq 30; echo la\"\"ter\r"
            .as_bytes(),
    )
    .unwrap();
    let text = "λ東京 wraps at the edge";
    until(&mut t, text);
    let row = t
        .parser
        .screen()
        .rows(0, 24)
        .position(|r| r.contains("λ東"));
    let row = row.unwrap() as u16;
    select(&mut t, (row, 5), (row + 1, 3));
    assert_eq!(copied(&mut t).as_deref(), Some(text));
    std::fs::write(dir.join("go"), "").unwrap();
    until(&mut t, "later");
    assert!(!t.parser.screen().contents().contains(text));
    assert_eq!(copied(&mut t).as_deref(), Some(text));
}

/// A screen with text selected on it, without a shell.
struct Page {
    parser: Parser,
    selected: Selected,
}

impl Page {
    fn new(rows: u16, cols: u16, history: usize, text: &str) -> Self {
        let mut parser = Parser::new_with_callbacks(
            rows.try_into().unwrap(),
            cols.try_into().unwrap(),
            history,
            input::Callbacks::default(),
        );
        parser.process(text.as_bytes());
        let selected = Selected::default();
        Self { parser, selected }
    }
    fn select(mut self, from: Position, to: Position) -> Self {
        self.selected.press(self.parser.screen(), from, false);
        self.selected.drag(self.parser.screen(), to);
        self.selected.release();
        self
    }
    fn print(&mut self, text: &str) {
        let view = self.selected.hold(&mut self.parser);
        self.parser.process(text.as_bytes());
        self.selected.follow(view, &mut self.parser);
    }
    fn copy(&mut self) -> Result<String, &'static str> {
        self.selected.copy(self.parser.screen_mut())
    }
    fn link(&mut self, row: u16) -> Option<String> {
        let screen = self.parser.screen();
        let painted: Vec<_> = screen.rows(0, screen.size().1.get()).collect();
        Grid::new(screen).diagnostic(&mut self.parser, row, 0, |y| painted[y as usize].clone())
    }
    fn highlighted(&self) -> Vec<Position> {
        let screen = self.parser.screen();
        let (rows, cols) = screen.size();
        (0..rows.get())
            .flat_map(|y| (0..cols.get()).map(move |x| (y, x)))
            .filter(|at| {
                self.selected
                    .range()
                    .is_some_and(|s| s.contains(screen, *at))
            })
            .collect()
    }
}

#[test]
fn a_selection_follows_wrapped_and_wide_text_into_history_and_back_into_view() {
    let mut page = Page::new(4, 8, 2000, "top\r\n123456界λ\r\n").select((1, 4), (2, 0));
    page.print("one\r\n");
    assert_eq!(page.copy().unwrap(), "56界λ");
    assert_eq!(page.highlighted().first(), Some(&(0, 4)));
    assert_eq!(page.highlighted().last(), Some(&(1, 0)));
    for n in 0..20 {
        page.print(&format!("{n}\r\n"));
    }
    assert_eq!(page.copy().unwrap(), "56界λ");
    assert_eq!(page.highlighted(), []);
    assert_eq!(page.parser.screen().scrollback(), 0);
    page.parser.screen_mut().set_scrollback(2000);
    assert_eq!(page.highlighted().first(), Some(&(1, 4)));
    // Scrolled back, the view stays on the same text.
    page.print("more\r\n");
    assert_eq!(page.highlighted().first(), Some(&(1, 4)));
    assert_eq!(page.copy().unwrap(), "56界λ");
}

#[test]
fn a_selection_among_equal_lines_stays_on_its_own_when_history_is_full() {
    let mut page = Page::new(4, 8, 8, &"same\r\n".repeat(20)).select((2, 0), (2, 3));
    page.print("same\r\n");
    assert_eq!(page.highlighted().first(), Some(&(1, 0)));
    page.print("same\r\nsame\r\n");
    assert_eq!(page.highlighted(), []);
    page.parser.screen_mut().set_scrollback(1);
    assert_eq!(page.highlighted().first(), Some(&(0, 0)));
    // It leaves history while the lines that remain still match.
    page.print(&"same\r\n".repeat(6));
    page.print("same\r\nsame\r\n");
    assert_eq!(page.copy(), Err(SELECTION_LOST));
}

#[test]
fn a_replaced_selection_is_lost_and_copy_does_not_take_the_screen_instead() {
    let screen = "keep\r\nold λ界\r\nend";
    for (output, kept) in [
        ("\x1b[Hkeen", true),
        ("\r\x1b[Kprogress 10%\rprogress 20%", true),
        // The same text again leaves nothing different to copy.
        ("\x1b[2;1H\x1b[2Kold λ界", true),
        ("\x1b[2;5Hx", false),
        ("\x1b[2;6H世", false),
        ("\x1b[2;1H\x1b[2K", false),
        ("\x1b[H\x1b[L", false),
        ("\x1b[H\x1b[2J\x1b[3J", false),
        ("\x1b[?1049h", false),
        ("\x1bc", false),
    ] {
        let mut page = Page::new(5, 16, 2000, screen).select((1, 0), (1, 6));
        page.print(output);
        assert_eq!(page.selected.lost(), !kept, "{output:?}");
        let expected = if kept {
            Ok("old λ界".into())
        } else {
            Err(SELECTION_LOST)
        };
        assert_eq!(page.copy(), expected, "{output:?}");
        assert_eq!(page.highlighted().is_empty(), !kept, "{output:?}");
        page.print("later");
        assert_eq!(page.copy(), expected, "{output:?}");
        page.selected.press(page.parser.screen(), (4, 0), false);
        page.selected.release();
        assert_eq!(page.copy(), Ok(page.parser.screen().contents()));
    }
}

#[test]
fn a_drag_continues_through_output_until_its_text_is_replaced() {
    let mut page = Page::new(3, 8, 2000, "one\r\ntwo\r\n");
    page.selected.press(page.parser.screen(), (0, 1), false);
    page.print("three\r\nfour");
    assert_eq!(page.parser.screen().contents(), "two\nthree\nfour");
    assert!(page.selected.drag(page.parser.screen(), (1, 1)));
    assert!(!page.selected.drag(page.parser.screen(), (1, 1)));
    assert_eq!(page.copy().unwrap(), "ne\ntwo\nth");
    page.print("\x1b[2;1HTHREE");
    assert!(!page.selected.drag(page.parser.screen(), (2, 1)));
    assert_eq!(page.copy(), Err(SELECTION_LOST));
}

#[test]
fn output_without_a_selection_reads_nothing_and_leaves_the_view_alone() {
    let mut page = Page::new(3, 8, 2000, &"line\r\n".repeat(9));
    page.parser.screen_mut().set_scrollback(4);
    assert!(page.selected.hold(&mut page.parser).is_none());
    assert_eq!(page.parser.screen().scrollback(), 4);
    page.print("more\r\n");
    assert!(page.selected.text.is_none() && !page.selected.lost());
    assert_eq!(page.copy(), Ok(page.parser.screen().contents()));
}

#[test]
fn output_never_includes_main_history_while_in_alternate_screen() {
    let mut parser = vt100::Parser::new(3u16.try_into().unwrap(), 8u16.try_into().unwrap(), 8);
    parser.process(b"main\r\nrows\r\n3\r\n4\x1b[?1049h\x1b[Halt");
    assert_eq!(retained_text(parser.screen()), "alt");
    parser.process(b"\x1b[?1049l");
    assert!(retained_text(parser.screen()).starts_with("main"));
}

#[cfg(windows)]
#[test]
fn console_starts_in_disposable_project_resizes_and_exits() {
    let dir = fixture();
    let mut term = Terminal::launch(&dir, &dir, 20, 80).unwrap();
    term.send(b"type README.md\r").unwrap();
    until(&mut term, "read me");
    term.resize(24, 90);
    let (rows, cols) = term.parser.screen().size();
    assert_eq!((rows.get(), cols.get()), (24, 90));
    term.send(b"type src\\clock.rs 1>&2\r").unwrap();
    until(&mut term, "before");
    term.send(b"exit 7\r").unwrap();
    let limit = Instant::now() + Duration::from_secs(4);
    while term.running() && Instant::now() < limit {
        term.pump();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(term.exit, Some(7));
}

#[cfg(windows)]
#[test]
fn console_is_independent_of_redirected_host_streams() {
    use std::process::{Command, Stdio};

    // Reproduce a host with EOF on stdin and separate output pipes even
    // when the developer runs the test from an interactive console.
    let test = "terminal::session::tests::console_starts_in_disposable_project_resizes_and_exits";
    let host = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test, "--format=pretty"])
        .stdin(Stdio::piped())
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&host.stdout);
    assert!(stdout.contains(test), "Console test did not run");
    for stream in [&host.stdout, &host.stderr] {
        let text = String::from_utf8_lossy(stream);
        assert!(
            !text.contains("axio-window-"),
            "Shell prompt escaped to host"
        );
        assert!(
            !text.contains("read me") && !text.contains("before"),
            "File contents escaped to host"
        );
    }
    assert!(
        host.status.success(),
        "Console test failed under redirection"
    );
}

#[test]
fn a_click_in_changing_output_still_copies_the_screen() {
    let mut page = Page::new(3, 8, 10, "");
    page.selected.press(page.parser.screen(), (0, 0), false);
    page.print("x");
    page.selected.release();
    assert_eq!(page.copy(), Ok("x".into()));
}

#[test]
fn a_small_drag_keeps_the_whole_double_clicked_word() {
    let mut page = Page::new(3, 16, 10, "one word two");
    page.selected.press(page.parser.screen(), (0, 5), true);
    assert!(!page.selected.drag(page.parser.screen(), (0, 5)));
    assert_eq!(page.copy().unwrap(), "word");
    assert!(page.selected.drag(page.parser.screen(), (0, 9)));
    assert_eq!(page.copy().unwrap(), "word t");
}

#[test]
fn a_fixed_footer_stays_selected_as_rows_above_it_scroll() {
    let mut page = Page::new(4, 8, 20, "a\r\nb\r\nc\r\nfoot").select((3, 0), (3, 3));
    page.print("\x1b[1;3r\x1b[3;1H\nnew");
    assert_eq!(page.copy().unwrap(), "foot");
    assert_eq!(page.highlighted().first(), Some(&(3, 0)));
}

#[test]
fn holding_a_selection_never_changes_the_view_after_an_alternate_screen() {
    let mut page = Page::new(3, 8, 10, "a\r\nb\r\nc\r\nd").select((1, 0), (1, 0));
    page.print("\x1b[?1049h");
    page.print("\x1b[?1049l");
    assert_eq!(page.parser.screen().scrollback(), 0);
    assert_eq!(page.copy(), Err(SELECTION_LOST));
}

#[test]
fn a_burst_can_fill_history_and_still_retain_the_selected_line() {
    let mut page = Page::new(3, 8, 8, "a\r\nb\r\nc\r\nd").select((2, 0), (2, 0));
    page.print(&"\r\nline".repeat(8));
    assert_eq!(page.copy().unwrap(), "d");
    page.print("\r\nline\r\nline\r\nline");
    assert_eq!(page.copy(), Err(SELECTION_LOST));
}

#[test]
fn diagnostic_grid_joins_soft_wraps_and_checks_the_painted_bytes() {
    let mut page = Page::new(6, 10, 8, "  --> 📂/e\u{301}xample.rs:2:4: see other.rs:1");
    let screen = page.parser.screen_mut();
    let painted: Vec<_> = screen.rows(0, 10).collect();
    let view = Grid::new(screen);
    let get = |parser: &mut Parser, row, byte| {
        view.diagnostic(parser, row, byte, |y| painted[y as usize].clone())
    };
    let token = "📂/e\u{301}xample.rs:2:4";
    for (row, byte) in [(0, 6), (1, 0), (2, 0)] {
        assert_eq!(
            get(&mut page.parser, row, byte).as_deref(),
            Some(token),
            "{painted:?}"
        );
    }
    assert!(get(&mut page.parser, 0, 3).is_none());
    assert!(
        get(&mut page.parser, 3, 0).is_none(),
        "linked the explanation"
    );
    assert!(
        get(&mut page.parser, 1, 12).is_none(),
        "hit beyond a displayed row"
    );
    page.parser.process(b"\x1b[2;1Hchanged");
    assert!(
        get(&mut page.parser, 0, 6).is_none(),
        "accepted a stale continuation"
    );
}

#[test]
fn diagnostic_grid_refuses_clipped_rows_and_preserves_scrollback() {
    let mut page = Page::new(3, 10, 10, "some line\r\nsrc/clock.rs:1:2\r\nthree\r\nfour");
    assert!(page.link(0).is_none(), "opened a suffix off the top");
    page.parser.screen_mut().set_scrollback(1);
    assert_eq!(page.link(1).as_deref(), Some("src/clock.rs:1:2"));
    assert_eq!(page.parser.screen().scrollback(), 1);
    let mut cut = Page::new(4, 16, 2, "src/a.rs:123");
    cut.parser
        .set_size(4.try_into().unwrap(), 11.try_into().unwrap());
    assert!(cut.link(0).is_none(), "truncated line number");
    for sample in ["1234567890\r\nabc.rs:1", "123456789界.rs:1"] {
        let mut page = Page::new(3, 10, 10, sample);
        assert!(page.link(1).is_none(), "{sample}");
    }
    let mut old = Page::new(2, 10, 1, "gone\r\nabc.rs:1\r\nb\r\nc");

    old.parser.screen_mut().set_scrollback(1);
    assert!(old.link(0).is_none());
    assert_eq!(old.parser.screen().scrollback(), 1);
}

#[test]
fn diagnostic_grid_refuses_fragments_after_resize_and_erased_history() {
    let mut jumps = vec![];
    for (text, rows, cols, widths, view, row) in [
        ("src/a.rs:123", 4, 10, &[20][..], 0, 0),
        ("crates/x/a.rs:2", 4, 9, &[20], 0, 1),
        ("src/a.rs:123", 4, 16, &[11, 16], 0, 0),
        ("src/a.rs:123:4\r\nb\r\nc\r\nd", 2, 10, &[9], 3, 0),
        ("crates/x/a.rs:2\r\nb\x1b[3J", 2, 9, &[], 0, 0),
    ] {
        let mut page = Page::new(rows, cols, 10, text);
        for &width in widths {
            resize_grid(&mut page.parser, rows, width);
        }
        page.parser.screen_mut().set_scrollback(view);
        if let Some(token) = page.link(row) {
            jumps.push((text, token));
        }
        assert_eq!(page.parser.screen().scrollback(), view);
    }
    assert!(
        jumps.is_empty(),
        "truncated locations were actionable: {jumps:?}"
    );
    // A height-only resize can move a pending wrap back one cell.
    let mut page = Page::new(4, 11, 10, "src/a.rs:12");
    resize_grid(&mut page.parser, 5, 11);
    page.print(":");
    assert_eq!(page.link(0), None);
    let mut page = Page::new(4, 10, 10, "src/a.rs:123");
    resize_grid(&mut page.parser, 4, 20);
    page.print("\r\n\r\n\r\n\r\nsrc/b.rs:5");
    assert_eq!(page.link(3).as_deref(), Some("src/b.rs:5"));
}

#[test]
fn terminal_location_reads_a_wrapped_selection_and_never_the_rest_of_the_screen() {
    let mut page = Page::new(4, 8, 8, "src/lib.rs:3:2\r\nother:1");
    assert!(page.selected.excerpt(page.parser.screen_mut()).is_err());
    let mut page = page.select((1, 5), (0, 0));
    page.print("\r\nmore\r\nnew\r\n");
    assert_eq!(
        page.selected.excerpt(page.parser.screen_mut()).unwrap().1,
        "src/lib.rs:3:2"
    );
    assert_eq!(page.parser.screen().scrollback(), 0);
    page.print(&"later\r\n".repeat(14));
    assert!(page.selected.excerpt(page.parser.screen_mut()).is_err());
}

#[test]
fn terminal_excerpt_requires_an_intact_selection_even_in_scrollback() {
    let mut page = Page::new(4, 8, 8, "other\r\n123456界λ\r\n");
    assert!(page.selected.draft(page.parser.screen_mut(), 0).is_err());
    let mut page = page.select((2, 0), (1, 4));
    page.print("one\r\ntwo\r\nthree\r\n");
    let block = page.selected.draft(page.parser.screen_mut(), 4).unwrap();
    assert_eq!(block, "\n\nTerminal output\n```text\n56界λ\n```\n");
    assert_eq!(page.parser.screen().scrollback(), 0);
    assert!(
        page.selected
            .draft(page.parser.screen_mut(), 65530)
            .is_err()
    );
    page.print(&"later\r\n".repeat(14));
    assert!(page.selected.lost());
    assert!(page.selected.draft(page.parser.screen_mut(), 0).is_err());
}

#[test]
fn terminal_excerpt_screens_whole_wrapped_lines_but_inserts_only_selected_text() {
    let mut page = Page::new(4, 8, 8, "API_KEY=short\r\nhello!").select((1, 0), (1, 4));
    assert_eq!(page.copy().unwrap(), "short");
    assert!(page.selected.draft(page.parser.screen_mut(), 0).is_err());
    let mut page = page.select((2, 1), (2, 4));
    assert_eq!(
        page.selected.draft(page.parser.screen_mut(), 0).unwrap(),
        "Terminal output\n```text\nello\n```\n"
    );
    let mut blank = Page::new(4, 8, 8, "  ").select((0, 0), (0, 1));
    assert!(blank.selected.draft(blank.parser.screen_mut(), 0).is_err());
}

#[test]
fn terminal_excerpt_snapshot_checks_the_source_line_and_selection_boundaries() {
    let output = "unrelated\npassword=hidden\n🪸 reef\n";
    let reef = output.find("🪸").unwrap();
    assert!(super::snapshot_draft(output, 19..25, 0).is_err());
    assert!(super::snapshot_draft(output, reef + 1..reef + 5, 0).is_err());
    assert!(super::snapshot_draft(output, reef..reef, 0).is_err());
    assert!(super::snapshot_draft("ab\u{200b}cd", 0..2, 0).is_err());
    assert_eq!(
        super::snapshot_draft(output, reef..reef + 4, 0).unwrap(),
        "Terminal output\n```text\n🪸\n```\n"
    );
}
