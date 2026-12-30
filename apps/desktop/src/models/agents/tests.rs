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

pub(crate) fn plan(modes: &[&str]) -> Plan {
    Plan::new(&reef(), &looked(&[("/modes", json!(modes))])).unwrap()
}

fn reef() -> Other {
    Other {
        id: "reef".into(),
        name: "Reef".into(),
    }
}

// A look that found one agent, changed from one that is ready by `with`.
fn looked(with: &[(&str, Value)]) -> Vec<Found> {
    let mut doc = line("reef", "Reef", "ready");
    for (at, value) in with {
        *doc.pointer_mut(at).unwrap() = value.clone();
    }
    parse(&doc.to_string()).unwrap()
}

#[test]
fn only_an_agent_that_can_run_gets_a_message() {
    let plan = |with: &[(&str, Value)]| Plan::new(&reef(), &looked(with));
    assert!(plan(&[]).is_ok());
    assert!(
        plan(&[("/state", json!("unknown"))]).is_ok(),
        "tried anyway"
    );
    for (with, why) in [
        (
            ("/state", json!("too_old")),
            "Reef 2.4.1 is too old for Axio.",
        ),
        (("/state", json!("not_signed_in")), "Reef isn’t signed in."),
        (("/state", json!("not_installed")), "isn’t on this computer"),
        (("/program", json!(null)), "isn’t on this computer"),
        // One that Axio could not name or would look for elsewhere.
        (("/program", json!("bin/reef")), "isn’t on this computer"),
        (
            ("/program", json!(whole("/opt/\u{202e}reef"))),
            "isn’t on this computer",
        ),
        (("/id", json!("bay")), "not in Axio’s list"),
        // Nobody knows whether these can keep to the user's choice.
        (("/version", json!(null)), "couldn’t read Reef’s version"),
        (
            ("/version", json!("2.\u{202e}4")),
            "couldn’t read Reef’s version",
        ),
    ] {
        let said = plan(&[with]).unwrap_err();
        assert!(said.contains(why), "{said}");
    }
    let mut pictures = looked(&[]);
    let refused = Plan::new(&reef(), &pictures).unwrap().with(1).unwrap_err();
    assert!(refused.contains("doesn’t take pictures"), "{refused}");
    pictures[0].pictures = true;
    assert!(Plan::new(&reef(), &pictures).unwrap().with(2).is_ok());
}

#[test]
fn the_users_consent_ends_when_what_they_agreed_to_is_another() {
    let recipient = |look: &[Found]| {
        let plan = Plan::new(&reef(), look).unwrap();
        plan.recipient().to_owned()
    };
    let agreed = recipient(&looked(&[]));
    // Neither a look that says the same nor a new version asks again.
    assert_eq!(recipient(&looked(&[])), agreed);
    assert_eq!(recipient(&looked(&[("/version", json!("2.5.0"))])), agreed);
    for with in [
        ("/program", json!(whole("/opt/other/reef"))),
        ("/account", json!("subscription")),
        ("/account", json!("api_key")),
        ("/modes", json!(["read", "review", "alone"])),
        ("/can", json!({"read_only": true})),
    ] {
        assert_ne!(
            recipient(&looked(std::slice::from_ref(&with))),
            agreed,
            "{with:?}"
        );
    }
    let paid = |plan: Value| {
        recipient(&looked(&[
            ("/account", json!("subscription")),
            ("/plan", plan),
        ]))
    };
    assert_ne!(paid(json!("Max")), paid(json!("Team")));
    // Another agent at the same place, even one that calls itself the same.
    let look = looked(&[("/id", json!("bay"))]);
    let bay = Plan::new(&look[0].agent, &look).unwrap();
    assert_ne!(bay.recipient(), agreed);
}

