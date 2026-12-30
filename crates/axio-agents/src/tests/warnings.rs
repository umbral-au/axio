use super::*;

#[test]
fn what_codex_warns_about_is_a_notice() {
    let mut script = Script::new(Agent::Codex, setup(Access::Review));
    script.sent();
    // Some come before Codex names the conversation. Helpers repeat them.
    for (thread, words) in [
        (Some("th"), "Unknown model"),
        (None, "No log"),
        (Some("helper"), "Unknown model"),
        (Some("helper"), "Old rule"),
        (Some("th"), " \u{200b}\n"),
    ] {
        script.hear(json!({"method":"warning","params":{"threadId":thread,"message":words}}));
    }
    script.hear(json!({"method":"warning","params":{}}));
    let words = format!("\u{1b}[2J\nA\u{202e}B {}\nsecond", "x ".repeat(300));
    script.hear(json!({"method":"warning","params":{"message":words}}));
    let notices: Vec<_> = script
        .take()
        .into_iter()
        .map(|event| match event {
            Event::Notice(said) => said.unfiltered().to_owned(),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(notices.len(), 4);
    assert_eq!(
        &notices[..3],
        [
            "Codex warns: “Unknown model”",
            "Codex warns: “No log”",
            "Codex warns: “Old rule”"
        ]
    );
    let last = &notices[3];
    assert!(last.starts_with("Codex warns: “AB x") && last.ends_with("x…”"));
    assert_eq!(last.chars().count(), TITLE_LIMIT);
    assert!(script.sent().is_empty());
    assert!(!script.closing);
}

/// One that never ends would push the turn out of sight.
#[test]
fn a_turn_shows_no_more_than_five_different_warnings() {
    let mut script = Script::new(Agent::Codex, setup(Access::Review));
    for n in 0..5 {
        let words = format!("Rule {n}");
        script.hear(json!({"method":"warning","params":{"message":words}}));
    }
    let shown = script.take();
    assert_eq!(shown.len(), 5);
    assert!(matches!(&shown[4], Event::Notice(said) if said.unfiltered().ends_with("Rule 4”")));
    for words in ["Rule 0", "Rule 4", " "] {
        script.hear(json!({"method":"warning","params":{"message":words}}));
    }
    assert!(script.take().is_empty());
    for n in 5..30 {
        script.hear(json!({"method":"warning","params":{"message":format!("Rule {n}")}}));
    }
    assert_eq!(
        script.take(),
        [Event::Notice(Raw::line("Codex sent more warnings."))]
    );
}

#[test]
fn the_same_warning_can_be_shown_in_a_new_codex_turn() {
    let mut script = codex::working(Access::Review);
    let warning = json!({"method":"warning","params":{"message":"Old rule"}});
    let notice = Event::Notice(Raw::line("Codex warns: “Old rule”"));
    script.hear(warning.clone());
    assert_eq!(script.take(), std::slice::from_ref(&notice));
    script.hear(json!({"method":"turn/completed","params":{"threadId":"th","turn":{"id":"tu","status":"completed"}}}));
    assert_eq!(script.end().cause, Cause::Completed);
    script.send("Again", Access::Review);
    script.hear(warning);
    assert_eq!(script.take(), [notice]);
}

#[test]
fn a_configuration_warning_can_precede_the_conversation() {
    let mut script = Script::new(Agent::Codex, setup(Access::Review));
    script.hear(json!({"method":"configWarning","params":{"summary":"Ignored a rule","details":"details","path":"somewhere"}}));
    assert_eq!(
        script.take(),
        [Event::Notice(Raw::line("Codex warns: “Ignored a rule”"))]
    );
    script.hear(json!({"method":"warning","params":{"message":"Ignored a rule"}}));
    assert!(script.take().is_empty());
}

#[test]
fn even_the_first_word_of_a_warning_is_never_cut_in_two() {
    let mut script = Script::new(Agent::Codex, setup(Access::Review));
    script.hear(json!({"method":"warning","params":{"message":"x".repeat(300)}}));
    assert_eq!(
        script.take(),
        [Event::Notice(Raw::line("Codex warns: “…”"))]
    );
}
