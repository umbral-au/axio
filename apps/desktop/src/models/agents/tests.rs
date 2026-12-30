use super::*;

thread_local! {
    /// Whether another agent can be chosen in this test.
    pub(crate) static OFFERED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A whole path on every system. Windows wants a drive before it.
pub(crate) fn whole(path: &str) -> String {
    let drive = if cfg!(windows) { "C:" } else { "" };
    format!("{drive}{path}")
}

fn line(id: &str, name: &str, state: &str) -> Value {
    let sign_in = match id {
        "claude" => "claude auth login".to_owned(),
        _ => format!("{id} login"),
    };
    json!({
        "id": id, "kind": id, "name": name, "program": whole("/opt/reef/bin/reef"),
        "version": "2.4.1", "lowest": "2.0.0", "state": state, "account": null,
        "plan": null, "sign_in": sign_in, "next": null,
        "modes": ["read", "review"], "can": {"resume": true},
    })
}

pub(crate) fn found(id: &str, name: &str, state: &str) -> Found {
    Found::read(&line(id, name, state).to_string()).unwrap()
}

/// One that did not say its version.
pub(crate) fn silent(id: &str, name: &str) -> Found {
    let mut doc = line(id, name, "unknown");
    doc["version"] = Value::Null;
    Found::read(&doc.to_string()).unwrap()
}

#[test]
fn each_state_has_its_words_and_one_thing_to_do() {
    let table = [
        ("ready", State::Ready, "Ready · 2.4.1", None),
        (
            "not_installed",
            State::NotInstalled,
            "Not installed",
            Some("Install it the way its makers describe"),
        ),
        (
            "inside_project",
            State::InsideProject,
            "Inside this project",
            Some(
                "Axio doesn’t ask programs inside this project. To use Reef, open a folder that it isn’t in.",
            ),
        ),
        (
            "not_signed_in",
            State::NotSignedIn,
            "Not signed in",
            Some("Axio never handles this sign-in."),
        ),
        (
            "too_old",
            State::TooOld,
            "Version 2.4.1 is too old",
            Some("Axio needs 2.0.0 or newer. Update it the way you installed it."),
        ),
        (
            "unknown",
            State::CantTell,
            "Can’t tell",
            Some("didn’t say whether it is ready"),
        ),
        ("asleep", State::CantTell, "Can’t tell", None),
    ];
    for (word, state, words, note) in table {
        let agent = found("reef", "Reef", word);
        assert_eq!((agent.state, agent.words().as_str()), (state, words));
        let said = agent.note().unwrap_or_default();
        assert!(said.contains(note.unwrap_or_default()), "{said}");
    }
}

/// Where the user chooses, whatever else is said about the agent.
#[test]
fn an_agent_that_can_be_chosen_says_what_it_does_its_own_way() {
    let codex = "Commands allowed by your rules or a project you trust in Codex run without asking, outside its sandbox.";
    let claude = "Starts without your hooks, this project’s Claude Code settings or CLAUDE.md. Your organisation’s managed hooks can still run.";
    for (id, name, limits) in [("codex", "Codex", codex), ("claude", "Claude Code", claude)] {
        assert_eq!(found(id, name, "ready").note().unwrap(), limits);
        let tried = found(id, name, "unknown").note().unwrap();
        assert_eq!(
            tried,
            format!("{name} didn’t say whether it is ready. {limits}")
        );
        for state in [
            "not_installed",
            "inside_project",
            "not_signed_in",
            "too_old",
        ] {
            assert!(!found(id, name, state).note().unwrap().contains(limits));
        }
    }
    assert_eq!(found("reef", "Reef", "ready").note(), None);
}

/// What Axio promises about an agent rests on its lowest version.
#[test]
fn an_agent_without_a_version_cannot_be_tried() {
    let agent = silent("reef", "Reef");
    assert_eq!(agent.words(), "Can’t tell");
    assert_eq!(
        agent.note().unwrap(),
        "Axio couldn’t read Reef’s version and needs 2.0.0 or newer."
    );
}

#[test]
fn a_version_or_command_that_would_not_show_as_it_is_is_left_out() {
    let mut doc = line("reef", "Reef", "too_old");
    doc["version"] = json!("2.4\u{202e}1");
    doc["lowest"] = json!("a".repeat(101));
    let agent = Found::read(&doc.to_string()).unwrap();
    assert_eq!(agent.words(), "Too old");
    assert_eq!(agent.note().unwrap(), "Update it the way you installed it.");
    // Only the words that Axio knows itself reach a terminal.
    for (id, words) in [
        ("codex", "codex login"),
        ("claude", "claude auth login"),
        ("reef", "reef login"),
    ] {
        doc["id"] = json!(id);
        doc["sign_in"] = json!(words);
        let agent = Found::read(&doc.to_string()).unwrap();
        assert_eq!(agent.can_sign_in, id != "reef");
        assert_eq!(agent.agent.sign_in(), (id != "reef").then_some(words));
    }
    doc["id"] = json!("codex");
    for typed in [
        "",
        "codex",
        "codex login ",
        "codex login; reef",
        "claude auth login",
        "-c reef",
        " reef",
        "reef\nlogin",
        "reef\u{1b}[A",
        "rééf",
        &"r".repeat(201),
    ] {
        doc["sign_in"] = json!(typed);
        let agent = Found::read(&doc.to_string()).unwrap();
        assert!(!agent.can_sign_in, "{typed:?}");
    }
}

#[test]
fn nonsense_is_no_list() {
    let row = |id: &str| line(id, "Reef", "ready").to_string();
    assert_eq!(
        parse(&format!("{}\n{}\n", row("a"), row("b")))
            .unwrap()
            .len(),
        2
    );
    assert_eq!(parse("").unwrap(), []);
    let many: String = (0..33).map(|n| row(&format!("a-{n}")) + "\n").collect();
    for text in [
        "hello",
        "{}",
        "[]",
        r#"{"id":"../reef","name":"Reef","state":"ready"}"#,
        r#"{"id":"reef","name":"","state":"ready"}"#,
        r#"{"id":"reef","name":"Reef"}"#,
        &format!("{}\n{}", row("a"), row("a")),
        &format!("{}\nhello", row("a")),
        &many,
    ] {
        assert_eq!(parse(text), Err(BAD), "{text:.80}");
    }
}

#[test]
fn a_failed_look_keeps_what_was_known() {
    let mut agents = Agents {
        checking: true,
        ..Default::default()
    };
    agents.learn(Ok(vec![found("reef", "Reef", "ready")]));
    assert!(!agents.checking && agents.problem.is_none());
    agents.checking = true;
    agents.learn(Err(BAD));
    assert_eq!((agents.found.len(), agents.problem), (1, Some(BAD)));
    assert!(!agents.checking);
}

#[cfg(unix)]
mod programs {
    use super::*;
    use crate::project::fixture;
    use std::os::unix::fs::PermissionsExt;

    fn asked(says: &str) -> Result<Vec<Found>, &'static str> {
        let dir = fixture();
        let exe = dir.join("made-up-axio");
        std::fs::write(&exe, format!("#!/bin/sh\n{says}\n")).unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o700)).unwrap();
        look(&exe, &dir, Some("/made/up:/bin:/usr/bin".into()))
    }

    #[test]
    fn the_cli_is_asked_with_the_users_folders() {
        let row = line("reef", "Reef", "ready");
        let says = format!(
            r#"[ "$*" = "agents --json" ] && [ "$PATH" = /made/up:/bin:/usr/bin ] && echo '{row}'"#
        );
        assert_eq!(asked(&says).unwrap(), [found("reef", "Reef", "ready")]);
    }

    #[test]
    fn a_slow_launcher_can_finish_before_the_list_gives_up() {
        use std::time::Duration;
        assert!(LIST_TIMEOUT > Duration::from_secs(2 * 10 + 10));

        let dir = fixture();
        let run = |says: &str, limit| {
            let mut cmd = saved::base(Path::new("/bin/sh"), &dir);
            cmd.env_clear().arg("-c").arg(says).arg("made-up-axio");
            saved::run_for(cmd, &ARGS, LIST_BYTES, None, None, limit)
        };
        let row = line("reef", "Reef", "ready");
        let text = run(
            &format!("/bin/sleep 0.01; echo '{row}'"),
            Duration::from_secs(5),
        )
        .unwrap();
        assert_eq!(parse(&text).unwrap(), [found("reef", "Reef", "ready")]);
        assert_eq!(
            run("exec /bin/sleep 2", Duration::from_millis(500)),
            Err(Some("Axio took too long to answer."))
        );
    }

    #[test]
    fn a_cli_that_fails_or_says_far_too_much_gives_no_list() {
        assert_eq!(
            asked("exit 1"),
            Err("Axio could not look for other agents.")
        );
        assert_eq!(asked("echo hello"), Err(BAD));
        assert_eq!(
            asked("exec head -c 300000 /dev/zero"),
            Err("Axio's answer was too long.")
        );
    }
}