#[test]
fn the_question_says_who_gets_what_and_what_axio_cannot_hold_back() {
    let mut look = looked(&[("/account", json!("subscription")), ("/plan", json!("Max"))]);
    let detail = |look: &[Found]| Plan::new(&reef(), look).unwrap().detail();
    // The same for every agent, whoever keeps to the mode.
    let alone = "With Work without asking the agent can change files and run commands without telling Axio first. Axio normally allows what the agent asks to do. Axio can’t hold back a change to a file with unsaved edits unless the agent asks first. Such a turn ends when Axio is gone, unless you chose to let it keep working.";
    let text = detail(&look);
    for part in [
        alone,
        &format!("Its program\n{}", whole("/opt/reef/bin/reef")),
        "go to the provider you use in Reef, under your account there.",
        "It signs in with a subscription, Max.",
        "Like a program you start in a terminal, Reef gets the environment variables that Axio has. They can hold keys.",
        "What you have already allowed in Reef runs without asking here too.",
        "Your hooks and settings in Reef go on applying.",
        "Axio shows you what this agent asks. It may do other things without asking. A command you allow can reach files outside this folder and the network.",
        "Reef keeps to your choice itself. Axio can’t check that from outside.",
        "Axio’s deny rules and web search switch don’t reach it. Axio can’t undo what this agent changes. Save your work first.",
    ] {
        assert!(text.contains(part), "missing {part:?} in {text}");
    }
    for part in ["This project", "sandbox", "Read only isn’t"] {
        assert!(!text.contains(part), "{part:?} in {text}");
    }

    look[0].sandboxed = true;
    look[0].modes = vec![Mode::Review, Mode::Alone];
    let text = detail(&look);
    for part in [
        "Reef keeps to your choice with its own sandbox. Axio can’t check that from outside.",
        "Hooks set up in Reef run outside its sandbox.",
        alone,
        "Read only isn’t available, because Reef can’t promise it.",
    ] {
        assert!(text.contains(part), "missing {part:?} in {text}");
    }
    let choices = look[0].choices();
    let labels: Vec<_> = choices.iter().map(|(label, _)| *label).collect();
    assert_eq!(labels, ["Review actions", "Work without asking"]);
}

// A program that is there on every system.
fn here() -> String {
    let path = std::env::current_exe().unwrap();
    path.to_str().unwrap().to_owned()
}

#[test]
fn a_message_goes_only_to_a_program_that_is_there_and_in_a_mode_it_offers() {
    let plan = |program: String| {
        let look = looked(&[("/program", json!(program))]);
        Plan::new(&reef(), &look).unwrap()
    };
    let there = plan(here());
    assert_eq!(there.check(Mode::ReadOnly), Ok(()));
    let Err(why) = there.check(Mode::Alone) else {
        panic!("it took a mode that the agent does not offer");
    };
    assert!(why.contains("doesn’t offer Work without asking"), "{why}");
    let dir = crate::project::fixture();
    let missing = dir.join("reef");
    let folder = dir.join("reef-folder");
    std::fs::create_dir(&folder).unwrap();
    let mut places = vec![missing, folder];
    if cfg!(unix) {
        let text = dir.join("reef-text");
        std::fs::write(&text, "#!/bin/sh\n").unwrap();
        places.push(text);
    }
    for place in places {
        let gone = plan(place.to_str().unwrap().to_owned());
        let Err(why) = gone.check(Mode::ReadOnly) else {
            panic!("{} can’t run", place.display());
        };
        assert!(why.contains("can’t find Reef’s program"), "{why}");
    }
}

// The driver starts it so. Nobody else gets the sentence.
#[test]
fn the_question_says_that_claude_code_leaves_out_what_the_project_sets() {
    let said = |kind: &str| {
        let look = looked(&[("/kind", json!(kind))]);
        Plan::new(&reef(), &look).unwrap().detail()
    };
    let only = "Axio starts Reef with your own settings only. The settings this project has for it and its CLAUDE.md are left out.";
    assert!(said("claude").contains(only), "{}", said("claude"));
    assert!(!said("codex").contains("CLAUDE.md"));
    assert!(said("claude").contains("Axio turns off your Claude Code hooks in every mode"));
    assert!(said("claude").contains("managed hooks can still run"));
    assert!(!said("claude").contains("hooks and settings in Reef go on applying"));
    assert!(said("claude").contains("no commands, edits, helpers or external tool servers"));
    // An address could carry away what it has read.
    let web = "With Read only, Reef also has none of its web tools, because a web address could carry away what it has just read.";
    assert!(said("claude").contains(web), "{}", said("claude"));
    assert!(!said("codex").contains("web tools"));
}

