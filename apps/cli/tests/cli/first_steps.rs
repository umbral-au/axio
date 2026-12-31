//! What somebody meets in the first minutes: a place to put the settings,
//! every provider they could use, errors that name the wrong word and an
//! answer that ends its line. Every key is made up and none may be shown.

use std::io::{Read, pipe};
use std::process::Output;

use serde_json::json;

use super::{Workspace, ask, ask_command, axio_in, events, fixture, spawning, start, text};

const SECRET: &str = "sk-synthetic-first-steps-0123456789";

fn run(workspace: &Workspace, args: &[&str]) -> Output {
    let output = start(&mut axio_in(workspace, args))
        .wait_with_output()
        .unwrap();
    for stream in [&output.stdout, &output.stderr] {
        assert!(!text(stream).contains(SECRET), "{args:?} repeats a key");
    }
    output
}

/// The one line that `args` fails with, as a usage error.
fn refused(workspace: &Workspace, args: &[&str]) -> String {
    let output = run(workspace, args);
    assert_eq!(output.status.code(), Some(2), "{args:?}");
    assert!(output.stdout.is_empty(), "{args:?}");
    let error = text(&output.stderr);
    assert_eq!(error.lines().count(), 1, "{args:?}: {error}");
    error
}

/// What `axio ask` writes when both of its streams go to one place, as with
/// `2>&1` or in a log.
fn together(workspace: &Workspace, script: serde_json::Value, args: &[&str]) -> String {
    workspace.put("script.json", &script.to_string());
    let (mut reader, writer) = pipe().unwrap();
    let mut command = ask_command(workspace, Some(&workspace.0.join("script.json")), args);
    let mut child = {
        let _spawning = spawning();
        command
            .stdout(writer.try_clone().unwrap())
            .stderr(writer)
            .spawn()
            .unwrap()
    };
    // The command holds copies of the pipe's writing end.
    drop(command);
    let mut shown = String::new();
    reader.read_to_string(&mut shown).unwrap();
    child.wait().unwrap();
    shown
}

fn edit() -> serde_json::Value {
    json!({ "tool_call": { "id": "edit-1", "name": "edit_file", "arguments": {
        "path": "notes.txt", "old_text": "draft", "new_text": "final"
    } } })
}

#[test]
fn an_answer_ends_its_line_before_anything_else_is_said() {
    let workspace = Workspace::new();
    workspace.put("work/notes.txt", "a draft\n");
    let script =
        json!({ "replies": [[{ "text": "Changing it." }, edit()], [{ "text": "Done." }]] });
    let shown = together(&workspace, script, &["--strict", "Finish the notes"]);
    let lines: Vec<&str> = shown.lines().collect();
    assert_eq!(lines[0], "Changing it.", "{shown}");
    assert!(lines[1].starts_with("Refused edit_file: "), "{shown}");
    assert_eq!(lines[2], "Done.", "{shown}");
    assert!(lines[3].starts_with("Strict mode: "), "{shown}");
    assert_eq!(lines.len(), 4, "{shown}");
}

#[test]
fn a_redirected_answer_gets_one_line_end_and_only_if_it_has_none() {
    let workspace = Workspace::new();
    for (answer, expected) in [
        ("Done.", "Done.\n"),
        ("Done.\n", "Done.\n"),
        ("Done.\n\n", "Done.\n\n"),
        ("Done.\r\n", "Done.\r\n"),
    ] {
        let script = json!({ "replies": [[{ "text": answer }]] });
        workspace.put("script.json", &script.to_string());
        let path = workspace.0.join("script.json");
        let plain = ask(&workspace, Some(&path), &["Go"]);
        assert_eq!(plain.status.code(), Some(0), "{}", text(&plain.stderr));
        assert_eq!(text(&plain.stdout), expected);
        let json = events(&ask(&workspace, Some(&path), &["--json", "Go"]));
        assert_eq!(json.last().unwrap()["text"], answer);
    }
    // No answer, no line.
    let script = json!({ "replies": [[]] });
    workspace.put("script.json", &script.to_string());
    let none = ask(&workspace, Some(&workspace.0.join("script.json")), &["Go"]);
    assert_eq!(text(&none.stdout), "");
}

