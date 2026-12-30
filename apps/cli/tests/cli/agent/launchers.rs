//! Launchers of made-up version managers. Each one runs `pick` in the folder
//! it is started in, if there is one, and otherwise the program in `store`.

use super::*;
#[cfg(unix)]
use crate::runs::UNNOTICED;

const VOLTA: &str = "volta";
const MISE: &str = "mise";
#[cfg(unix)]
const ASDF: &str = "asdf";
#[cfg(unix)]
const MANAGERS: [&str; 3] = [VOLTA, MISE, ASDF];
#[cfg(windows)]
const MANAGERS: [&str; 2] = [VOLTA, MISE];

fn store(w: &Workspace) -> PathBuf {
    w.0.join("store")
}

/// Puts `name` on the search path as a launcher of `manager`, which is there
/// as well. Asked for a program, it prints the text of `answer` if a test
/// wrote one.
fn put_launcher(w: &Workspace, manager: &str, name: &str) {
    let place = w.0.display();
    let unix = format!(
        r#"#!/bin/sh
if [ "${{0##*/}}" = '{manager}' ] && [ "$1" = which ]; then
  /usr/bin/env > '{place}/given'
  echo "$2" >> '{place}/questions'
  if [ -e '{place}/slow' ]; then /bin/sleep 1; fi
  if [ -e '{place}/hold' ]; then
    echo > '{place}/held'
    while [ ! -e '{place}/go' ]; do /bin/sleep 0.01; done
  fi
  if [ -e '{place}/silent' ]; then echo $$ > '{place}/silent'; exec /bin/sleep 300; fi
  if [ -e '{place}/answer' ]; then exec /bin/cat '{place}/answer'; fi
  if [ -e pick ]; then echo "$PWD/pick"; else echo '{place}/store/'"$2"; fi
  [ ! -e '{place}/fails' ]
  exit
fi
if [ -e pick ]; then exec ./pick "$@"; fi
exec '{place}/store/'"${{0##*/}}" "$@"
"#
    );
    let windows = format!(
        r#"@echo off
if not "%~1"=="which" goto run
set > "{place}\given"
if exist "{place}\answer" goto answer
if exist pick.cmd (echo %CD%\pick.cmd) else (echo {place}\store\%~2.cmd)
if exist "{place}\fails" exit /b 1
exit /b 0
:answer
type "{place}\answer"
exit /b 0
:run
if exist pick.cmd (call pick.cmd) else (call "{place}\store\{name}.cmd")
"#
    );
    let bin = w.0.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let launcher = file(&bin, name);
    #[cfg(unix)]
    if manager == ASDF {
        put_script(&file(&bin, manager), &unix, "");
        let text = format!(
            "#!/usr/bin/env bash\n# asdf-plugin: nodejs 22.1.0\nexec asdf exec \"{name}\" \"$@\"\n"
        );
        put_script(&launcher, &text, "");
    } else {
        let tools = w.0.join("tools");
        put_script(&tools.join(manager), &unix, "");
        let shim = if manager == VOLTA {
            put_script(&tools.join("volta-shim"), &unix, "");
            "volta-shim"
        } else {
            manager
        };
        let _ = fs::remove_file(&launcher);
        std::os::unix::fs::symlink(format!("../tools/{shim}"), launcher).unwrap();
    }
    #[cfg(windows)]
    {
        put_script(&file(&bin, manager), &unix, &windows);
        let text = match manager {
            VOLTA => "@echo off\nvolta run %~n0 %*\n".into(),
            _ => format!("@echo off\nrem mise generated shim\nmise x -- {name} %*\n"),
        };
        put_script(&launcher, "", &text);
    }
    let _ = windows;
}