#[test]
fn each_message_has_an_id_of_its_own_in_the_form_of_a_uuid() {
    let (one, two) = (plan::message_id(), plan::message_id());
    assert_ne!(one, two);
    let parts: Vec<_> = one.split('-').map(str::len).collect();
    assert_eq!(parts, [8, 4, 4, 4, 12]);
    assert!(one.bytes().all(|b| b == b'-' || b.is_ascii_hexdigit()));
    assert!(one.as_bytes()[14] == b'4' && b"89ab".contains(&one.as_bytes()[19]));
}

#[test]
fn codex_never_offers_read_only_and_names_the_projects_own_rules() {
    let look = looked(&[
        ("/kind", json!("codex")),
        ("/modes", json!(["read", "review", "alone"])),
        ("/program", json!(here())),
    ]);
    let plan = Plan::new(&reef(), &look).unwrap();
    assert_eq!(
        plan.choices(),
        [
            ("Review actions", Mode::Review),
            ("Work without asking", Mode::Alone)
        ]
    );
    assert!(plan.check(Mode::ReadOnly).is_err());
    let root = crate::project::fixture();
    let words = plan.detail_in(&root);
    assert!(
        words.contains("rules")
            && words.contains("project you trust in Codex")
            && words.contains("outside its sandbox")
    );
    assert!(!words.contains(".codex"));
    let marker = root.join(".codex");
    std::fs::create_dir(&marker).unwrap();
    assert!(plan.detail_in(&root).contains(".codex"));
    assert_eq!(std::fs::read_dir(marker).unwrap().count(), 0);
}

#[cfg(unix)]
#[test]
fn confirmation_names_the_program_and_expires_when_its_link_moves() {
    let path = std::env::current_exe().unwrap();
    let root = crate::project::fixture();
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let link = root.join("tool");
        symlink(&path, &link).unwrap();
        let found = looked(&[("/program", json!(link))]);
        let plan = Plan::new(&reef(), &found).unwrap();
        assert!(plan.check(Mode::Review).is_ok());
        std::fs::remove_file(&link).unwrap();
        let other = root.join("replacement");
        use std::os::unix::fs::PermissionsExt;
        std::fs::write(&other, "#!/bin/sh\nexit 1\n").unwrap();
        std::fs::set_permissions(&other, std::fs::Permissions::from_mode(0o700)).unwrap();
        symlink(other, &link).unwrap();
        assert!(plan.check(Mode::Review).is_err());
        let changed = Plan::new(&reef(), &found).unwrap();
        assert_ne!(changed.recipient(), plan.recipient());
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
fn the_worktree_must_find_the_same_agent_and_no_unannounced_rules() {
    let before = crate::project::fixture();
    let after = crate::project::fixture();
    let plan = |root: &Path, with: &[(&str, Value)]| {
        let mut fields = vec![
            ("/kind", json!("codex")),
            ("/program", json!(here())),
            ("/modes", json!(["review", "alone"])),
        ];
        fields.extend_from_slice(with);
        Plan::new(&reef(), &looked(&fields))
            .unwrap()
            .in_folder(root)
    };
    let reviewed = plan(&before, &[]);
    let found = plan(&after, &[]);
    assert_ne!(reviewed.recipient(), found.recipient());
    assert!(reviewed.accepts_worktree(&found));
    assert!(found.check_in(&after, Mode::Review).is_ok());
    assert!(found.check_in(&before, Mode::Review).is_err());
    for change in [
        ("/account", json!("subscription")),
        ("/program", json!(whole("/opt/bay"))),
        ("/modes", json!(["review"])),
    ] {
        let other = plan(&after, &[change]);
        assert!(!reviewed.accepts_worktree(&other));
    }
    std::fs::create_dir(after.join(".codex")).unwrap();
    let with_rules = plan(&after, &[]);
    assert!(!reviewed.accepts_worktree(&with_rules));
    std::fs::create_dir(before.join(".codex")).unwrap();
    let warned = plan(&before, &[]);
    assert!(warned.detail().contains(".codex"));
    assert!(warned.accepts_worktree(&with_rules));
}

impl Agents {
    pub(crate) fn for_test(&mut self, root: &Path, found: Vec<Found>) {
        let request = self.begin(root).unwrap();
        assert!(self.finish(&request, root, Ok(found)));
    }
}

pub(crate) fn running_plan() -> Plan {
    Plan::new(&reef(), &looked(&[("/program", json!(here()))])).unwrap()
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
        let reason = Plan::new(&found.agent, std::slice::from_ref(&found)).unwrap_err();
        assert_eq!(reason, next);
    }
}

