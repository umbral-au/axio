use super::*;

#[test]
fn commands_visit_settings_without_running_the_selected_action() {
    let mut commands = picker::Picker::commands(true);
    let mut section = Section::new("General");
    section.reset();
    commands.rows.link_settings(vec![section]);
    commands.search("Reset window layout");
    assert!(matches!(commands.choice(), Some(Command::ResetLayout)));
    commands.search("Reset settings…");
    assert!(
        matches!(commands.choice(), Some(Command::Settings(settings::Command::Visit(name))) if name == "Reset settings…")
    );
}

#[test]
fn each_provider_has_one_key_and_the_same_dialog_command() {
    let mut section = Section::new("Sign-in and keys");
    section.accounts(None);
    assert_eq!(section.rows.len(), api_key::PROVIDERS.len() + 1);
    assert!(matches!(
        section.rows[0].command,
        Command::Settings(settings::Command::SignIn)
    ));
    assert_eq!(section.rows[0].value, "Check…");
    for provider in api_key::PROVIDERS {
        let mut keys = section.rows.iter().filter(|row| {
            matches!(
                row.command, Command::Settings(settings::Command::ApiKey(p)) if p.id == provider.id
            )
        });
        let key = keys.next().unwrap();
        assert_eq!(key.label, format!("{} key…", provider.name));
        assert_eq!(key.value, "Check…");
        assert!(keys.next().is_none());
    }
}

#[test]
fn chat_settings_show_the_chats_own_choices_and_match_across_sections() {
    let mut agent = agent::Agent::default();
    agent.choice.model = Some("openai:coast".into());
    agent.choice.reasoning = Some("high");
    agent.access = Some(agent::Mode::Review);
    agent.set_web_search(true);
    let mut section = Section::new("Chat");
    section.chat(&agent, false);
    let values: Vec<_> = section.rows.iter().map(|r| r.value.as_str()).collect();
    assert_eq!(values, ["openai:coast", "high", "Review actions", "On"]);
    assert!(section.rows.iter().all(|r| !r.note.is_empty()));
    let hits = section.results("Look", "  WEB   chat ");
    assert_eq!(hits.len(), 1);
    assert!(matches!(
        hits[0].command,
        Command::Turns(turns::Command::WebSearch)
    ));
    assert!(section.results("Look", "").is_empty());
    assert_eq!(section.results("Chat", "").len(), section.rows.len());
    agent.access = Some(agent::Mode::Alone);
    let mut limited = Section::new("Chat");
    limited.chat(&agent, true);
    assert_eq!(limited.rows.len(), 1);
    assert_eq!(limited.rows[0].value, "Work without asking");
}

#[test]
fn settings_name_the_selected_agent_without_offering_axios_reasoning() {
    agents::tests::OFFERED.set(true);
    let rows = |agent: &agent::Agent| {
        let mut section = Section::new("Chat");
        section.chat(agent, false);
        section
            .rows
            .into_iter()
            .filter(|row| matches!(row.command, Command::Models(_)))
            .map(|row| (row.label, row.value))
            .collect::<Vec<_>>()
    };
    let mut agent = agent::Agent::default();
    agent.choice.model = Some("openai:reef".into());
    assert_eq!(
        rows(&agent),
        [
            ("Chat model…".into(), "openai:reef".into()),
            ("Chat reasoning…".into(), "Default".into()),
        ]
    );
    agent.choice.agent = Some(agents::Other {
        id: "claude".into(),
        name: "Claude Code".into(),
    });
    assert_eq!(rows(&agent), [("Chat model…".into(), "Claude Code".into())]);
}

#[test]
fn resetting_asks_first() {
    let mut general = Section::new("General");
    general.reset();
    let [reset] = general.rows.as_slice() else {
        panic!("expected one row");
    };
    assert_eq!(reset.label, "Reset settings…");
    assert!(matches!(
        reset.command,
        Command::Settings(settings::Command::Reset)
    ));
}

/// The key has one name on a Mac and another one elsewhere, and a search looks
/// at every word of a row.
#[test]
fn a_search_for_the_key_that_sends_finds_only_its_own_row() {
    for key in ["Return key", "Enter key"] {
        let [mut chat, mut look, mut accounts, mut general] =
            ["Chat", "Look", "Sign-in and keys", "General"].map(Section::new);
        chat.chat(&agent::Agent::default(), false);
        look.text_size(100);
        accounts.accounts(None);
        general.add(key, "", "", Command::Settings(settings::Command::ReturnKey));
        general.reset();
        let sections = [chat, look, accounts, general];
        let found = sections.iter().flat_map(|s| s.results("", key));
        let labels: Vec<_> = found.map(|row| row.label.as_str()).collect();
        assert_eq!(labels, [key]);
    }
}

#[test]
fn the_access_row_still_opens_the_question_even_in_a_scripted_chat() {
    for scripted in [false, true] {
        let mut section = Section::new("Chat");
        section.chat(&agent::Agent::default(), scripted);
        let matches = section.results("", "what this chat may do");
        assert_eq!(matches.len(), 1);
        assert!(matches!(
            matches[0].command,
            Command::Turns(turns::Command::Access)
        ));
        assert_eq!(matches[0].value, "Asks when you send");
    }
}

