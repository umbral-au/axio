//! Command lines, versions, sign-in and what to do next.

use super::{FRESH, setup};
use crate::*;

fn arguments(setup: &Setup) -> Vec<String> {
    Agent::ClaudeCode.launch(setup).unwrap().arguments
}

/// The value after a flag.
fn given<'a>(arguments: &'a [String], flag: &str) -> Option<&'a str> {
    let at = arguments.iter().position(|it| it == flag)?;
    arguments.get(at + 1).map(String::as_str)
}

#[test]
fn claude_code_is_started_to_ask_through_its_messages() {
    let mut setup = setup(Access::Review);
    let plain = arguments(&setup);
    assert_eq!(given(&plain, "--permission-prompt-tool"), Some("stdio"));
    assert_eq!(given(&plain, "--permission-mode"), Some("default"));
    assert!(plain.iter().any(|it| it == "--include-hook-events"));
    for flag in ["--input-format", "--output-format"] {
        assert_eq!(given(&plain, flag), Some("stream-json"));
    }
    for flag in ["--model", "--effort", "--resume", "--tools"] {
        assert_eq!(given(&plain, flag), None);
    }
    assert_eq!(given(&plain, "--session-id"), Some(FRESH));
    setup.model = Some("large".into());
    setup.effort = Some("high".into());
    setup.resume = Some("c-1".into());
    let full = arguments(&setup);
    assert_eq!(given(&full, "--model"), Some("large"));
    assert_eq!(given(&full, "--effort"), Some("high"));
    assert_eq!(given(&full, "--resume"), Some("c-1"));
    assert_eq!(given(&full, "--session-id"), None);
    // Work without questions is the same for the agent.
    setup.access = Access::Alone;
    assert_eq!(arguments(&setup), full);
}

/// Word for word, as one of them more or less changes what may happen.
#[test]
fn claude_code_gets_these_arguments_and_no_others() {
    let every = [
        "-p",
        "--verbose",
        "--include-partial-messages",
        "--include-hook-events",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--permission-prompt-tool",
        "stdio",
        // Nothing that a folder brings, whatever the turn may do.
        "--setting-sources",
        "user",
        "--permission-mode",
    ];
    let reads = [
        "plan",
        "--tools",
        "Read,Glob,Grep,TodoWrite,AskUserQuestion,ExitPlanMode",
        "--strict-mcp-config",
    ];
    for (access, more) in [
        (Access::Read, &reads[..]),
        (Access::Review, &["default"]),
        (Access::Alone, &["default"]),
    ] {
        let settings = [
            "--settings",
            if access == Access::Read {
                r#"{"disableAllHooks":true,"disableSkillShellExecution":true}"#
            } else {
                r#"{"disableAllHooks":true}"#
            },
        ];
        let wanted = [&every[..], more, &settings, &["--session-id", FRESH]].concat();
        assert_eq!(arguments(&setup(access)), wanted, "{access:?}");
    }
}

#[test]
fn claude_code_requests_user_settings_and_disables_unmanaged_hooks() {
    for access in Agent::ClaudeCode.accesses() {
        let args = arguments(&setup(*access));
        assert_eq!(given(&args, "--setting-sources"), Some("user"));
        let settings: serde_json::Value =
            serde_json::from_str(given(&args, "--settings").unwrap()).unwrap();
        assert_eq!(settings["disableAllHooks"], true);
        assert_eq!(
            settings
                .get("disableSkillShellExecution")
                .and_then(serde_json::Value::as_bool),
            (*access == Access::Read).then_some(true)
        );
    }
}

#[test]
fn claude_code_gets_nothing_to_write_with_when_it_may_only_read() {
    let reads = arguments(&setup(Access::Read));
    assert_eq!(given(&reads, "--permission-mode"), Some("plan"));
    let tools: Vec<&str> = given(&reads, "--tools").unwrap().split(',').collect();
    assert!(tools.contains(&"Read") && tools.contains(&"Grep"));
    // An address can carry what was read just before.
    for other in [
        "Bash",
        "Edit",
        "Write",
        "NotebookEdit",
        "Agent",
        "Task",
        "WebFetch",
        "WebSearch",
    ] {
        assert!(!tools.contains(&other), "{other}");
    }
    // What the person's settings bring could write as well.
    assert!(reads.iter().any(|it| it == "--strict-mcp-config"));
    let settings = given(&reads, "--settings").unwrap();
    assert_eq!(
        settings,
        r#"{"disableAllHooks":true,"disableSkillShellExecution":true}"#
    );
}

