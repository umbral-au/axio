//! What `axio agents` says about the program of another agent, and `axio
//! runs` about a turn of it.

use super::*;

mod checkouts;
mod launchers;

/// The turn as `axio runs --json` has it, once `doing` fits.
fn doing(w: &Workspace, doing: &str) -> Value {
    wait_for(doing, || {
        let shown = ok(&super::super::run(w, &["runs", "--json"]));
        let row: Value = serde_json::from_str(shown.lines().next()?).unwrap();
        (row["doing"] == doing).then_some(row)
    })
}

fn says(w: &Workspace) -> String {
    let shown = ok(&super::super::run(w, &["runs"]));
    let columns: Vec<_> = shown.trim_end().split("  ").collect();
    columns[2].trim().to_owned()
}

#[test]
fn the_program_that_a_turn_would_run_is_listed_as_ready() {
    let w = Workspace::new();
    install(&w, "claude", &[]);
    let account = r#"{"loggedIn": true, "authMethod": "claude.ai", "subscriptionType": "max"}"#;
    w.put("agent/account", account);
    let shown = ok(&quiet(&w, &["agents", "--json"]).output().unwrap());
    let claude: Value = serde_json::from_str(shown.lines().next().unwrap()).unwrap();
    let program = about(&w, "claude", "review")["agent"]["program"].clone();
    assert_eq!(claude["program"], program);
    assert_eq!(claude["version"], "9.8.7");
    assert_eq!(claude["state"], "ready", "{claude}");
    assert_eq!(claude["plan"], "max");
}

#[test]
fn a_turn_of_another_agent_is_listed_with_its_name_and_what_it_does() {
    let w = Workspace::new();
    let line = json!({"command": "make tidy"});
    let mut script = vec![json!({"await": "begin"})];
    script.extend(claude::open("default"));
    script.extend([
        json!({"await": "ask"}),
        claude::tool("t", "Bash", line.clone()),
        claude::ask("q", "t", "Bash", line),
        json!({"await": "more"}),
        claude::text("m", "Meanwhile."),
        json!({"await": "withdraw"}),
        claude::cancel("q"),
        json!({"await": "end"}),
        claude::output("t", "tidy", false),
        claude::done(),
    ]);
    let mut turn = launch(&w, "claude", "review", &script);
    assert_eq!(doing(&w, "start")["agent"], "Claude Code");
    assert_eq!(says(&w), "Claude Code: starting");
    go(&w, "begin");
    doing(&w, "model");
    assert_eq!(says(&w), "Claude Code: thinking");

    go(&w, "ask");
    let row = doing(&w, "question");
    assert_eq!(
        (&row["state"], &row["tool"]),
        (&json!("waiting"), &json!("run"))
    );
    assert!(row["waiting_since"].is_string());
    assert_eq!(says(&w), "Claude Code: asks to run a command");
    // The agent goes on, and nobody knows any more when it asked.
    go(&w, "more");
    event(&turn, &json!({"type": "item.completed"}));
    let row = doing(&w, "question");
    assert_eq!(
        (&row["state"], &row["waiting_since"]),
        (&json!("waiting"), &Value::Null)
    );

    go(&w, "withdraw");
    let row = doing(&w, "tool");
    assert_eq!(
        (&row["state"], &row["tool"]),
        (&json!("working"), &json!("run"))
    );
    assert_eq!(says(&w), "Claude Code: running a command");
    go(&w, "end");
    assert_eq!(result(&turn.end())["outcome"], "completed");
}