#[test]
fn a_late_answer_and_an_old_sign_in_row_cannot_follow_a_project_switch() {
    let (a, b) = (crate::project::fixture(), crate::project::fixture());
    let old = found("codex", "Codex", "not_signed_in");
    let local = found("codex", "Codex", "inside_project");
    let mut agents = Agents::default();
    let first = agents.begin(&a).unwrap();
    agents.finish(&first, &a, Ok(vec![old.clone()]));
    let slow = agents.begin(&a).unwrap();
    assert!(agents.begin(&a).is_none());
    assert_eq!(agents.found, std::slice::from_ref(&old));
    let next = agents
        .begin(&b)
        .expect("look in B while A is still checking");
    assert!(agents.found.is_empty());
    agents.finish(&slow, &b, Ok(vec![old.clone()]));
    assert!(agents.checking && agents.found.is_empty());
    agents.finish(&next, &b, Ok(vec![local.clone()]));
    assert_eq!(agents.found, [local]);
    let stale = agents.begin(&a).unwrap();
    agents.begin(&b).unwrap();
    let latest = agents.begin(&a).unwrap();
    agents.finish(&stale, &a, Ok(vec![old]));
    assert!(agents.checking && agents.found.is_empty());
    agents.finish(&latest, &a, Err(BAD));
    assert_eq!(agents.problem, Some(BAD));
    let again = agents.begin(&a).unwrap();
    agents.finish(&again, &b, Ok(vec![found("codex", "Codex", "ready")]));
    assert!(!agents.checking && agents.found.is_empty());
    assert!(agents.begin(&b).is_some());
}

#[test]
fn the_list_gives_the_programs_next_step_even_without_a_version() {
    for (state, next) in [
        (
            "launcher",
            "Install the Reef program instead of the launcher.",
        ),
        (
            "unknown",
            "The link to Reef could not be followed. Put its own folder on the search path.",
        ),
    ] {
        let mut doc = line("reef", "Reef", state);
        doc["version"] = Value::Null;
        doc["program"] = Value::Null;
        doc["next"] = json!(next);
        let found = Found::read(&doc.to_string()).unwrap();
        assert_eq!(found.note().as_deref(), Some(next));
        doc["next"] =
            json!("Run `reef set current` (version 2 or later) or `reef help` in a terminal.");
        assert_eq!(
            Found::read(&doc.to_string()).unwrap().note().as_deref(),
            Some("Run “reef set current” (version 2 or later) or “reef help” in a terminal.")
        );
        assert!(!found.can_try());
    }
}