#[test]
fn the_question_tells_when_axio_asks_again_about_the_program() {
    assert!(REMEMBERED.contains("if the program’s place changes"));
    assert!(REMEMBERED.contains("kind of account or plan"));
    assert!(REMEMBERED.contains("two accounts on the same plan"));
}

#[test]
fn the_question_names_the_default_model_and_says_when_the_account_kind_is_unknown() {
    for (kind, unknown) in [
        (json!(null), true),
        (json!("unfamiliar"), true),
        (json!("api_key"), false),
    ] {
        let plan = Plan::new(&reef(), &looked(&[("/account", kind)])).unwrap();
        let text = plan.detail();
        assert!(text.contains("Reef uses its own default model."), "{text}");
        assert!(plan.who().model.is_none());
        assert_eq!(
            text.contains("Axio can’t tell what kind of account you use."),
            unknown,
            "{text}"
        );
        assert_eq!(
            text.contains("It signs in with an API key."),
            !unknown,
            "{text}"
        );
    }
}

#[test]
fn codex_rules_are_named_from_the_open_folder_to_the_nearest_git_root() {
    let outside = crate::project::fixture();
    let root = outside.join("harbour");
    let middle = root.join("module");
    let opened = middle.join("src");
    std::fs::create_dir_all(&opened).unwrap();
    let plan = || {
        Plan::new(
            &reef(),
            &looked(&[("/kind", json!("codex")), ("/program", json!(here()))]),
        )
        .unwrap()
        .in_folder(&opened)
    };
    for dir in [&*outside, &root, &middle] {
        std::fs::create_dir(dir.join(".codex")).unwrap();
    }
    let no_git = plan();
    assert!(!no_git.detail().contains(".codex"));
    std::fs::create_dir(root.join(".git")).unwrap();
    let with_git = plan();
    let words = with_git.detail();
    for dir in [&root, &middle] {
        assert!(
            words.contains(&dir.join(".codex").display().to_string()),
            "{words}"
        );
    }
    assert!(
        no_git
            .detail()
            .contains("Codex’s own settings can add more folders")
    );
    assert!(!words.contains(&outside.join(".codex").display().to_string()));
    assert!(no_git.check_in(&opened, Mode::Review).is_err());
    // The dialog must still name everything in the answer it would store
    // if a folder disappears and returns before the final check.
    std::fs::remove_dir(root.join(".codex")).unwrap();
    assert!(
        with_git
            .detail_in(&opened)
            .contains(&root.join(".codex").display().to_string())
    );
    std::fs::create_dir(root.join(".codex")).unwrap();
    std::fs::write(middle.join(".git"), "gitdir: elsewhere").unwrap();
    let closer = plan();
    assert!(
        closer
            .detail()
            .contains(&middle.join(".codex").display().to_string())
    );
    assert!(
        !closer
            .detail()
            .contains(&root.join(".codex").display().to_string())
    );
    assert!(with_git.check_in(&opened, Mode::Review).is_err());
    std::fs::create_dir(opened.join(".codex")).unwrap();
    assert!(closer.check_in(&opened, Mode::Review).is_err());
    assert!(
        plan()
            .detail()
            .contains(&opened.join(".codex").display().to_string())
    );
    let other = Plan::new(&reef(), &looked(&[("/kind", json!("claude"))])).unwrap();
    assert!(!other.detail_in(&opened).contains(".codex"));
}
