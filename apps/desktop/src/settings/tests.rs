use super::*;

#[test]
fn commands_visit_settings_without_running_the_selected_action() {
    let mut commands = picker::Picker::commands(true);
    for name in [
        "Set up new worktrees",
        "Larger text",
        "Reset window layout",
        "Keyboard shortcuts",
    ] {
        commands.search(name);
        assert!(
            matches!(commands.choice(), Some(Command::Settings(_))),
            "{name} should go to its setting"
        );
    }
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
    for provider in api_key::PROVIDERS {
        let mut keys = section.rows.iter().filter(|row| {
            matches!(
                row.command, Command::Settings(settings::Command::ApiKey(p)) if p.id == provider.id
            )
        });
        let key = keys.next().unwrap();
        assert_eq!(key.label, format!("{} key…", provider.name));
        assert_eq!(key.value, "Not checked");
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
fn saving_and_clearing_keep_their_own_commands() {
    let mut general = Section::new("General");
    general.preferences();
    let [save, clear] = general.rows.as_slice() else {
        panic!("expected one save and one clear action");
    };
    assert!(save.label.starts_with("Save window, editor and "));
    assert!(matches!(
        save.command,
        Command::Settings(settings::Command::SavePreferences)
    ));
    assert_eq!(clear.label, "Clear saved preferences");
    assert!(matches!(
        clear.command,
        Command::Settings(settings::Command::ClearPreferences)
    ));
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
fn zoom_limits_never_leave_a_link_to_a_missing_setting() {
    for (size, missing) in [(85, "Smaller text"), (150, "Larger text")] {
        let mut section = Section::new("Look");
        section.text_size(size);
        assert!(section.rows.iter().all(|row| row.label != missing));
        assert_eq!(section.rows.len(), 2);
        assert!(
            section
                .rows
                .iter()
                .all(|row| row.value == format!("{size}%"))
        );
        let mut commands = picker::Picker::commands(true);
        commands.rows.link_settings(vec![section]);
        assert!(!commands.entries.iter().any(|entry| entry.label == missing));
    }
}