#[test]
fn zoom_limits_keep_both_rows_in_place_and_explain_the_limit() {
    for (size, blocked) in [(85, "Smaller text"), (150, "Larger text")] {
        let mut section = Section::new("Look");
        section.text_size(size);
        let rows = &section.rows;
        assert_eq!(
            rows.iter().map(|r| r.label.as_str()).collect::<Vec<_>>(),
            ["Larger text", "Smaller text", "Actual size (100%)"]
        );
        for row in rows {
            assert_eq!(row.value, format!("{size}%"));
            assert_eq!(row.spoken().contains("limit"), row.label == blocked);
            assert_eq!(row.enabled, row.label != blocked);
        }
        let mut commands = picker::Picker::commands(true);
        commands.rows.link_settings(vec![section]);
        commands.search(blocked);
        assert!(matches!(
            commands.choice(),
            Some(Command::LargerText | Command::SmallerText)
        ));
    }
}

#[test]
fn commands_act_directly_on_the_view_and_open_lists_and_questions() {
    let root = project::fixture();
    let mut project = Project::open(&root).unwrap();
    project.select("README.md").unwrap();
    project.dock = Some(Dock::Editor);
    project.organization_unavailable = true;
    let mut commands = picker::Picker::commands_for(1, &project);
    let mut section = Section::new("Look");
    section.add("Widen sidebar", "", "", Command::Wider);
    section.add("Narrow sidebar", "", "", Command::Narrower);
    section.add("Hide sidebar", "", "", Command::Sidebar);
    let set_up = Command::Worktrees(worktrees::Command::SetUp);
    section.add("Set up new worktrees…", "", "", set_up.clone());
    commands.rows.link_settings(vec![section]);
    for (label, action) in [
        ("Larger text", Command::LargerText),
        ("Smaller text", Command::SmallerText),
        ("Actual size (100%)", Command::DefaultText),
        ("Toggle sidebar", Command::Sidebar),
        ("Hide sidebar", Command::Sidebar),
        ("Widen sidebar", Command::Wider),
        ("Narrow sidebar", Command::Narrower),
        ("Keyboard shortcuts…", Command::Shortcuts),
        (
            "Toggle line wrapping",
            Command::Files(files::Command::ToggleWrap),
        ),
        ("Set up new worktrees…", set_up),
        (
            "Draft recovery…",
            Command::Prompt(prompt::Command::DraftRecovery),
        ),
        (
            "Names and pins…",
            Command::Chats(chats::Command::ChatOrganization),
        ),
        (
            "Delete names and pins…",
            Command::Chats(chats::Command::ChatOrganization),
        ),
        (
            "Follow-up recovery…",
            Command::Prompt(prompt::Command::FollowUpRecovery),
        ),
    ] {
        commands.search(label);
        assert_eq!(
            tables::labels::label(&commands.choice().unwrap()),
            tables::labels::label(&action),
            "{label}"
        );
    }
}

#[test]
fn a_search_finds_a_row_by_each_name_that_it_can_have() {
    for (names, command) in [
        (["Hide sidebar", "Show sidebar"], Command::Sidebar),
        (
            ["Remember this project…", "Update recent project…"],
            Command::Chats(chats::Command::RememberProject(1)),
        ),
    ] {
        for label in names {
            let mut section = Section::new("Any");
            section.add(label, "", "", command.clone());
            for query in names {
                let query = query.trim_end_matches('…');
                assert_eq!(section.results("", query).len(), 1, "{query} for {label}");
            }
        }
    }
}

#[test]
fn renamed_settings_do_not_add_a_second_way_to_run_a_command() {
    let root = project::fixture();
    let mut project = Project::open(&root).unwrap();
    project.select("README.md").unwrap();
    project.dock = Some(Dock::Editor);
    let mut menu = picker::Picker::commands_for(1, &project);
    let mut section = Section::new("Look");
    for (label, cmd) in [
        ("Text size", Command::DefaultText),
        ("Sidebar", Command::Sidebar),
        ("Sidebar width", Command::Wider),
        ("Keyboard help", Command::Shortcuts),
        (
            "Editor wrapping",
            Command::Files(files::Command::ToggleWrap),
        ),
        (
            "Remember drafts",
            Command::Prompt(prompt::Command::DraftRecovery),
        ),
    ] {
        section.add(label, "", "", cmd);
    }
    let before = menu.entries.len();
    menu.rows.link_settings(vec![section]);
    assert_eq!(menu.entries.len(), before);
}

#[test]
fn wrapping_visits_look_only_when_the_editor_is_unavailable() {
    let root = project::fixture();
    let mut project = Project::open(&root).unwrap();
    for editor in [false, true] {
        if editor {
            project.select("README.md").unwrap();
            project.dock = Some(Dock::Editor);
        }
        let mut menu = picker::Picker::commands_for(1, &project);
        let mut section = Section::new("Look");
        section.add(
            "Wrap editor lines",
            "",
            "",
            Command::Files(files::Command::ToggleWrap),
        );
        menu.rows.link_settings(vec![section]);
        for query in ["wrap editor lines", "toggle line wrapping", "word wrap"] {
            menu.search(query);
            assert_eq!(
                menu.entries
                    .iter()
                    .filter(|e| e.label == "Wrap editor lines")
                    .count(),
                1
            );
            if editor {
                assert!(matches!(
                    menu.choice(),
                    Some(Command::Files(files::Command::ToggleWrap))
                ));
            } else {
                assert!(
                    matches!(menu.choice(), Some(Command::Settings(settings::Command::Visit(s))) if s == "Wrap editor lines")
                );
            }
        }
    }
}
