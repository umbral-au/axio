use super::transcript::{read_page, scan};
use super::*;
use crate::project::fixture;
use std::io::Write;
use std::process::Stdio;
#[cfg(unix)]
mod scripts {
    use super::super::command::read_output;
    use super::super::pages::{TITLE_CHARS, title};
    use super::*;
    use crate::drafts::fingerprint;
    use std::io::Read;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    use std::process::Command;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    const ROWS: &str = concat!(
        r#"{"first":"Fix the\nclock","id":"a-1","modified":"2026-01-01T00:00:00Z","partial":false,"state":"ready","turns":2}"#,
        "\n",
        r#"{"agent":{"id":"harbour-1","kind":"acp","name":"Har\u202ebour"},"first":null,"id":"b_2","modified":"2026-01-01T00:00:00Z","partial":false,"state":"newer_format","turns":0}"#,
        "\n"
    );

    /// A stand-in CLI that logs its arguments and prints `body` for the
    /// first command word given.
    fn fake(dir: &Path, list: &str, export: &str) -> std::path::PathBuf {
        let exe = dir.join("fake-axio");
        std::fs::write(dir.join("list.out"), list).unwrap();
        std::fs::write(dir.join("export.out"), export).unwrap();
        let script = format!(
            "#!/bin/sh\necho \"$(pwd -P)|$*\" >> '{d}/args.log'\n\
             if [ \"$2\" = export ]; then cat '{d}/export.out'; else cat '{d}/list.out'; fi\n",
            d = dir.display()
        );
        std::fs::write(&exe, script).unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o700)).unwrap();
        exe
    }

    #[test]
    fn asks_for_many_chats_a_few_at_a_time_and_fails_as_a_whole() {
        let dir = fixture();
        let exe = fake(&dir, "", "");
        let tide = fingerprint(b"tide");
        let script = format!(
            "#!/bin/sh\ncd '{d}'\nkeys=$(cat)\necho \"$keys\" | grep -c . >> lots.log\n\
             case \"$keys\" in *{tide}*) [ ! -e broken ] || exit 1\n\
             echo '{{\"id\":\"tide\",\"state\":\"ready\",\"turns\":1,\"first\":\"Tide\"}}';; esac\n",
            d = dir.display()
        );
        std::fs::write(&exe, script).unwrap();
        let mut keys: Vec<_> = (0..299)
            .map(|n: u32| fingerprint(&n.to_be_bytes()))
            .collect();
        keys.push(tide);
        let found = selected(&exe, &dir, &keys).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].id.as_str(), &found[0].key), ("tide", &keys[299]));
        let lots = std::fs::read_to_string(dir.join("lots.log")).unwrap();
        assert_eq!(
            lots.split_whitespace().collect::<Vec<_>>(),
            ["128", "128", "44"]
        );
        std::fs::write(dir.join("broken"), "").unwrap();
        assert!(selected(&exe, &dir, &keys).is_err());
    }

    #[test]
    fn lists_validated_rows_with_flat_titles() {
        let dir = fixture();
        let exe = fake(&dir, ROWS, "");
        let saved = list(&exe, &dir.join("src"), None, 0).unwrap().rows;
        assert_eq!(
            saved,
            vec![
                Saved {
                    id: "a-1".into(),
                    key: fingerprint(b"a-1"),
                    title: "Fix the clock".into(),
                    turns: 2,
                    state: "ready",
                    modified: "2026-01-01T00:00:00Z".into(),
                    agent: None,
                },
                Saved {
                    id: "b_2".into(),
                    key: fingerprint(b"b_2"),
                    title: "Untitled chat".into(),
                    turns: 0,
                    state: "newer_format",
                    modified: "2026-01-01T00:00:00Z".into(),
                    agent: Some("Harbour".into()),
                },
            ]
        );
        let log = std::fs::read_to_string(dir.join("args.log")).unwrap();
        assert!(
            log.ends_with("/src|sessions --json --limit 51 --offset 0\n"),
            "{log}"
        );
    }

    #[test]
    fn rejects_unknown_states_bad_ids_and_malformed_rows() {
        for bad in [
            r#"{"first":"x","id":"a","state":"open","turns":1}"#,
            r#"{"first":"x","id":"../a","state":"ready","turns":1}"#,
            r#"{"first":"x","id":"a","state":"ready","turns":-1}"#,
            r#"{"first":1,"id":"a","state":"ready","turns":1}"#,
            "not json",
        ] {
            assert!(parse(bad, 0).is_err(), "{bad}");
        }
        let twice = format!(
            "{0}\n{0}\n",
            r#"{"first":"x","id":"a","state":"ready","turns":1}"#
        );
        assert!(parse(&twice, 0).is_err());
    }

    #[test]
    fn a_saved_chat_says_what_its_file_says_about_it() {
        let says = |state: &str, turns: u64| {
            let row = format!(r#"{{"first":"x","id":"a","state":"{state}","turns":{turns}}}"#);
            parse(&row, 0).unwrap().rows[0].stands()
        };
        assert_eq!(says("ready", 0), "0 turns");
        assert_eq!(says("ready", 1), "1 turn");
        assert_eq!(says("ready", 2), "2 turns");
        assert_eq!(says("in_use", 1), "In use");
        assert_eq!(says("damaged", 1), "Damaged");
        assert_eq!(says("newer_format", 1), "Newer format");
    }

    #[test]
    fn long_titles_are_shortened_on_a_character_boundary() {
        let t = title(&"é".repeat(200));
        assert_eq!(t.chars().count(), TITLE_CHARS + 1);
        assert!(t.ends_with('…'));
    }

    #[test]
    fn transcript_exports_only_exact_listed_ids() {
        let dir = fixture();
        let exe = fake(
            &dir,
            ROWS,
            r#"{"version":1,"id":"a-1","damaged":false,"parts":[],"page":1,"pages":1,"snapshot":"0-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","recall":[]}"#,
        );
        assert_eq!(
            transcript(&exe, &dir, "a-1", None, 0).unwrap().parts,
            Vec::<Part>::new()
        );
        for id in ["a", "--full", "a-1 --full", "../a-1", ""] {
            assert!(transcript(&exe, &dir, id, None, 0).is_err(), "{id}");
        }
        assert!(transcript(&exe, &dir, "b_2", None, 0).is_err());
        let log = std::fs::read_to_string(dir.join("args.log")).unwrap();
        let exports: Vec<_> = log.lines().filter(|l| l.contains("export")).collect();
        assert_eq!(exports.len(), 1);
        assert!(
            exports[0].ends_with("|sessions export a-1 --json --page latest --with-recall"),
            "{log}"
        );
    }

    #[test]
    fn stale_listing_cannot_substitute_a_different_session() {
        let dir = fixture();
        let exe = fake(
            &dir,
            ROWS,
            r#"{"version":1,"id":"a-12","damaged":false,"parts":[],"page":1,"pages":1,"snapshot":"0-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","recall":[]}"#,
        );
        assert!(transcript(&exe, &dir, "a-1", None, 0).is_err());
    }

    #[test]
    fn cancelled_after_stdout_closes_stops_the_helper_before_exit() {
        let dir = fixture();
        let mut cmd = Command::new("/bin/sh");
        cmd.current_dir(&*dir);
        let cancel = Arc::new(AtomicBool::new(false));
        let signal = cancel.clone();
        let output = read_output(
            cmd,
            &["-c", "exec 1>&-; sleep 1; echo finished >completed"],
            None,
            Some(&cancel),
            super::super::command::TIMEOUT,
            move |mut out| {
                assert_eq!(out.read(&mut [0]).unwrap(), 0);
                signal.store(true, Ordering::Relaxed);
                Ok(())
            },
        );
        assert!(
            output.is_err(),
            "a cancelled helper must never return success"
        );
        assert!(
            !dir.join("completed").exists(),
            "helper kept running after cancellation"
        );
    }

    #[test]
    fn failing_or_oversized_output_is_an_error() {
        let dir = fixture();
        let exe = dir.join("fail");
        std::fs::write(&exe, "#!/bin/sh\nexit 3\n").unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(
            list(&exe, &dir, None, 0),
            Err("Axio could not list saved chats.")
        );
        let big = fake(&dir, ROWS, &"x".repeat(TRANSCRIPT_BYTES + 1));
        assert_eq!(
            transcript(&big, &dir, "a-1", None, 0),
            Err("Axio's answer was too long.")
        );
        assert_eq!(
            list(&dir.join("missing"), &dir, None, 0),
            Err("Could not start Axio.")
        );
    }
}
#[test]
#[ignore = "requires locally built engine"]
fn bundled_engine_reads_a_chat_beyond_the_old_pipe_limit() {
    let dir = fixture();
    let data = fixture();
    let exe = std::path::PathBuf::from(std::env::var_os("AXIO_TEST_ENGINE").expect("engine"));
    let script = data.join("script.json");
    let isolated = || {
        let mut cmd = base(&exe, &dir);
        cmd.env_clear()
            .env("AXIO_DIR", &*data)
            .env("HOME", &*data)
            .env("AXIO_DEV_SCRIPT", &script)
            .env("PATH", "/usr/bin:/bin");
        cmd
    };
    for i in 0..7 {
        let body = if i == 6 {
            "Last reply".to_owned()
        } else {
            "Seas are changing.\n".repeat(38_000) + "🦀 Tail"
        };
        let mock = serde_json::json!({"replies":[[{"text":body}]]});
        std::fs::write(&script, mock.to_string()).unwrap();
        let flag = if i == 0 { "--new-session" } else { "--session" };
        let result = isolated()
            .args(["ask", flag, "lagoon", &format!("tide {i}")])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(result.success());
    }
    let all = isolated()
        .args(["sessions", "export", "lagoon", "--json"])
        .output()
        .unwrap();
    assert!(all.status.success() && all.stdout.len() > 4 * 1024 * 1024);
    let view = transcript_by(&isolated, "lagoon", None, 0).unwrap();
    assert!(view.parts.contains(&Part::Reply("Last reply".into())));
    assert!(view.cursor.page > 30);
    assert_eq!(view.recall.len(), 7);
    let counts = scan(
        isolated(),
        "lagoon",
        &view.cursor,
        "🦀 Tail",
        Default::default(),
    )
    .unwrap();
    assert_eq!(counts.len(), view.cursor.pages);
    assert_eq!(counts.iter().sum::<usize>(), 6);
    let first = read_page(
        isolated(),
        "lagoon",
        Some(&view.cursor),
        Some(&Search::questions("tide 0")),
        None,
    )
    .unwrap();
    assert_eq!(first.cursor.page, 1);
    assert_eq!(first.recall, view.recall);
    assert!(first.parts.contains(&Part::Question("tide 0".into())));
    let before = Cursor {
        page: view.cursor.page - 1,
        ..view.cursor
    };
    let prev = read_page(isolated(), "lagoon", Some(&before), None, None).unwrap();
    assert!(prev.parts.iter().any(|p| matches!(
        p,
        Part::Fragment {
            question: false,
            ..
        }
    )));
    assert_eq!(prev.cursor, before);
}