#[test]
fn a_refusal_says_the_narrowest_way_to_allow_the_call() {
    let workspace = Workspace::new();
    workspace.put("work/notes.txt", "a draft\n");
    let refusal = |call: serde_json::Value, args: &[&str]| {
        let script = json!({ "replies": [[{ "tool_call": call }], [{ "text": "Done.\n" }]] });
        workspace.put("script.json", &script.to_string());
        let args: Vec<&str> = args.iter().copied().chain(["Go"]).collect();
        let output = ask(&workspace, Some(&workspace.0.join("script.json")), &args);
        assert_eq!(output.status.code(), Some(0));
        let said = text(&output.stderr);
        assert!(!said.contains("call-1"), "{said}");
        said.lines().next().unwrap().to_owned()
    };
    let edit = |path: &str| {
        json!({ "id": "call-1", "name": "edit_file", "arguments": {
            "path": path, "old_text": "draft", "new_text": "final"
        } })
    };
    let shell =
        |line: &str| json!({ "id": "call-1", "name": "shell", "arguments": { "command": line } });
    const ANSWER: &str = "run axio in a terminal and answer there";

    assert_eq!(
        refusal(edit("notes.txt"), &[]),
        format!(
            "Refused edit_file: changing files needs approval by default, and a headless run \
             cannot ask. To allow it, add --allow edit_file or {ANSWER}."
        )
    );
    // One rule for the tool would let every command run, so none is named.
    let command = refusal(shell("rm -rf build"), &[]);
    assert!(
        command.ends_with(&format!("To allow it, {ANSWER}.")),
        "{command}"
    );
    assert!(!command.contains("--allow"), "{command}");
    // An allow rule cannot win over an ask rule.
    let asked = refusal(edit("notes.txt"), &["--ask", "edit_file"]);
    assert!(
        asked.ends_with(&format!("To allow it, {ANSWER}.")),
        "{asked}"
    );
    assert!(!asked.contains("--allow"), "{asked}");
    // What a rule forbids, nobody is told to allow.
    let denied = refusal(edit("notes.txt"), &["--deny", "edit_file"]);
    assert_eq!(
        denied,
        "Refused edit_file: the rule deny edit_file forbids it."
    );
}

/// Programs read these lines, and Axio Desktop shows them as a turn's
/// details, so only the plain form got the words for people.
#[test]
fn json_keeps_the_line_of_each_refusal_on_stderr_word_for_word() {
    let workspace = Workspace::new();
    workspace.put("work/notes.txt", "a draft\n");
    let headless = "needs approval by default, and a headless run cannot ask.";
    for (rules, edit, shell) in [
        (
            &[][..],
            format!("changing files {headless}"),
            format!("running commands {headless}"),
        ),
        (
            &["--deny", "edit_file", "--deny", "shell"],
            "the rule deny edit_file forbids it.".into(),
            "the rule deny shell forbids it.".into(),
        ),
    ] {
        let args: Vec<&str> = ["--json", "Go"].iter().chain(rules).copied().collect();
        let output = ask(&workspace, Some(&fixture("task.json")), &args);
        assert_eq!(output.status.code(), Some(0));
        assert_eq!(
            text(&output.stderr),
            format!("Refused edit_file (edit-1): {edit}\nRefused shell (shell-1): {shell}\n")
        );
        let refused = events(&output)
            .into_iter()
            .filter(|event| event["type"] == "tool.refused")
            .count();
        assert_eq!(refused, 2);
    }
}

#[test]
fn an_unknown_option_is_named_and_its_value_never_is() {
    let workspace = Workspace::new();
    let ask = refused(&workspace, &["ask", "--bogus-flag", "Hello"]);
    assert!(
        ask.contains("--bogus-flag") && ask.contains("axio ask --help"),
        "{ask}"
    );
    for args in [
        &["--bogus-flag"][..],
        &["--continue", "--bogus-flag"],
        &["models", "--bogus-flag"],
        &["providers", "--bogus-flag"],
        &["doctor", "--bogus-flag"],
        &["config", "--bogus-flag"],
        &["config", "get", "model", "--bogus-flag"],
        &["sessions", "--bogus-flag"],
        &["sessions", "export", "--bogus-flag"],
        &["runs", "--bogus-flag"],
    ] {
        let error = refused(&workspace, args);
        assert!(error.contains("--bogus-flag"), "{args:?}: {error}");
        assert!(error.contains("--help"), "{args:?}: {error}");
    }
    let joined = format!("--key={SECRET}");
    let glued = format!("--{SECRET}");
    for args in [
        &["ask", &joined, "Hello"][..],
        &["doctor", &joined],
        &[&joined],
    ] {
        let error = refused(&workspace, args);
        assert!(error.contains("--key"), "{args:?}: {error}");
    }
    // Neither a key typed as an option nor any other word is repeated.
    for word in [
        glued.as_str(),
        SECRET,
        "-pmypassword",
        "--m\u{1b}[31mred",
        "--PassWord1",
    ] {
        for command in [
            &["ask", "Hello"][..],
            &["doctor"],
            &["config"],
            &["sessions"],
            &[],
        ] {
            let args: Vec<&str> = command.iter().copied().chain([word]).collect();
            if command.is_empty() && word == "-pmypassword" {
                continue;
            }
            let error = refused(&workspace, &args);
            let shown = word.trim_start_matches('-');
            assert!(
                !error.contains(shown) && !error.contains("mypassword"),
                "{error}"
            );
        }
    }
    let set = refused(&workspace, &["auth", "set", "openai", SECRET]);
    assert!(set.contains("A key is never an argument"), "{set}");
    // An option that exists but takes no value says that.
    let valued = refused(&workspace, &["ask", "--json=yes", "Hello"]);
    assert!(valued.contains("--json takes no value"), "{valued}");
}