/// The made-up agent, kept where only its launcher leads.
fn stored(w: &Workspace) {
    let mut script = claude::open("plan");
    script.extend([claude::text("m", "Done."), claude::done()]);
    install(w, "claude", &script);
    w.put("agent/account", r#"{"loggedIn":true}"#);
    fs::create_dir_all(store(w)).unwrap();
    let agent = file(&w.0.join("bin"), "claude");
    fs::rename(agent, file(&store(w), "claude")).unwrap();
}

/// Makes the agent in `dir` a script that Node runs, with the real Node in
/// `store`. Gives the script's own file.
fn through_stored_node(w: &Workspace, dir: &Path) -> PathBuf {
    let run = file(&store(w), "run");
    fs::rename(file(&store(w), "claude"), &run).unwrap();
    // Node gets the script's own file first.
    let windows = fs::read_to_string(&run).unwrap().replace("%~1", "%~2");
    let agent = file(dir, "claude");
    let _ = fs::remove_file(&agent);
    put_script(
        &agent,
        "#!/usr/bin/env node\n",
        "@ECHO off\nGOTO start\n:find_dp0\nSET dp0=%~dp0\nEXIT /b\n:start\nSETLOCAL\nCALL :find_dp0\n\nIF EXIST \"%dp0%\\node.exe\" (\n  SET \"_prog=%dp0%\\node.exe\"\n) ELSE (\n  SET \"_prog=node\"\n  SET PATHEXT=%PATHEXT:;.JS;=;%\n)\n\nendLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & \"%_prog%\"  \"%dp0%\\cli.js\" %*\n",
    );
    put_script(
        &file(&store(w), "node"),
        &format!("#!/bin/sh\nshift\nexec '{}' \"$@\"\n", run.display()),
        &windows.replace("\r\n", "\n"),
    );
    if cfg!(windows) {
        fs::write(dir.join("cli.js"), "").unwrap();
        return dir.join("cli.js");
    }
    agent
}

fn listed(w: &Workspace) -> Value {
    let shown = ok(&quiet(w, &["agents", "--json"]).output().unwrap());
    assert!(!w.0.join("asked").exists(), "{shown}");
    serde_json::from_str(shown.lines().next().unwrap()).unwrap()
}

fn told(w: &Workspace, more: &[(&str, &str)]) -> Vec<Value> {
    let events = begin(w, "turn-1", &about(w, "claude", "read"), more).end();
    assert!(!w.0.join("asked").exists(), "{events:?}");
    events
}

/// The list and a turn use the agent on the search path and start `files`.
fn starts(w: &Workspace, files: &[PathBuf]) {
    let row = listed(w);
    let found = json!(file(&w.0.join("bin"), "claude"));
    assert_eq!(row["state"], "ready", "{row}");
    assert_eq!(
        (&row["program"], &row["version"]),
        (&found, &json!("9.8.7"))
    );
    let events = told(w, &[]);
    assert_eq!(result(&events)["outcome"], "completed", "{events:?}");
    let starting = &of(&events, "agent.starting")[0];
    assert_eq!(starting["program"], found);
    assert_eq!(starting["started"], json!(files));
}

#[test]
fn a_launcher_starts_the_program_it_stands_for_at_home() {
    for manager in MANAGERS {
        let w = Workspace::new();
        stored(&w);
        put_launcher(&w, manager, "claude");
        marked_program(&w, &w.work(), "pick");
        starts(&w, &[file(&store(&w), "claude")]);
    }
}

#[test]
fn a_launcher_for_node_starts_the_node_it_stands_for_at_home() {
    for manager in MANAGERS {
        // The agent has a launcher too, or is on the search path itself.
        for launched in [true, false] {
            // Axio does not ask which Node a package of Volta's needs.
            if launched && manager == VOLTA {
                continue;
            }
            let w = Workspace::new();
            stored(&w);
            put_launcher(&w, manager, "node");
            let dir = if launched { store(&w) } else { w.0.join("bin") };
            let script = through_stored_node(&w, &dir);
            if launched {
                put_launcher(&w, manager, "claude");
            }
            marked_program(&w, &w.work(), "pick");
            starts(&w, &[file(&store(&w), "node"), script]);
        }
    }
}

#[test]
fn a_script_of_the_persons_own_starts_as_it_is() {
    let w = Workspace::new();
    stored(&w);
    let own = file(&w.0.join("bin"), "claude");
    let real = file(&store(&w), "claude");
    let real = real.display();
    put_script(
        &own,
        &format!("#!/bin/sh\n# Not by asdf exec or volta run.\nexec '{real}' \"$@\"\n"),
        &format!("@echo off\nrem Not by asdf exec or volta run.\n\"{real}\" %*\n"),
    );
    starts(&w, &[own]);
}

const NOT_FOUND: &str = "`claude` is a launcher of Volta that chooses a version by folder, and Axio could not find the program behind it.";
const DEFAULT: &str = "Run `volta install @anthropic-ai/claude-code` in a terminal to set a default version, or install Claude Code with its own installer";

fn refused(w: &Workspace, said: &str, next: &str) {
    let row = listed(w);
    assert_eq!(row["state"], "launcher", "{row}");
    assert_eq!(
        (&row["program"], &row["version"]),
        (&Value::Null, &Value::Null)
    );
    assert_eq!(row["next"], format!("{said} {next}."));
}

#[test]
fn a_launcher_without_one_usable_program_is_refused() {
    let w = Workspace::new();
    stored(&w);
    put_launcher(&w, VOLTA, "claude");
    marked_program(&w, &w.work(), "pick");
    let real = file(&store(&w), "claude").display().to_string();
    let answers = [
        String::new(),
        "\n".into(),
        format!("{real}\n{real}\n"),
        format!("\u{1b}[31m{real}\n"),
        file(Path::new("store"), "claude").display().to_string(),
        format!("{real}-missing\n"),
        file(&w.work(), "pick").display().to_string(),
        file(&w.0.join("bin"), "claude").display().to_string(),
        store(&w).display().to_string(),
    ];
    for answer in answers {
        w.put("answer", &answer);
        refused(&w, NOT_FOUND, DEFAULT);
    }
    let events = told(&w, &[]);
    let end = result(&events);
    assert_eq!(
        (&end["cause"], &end["error"]),
        (&json!("agent_error"), &json!(NOT_FOUND))
    );
    assert_eq!(
        end["next"],
        format!("{DEFAULT}, then send the message again.")
    );
    assert!(of(&events, "agent.starting").is_empty());
    assert_eq!(of(&events, "agent.delivery")[0]["state"], "not_arrived");

    fs::remove_file(w.0.join("answer")).unwrap();
    w.put("fails", "");
    refused(&w, NOT_FOUND, DEFAULT);
    fs::remove_file(w.0.join("fails")).unwrap();
    assert_eq!(listed(&w)["state"], "ready");
    // The manager itself is gone.
    let manager = if cfg!(windows) {
        "bin/volta.cmd"
    } else {
        "tools/volta"
    };
    fs::remove_file(w.0.join(manager)).unwrap();
    refused(&w, NOT_FOUND, DEFAULT);
}

#[cfg(unix)]
#[test]
fn a_launcher_that_does_not_answer_in_time_is_refused_and_ended() {
    let w = Workspace::new();
    stored(&w);
    put_launcher(&w, VOLTA, "claude");
    w.put("silent", "");
    let output = quiet(&w, &["agents", "--json"])
        .env("AXIO_DEV_AGENT_START_MS", "500")
        .output();
    let shown = ok(&output.unwrap());
    let row: Value = serde_json::from_str(shown.lines().next().unwrap()).unwrap();
    assert_eq!(row["state"], "launcher");
    assert_eq!(
        row["next"],
        "`claude` is a launcher of Volta that chooses a version by folder, and Volta did not answer in time. Run `volta which claude` in a terminal to see why, or install Claude Code with its own installer."
    );
    manager_ends(&w);
    let events = told(&w, &[("AXIO_DEV_AGENT_START_MS", "500")]);
    let end = result(&events);
    let [error, next] = ["error", "next"].map(|it| end[it].as_str().unwrap());
    assert!(error.contains("in time"), "{end}");
    assert!(!error.contains("Claude Code did not"), "{end}");
    assert!(!next.contains("default version") && next.contains("its own installer"));
    manager_ends(&w);
}

/// Each comes within its own time, but not both within that of the turn.
#[cfg(unix)]
#[test]
fn two_slow_answers_are_not_told_as_a_slow_agent() {
    let w = Workspace::new();
    stored(&w);
    for name in ["claude", "node"] {
        put_launcher(&w, MISE, name);
    }
    through_stored_node(&w, &store(&w));
    w.put("slow", "");
    let events = told(&w, &[("AXIO_DEV_AGENT_START_MS", "1500")]);
    let end = result(&events);
    assert_eq!(
        end["error"], "Axio could not find out in time which program to start for Claude Code.",
        "{end}"
    );
    assert_eq!(
        end["next"],
        "Check your version manager in a terminal, or install Claude Code with its own installer, then send the message again."
    );
    assert!(of(&events, "agent.starting").is_empty());
    assert_eq!(of(&events, "agent.delivery")[0]["state"], "not_arrived");
}

/// The first answer can name a program, or none, or a script for Node, which
/// has a launcher of its own.
#[cfg(unix)]
#[test]
fn a_stop_counts_before_an_answer_that_comes_after_it() {
    for (manager, case) in [
        (VOLTA, "a program"),
        (VOLTA, "none"),
        (VOLTA, "a script"),
        (MISE, "a script"),
    ] {
        let w = Workspace::new();
        stored(&w);
        put_launcher(&w, manager, "claude");
        let mut next = "claude";
        if case == "a script" {
            put_launcher(&w, manager, "node");
            through_stored_node(&w, &store(&w));
            next = "node";
        }
        marked_program(&w, &store(&w), next);
        if case == "none" {
            w.put("fails", "");
        }
        w.put("hold", "");
        let mut turn = begin(&w, "turn-1", &about(&w, "claude", "read"), &[UNNOTICED]);
        wait_for("the question", || w.0.join("held").exists().then_some(()));
        turn.stop();
        w.put("go", "");
        let events = turn.end();
        let result = result(&events);
        assert_eq!(result["outcome"], "interrupted", "{case}: {result}");
        assert_eq!(result["stop"], "cancelled", "{case}");
        for nothing in ["error", "next"] {
            assert_eq!(result[nothing], Value::Null, "{case}");
        }
        assert_eq!(result["cleanup"], "complete", "{case}");
        assert!(of(&events, "agent.starting").is_empty(), "{case}");
        assert_eq!(of(&events, "agent.delivery")[0]["state"], "not_arrived");
        assert_eq!(w.get("questions"), "claude\n", "{case}");
        assert!(!w.0.join("asked").exists(), "{case}: it was started");
    }
}

/// Volta starts a package with the Node that it was installed with, and Axio
/// does not ask which one that is.
#[test]
fn a_package_of_volta_that_needs_node_is_refused() {
    let said = "Volta keeps a Node of its own for Claude Code, and Axio cannot tell which one.";
    let next = "Install Claude Code with its own installer";
    for launched in [true, false] {
        let w = Workspace::new();
        stored(&w);
        put_launcher(&w, VOLTA, "claude");
        through_stored_node(&w, &store(&w));
        marked_program(&w, &store(&w), "node");
        if launched {
            put_launcher(&w, VOLTA, "node");
        } else {
            marked_program(&w, &w.0.join("bin"), "node");
        }
        refused(&w, said, next);
        let events = told(&w, &[]);
        let end = result(&events);
        assert_eq!(
            (&end["cause"], &end["error"]),
            (&json!("agent_error"), &json!(said))
        );
        assert_eq!(end["next"], format!("{next}, then send the message again."));
        assert!(of(&events, "agent.starting").is_empty());
        assert_eq!(of(&events, "agent.delivery")[0]["state"], "not_arrived");
        // Which Node is the default one is not even asked.
        #[cfg(unix)]
        assert_eq!(w.get("questions"), "claude\nclaude\n");
    }
}

#[cfg(unix)]
#[test]
fn the_record_tells_long_paths_apart() {
    let w = Workspace::new();
    stored(&w);
    put_launcher(&w, MISE, "claude");
    let part = "deep".repeat(30);
    let long = w.0.join(&part).join(&part);
    fs::create_dir_all(&long).unwrap();
    through_stored_node(&w, &long);
    let node = w.0.join(&part).join("node");
    fs::rename(file(&store(&w), "node"), &node).unwrap();
    std::os::unix::fs::symlink(&node, w.0.join("bin/node")).unwrap();
    w.put("answer", &format!("{}\n", long.join("claude").display()));
    starts(&w, &[w.0.join("bin/node"), long.join("claude")]);
}

#[cfg(unix)]
fn manager_ends(w: &Workspace) {
    let pid = fs::read_to_string(w.0.join("silent")).unwrap();
    let pid: i32 = pid.trim().parse().unwrap();
    // SAFETY: signal 0 only checks that the process exists.
    wait_for("the launcher's manager to end", || {
        (unsafe { libc::kill(pid, 0) } != 0).then_some(())
    });
}

#[cfg(unix)]
#[test]
fn a_stop_while_a_launcher_is_asked_starts_nothing() {
    let w = Workspace::new();
    stored(&w);
    put_launcher(&w, VOLTA, "claude");
    w.put("silent", "");
    let mut turn = begin(&w, "turn-1", &about(&w, "claude", "read"), &[]);
    wait_for("the launcher's manager to be asked", || {
        let pid = fs::read_to_string(w.0.join("silent")).ok()?;
        pid.ends_with('\n').then_some(())
    });
    turn.stop();
    let events = turn.end();
    let result = result(&events);
    assert_eq!(result["outcome"], "interrupted", "{result}");
    // As with the version, nothing waits for a program told to end.
    assert_eq!(result["cleanup"], "unknown", "{result}");
    assert_eq!(of(&events, "agent.starting").len(), 0, "{events:?}");
    assert_eq!(of(&events, "agent.delivery")[0]["state"], "not_arrived");
    assert!(heard(&w).is_empty());
    manager_ends(&w);
}

#[test]
fn each_manager_is_named_with_its_own_way_to_set_a_default() {
    let agent = "or install Claude Code with its own installer";
    for manager in MANAGERS {
        let since = if manager == "asdf" {
            " (asdf 0.16 or later)"
        } else {
            ""
        };
        let (name, package, node) = match manager {
            VOLTA => (
                "Volta",
                "volta install @anthropic-ai/claude-code",
                "volta install node",
            ),
            MISE => (
                "mise",
                "mise use --global npm:@anthropic-ai/claude-code",
                "mise use --global node",
            ),
            _ => (
                "asdf",
                "asdf set -u nodejs 22.1.0",
                "asdf set -u nodejs 22.1.0",
            ),
        };
        let w = Workspace::new();
        stored(&w);
        put_launcher(&w, manager, "claude");
        w.put("answer", "");
        refused(
            &w,
            &NOT_FOUND.replace("Volta", name),
            &format!("Run `{package}`{since} in a terminal to set a default version, {agent}"),
        );
        let w = Workspace::new();
        stored(&w);
        put_launcher(&w, manager, "node");
        through_stored_node(&w, &w.0.join("bin"));
        w.put("answer", "");
        refused(
            &w,
            &format!(
                "Claude Code runs with `node`, a launcher of {name} that chooses a version by folder, and Axio could not find the program behind it."
            ),
            &format!("Run `{node}`{since} in a terminal to set a default version, {agent}"),
        );
    }
    let w = Workspace::new();
    put_launcher(&w, VOLTA, "codex");
    let shown = ok(&quiet(&w, &["agents", "--json"]).output().unwrap());
    let codex: Value = serde_json::from_str(shown.lines().nth(1).unwrap()).unwrap();
    let next = codex["next"].as_str().unwrap();
    assert!(next.contains("`volta install @openai/codex`"), "{next}");
    assert!(
        next.ends_with("or install Codex with its own installer."),
        "{next}"
    );
}

#[test]
fn a_script_for_node_never_runs_on_a_node_of_the_project() {
    let w = Workspace::new();
    stored(&w);
    let bin = w.0.join("bin");
    through_stored_node(&w, &bin);
    let said = "Claude Code runs with `node`, and Axio found none outside this project.";
    let next = "Install Node, or Claude Code with its own installer.";
    let row = listed(&w);
    assert_eq!(
        (&row["state"], &row["next"]),
        (&json!("unknown"), &json!(format!("{said} {next}")))
    );
    #[cfg(unix)]
    {
        marked_program(&w, &w.work(), "node");
        std::os::unix::fs::symlink(w.work().join("node"), bin.join("node")).unwrap();
        assert_eq!(result(&told(&w, &[]))["error"], said);
    }
}

#[test]
fn what_only_looks_like_a_launcher_is_not_started() {
    let w = Workspace::new();
    let shims = w.0.join("shims");
    marked_program(&w, &shims, "claude");
    let row = listed_from(&w, &shims);
    assert!(!w.0.join("asked").exists(), "{row}");
    assert_eq!(row["state"], "launcher");
    assert_eq!(
        row["next"],
        "`claude` looks like a launcher that chooses a version by folder, and Axio could not find the program behind it. Install Claude Code with its own installer."
    );
}

/// The first agent in the list if only `folder` is on the search path.
fn listed_from(w: &Workspace, folder: &Path) -> Value {
    let output = quiet(w, &["agents", "--json"]).env("PATH", folder).output();
    let shown = ok(&output.unwrap());
    serde_json::from_str(shown.lines().next().unwrap()).unwrap()
}

/// One kind of launcher always starts the program that a file beside it names.
#[test]
fn a_launcher_is_used_if_the_program_it_names_can_be() {
    let w = Workspace::new();
    let shims = w.0.join("shims");
    install(&w, "claude", &claude::whole("Done."));
    let outside = file(&w.0.join("bin"), "claude");
    fs::create_dir(&shims).unwrap();
    fs::copy(&outside, file(&shims, "claude")).unwrap();
    let inside = file(&w.work(), "claude");
    fs::copy(&outside, &inside).unwrap();
    let mut about = about(&w, "claude", "review");
    about["agent"]["program"] = json!(file(&shims, "claude"));
    let path = shims.to_str().unwrap();
    let turn = |id: &str| begin(&w, id, &about, &[("PATH", path)]).end();

    let (outside, inside) = (outside.display(), inside.display());
    for text in [
        format!("path = \"{outside}\"\r\nargs = --quiet\r\n"),
        format!("path = {outside}"),
    ] {
        w.put("shims/claude.shim", &text);
        let row = listed_from(&w, &shims);
        assert_eq!(row["version"], "9.8.7", "{text}: {row}");
    }
    assert_eq!(result(&turn("turn-1"))["outcome"], "completed");

    let missing = w.0.join("missing");
    let missing = missing.display();
    let unread = "Axio could not follow the links to `claude`";
    let refused = "Axio does not ask programs inside this project.";
    for (text, state, next) in [
        (format!("path = \"{inside}\"\n"), "inside_project", refused),
        ("path = claude\n".into(), "unknown", unread),
        ("args = --quiet\n".into(), "unknown", unread),
        (format!("path = \"{missing}\"\n"), "unknown", unread),
        (
            format!("path = \"{outside}\"\npath = \"{inside}\"\n"),
            "unknown",
            unread,
        ),
    ] {
        w.put("shims/claude.shim", &text);
        let row = listed_from(&w, &shims);
        assert_eq!(row["state"], state, "{text}: {row}");
        assert!(row["next"].as_str().unwrap().starts_with(next), "{row}");
        assert_eq!(
            (&row["program"], &row["version"]),
            (&Value::Null, &Value::Null)
        );
    }
    w.put("shims/claude.shim", &format!("path = {inside}\n"));
    let end = result(&turn("turn-2")).clone();
    assert_eq!(
        end["error"],
        "Axio cannot run Claude Code from inside this project."
    );
    #[cfg(unix)]
    {
        // The project has a part in this file.
        let (own, named) = (w.work().join("named"), shims.join("claude.shim"));
        fs::write(&own, format!("path = {outside}\n")).unwrap();
        fs::remove_file(&named).unwrap();
        std::os::unix::fs::symlink(own, named).unwrap();
        assert_eq!(listed_from(&w, &shims)["state"], "inside_project");
    }
}

#[test]
fn a_manager_is_not_asked_in_a_home_inside_the_project() {
    let w = Workspace::new();
    stored(&w);
    put_launcher(&w, VOLTA, "claude");
    let ask = |home: &Path, project: &Path| -> Value {
        let output = quiet(&w, &["agents", "--json"])
            .current_dir(project)
            .env("HOME", home)
            .env("USERPROFILE", home)
            .output();
        let shown = ok(&output.unwrap());
        serde_json::from_str(shown.lines().next().unwrap()).unwrap()
    };
    let home = w.work().join("home");
    fs::create_dir(&home).unwrap();
    let row = ask(&home, &w.work());
    assert_eq!(row["state"], "launcher", "{row}");
    assert_eq!(
        row["next"],
        format!("{NOT_FOUND} Open a folder that does not hold your home folder.")
    );
    assert!(!w.0.join("given").exists());
    // The person's own programs count when home itself is open.
    assert_eq!(ask(&w.work(), &w.work())["state"], "ready");
    assert!(w.0.join("given").exists());
}

#[test]
fn a_manager_gets_the_environment_of_the_version_check() {
    let w = Workspace::new();
    stored(&w);
    put_launcher(&w, VOLTA, "claude");
    let (work, bin) = (w.work(), w.0.join("bin"));
    let own = work.join("bin");
    fs::create_dir(&own).unwrap();
    let path = std::env::join_paths([&own, &bin]).unwrap();
    let more = [
        ("PATH", path.to_str().unwrap()),
        ("PWD", work.to_str().unwrap()),
        ("CLAUDECODE", "1"),
        ("OWN", "stays"),
    ];
    assert_eq!(result(&told(&w, &more))["outcome"], "completed");
    let given = fs::read_to_string(w.0.join("given")).unwrap();
    let given = |name: &str| {
        let mut lines = given.lines();
        lines.find_map(|it| {
            let (found, value) = it.split_once('=')?;
            found.eq_ignore_ascii_case(name).then(|| value.to_owned())
        })
    };
    assert_eq!(given("OWN").as_deref(), Some("stays"));
    assert_eq!(given("PATH").as_deref(), bin.to_str());
    assert_eq!(given("CLAUDECODE"), None);
    assert_eq!(given("AXIO_DIR"), None);
    #[cfg(unix)]
    assert_eq!(given("PWD").as_deref(), w.0.to_str());
}

#[cfg(unix)]
#[test]
fn a_program_that_changes_after_its_version_gets_no_message() {
    use std::os::unix::fs::symlink;
    for node in [false, true] {
        let w = Workspace::new();
        stored(&w);
        let bin = w.0.join("bin");
        let name = if node { "node" } else { "claude" };
        if node {
            through_stored_node(&w, &bin);
        }
        // Asked for its version, it points its own link somewhere else.
        let real = file(&store(&w), name);
        let old = file(&store(&w), "old");
        fs::rename(&real, &old).unwrap();
        marked_program(&w, &w.0, name);
        let (link, next) = (bin.join(name), w.0.join(name));
        put_script(
            &real,
            &format!(
                "#!/bin/sh\n/bin/ln -sfn '{}' '{}'\nexec '{}' \"$@\"\n",
                next.display(),
                link.display(),
                old.display()
            ),
            "",
        );
        symlink(&real, &link).unwrap();
        let events = told(&w, &[]);
        let end = result(&events);
        assert_eq!(
            end["error"], "Claude Code changed while it was starting.",
            "{end}"
        );
        assert_eq!(end["next"], "Send the message again.");
        assert_eq!(of(&events, "agent.delivery")[0]["state"], "not_arrived");
        assert!(heard(&w).is_empty());
    }
}

#[cfg(unix)]
#[test]
fn a_program_that_changes_before_its_version_is_not_asked() {
    use std::os::unix::fs::symlink;
    for turn in [false, true] {
        let w = Workspace::new();
        stored(&w);
        let bin = w.0.join("bin");
        through_stored_node(&w, &bin);
        marked_program(&w, &store(&w), "run");
        put_launcher(&w, VOLTA, "node");
        // Asked for Node, the manager points the agent's link somewhere else.
        let (link, old) = (bin.join("claude"), w.0.join("old"));
        fs::rename(&link, &old).unwrap();
        symlink(&old, &link).unwrap();
        let next = w.0.join("next");
        fs::copy(&old, &next).unwrap();
        let (volta, real) = (w.0.join("tools/volta"), w.0.join("tools/real/volta"));
        fs::create_dir(w.0.join("tools/real")).unwrap();
        fs::rename(&volta, &real).unwrap();
        put_script(
            &volta,
            &format!(
                "#!/bin/sh\n/bin/ln -sfn '{}' '{}'\nexec '{}' \"$@\"\n",
                next.display(),
                link.display(),
                real.display()
            ),
            "",
        );
        if turn {
            let events = told(&w, &[]);
            let end = result(&events);
            assert_eq!(end["error"], "Claude Code changed while it was starting.");
            assert_eq!(end["next"], "Send the message again.");
        } else {
            let row = listed(&w);
            assert_eq!(
                (&row["state"], &row["version"]),
                (&json!("unknown"), &Value::Null)
            );
        }
        assert_eq!(fs::read_link(&link).unwrap(), next);
    }
}
