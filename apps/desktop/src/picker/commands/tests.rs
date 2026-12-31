use super::*;

#[test]
fn a_fresh_project_offers_no_commands_that_need_a_draft_queue_or_editor() {
    let picker = Picker::commands(true);
    let unavailable: Vec<_> = picker
        .entries
        .iter()
        .filter(|e| {
            matches!(
                e.command,
                Command::Prompt(
                    prompt::Command::SaveDraft
                        | prompt::Command::QueueFollowUp
                        | prompt::Command::NextFollowUp
                        | prompt::Command::SendQueued
                        | prompt::Command::AddSelection
                        | prompt::Command::Recover
                ) | Command::Files(
                    files::Command::SaveAll
                        | files::Command::CloseOtherSaved
                        | files::Command::Next
                        | files::Command::Previous
                        | files::Command::Close
                        | files::Command::Focus
                        | files::Command::Reopen
                        | files::Command::GoToLine
                        | files::Command::ToggleWrap
                        | files::Command::LocationBack
                        | files::Command::LocationForward
                        | files::Command::Move
                        | files::Command::Delete
                ) | Command::Find(find::Command::ShowReplace)
                    | Command::ProjectSearch(
                        crate::search::Command::Next | crate::search::Command::Previous
                    )
                    | Command::Chats(chats::Command::Delete | chats::Command::Latest)
            )
        })
        .map(|e| &e.label)
        .collect();
    assert!(unavailable.is_empty(), "{unavailable:?}");
    assert!(
        picker
            .entries
            .iter()
            .any(|e| matches!(e.command, Command::Prompt(prompt::Command::FollowUps)))
    );
    assert!(
        !Picker::commands(false)
            .entries
            .iter()
            .any(|e| matches!(e.command, Command::Terminal(_)))
    );
}

#[test]
fn commands_follow_the_open_file_draft_queue_and_saved_chat() {
    let root = project::fixture();
    let mut p = Project::open(&root).unwrap();
    let has = |p: &Project, name: &str| {
        Commands::rows(1, p, None, true, false)
            .entries
            .iter()
            .any(|e| e.label == name)
    };
    assert!(!has(&p, "Names and pins…"));
    assert!(!has(&p, "Delete names and pins…"));
    p.organization_unavailable = true;
    assert!(has(&p, "Delete names and pins…"));
    assert!(has(&p, "Recover draft…"));
    p.chat_mut().note = "check tide".into();
    assert!(!has(&p, "Recover draft…"));
    assert!(has(&p, "Save draft copy…"));
    assert!(has(&p, "Queue follow-up in this chat"));
    p.chat_mut().queue().unwrap();
    assert!(has(&p, "Load next follow-up for review"));
    assert!(has(&p, "Send next queued follow-up"));
    p.chat_mut().note = "another draft".into();
    assert!(!has(&p, "Load next follow-up for review"));
    p.chat_mut().agent.session = Some("saved".into());
    assert!(has(&p, "Delete chat…"));
    p.history.loading = true;
    assert!(!has(&p, "Delete chat…"));
    assert!(!has(&p, "Refresh history"));
    assert!(!has(&p, "Delete names and pins…"));

    p.select("README.md").unwrap();
    p.dock = Some(Dock::Editor);
    assert!(has(&p, "Go to line and column…"));
    assert!(has(&p, "Find and replace in file"));
    assert!(!has(&p, "Next file"));
    assert!(has(&p, "Recover file edits…"));
    assert!(!has(&p, "Save all files"));
    p.edit("changed".into());
    assert!(!has(&p, "Recover file edits…"));
    assert!(has(&p, "Save all files"));
    p.review = true;
    assert!(!has(&p, "Find and replace in file"));
    p.review = false;
    p.dock = Some(Dock::Files);
    assert!(!has(&p, "Go to line and column…"));
    assert!(has(&p, "Focus file"));
    let rows = Commands::rows(1, &p, Some(&("src".into(), true)), true, false);
    assert!(!rows.entries.iter().any(|e| matches!(
        e.command,
        Command::Files(files::Command::Move | files::Command::Delete)
    )));
}

