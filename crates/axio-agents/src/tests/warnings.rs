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
    let words = format!("\u{1b}[2J\nA\u{202e}B {}\nsecond", "x".repeat(300));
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
            "Codex warns: Unknown model",
            "Codex warns: No log",
            "Codex warns: Old rule"
        ]
    );
    let last = &notices[3];
    assert!(last.starts_with("Codex warns: AB x") && last.ends_with("x…"));
    assert_eq!(last.chars().count(), TITLE_LIMIT);
    assert!(script.sent().is_empty());
    assert!(!script.closing);
}

/// One that never ends would push the turn out of sight.
#[test]
fn a_turn_shows_no_more_than_twenty_different_warnings() {
    let mut script = Script::new(Agent::Codex, setup(Access::Review));
    for n in 0..30 {
        let words = format!("Rule {n}");
        script.hear(json!({"method":"warning","params":{"message":words}}));
    }
    let shown = script.take();
    assert_eq!(shown.len(), 20);
    assert!(matches!(&shown[19], Event::Notice(said) if said.unfiltered().ends_with("Rule 19")));
}