#[test]
fn a_value_cannot_become_an_option() {
    for value in [
        "--allowedTools=Bash",
        "-p",
        "",
        "a\nb",
        "a b",
        "%PATH%",
        "a&b",
        "a\"b",
        "a^b",
        "größe",
    ] {
        let mut model = setup(Access::Review);
        model.model = Some(value.into());
        assert_eq!(Agent::ClaudeCode.launch(&model), Err(Unfit("model")));
        let mut effort = setup(Access::Review);
        effort.effort = Some(value.into());
        assert_eq!(Agent::ClaudeCode.launch(&effort), Err(Unfit("effort")));
        let mut resume = setup(Access::Review);
        resume.resume = Some(value.into());
        let mut fresh = setup(Access::Review);
        fresh.fresh = value.into();
        for conversation in [resume, fresh] {
            let refused = Err(Unfit("conversation"));
            assert_eq!(Agent::ClaudeCode.launch(&conversation), refused);
        }
    }
}

#[test]
fn the_ids_of_models_go_along_as_they_are() {
    for value in [
        "fable",
        "claude-opus-5.6",
        "opus[1m]",
        "vendor/model:free",
        "a@b_c",
        "arn:1/x",
    ] {
        let mut chosen = setup(Access::Review);
        chosen.model = Some(value.into());
        assert_eq!(given(&arguments(&chosen), "--model"), Some(value));
    }
}

#[test]
fn no_agent_promises_to_only_read() {
    for agent in Agent::ALL {
        assert!(!agent.driver(setup(Access::Read)).abilities().read_only);
    }
}

#[test]
fn codex_is_not_there_to_only_read() {
    use Access::{Alone, Read, Review};
    assert_eq!(Agent::ClaudeCode.accesses(), [Read, Review, Alone]);
    assert_eq!(Agent::Codex.accesses(), [Review, Alone]);
}

#[test]
fn every_agent_acts_without_a_request_when_it_works_alone() {
    for agent in Agent::ALL {
        assert!(agent.acts_unasked(Access::Alone));
        assert!(!agent.acts_unasked(Access::Read));
        assert!(!agent.acts_unasked(Access::Review));
    }
}

#[test]
fn codex_is_told_everything_by_message() {
    let mut setup = setup(Access::Read);
    setup.resume = Some("--c".into());
    let launch = Agent::Codex.launch(&setup).unwrap();
    assert_eq!(
        (launch.program, launch.arguments),
        ("codex", vec!["app-server".into()])
    );
}

#[test]
fn a_sign_in_through_a_variable_survives() {
    for agent in Agent::ALL {
        let launch = agent.launch(&setup(Access::Review)).unwrap();
        let removed: Vec<&str> = launch.remove.iter().map(|it| it.name).collect();
        for kept in [
            "ANTHROPIC_API_KEY",
            "ANTHROPIC_AUTH_TOKEN",
            "ANTHROPIC_BASE_URL",
            "CLAUDE_CODE_OAUTH_TOKEN",
            "CLAUDE_CODE_USE_BEDROCK",
            "CLAUDE_CODE_USE_VERTEX",
            "CLAUDE_CONFIG_DIR",
            "CODEX_API_KEY",
            "CODEX_HOME",
            "OPENAI_API_KEY",
        ] {
            assert!(!removed.contains(&kept), "{kept}");
        }
        assert!(launch.remove.iter().all(|it| !it.why.is_empty()));
        // The same for the question who is signed in.
        assert_eq!(agent.sign_in_status_command().remove, launch.remove);
        assert_eq!(agent.version_command().remove, launch.remove);
    }
    let claude_code = Agent::ClaudeCode.version_command();
    assert!(claude_code.remove.iter().any(|it| it.name == "CLAUDECODE"));
}

#[test]
fn versions_are_read_from_what_programs_print() {
    for (printed, wanted) in [
        ("2.1.358 (Claude Code)\n", Some("2.1.358")),
        ("codex-cli 0.180.0\n", Some("0.180.0")),
        ("\u{1b}[32mv1.2.3-beta.1\u{1b}[0m", Some("1.2.3-beta.1")),
        ("warning: 3 updates\ncodex-cli 0.180.0", Some("0.180.0")),
        ("command not found", None),
        ("1.2;rm", None),
        ("", None),
    ] {
        assert_eq!(version(printed).as_deref(), wanted, "{printed}");
    }
    assert_eq!(version(&format!("1.{}", "0".repeat(100))), None);
}

#[test]
fn a_launch_needs_one_version_line_from_the_chosen_agent() {
    for (agent, printed) in [
        (Agent::ClaudeCode, "2.1.314 (Claude Code)"),
        (Agent::Codex, "codex-cli 0.180.0"),
    ] {
        let answer = format!("made with 22.4.1\r\n{printed}\r\n");
        assert_eq!(
            agent.read_version(&answer).as_deref(),
            Some(agent.lowest_version())
        );
        assert!(agent.read_version(&format!("{answer}{printed}")).is_none());
        for wrong in [
            "22.4.1",
            "built with 22.4.1",
            "codex-cli 9.2",
            "9.foo (Claude Code)",
        ] {
            assert!(agent.read_version(wrong).is_none(), "{wrong}");
        }
    }
}