#[test]
fn lines_can_only_move_past_another_source_line() {
    for (anchor, caret, want) in [
        (0, 0, [false, true, true]),
        (3, 0, [false, true, true]),
        (3, 3, [true, false, true]),
        (0, 4, [false, false, true]),
        (6, 6, [false; 3]),
    ] {
        let at = project::Selection { anchor, caret };
        assert_eq!(available::line_actions("a\r\nb\r\n", at), want);
    }
}

#[test]
fn commands_find_projects_and_chats_by_name_after_the_commands() {
    let root = project::fixture();
    let mut projects = Vec::new();
    for name in ["", "shore-files", "reef"] {
        let mut p = Project::default();
        if !name.is_empty() {
            p.root = root.join(name);
        }
        projects.push(p);
    }
    for title in ["Count the waves", "", "Files of the reef"] {
        let chat = project::Chat {
            data: crate::chats::ChatData {
                custom_title: title.into(),
                note: "an unsent draft".into(),
                archived: title.starts_with("Files"),
                ..Default::default()
            },

            ..Default::default()
        };
        projects[2].work.chats.push(chat);
    }
    let mut menu = Picker::commands(true);
    menu.add_places(&projects, &[]);
    let mut found = |query: &str| -> Vec<String> {
        menu.search(query);
        let entries = menu.matches.iter().map(|&i| &menu.entries[i]);
        entries.map(|e| e.label.clone()).collect()
    };
    assert_eq!(found("reef")[..2], ["reef", "reef · Count the waves"]);
    assert_eq!(found("count the")[0], "reef · Count the waves");
    let all = found("");
    assert!(
        !all.iter()
            .any(|label| label.contains("draft") && label.contains('·'))
    );
    assert!(
        !all.iter().any(|label| label.contains("Files of")),
        "archived"
    );
    // A command with the same word stays above a project.
    let files = found("files");
    let at = |label: &str| files.iter().position(|l| l == label).unwrap();
    assert!(at("Show files") < at("shore-files"));
    menu.search("waves");
    assert!(matches!(
        menu.choice(),
        Some(Command::Chats(chats::Command::Show(2, _)))
    ));
    menu.search("reef");
    assert!(matches!(
        menu.choice(),
        Some(Command::Chats(chats::Command::Project(2)))
    ));
}

#[test]
fn refresh_history_is_for_the_project_on_screen() {
    let mut picker = Picker::commands(true);
    picker.search("Refresh history");
    assert!(matches!(
        picker.choice(),
        Some(Command::Chats(chats::Command::LoadSaved(1)))
    ));
    let mut scratch = Picker::commands(false);
    scratch.search("Refresh history");
    assert!(!matches!(
        scratch.choice(),
        Some(Command::Chats(chats::Command::LoadSaved(_)))
    ));
}

#[test]
fn branch_actions_are_separate_project_commands() {
    for active in [true, false] {
        let mut picker = Picker::commands(active);
        for label in ["New task worktree…", "Compare with branch…"] {
            picker.search(label.trim_end_matches('…'));
            assert_eq!(
                picker
                    .matches
                    .iter()
                    .filter(|&&i| picker.entries[i].label == label)
                    .count(),
                usize::from(active),
                "{label}",
            );
        }
    }
}

#[test]
fn worktree_switching_is_discoverable_only_in_a_project() {
    for active in [true, false] {
        let mut menu = Picker::commands(active);
        menu.search("worktree");
        assert_eq!(menu.total, 4 * usize::from(active));
        let count = |wanted: fn(&Command) -> bool| {
            let entries = menu.matches.iter().map(|&i| &menu.entries[i].command);
            entries.filter(|command| wanted(command)).count()
        };
        let switch = count(|command| {
            matches!(
                command,
                Command::Worktrees(crate::worktrees::Command::Switch)
            )
        });
        let remove = count(|command| {
            matches!(
                command,
                Command::Worktrees(crate::worktrees::Command::Remove)
            )
        });
        let setup = count(|command| {
            matches!(
                command,
                Command::Worktrees(crate::worktrees::Command::SetUp)
            )
        });
        assert_eq!([switch, remove, setup], [usize::from(active); 3]);
    }
}

