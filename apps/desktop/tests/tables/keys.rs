//! Which action each key runs, in each place that can have the keyboard.
use super::compare::compare;
use crate::keys::bindings;
use gpui::{KeyBinding, KeyContext, Keymap, OperatingSystem};
use std::collections::BTreeSet;

macro_rules! table {
    ($name:literal) => {
        ($name, include_str!($name))
    };
}
// The systems use other keys, and the voice build has a few of its own.
const TABLE: (&str, &str) = match (
    cfg!(target_os = "macos"),
    cfg!(windows),
    cfg!(feature = "voice-local"),
) {
    (true, _, false) => table!("keys-mac.txt"),
    (true, _, true) => table!("keys-mac-voice.txt"),
    (_, true, false) => table!("keys-windows.txt"),
    (_, true, true) => table!("keys-windows-voice.txt"),
    (_, _, false) => table!("keys-linux.txt"),
    (_, _, true) => table!("keys-linux-voice.txt"),
};

const HEAD: &str = "\
# Which action a key runs, by where the keyboard is. The first place names every
# key, each other one only the keys that do something else there. The second
# action in a line runs where nothing takes the first.
";

// The key contexts around the focused element, outermost first and nested as
// the window draws them. The first one is the frame that all others are in.
const PLACES: &[&str] = &[
    "Axio",
    "Axio > AgentComposer",
    "Axio > AgentComposer ReturnSends",
    "Axio > AgentComposer Holding",
    "Axio > AgentComposer SpaceKey",
    "Axio > AgentComposer SpaceKey SpaceDown",
    "Axio > AgentComposer SpaceKey SpaceDown Holding",
    "Axio > Prompt",
    "Axio > Prompt Holding",
    "Axio > Prompt SpaceKey",
    "Axio > Prompt SpaceKey SpaceDown",
    "Axio > Prompt SpaceKey SpaceDown Holding",
    #[cfg(feature = "voice-local")]
    "Axio > VoicePrompt",
    #[cfg(feature = "voice-local")]
    "Axio > VoicePrompt AgentDraft",
    #[cfg(feature = "voice-local")]
    "Axio > VoicePrompt Holding",
    #[cfg(feature = "voice-local")]
    "Axio > VoicePrompt AgentDraft SpaceKey",
    #[cfg(feature = "voice-local")]
    "Axio > VoicePrompt Holding SpaceKey SpaceDown",
    "Axio > ChatControls",
    "Axio > ChatControls > ChatField",
    "Axio > AnswerField",
    "Axio > Transcript",
    "Axio > FileEditor",
    "Axio > FileEditor DocumentFind",
    "Axio > FileReview",
    "Axio > FileReview DocumentFind",
    "Axio > FindControls",
    "Axio > FindControls > FindBar",
    "Axio > FindControls > FindBar TerminalFind",
    "Axio > FindControls DocumentFind",
    "Axio > FindControls DocumentFind > FindBar",
    "Axio > FindControls DocumentFind > ReplaceBar",
    "Axio > ProjectFiles",
    "Axio > PullRequest",
    "Axio > Terminal TerminalGrid",
    "Axio > TerminalReader",
    "Axio > Page",
    "Axio > Page > SettingsSearch",
    "Axio > Picker",
    "Axio > Picker FollowUps",
    "Axio > Picker ProjectFind",
    "Axio > Picker DraftPicker",
    "Axio > Picker ProjectReplace",
    "Axio > Page > Picker",
    // A question is drawn instead of the window, not inside it.
    "Decision",
];

#[test]
fn keys_run_the_actions_in_the_table() {
    compare(TABLE.0, TABLE.1, &table(bindings()));
}

fn table(all: Vec<KeyBinding>) -> String {
    let mut keys: Vec<_> = all.iter().map(|b| (written(b), b.keystrokes())).collect();
    keys.sort_by(|a, b| a.0.cmp(&b.0));
    keys.dedup_by(|a, b| a.0 == b.0);
    let map = Keymap::new(all.clone());
    let actions = |place: &str| -> Vec<String> {
        let stack: Vec<_> = place
            .split(" > ")
            .map(|c| KeyContext::parse(c).unwrap())
            .collect();
        keys.iter()
            .map(|(_, strokes)| {
                let strokes: Vec<_> = strokes.iter().map(|k| k.inner().clone()).collect();
                let (found, _) = map.bindings_for_input(&strokes, &stack);
                let names: Vec<_> = found
                    .iter()
                    .map(|b| b.action().name().trim_start_matches("axio::"))
                    .collect();
                names.join(", ")
            })
            .collect()
    };
    let frame = actions(PLACES[0]);
    let mut out = HEAD.to_owned();
    for place in PLACES {
        out += &format!("\n[{place}]\n");
        for (((key, _), found), usual) in keys.iter().zip(actions(place)).zip(&frame) {
            if *place == PLACES[0] || found != *usual {
                out += &format!(
                    "{key:<20} {}\n",
                    if found.is_empty() { "-" } else { &found }
                );
            }
        }
    }
    out
}

// A place that is missing above would leave its keys out of the table.
#[test]
fn every_place_that_a_key_asks_for_is_in_the_table() {
    let listed: BTreeSet<_> = PLACES.iter().flat_map(|p| words(p)).collect();
    for binding in bindings() {
        if let Some(asked) = binding.predicate() {
            for word in words(&asked.to_string()) {
                assert!(
                    listed.contains(&word),
                    "{} asks for {word}",
                    written(&binding)
                );
            }
        }
    }
}

fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

fn written(binding: &KeyBinding) -> String {
    let os = if cfg!(target_os = "macos") {
        OperatingSystem::Mac
    } else {
        OperatingSystem::Linux
    };
    let strokes: Vec<_> = binding
        .keystrokes()
        .iter()
        .map(|k| k.inner().unparse(os))
        .collect();
    strokes.join(" ")
}