#[test]
fn an_older_version_than_the_lowest_is_too_old() {
    for agent in Agent::ALL {
        let lowest = agent.lowest_version();
        assert_eq!(version(lowest).as_deref(), Some(lowest));
        assert!(!agent.is_too_old(lowest));
    }
    for (version, wanted) in [
        ("2.1.313", true),
        ("2.1.99", true),
        ("2.0.300", true),
        ("1.9.999", true),
        ("2.1", true),
        ("2.1.314", false),
        ("2.1.314-beta.1", false),
        ("2.1.1000", false),
        ("2.2.0", false),
        ("3.0", false),
    ] {
        assert_eq!(Agent::ClaudeCode.is_too_old(version), wanted, "{version}");
    }
    assert!(Agent::Codex.is_too_old("0.179.2"));
    assert!(!Agent::Codex.is_too_old("0.180.0"));
}

#[test]
fn claude_code_says_how_someone_is_signed_in() {
    let read = |printed: &str| Agent::ClaudeCode.sign_in(true, printed);
    let max = Account::Subscription(Some(Raw::line("max")));
    for (printed, wanted) in [
        (
            r#"{"loggedIn": true, "authMethod": "claude.ai", "email": "a@b.example", "subscriptionType": "max"}"#,
            SignIn::In(max.clone()),
        ),
        (
            "A new version is out.\n{\n  \"loggedIn\": true, \"subscriptionType\": \"max\"\n}\nBye",
            SignIn::In(max),
        ),
        (
            r#"{"loggedIn": true, "authMethod": "claude.ai"}"#,
            SignIn::In(Account::Subscription(None)),
        ),
        (
            r#"{"loggedIn": true, "authMethod": "api_key"}"#,
            SignIn::In(Account::ApiKey),
        ),
        (r#"{"loggedIn": true}"#, SignIn::In(Account::Other)),
        (r#"{"loggedIn": false}"#, SignIn::Out),
        (r#"{"loggedIn": "maybe"}"#, SignIn::Unknown),
        ("} unknown command {", SignIn::Unknown),
        ("", SignIn::Unknown),
    ] {
        let found = read(printed);
        assert_eq!(found, wanted, "{printed}");
        assert!(!format!("{found:?}").contains("a@b.example"));
    }
}

#[test]
fn codex_says_how_someone_is_signed_in_and_no_key_gets_through() {
    for (succeeded, printed, wanted) in [
        (
            true,
            "Logged in using ChatGPT\n",
            SignIn::In(Account::Subscription(None)),
        ),
        (
            true,
            "Logged in using an API key - made-***up\n",
            SignIn::In(Account::ApiKey),
        ),
        (
            true,
            "Logged in using something new",
            SignIn::In(Account::Other),
        ),
        (true, "", SignIn::In(Account::Other)),
        (false, "Not logged in", SignIn::Out),
        (false, "error: unknown command", SignIn::Unknown),
    ] {
        let found = Agent::Codex.sign_in(succeeded, printed);
        assert_eq!(found, wanted, "{printed}");
        assert!(!format!("{found:?}").contains("made"));
    }
}

#[test]
fn every_failure_has_one_next_step() {
    use Cause::*;
    for agent in Agent::ALL {
        assert_eq!(agent.next_step(Completed), None);
        assert_eq!(agent.next_step(Interrupted), None);
        assert_eq!(agent.next_step(Unattended), None);
        assert_eq!(
            agent.next_step(CannotReadOnly).unwrap(),
            "Choose Review actions, or Axio's own agent for Read only."
        );
        for cause in [
            Limit,
            NotSignedIn,
            ConversationLost,
            Crashed,
            Protocol,
            Failed,
            NotInstalled,
            TooOld,
            StartTimeout,
            Silent,
            CannotReadOnly,
            FolderBusy,
            TooLarge,
            ProgramChanged,
        ] {
            let step = agent.next_step(cause).unwrap();
            assert!(step.ends_with('.') && step.len() < 120, "{step}");
        }
        assert_eq!(Agent::from_kind(agent.kind()), Some(agent));
    }
    for (agent, command) in [
        (Agent::ClaudeCode, "claude auth login"),
        (Agent::Codex, "codex login"),
    ] {
        assert_eq!(agent.sign_in_command(), command);
        assert_eq!(
            agent.next_step(NotSignedIn).unwrap(),
            format!("Run `{command}` in a terminal, then send the message again.")
        );
    }
    assert_eq!(Agent::from_kind("other"), None);
}