#[test]
fn old_words_find_one_current_command() {
    let root = project::fixture();
    let mut p = Project::open(&root).unwrap();
    p.select("README.md").unwrap();
    p.dock = Some(Dock::Editor);
    let mut list = Picker::commands_for(1, &p);
    for (old, now) in [
        ("toggle sidebar", "Hide sidebar"),
        ("toggle terminal", "Show terminal"),
        ("toggle files", "Show files"),
        ("toggle changes", "Show changes"),
        ("quick open file", "Quick open"),
        ("find chat", "Search chats"),
        ("search chats and prompts", "Search chats"),
        ("agent activity", "Activity"),
        ("activity: search", "Search activity"),
        ("toggle line wrapping", "Wrap editor lines"),
        ("word wrap", "Wrap editor lines"),
        ("project recovery", "Draft recovery…"),
    ] {
        list.search(old);
        assert_eq!(
            list.matches
                .first()
                .map(|&i| list.entries[i].label.as_str()),
            Some(now),
            "{old}"
        );
        assert_eq!(list.entries.iter().filter(|e| e.label == now).count(), 1);
    }
}

#[test]
fn commands_run_the_selection_and_shortcuts_use_the_same_words() {
    assert_eq!(Commands.returns(), Some("↵  Run"));
    let rows = crate::picker::Shortcuts::rows(true);
    for name in [
        "Quick open",
        "Activity",
        "Search chats",
        "Actual size (100%)",
        "Save all files",
    ] {
        assert!(
            rows.entries
                .iter()
                .any(|e| e.label.split_once(" · ").unwrap().0 == name),
            "{name}"
        );
    }
}

#[test]
fn each_toggle_says_what_it_will_do() {
    let mut p = Project::default();
    p.work.panel = true;
    for (dock, visible, hidden) in [
        (Dock::Files, "Hide files", "Show changes"),
        (Dock::Changes, "Hide changes", "Show files"),
    ] {
        p.dock = Some(dock);
        let rows = Commands::rows(1, &p, None, false, false);
        for name in ["Show sidebar", "Hide terminal", visible, hidden] {
            assert_eq!(rows.entries.iter().filter(|e| e.label == name).count(), 1);
        }
        let over = Commands::rows(1, &p, None, true, true);
        for name in [
            "Hide sidebar",
            "Show terminal",
            "Show files",
            "Show changes",
        ] {
            assert_eq!(over.entries.iter().filter(|e| e.label == name).count(), 1);
        }
    }
}

#[test]
fn the_magnifier_only_means_search() {
    use ui::Icon;
    for e in Picker::commands(true).entries.iter() {
        assert_eq!(
            matches!(Commands::icon(&e.command), Some(Icon::Search)),
            matches!(
                e.command,
                Command::Find(_)
                    | Command::ProjectSearch(_)
                    | Command::Chats(chats::Command::Search)
                    | Command::Activity(activity::Command::Filter(Filter::All))
            ),
            "{}",
            e.label
        );
    }
    assert!(Commands::icon(&Command::Shortcuts).is_none());
    assert!(Commands::icon(&Command::LargerText).is_none());
    assert!(Commands::icon(&Command::SmallerText).is_none());
    let edit = crate::search::replace::Action::Review(Arc::new(()));
    assert!(!matches!(
        Commands::icon(&Command::ProjectSearch(crate::search::Command::Edit(edit))),
        Some(Icon::Search)
    ));
    assert!(matches!(
        Commands::icon(&Command::Voice(voice::Command::KeptWords(true))),
        Some(Icon::Copy)
    ));
    assert!(matches!(
        Commands::icon(&Command::Files(files::Command::SaveAll)),
        Some(Icon::Save)
    ));
    assert!(matches!(
        Commands::icon(&Command::Files(files::Command::Delete)),
        Some(Icon::Trash)
    ));
    assert!(matches!(
        Commands::icon(&Command::Chats(chats::Command::Delete)),
        Some(Icon::Trash)
    ));
    assert!(matches!(
        Commands::icon(&Command::Chats(chats::Command::Refresh)),
        Some(Icon::Reload)
    ));
    assert!(matches!(
        Commands::icon(&Command::Prompt(prompt::Command::SendQueued)),
        Some(Icon::Chat)
    ));
}

