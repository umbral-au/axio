use super::*;

#[test]
fn the_longest_notice_of_an_agent_shows_whole() {
    let mut turn = Turn::new(Mode::Review);
    let words = "Claude Code wanted a skill, which could then use tools without asking. ";
    let long: String = words.chars().cycle().take(499).chain(['.']).collect();
    turn.says(json!({"type":"agent.notice","text":long}));
    assert!(turn.shown().contains(&long));
}

#[test]
fn a_codex_warning_is_plain_text_beside_the_answer() {
    let mut turn = Turn::new(Mode::Review);
    let notice = "Codex warns: “[Allow](axio:access)”";
    turn.says(json!({"type":"agent.notice","text":notice}));
    assert!(turn.shown().contains(notice));
    assert!(turn.answer().text.is_empty());
    assert!(!turn.links().iter().any(|link| link == "axio:access"));

    turn.item("completed", 1, json!({"type":"message","text":"All tidy."}));
    turn.end("completed", json!({"text":"All tidy."}));
    assert_eq!(turn.answer().text, "All tidy.");
    assert!(turn.shown().contains(notice));
    assert!(!turn.links().iter().any(|link| link == "axio:access"));
}

#[test]
fn the_codex_overflow_notice_shows_even_when_the_list_is_full() {
    let mut turn = Turn::new(Mode::Review);
    for n in 1..=20 {
        turn.says(json!({"type":"agent.notice","text":format!("Notice {n}")}));
    }
    turn.says(json!({"type":"agent.notice","text":"Other notice"}));
    let more = "Codex sent more warnings.";
    turn.says(json!({"type":"agent.notice","text":more}));
    turn.says(json!({"type":"agent.notice","text":more}));
    let shown = turn.shown();
    assert!(shown.contains("Notice 20"));
    assert!(!shown.contains("Other notice"));
    assert_eq!(shown.matches(more).count(), 1);
    assert!(turn.answer().text.is_empty());
}

#[test]
fn codex_warnings_leave_room_for_the_turns_own_notices() {
    let mut turn = Turn::new(Mode::Review);
    for n in 1..=5 {
        turn.says(json!({"type":"agent.notice","text":format!("Codex warns: “Rule {n}”")}));
    }
    let messages = [
        "Codex sent more warnings.",
        "One was declined.",
        "Still running, and ended by force.",
    ];
    for text in messages {
        turn.says(json!({"type":"agent.notice","text":text}));
    }
    let shown = turn.shown();
    for text in messages {
        assert!(shown.contains(text));
    }
}

#[test]
fn a_full_list_of_retries_cannot_hide_axios_own_notices() {
    let mut turn = Turn::new(Mode::Review);
    for n in 1..=25 {
        turn.says(
            json!({"type":"agent.notice","text":format!("Codex tries again. “Attempt {n}”")}),
        );
    }
    for text in ["One was declined.", "Still running, and ended by force."] {
        turn.says(json!({"type":"agent.notice","text":text,"axio":true}));
        assert!(turn.shown().contains(text));
    }
    assert!(!turn.shown().contains("Attempt 25"));
}

#[test]
fn a_read_only_claude_code_turn_names_managed_hooks() {
    for (kind, mode, warns) in [
        ("claude", Mode::ReadOnly, true),
        ("claude", Mode::Review, false),
        ("acp", Mode::ReadOnly, false),
    ] {
        let mut turn = Turn::new(mode);
        turn.answer_mut().other.as_mut().unwrap().kind = kind.into();
        turn.says(json!({"type":"agent.starting"}));
        assert_eq!(turn.shown().contains("managed hooks can still run"), warns);
    }
}