#[test]
fn setup_errors_say_what_to_do_next() {
    let workspace = Workspace::new();
    let none = refused(&workspace, &["ask", "Hello"]);
    let doctor = text(&run(&workspace, &["doctor"]).stdout);
    let fix = doctor
        .lines()
        .find_map(|line| line.trim().strip_prefix("Fix: "))
        .unwrap();
    assert!(none.starts_with("No model is configured. "), "{none}");
    assert!(none.contains(fix), "{none}\n{doctor}");
    assert!(none.contains("axio providers"), "{none}");

    let unknown = refused(&workspace, &["ask", "--model", "bogus:model", "Hello"]);
    for provider in ["openai:", "anthropic:", "opencode-go:", "chatgpt:"] {
        assert!(unknown.contains(provider), "{provider}: {unknown}");
    }

    for args in [
        &["config", "set", "model", SECRET][..],
        &["config", "unset", "model"],
    ] {
        let error = refused(&workspace, args);
        assert!(error.contains("--user"), "{error}");
        assert!(error.contains("axio config"), "{error}");
    }

    for args in [
        &["auth", "set", "chatgpt"][..],
        &["auth", "remove", "chatgpt"],
    ] {
        let error = refused(&workspace, args);
        assert!(error.contains("axio auth log"), "{args:?}: {error}");
    }

    workspace.put(
        "data/user-settings.json",
        r#"{"endpoints":{"local":{"base_url":"http://127.0.0.1:9/v1","models":["coder"],"local":true}}}"#,
    );
    let unlisted = refused(&workspace, &["ask", "--model", "local:wrong", "Hello"]);
    assert!(
        unlisted.contains("axio models --provider local"),
        "{unlisted}"
    );
}

#[test]
fn every_way_to_use_a_model_is_listed_before_signing_in() {
    let workspace = Workspace::new();
    let providers = run(&workspace, &["providers"]);
    assert_eq!(providers.status.code(), Some(0));
    let listed = text(&providers.stdout);
    let plan = listed.lines().last().unwrap();
    assert_eq!(
        plan, "chatgpt      not signed in (axio auth login chatgpt)",
        "{listed}"
    );
    let keys = text(&run(&workspace, &["auth", "list"]).stdout);
    assert_eq!(
        keys,
        "openai      not set\nanthropic   not set\nopencode-go not set\n\
         chatgpt     not signed in  axio auth login chatgpt\n"
    );
    // The names that programs read stay as they are.
    let json = events(&run(&workspace, &["providers", "--json"]));
    assert!(json.iter().all(|row| row["provider"] != "chatgpt"));
    // Nothing was made or opened to find out.
    assert!(!workspace.data().exists());

    // An account record that cannot be read is not called signed out.
    workspace.put("data/credentials/chatgpt.bin", "unavailable");
    let listed = text(&run(&workspace, &["providers"]).stdout);
    assert!(!listed.contains("not signed in"), "{listed}");
}

#[test]
fn doctor_and_config_say_where_user_settings_go() {
    let workspace = Workspace::new();
    let path = workspace.data().join("user-settings.json");
    let path = path.to_str().unwrap();
    let doctor = text(&run(&workspace, &["doctor"]).stdout);
    assert!(doctor.contains(path), "{doctor}");
    let config = text(&run(&workspace, &["config"]).stdout);
    assert!(config.contains(path), "{config}");
    assert!(config.contains("User settings: none"), "{config}");
    assert!(!workspace.data().exists());

    workspace.put("data/user-settings.json", r#"{"reasoning":"high"}"#);
    let doctor = text(&run(&workspace, &["doctor"]).stdout);
    assert!(doctor.contains(path), "{doctor}");
    let json = text(&run(&workspace, &["doctor", "--json"]).stdout);
    assert!(!json.contains("user-settings.json\""), "{json}");
    assert!(json.contains("Axio has a settings and a data folder."));
}