#[test]
fn a_question_in_words_and_work_in_the_background_are_listed_as_such() {
    let w = Workspace::new();
    let words = json!({"questions": [{"question": "Which table?", "header": "Table",
        "multiSelect": false, "options": [{"label": "First", "description": ""},
            {"label": "Second", "description": ""}]}]});
    let mut script = claude::open("default");
    script.extend([
        claude::tool("t", "AskUserQuestion", words.clone()),
        claude::ask("q", "t", "AskUserQuestion", words),
        claude::answer("q"),
        claude::output("t", "First", false),
        claude::background(&["Watch the tide"]),
        claude::done(),
        json!({"await": "never"}),
    ]);
    let mut turn = launch(&w, "claude", "review", &script);
    let row = doing(&w, "question");
    assert_eq!(
        (&row["state"], &row["tool"]),
        (&json!("waiting"), &Value::Null)
    );
    assert_eq!(says(&w), "Claude Code: asks you a question");
    let first = json!({"request": 1, "answers": [{"options": [0]}]});
    reply(&turn.dir, 1, &first);
    doing(&w, "background");
    assert_eq!(
        says(&w),
        "Claude Code: waiting for its work in the background"
    );
    turn.stop();
    turn.end();
    gone(&w);
}

/// A program whose first act, even for its version, is to leave a mark.
fn marked_program(w: &Workspace, dir: &Path, name: &str) {
    let mark = w.0.join("asked");
    let mark = mark.display();
    put_script(
        &file(dir, name),
        &format!("#!/bin/sh\necho asked > '{mark}'\n"),
        &format!("@echo asked > \"{mark}\"\n"),
    );
}

fn none_asked(w: &Workspace, path: &Path, home: &Path, inside: &[&str]) {
    none_asked_from(w, &w.work(), path, home, inside)
}

fn none_asked_from(w: &Workspace, project: &Path, path: &Path, home: &Path, inside: &[&str]) {
    let output = quiet(w, &["agents", "--json"])
        .current_dir(project)
        .env("PATH", std::env::join_paths([path]).unwrap())
        .env("HOME", home)
        .env("USERPROFILE", home)
        .output()
        .unwrap();
    let shown = ok(&output);
    assert!(!w.0.join("asked").exists(), "{shown}");
    assert_eq!(shown.lines().count(), 2);
    for line in shown.lines() {
        let row: Value = serde_json::from_str(line).unwrap();
        let inside = inside.contains(&row["id"].as_str().unwrap());
        let state = if inside {
            "inside_project"
        } else {
            "not_installed"
        };
        assert_eq!(row["state"], state, "{row}");
        assert_eq!(row["program"], Value::Null);
        assert_eq!(row["version"], Value::Null);
        let next = row["next"].as_str().unwrap();
        assert_eq!(next.starts_with("Install"), !inside, "{next}");
        if inside {
            assert!(
                next.starts_with("Axio does not ask programs inside this project."),
                "{next}"
            );
        }
    }
}

#[test]
fn nothing_that_the_project_brings_along_is_asked() {
    let w = Workspace::new();
    let own = w.work().join("bin");
    for name in ["claude", "codex"] {
        marked_program(&w, &own, name);
    }
    none_asked(&w, &own, &w.0, &["claude", "codex"]);
}

#[test]
fn listing_at_home_finds_the_same_program_as_a_turn() {
    let w = Workspace::new();
    install(&w, "claude", &[]);
    let home = w.work();
    let bin = home.join("bin");
    fs::rename(w.0.join("bin"), &bin).unwrap();
    let shown = ok(&quiet(&w, &["agents", "--json"])
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env("PATH", &bin)
        .output()
        .unwrap());
    let row: Value = serde_json::from_str(shown.lines().next().unwrap()).unwrap();
    assert_eq!(row["program"], json!(file(&bin, "claude")));
    assert_eq!(row["version"], "9.8.7");
    none_asked(&w, Path::new("bin"), &home, &[]);
}

