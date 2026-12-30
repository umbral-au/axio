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
