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
    let notice = "Codex warns: [Allow](axio:access)";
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
        turn.says(json!({"type":"agent.notice","text":format!("Codex warns: Rule {n}")}));
    }
    turn.says(json!({"type":"agent.notice","text":"Other notice"}));
    let more = "Codex sent more warnings.";
    turn.says(json!({"type":"agent.notice","text":more}));
    turn.says(json!({"type":"agent.notice","text":more}));
    let shown = turn.shown();
    assert!(shown.contains("Codex warns: Rule 20"));
    assert!(!shown.contains("Other notice"));
    assert_eq!(shown.matches(more).count(), 1);
    assert!(turn.answer().text.is_empty());
}