#[test]
fn opening_a_parent_of_home_does_not_exempt_its_programs() {
    let w = Workspace::new();
    let home = w.work().join("home");
    let bin = home.join("bin");
    marked_program(&w, &bin, "claude");
    none_asked(&w, &bin, &home, &["claude"]);
    let mut turn = begin(
        &w,
        "turn-1",
        &about(&w, "claude", "review"),
        &[
            ("HOME", home.to_str().unwrap()),
            ("USERPROFILE", home.to_str().unwrap()),
            ("PATH", bin.to_str().unwrap()),
        ],
    );
    let events = turn.end();
    assert!(!w.0.join("asked").exists());
    assert!(
        result(&events)["error"]
            .as_str()
            .unwrap()
            .contains("inside this project")
    );
}

#[test]
fn an_agent_is_asked_about_itself_outside_the_project() {
    let w = Workspace::new();
    install(&w, "claude", &claude::whole("Done."));
    w.put("agent/account", r#"{"loggedIn":true}"#);
    let found = file(&w.0.join("bin"), "claude");
    let real = file(&w.0.join("store"), "claude");
    fs::create_dir(w.0.join("store")).unwrap();
    fs::rename(&found, &real).unwrap();
    let (noted, real) = (w.0.join("noted"), real.display());
    let place = noted.display();
    put_script(
        &found,
        &format!(
            "#!/bin/sh\ncase \"$1\" in --version|auth) /bin/pwd -P >> '{place}';; esac\nexec '{real}' \"$@\"\n"
        ),
        &format!(
            "@echo off\nif \"%~1\"==\"--version\" cd >> \"{place}\"\nif \"%~1\"==\"auth\" cd >> \"{place}\"\ncall \"{real}\" %*\n"
        ),
    );
    let folder = |path: PathBuf| {
        fs::create_dir(&path).unwrap();
        path.to_str().unwrap().to_owned()
    };
    let (home, inside) = (folder(w.work().join("home")), folder(w.work().join("tmp")));
    let outside = folder(w.0.join("tmp"));
    let ask = |temporary: &str, id: &str| {
        let more = [
            ("HOME", home.as_str()),
            ("USERPROFILE", &home),
            ("TMPDIR", temporary),
            ("TMP", temporary),
            ("TEMP", temporary),
        ];
        let shown = ok(&quiet(&w, &["agents", "--json"])
            .envs(more)
            .output()
            .unwrap());
        let row: Value = serde_json::from_str(shown.lines().next().unwrap()).unwrap();
        let events = begin(&w, id, &about(&w, "claude", "review"), &more).end();
        let asked = fs::read_to_string(&noted).unwrap_or_default();
        let asked = asked.lines().map(|it| fs::canonicalize(it).unwrap());
        (row, result(&events).clone(), asked.collect::<Vec<_>>())
    };
    let (row, end, asked) = ask(&inside, "turn-1");
    assert_eq!(asked, [] as [PathBuf; 0]);
    let said = "Axio found no folder outside this project to ask Claude Code for its version in.";
    let next = "Open a folder that holds neither your home folder nor the temporary one";
    assert_eq!(row["state"], "unknown", "{row}");
    assert_eq!(row["next"], format!("{said} {next}."));
    assert_eq!(end["error"], said, "{end}");
    assert_eq!(end["next"], format!("{next}, then send the message again."));

    let (row, end, asked) = ask(&outside, "turn-2");
    assert_eq!(asked, vec![fs::canonicalize(&outside).unwrap(); 3]);
    assert_eq!(row["state"], "ready", "{row}");
    assert_eq!(end["outcome"], "completed", "{end}");
}

#[test]
fn listing_agents_skips_relative_search_paths() {
    let w = Workspace::new();
    marked_program(&w, &w.work().join("bin"), "codex");
    marked_program(&w, &w.0.join("bin"), "claude");
    none_asked(&w, Path::new("bin"), &w.0, &[]);
    none_asked(&w, &Path::new("..").join("bin"), &w.0, &[]);
}

#[cfg(unix)]
#[test]
fn listing_agents_skips_links_into_the_project() {
    let w = Workspace::new();
    marked_program(&w, &w.work(), "claude");
    let bin = w.0.join("bin");
    fs::create_dir(&bin).unwrap();
    std::os::unix::fs::symlink(w.work().join("claude"), bin.join("claude")).unwrap();
    none_asked(&w, &bin, &w.0, &["claude"]);
}

#[cfg(unix)]
#[test]
fn listing_agents_skips_a_link_the_project_supplies() {
    let w = Workspace::new();
    marked_program(&w, &w.0, "codex");
    std::os::unix::fs::symlink(w.0.join("codex"), w.work().join("codex")).unwrap();
    none_asked(&w, &w.work(), &w.0, &["codex"]);
}

#[cfg(unix)]
#[test]
fn listing_agents_skips_a_search_folder_linked_by_the_project() {
    let w = Workspace::new();
    marked_program(&w, &w.0.join("bin"), "codex");
    let link = w.work().join("bin");
    std::os::unix::fs::symlink(w.0.join("bin"), &link).unwrap();
    none_asked(&w, &link, &w.0, &["codex"]);
}

#[test]
fn listing_continues_past_the_projects_program() {
    let w = Workspace::new();
    let own = w.work().join("bin");
    let known = w.0.join("bin");
    marked_program(&w, &own, "claude");
    install(&w, "claude", &[]);
    w.put("agent/account", r#"{"loggedIn":true}"#);
    let path = std::env::join_paths([&own, &known]).unwrap();
    let output = quiet(&w, &["agents", "--json"])
        .env("PATH", path)
        .output()
        .unwrap();
    let shown = ok(&output);
    assert!(!w.0.join("asked").exists(), "{shown}");
    let row: Value = serde_json::from_str(shown.lines().next().unwrap()).unwrap();
    assert_eq!(row["program"], json!(file(&known, "claude")));
    assert_eq!(row["version"], "9.8.7");
}

/// Like an npm launcher, this agent finds its interpreter on the search path.
fn through_node(w: &Workspace, relative: bool) -> String {
    let mut script = claude::open("plan");
    script.extend([claude::text("m", "Done."), claude::done()]);
    install(w, "claude", &script);
    w.put("agent/account", r#"{"loggedIn":true}"#);
    let bin = w.0.join("bin");
    let agent = file(&bin, "claude");
    let run = file(&bin, "run");
    fs::rename(&agent, &run).unwrap();
    put_script(&agent, "#!/usr/bin/env node\n", "@node.cmd %*\n");
    let run = run.display();
    let expected = bin.display();
    put_script(
        &file(&bin, "node"),
        &format!("#!/bin/sh\n[ \"$PATH\" = '{expected}' ] || exit 1\nshift\nexec '{run}' \"$@\"\n"),
        &format!(
            "@echo off\nif not \"%PATH%\"==\"{expected}\" exit /b 1\nif not \"%NoDefaultCurrentDirectoryInExePath%\"==\"1\" exit /b 1\n\"{run}\" %*\n"
        ),
    );
    let entry = Path::new(".").join("node_modules").join(".bin");
    let own = w.work().join(&entry);
    marked_program(w, &own, "node");
    #[cfg(windows)]
    marked_program(w, &w.work(), "node");
    std::env::join_paths([if relative { entry } else { own }, bin])
        .unwrap()
        .into_string()
        .unwrap()
}

#[test]
fn listing_filters_the_path_for_both_version_and_sign_in() {
    for relative in [false, true] {
        let w = Workspace::new();
        let path = through_node(&w, relative);
        let output = quiet(&w, &["agents", "--json"])
            .env("PATH", path)
            .output()
            .unwrap();
        let shown = ok(&output);
        assert!(!w.0.join("asked").exists(), "{shown}");
        let row: Value = serde_json::from_str(shown.lines().next().unwrap()).unwrap();
        assert_eq!(row["state"], "ready", "{row}");
    }
}

#[test]
fn a_read_only_turn_filters_the_path_for_version_and_dialogue() {
    for relative in [false, true] {
        let w = Workspace::new();
        let path = through_node(&w, relative);
        let mut turn = begin(
            &w,
            "turn-1",
            &about(&w, "claude", "read"),
            &[("PATH", &path)],
        );
        let events = turn.end();
        assert!(!w.0.join("asked").exists(), "{events:?}");
        assert_eq!(result(&events)["outcome"], "completed", "{events:?}");
    }
}

#[test]
fn opening_a_subfolder_also_skips_the_repositorys_programs() {
    let w = Workspace::new();
    let sub = w.work().join("src");
    fs::create_dir(&sub).unwrap();
    fs::create_dir(w.work().join(".git")).unwrap();
    marked_program(&w, &w.work().join("bin"), "claude");
    none_asked_from(&w, &sub, &w.work().join("bin"), &w.0, &["claude"]);
}

#[test]
fn a_worktree_also_skips_the_main_checkouts_programs() {
    let w = Workspace::new();
    w.put("work/.git", "gitdir: ../main/.git/worktrees/branch\n");
    w.put("main/.git/worktrees/branch/commondir", "../..\n");
    let bin = w.0.join("main/bin");
    marked_program(&w, &bin, "codex");
    none_asked(&w, &bin, &w.0, &["codex"]);
}

#[cfg(unix)]
#[test]
fn the_middle_of_a_link_chain_must_stay_outside_the_project() {
    use std::os::unix::fs::symlink;
    let w = Workspace::new();
    let bin = w.0.join("bin");
    fs::create_dir(&bin).unwrap();
    let far = w.0.join("far");
    marked_program(&w, &far, "claude");
    marked_program(&w, &far, "codex");
    symlink("../work/claude", bin.join("claude")).unwrap();
    symlink("../far/claude", w.work().join("claude")).unwrap();
    symlink("work/bridge", w.0.join("linked")).unwrap();
    symlink("../far", w.work().join("bridge")).unwrap();
    none_asked(&w, &bin, &w.0, &["claude"]);
    none_asked(&w, &w.0.join("linked"), &w.0, &["claude", "codex"]);
}

#[cfg(unix)]
#[test]
fn listing_accepts_a_short_link_outside_and_stops_at_a_long_chain() {
    use std::os::unix::fs::symlink;
    let w = Workspace::new();
    install(&w, "claude", &[]);
    let bin = w.0.join("bin");
    let front = w.0.join("front");
    fs::create_dir(&front).unwrap();
    symlink("../bin/claude", front.join("claude")).unwrap();
    let shown = ok(&quiet(&w, &["agents", "--json"])
        .env("PATH", &front)
        .output()
        .unwrap());
    let row: Value = serde_json::from_str(shown.lines().next().unwrap()).unwrap();
    assert_eq!(row["version"], "9.8.7");
    marked_program(&w, &bin, "codex");
    let mut last = String::from("../bin/codex");
    for n in 0..16 {
        let next = format!("link-{n}");
        symlink(last, front.join(&next)).unwrap();
        last = next;
    }
    symlink(last, front.join("codex")).unwrap();
    let shown = ok(&quiet(&w, &["agents", "--json"])
        .env("PATH", &front)
        .output()
        .unwrap());
    assert!(!w.0.join("asked").exists());
    let row: Value = serde_json::from_str(shown.lines().nth(1).unwrap()).unwrap();
    not_followed(&row);
}

#[cfg(unix)]
#[test]
fn a_missing_target_is_not_an_installation_and_a_loop_is_refused() {
    use std::os::unix::fs::symlink;
    let w = Workspace::new();
    let bin = w.0.join("bin");
    fs::create_dir(&bin).unwrap();
    symlink("missing", bin.join("claude")).unwrap();
    symlink("codex", bin.join("codex")).unwrap();
    let shown = ok(&quiet(&w, &["agents", "--json"]).output().unwrap());
    let mut rows = shown.lines().map(|it| serde_json::from_str(it).unwrap());
    let claude: Value = rows.next().unwrap();
    assert_eq!(claude["state"], "not_installed");
    not_followed(&rows.next().unwrap());
}

#[cfg(unix)]
fn not_followed(codex: &Value) {
    assert_eq!(codex["state"], "unknown", "{codex}");
    assert_eq!(codex["program"], Value::Null);
    assert_eq!(codex["version"], Value::Null);
    assert_eq!(
        codex["next"],
        "Axio could not follow the links to `codex`, so it did not ask it. Put the folder of the program itself on your search path."
    );
}

#[test]
fn nested_repositories_skip_the_outer_repositorys_programs_too() {
    let w = Workspace::new();
    let sub = w.work().join("packages/app");
    fs::create_dir_all(sub.join(".git")).unwrap();
    fs::create_dir(w.work().join(".git")).unwrap();
    let bin = w.work().join("node_modules/.bin");
    marked_program(&w, &bin, "claude");
    none_asked_from(&w, &sub, &bin, &w.0, &["claude"]);
}

#[test]
fn main_and_linked_checkouts_skip_each_others_programs() {
    let w = Workspace::new();
    w.put("work/.git/worktrees/one/gitdir", "../../../../one/.git\n");
    w.put("one/.git", "gitdir: ../work/.git/worktrees/one\n");
    let two = w.0.join("two");
    w.put("two/.git", "gitdir: ../work/.git/worktrees/two\n");
    w.put(
        "work/.git/worktrees/two/gitdir",
        &format!("{}\n", two.join(".git").display()),
    );
    let bin = w.0.join("one/bin");
    marked_program(&w, &bin, "claude");
    none_asked(&w, &bin, &w.0, &["claude"]);
    none_asked_from(&w, &two, &bin, &w.0, &["claude"]);
    marked_program(&w, &two, "codex");
    none_asked(&w, &two, &w.0, &["codex"]);
}

#[test]
fn a_repository_at_home_does_not_hide_an_installed_agent() {
    let w = Workspace::new();
    fs::create_dir(w.0.join(".git")).unwrap();
    install(&w, "claude", &[]);
    let shown = ok(&quiet(&w, &["agents", "--json"])
        .env("HOME", &w.0)
        .env("USERPROFILE", &w.0)
        .output()
        .unwrap());
    let row: Value = serde_json::from_str(shown.lines().next().unwrap()).unwrap();
    assert_eq!(row["version"], "9.8.7", "{row}");
}

#[test]
fn a_worktree_of_the_home_repository_can_use_the_persons_programs() {
    let w = Workspace::new();
    w.put("work/.git", "gitdir: ../.git/worktrees/work\n");
    w.put(".git/worktrees/work/gitdir", "../../../work/.git\n");
    w.put(".git/worktrees/two/gitdir", "../../../two/.git\n");
    w.put("two/.git", "gitdir: ../.git/worktrees/two\n");
    let two = w.0.join("two");
    marked_program(&w, &two, "codex");
    none_asked(&w, &two, &w.0, &["codex"]);
    install(&w, "claude", &[]);
    let shown = ok(&quiet(&w, &["agents", "--json"])
        .env("HOME", &w.0)
        .env("USERPROFILE", &w.0)
        .output()
        .unwrap());
    let row: Value = serde_json::from_str(shown.lines().next().unwrap()).unwrap();
    assert_eq!(row["version"], "9.8.7", "{row}");
}

#[test]
fn a_turn_explains_why_it_skipped_a_program_in_the_project() {
    let w = Workspace::new();
    let bin = w.work().join("bin");
    marked_program(&w, &bin, "claude");
    let mut turn = begin(
        &w,
        "turn-1",
        &about(&w, "claude", "review"),
        &[("PATH", bin.to_str().unwrap())],
    );
    let events = turn.end();
    assert!(!w.0.join("asked").exists());
    assert_eq!(of(&events, "agent.delivery")[0]["state"], "not_arrived");
    let end = result(&events);
    assert!(
        end["error"]
            .as_str()
            .unwrap()
            .contains("inside this project"),
        "{end}"
    );
    assert_eq!(
        end["next"],
        "Install Claude Code outside this project, then send the message again."
    );
}

#[cfg(unix)]
#[test]
fn links_that_cannot_be_followed_are_not_said_to_be_the_projects() {
    let w = Workspace::new();
    let bin = w.0.join("bin");
    fs::create_dir(&bin).unwrap();
    std::os::unix::fs::symlink("claude", bin.join("claude")).unwrap();
    let mut turn = begin(&w, "turn-1", &about(&w, "claude", "review"), &[]);
    let end = result(&turn.end()).clone();
    assert_eq!(
        end["error"],
        "Axio could not follow the links to `claude`, so it did not start it."
    );
    assert_eq!(
        end["next"],
        "Put the folder of the program itself on your search path, then send the message again."
    );
}

#[cfg(windows)]
#[test]
fn a_relative_link_outside_works_from_a_windows_drive_root() {
    let w = Workspace::new();
    install(&w, "claude", &[]);
    let front = w.0.join("front");
    fs::create_dir(&front).unwrap();
    std::os::windows::fs::symlink_file(r"..\bin\claude.cmd", front.join("claude.cmd")).unwrap();
    let shown = ok(&quiet(&w, &["agents", "--json"])
        .env("PATH", &front)
        .output()
        .unwrap());
    let row: Value = serde_json::from_str(shown.lines().next().unwrap()).unwrap();
    assert_eq!(row["version"], "9.8.7", "{row}");
}

#[test]
fn worktrees_of_a_bare_repository_skip_each_others_programs() {
    let w = Workspace::new();
    w.put("work/.git", "gitdir: ../repo.git/worktrees/one\n");
    w.put("repo.git/worktrees/one/gitdir", "../../../work/.git\n");
    w.put("repo.git/worktrees/two/gitdir", "../../../two/.git\n");
    w.put("two/.git", "gitdir: ../repo.git/worktrees/two\n");
    let bin = w.0.join("two/bin");
    marked_program(&w, &bin, "claude");
    none_asked(&w, &bin, &w.0, &["claude"]);
    // The parent of a bare repository is not a checkout.
    install(&w, "claude", &[]);
    let shown = ok(&quiet(&w, &["agents", "--json"]).output().unwrap());
    let row: Value = serde_json::from_str(shown.lines().next().unwrap()).unwrap();
    assert_eq!(row["version"], "9.8.7");
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn the_same_project_with_other_capitals_is_still_skipped() {
    let w = Workspace::new();
    let bin = w.work().join("bin");
    marked_program(&w, &bin, "claude");
    let other = w.0.join("WoRk/bin");
    if other.is_dir() {
        none_asked(&w, &other, &w.0, &["claude"]);
    } else {
        none_asked(&w, &other, &w.0, &[]);
    }
}

#[test]
fn a_separate_git_directory_lists_its_linked_checkouts_too() {
    let w = Workspace::new();
    w.put("work/.git", "gitdir: ../store\n");
    w.put("store/worktrees/two/gitdir", "../../../two/.git\n");
    w.put("two/.git", "gitdir: ../store/worktrees/two\n");
    let bin = w.0.join("two/bin");
    marked_program(&w, &bin, "codex");
    none_asked(&w, &bin, &w.0, &["codex"]);
}

#[test]
fn opening_a_repository_above_home_still_skips_its_worktrees() {
    let w = Workspace::new();
    let home = w.work().join("home");
    fs::create_dir(&home).unwrap();
    w.put("work/.git/worktrees/two/gitdir", "../../../../two/.git\n");
    w.put("two/.git", "gitdir: ../work/.git/worktrees/two\n");
    let bin = w.0.join("two/bin");
    marked_program(&w, &bin, "claude");
    none_asked(&w, &bin, &home, &["claude"]);
}