fn running_project(root: &std::path::Path) -> Project {
    let mut p = Project::open(root).unwrap();
    // No engine. The turn stays active until Axio reads its result.
    let mut command = std::process::Command::new(std::env::current_exe().unwrap());
    command
        .arg("--list")
        .env_clear()
        .env("AXIO_DIR", root.join("data"))
        .current_dir(root);
    p.chat_mut()
        .agent
        .start(
            command,
            agent::Mode::ReadOnly,
            String::new(),
            "Read the tide table",
        )
        .unwrap();
    p
}

#[test]
fn stop_is_the_menu_action_for_a_live_turn_only() {
    let root = project::fixture();
    let live = running_project(&root);
    for (p, running) in [(&live, true), (&Project::default(), false)] {
        let mut menu = Picker::commands_for(1, p);
        menu.search("stop");
        assert_eq!(
            matches!(menu.choice(), Some(Command::Turns(turns::Command::Stop))),
            running
        );
        assert_eq!(
            menu.entries.iter().filter(|e| e.command.stops()).count(),
            usize::from(running)
        );
        if running {
            let row = &menu.entries[menu.matches[0]];
            assert_eq!(row.label, "Stop turn…");
            assert!(matches!(Commands::icon(&row.command), Some(ui::Icon::Stop)));
            assert_eq!(row.hint, keys::hint("⌘.", "Ctrl+."));
        }
    }
}