#[test]
#[ignore = "requires locally built engine"]
fn bundled_engine_lists_and_exports_a_scripted_chat() {
    let dir = fixture();
    let data = fixture();
    let exe = std::path::PathBuf::from(std::env::var_os("AXIO_TEST_ENGINE").expect("engine"));
    let script = data.join("script.json");
    std::fs::write(&script, r#"{"replies":[[{"text":"scripted reply"}]]}"#).unwrap();
    let isolated = || {
        let mut cmd = base(&exe, &dir);
        cmd.env_clear()
            .env("HOME", &*data)
            .env("AXIO_DIR", &*data)
            .env("AXIO_DEV_SCRIPT", &script)
            .env("PATH", "/usr/bin:/bin");
        cmd
    };
    let mut turn = crate::agent::command(&exe, &dir, None, crate::agent::Mode::ReadOnly);
    turn.env_clear()
        .env("HOME", &*data)
        .env("AXIO_DIR", &*data)
        .env("AXIO_DEV_SCRIPT", &script)
        .env("PATH", "/usr/bin:/bin")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // As Agent::start does; another test may be ignoring SIGINT meanwhile.
    crate::work::default_interrupt(&mut turn);
    let mut child = turn.spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"--test\nsaved title")
        .unwrap();
    assert!(child.wait().unwrap().success());
    let saved = listing(&isolated, None, 0).unwrap().rows;
    assert_eq!(saved.len(), 1, "{saved:?}");
    assert_eq!(saved[0].state, "ready");
    assert_eq!(saved[0].turns, 1);
    assert_eq!(
        listing(&isolated, Some(&Search::questions("SAVED title")), 0)
            .unwrap()
            .rows,
        saved
    );
    assert!(
        listing(&isolated, Some(&Search::questions("scripted reply")), 0)
            .unwrap()
            .rows
            .is_empty()
    );
    assert!(listing(&isolated, Some(&Search::questions("\n")), 0).is_err());
    let text = transcript_by(
        &isolated,
        &saved[0].id,
        Some(&Search::questions("saved title")),
        0,
    )
    .unwrap();
    assert!(
        text.parts.contains(&Part::Reply("scripted reply".into())),
        "{text:?}"
    );
    let other = fixture();
    let elsewhere = || {
        let mut cmd = isolated();
        cmd.current_dir(&*other);
        cmd
    };
    assert!(listing(&elsewhere, None, 0).unwrap().rows.is_empty());
    assert!(transcript_by(&elsewhere, &saved[0].id, None, 0).is_err());
}