#[test]
fn the_project_comes_first_only_after_it_opens() {
    let start = |open| {
        let list = Picker::commands(open);
        list.matches
            .iter()
            .take(6)
            .map(|&i| list.entries[i].label.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        start(true),
        [
            "New chat",
            "Search chats",
            "Show files",
            "Quick open",
            "Find in project",
            "Show changes"
        ]
    );
    assert_eq!(
        &start(false)[..5],
        [
            "Open project…",
            "Keyboard shortcuts…",
            "Settings…",
            "Next chat that needs you",
            "Next unread reply"
        ]
    );
}

#[test]
fn another_actions_name_never_selects_a_send_delete_or_removal() {
    use crate::{
        chats::Command as Chat, files::Command as File, prompt::Command as Prompt,
        worktrees::Command as Tree,
    };
    let root = project::fixture();
    for mut p in [Project::open(&root).unwrap(), running_project(&root)] {
        let running = p.chat().agent.target().is_some();
        p.organization_unavailable = true;
        p.select("README.md").unwrap();
        p.dock = Some(Dock::Editor);
        for queued in [true, false] {
            if queued {
                p.chat_mut().note = "Check the harbour".into();
                p.chat_mut().queue().unwrap();
            } else {
                p.chat_mut().follow_ups.clear();
            }
            let mut menu = Picker::commands_for(1, &p);
            for word in [
                "stop",
                "queue",
                "send",
                "delete",
                "remove",
                "close",
                "new",
                "agent activity",
                "toggle files",
                "word wrap",
                "find chat",
                "project recovery",
                "quick open file",
                "new file",
                "file",
                "queued",
            ] {
                menu.search(word);
                let first = menu.choice();
                let label = menu
                    .matches
                    .first()
                    .map(|&i| menu.entries[i].label.as_str());
                let verb = match first {
                    Some(Command::Prompt(Prompt::SendQueued) | Command::Worktrees(Tree::Send)) => {
                        "send"
                    }
                    Some(
                        Command::Files(File::Delete)
                        | Command::Chats(Chat::Delete | Chat::ChatOrganization),
                    ) => "delete",
                    Some(
                        Command::Chats(Chat::RemoveProject)
                        | Command::Worktrees(Tree::Remove | Tree::RemoveThis),
                    ) => "remove",
                    _ => "",
                };
                assert!(
                    verb.is_empty() || verb == word,
                    "{word}: {label:?}, running {running}, queued {queued}"
                );
                match word {
                    "stop" => {
                        assert_eq!(label == Some("Stop turn…"), running);
                        assert_eq!(menu.entries.iter().any(|e| e.command.stops()), running);
                    }
                    "new" => assert_eq!(label, Some("New chat")),
                    "close" => assert!(label.unwrap().starts_with("Close ")),
                    "send" if queued && !running => {
                        assert!(matches!(first, Some(Command::Prompt(Prompt::SendQueued))))
                    }
                    "delete" | "remove" => assert_eq!(verb, word),
                    "queue" => assert!(label.is_some_and(|name| name.contains("queue"))),
                    _ => {}
                }
            }
        }
    }
}

#[test]
fn a_lone_fuzzy_match_cannot_make_return_send_a_follow_up() {
    let mut menu = Picker::commands(true);
    menu.entries.clear();
    menu.entries.push(Entry::new(
        "Send next queued follow-up".into(),
        "",
        Command::Prompt(prompt::Command::SendQueued),
    ));
    menu.search("stop");
    assert_eq!(menu.matches, [0]);
    assert!(menu.choice().is_none());
    assert_eq!(menu.hints(), (true, None));
    menu.step(true);
    assert_eq!(menu.selected, 0);
    assert_eq!(menu.hints(), (true, Some("↵  Run")));
    menu.search("send");
    assert!(matches!(
        menu.choice(),
        Some(Command::Prompt(prompt::Command::SendQueued))
    ));
}

#[test]
fn action_prefixes_preserve_the_ordinary_order_and_all_matching_rows() {
    let root = project::fixture();
    for state in 0..16 {
        let mut p = Project::open(&root).unwrap();
        if state & 1 != 0 {
            p.select("README.md").unwrap();
            p.dock = Some(Dock::Editor);
        }
        if state & 2 != 0 {
            p.chat_mut().agent.session = Some("saved".into());
        }
        if state & 4 != 0 {
            p.chat_mut().note = "Check the harbour".into();
            p.chat_mut().queue().unwrap();
        }
        p.organization_unavailable = state & 8 != 0;
        let mut list = Picker::commands_for(1, &p);
        for verb in ["send", "delete", "remove", "names", "pins"] {
            let target = |e: &Entry| match verb {
                "names" | "pins" => {
                    matches!(e.command, Command::Chats(chats::Command::ChatOrganization))
                }
                _ => e.searchable.starts_with(verb),
            };
            let offered: Vec<_> = list
                .entries
                .iter()
                .enumerate()
                .filter_map(|(i, e)| target(e).then_some(i))
                .collect();
            if offered.is_empty() {
                continue;
            }
            for end in 1..=verb.len() {
                let query = &verb[..end];
                list.search(query);
                assert!(
                    offered.iter().all(|i| list.matches.contains(i)),
                    "{query} in {state}"
                );
                let first = &list.entries[list.matches[list.selected]];
                let eligible = match verb {
                    "names" | "pins" => query == verb,
                    _ => end >= 2,
                };
                assert!(
                    !target(first) || eligible,
                    "{query} in {state}: {}",
                    first.label
                );
                if state == 15 {
                    let expected = match query {
                        "s" | "se" => "Search chats",
                        "d" | "p" => "Draft recovery…",
                        "r" | "re" => "Review queued follow-ups…",
                        "n" => "New chat",
                        "na" => "Narrow sidebar",
                        "nam" | "name" => "Rename or move file…",
                        "pi" | "pin" => "Wrap editor lines",
                        _ => {
                            assert!(target(first), "{query}: {}", first.label);
                            continue;
                        }
                    };
                    assert_eq!(first.label, expected, "{query}");
                }
            }
        }
    }
}

#[test]
fn a_lone_command_waits_for_its_own_word_or_a_deliberate_selection() {
    use crate::{
        chats::Command as Chat, files::Command as File, prompt::Command as Prompt,
        worktrees::Command as Tree,
    };
    for (label, action) in [
        (
            "Send next queued follow-up",
            Command::Prompt(Prompt::SendQueued),
        ),
        ("Send in a new worktree…", Command::Worktrees(Tree::Send)),
        ("Remove worktree…", Command::Worktrees(Tree::Remove)),
        (
            "Remove this worktree…",
            Command::Worktrees(Tree::RemoveThis),
        ),
        ("Remove project…", Command::Chats(Chat::RemoveProject)),
        ("Delete file…", Command::Files(File::Delete)),
        ("Delete chat…", Command::Chats(Chat::Delete)),
        (
            "Delete names and pins…",
            Command::Chats(Chat::ChatOrganization),
        ),
    ] {
        let mut menu = Picker::commands(true);
        menu.entries = vec![Entry::new(label.into(), "", action)];
        if label == "Delete names and pins…" {
            for word in ["names", "pins"] {
                for end in 1..=word.len() {
                    menu.search(&word[..end]);
                    assert_eq!(menu.matches, [0]);
                    assert_eq!(menu.choice().is_some(), end == word.len());
                }
            }
        }
        let word = label.split_whitespace().next().unwrap();
        for end in 1..=word.len() {
            let query = &word[..end];
            menu.search(query);
            assert_eq!(menu.matches, [0], "{query} for {label}");
            assert_eq!(menu.choice().is_some(), end >= 2, "{query} for {label}");
            assert_eq!(menu.hints().1.is_some(), end >= 2);
            menu.step(true);
            assert_eq!(menu.selected, 0);
            assert!(menu.choice().is_some());
        }
    }
}

#[test]
fn name_and_pin_keep_deleting_saved_names_below_other_matches() {
    let (root, data) = (project::fixture(), project::fixture());
    let mut project = Project::open(&root).unwrap();
    project.chat_mut().agent.session = Some("saved".into());
    project.chat_mut().custom_title = "Harbour".into();
    project.remember_chat(&data, project.selected, 1).unwrap();
    assert_eq!(project.organized_chats(), 1);
    for terminal in [false, true] {
        let mut menu = Picker::commands_for(1, &project);
        if terminal {
            menu.entries.push(Entry::new(
                "Rename terminal…".into(),
                "",
                Command::Terminal(terminal::Command::Rename(1)),
            ));
        }
        for query in ["nam", "name", "pin", "names", "pins"] {
            menu.search(query);
            let deletes = |&i: &usize| {
                matches!(
                    menu.entries[i].command,
                    Command::Chats(chats::Command::ChatOrganization)
                )
            };
            assert!(menu.matches.iter().any(deletes));
            assert_eq!(
                deletes(&menu.matches[0]),
                matches!(query, "names" | "pins"),
                "{query}, terminal {terminal}"
            );
            if query == "name" {
                assert!(matches!(
                    menu.choice(),
                    Some(Command::Chats(chats::Command::Rename))
                ));
            }
        }
    }
}

#[test]
fn a_page_keeps_wrapping_in_settings() {
    let root = project::fixture();
    let mut p = Project::open(&root).unwrap();
    p.select("README.md").unwrap();
    p.dock = Some(Dock::Editor);
    for page in [false, true] {
        let rows = Commands::rows(1, &p, None, true, page);
        assert_eq!(
            rows.entries
                .iter()
                .any(|e| matches!(e.command, Command::Files(files::Command::ToggleWrap))),
            !page
        );
    }
}

#[test]
fn the_layout_waits_for_its_own_verb() {
    let mut menu = Picker::commands(true);
    for search in [
        "win",
        "lay",
        "layout",
        "window",
        "reset",
        "reset window layout",
    ] {
        menu.search(search);
        assert!(
            menu.matches
                .iter()
                .any(|&i| matches!(menu.entries[i].command, Command::ResetLayout))
        );
        assert_eq!(
            matches!(menu.choice(), Some(Command::ResetLayout)),
            search.starts_with("reset"),
            "{search}"
        );
    }
}
