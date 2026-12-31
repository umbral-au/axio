//! What a key is called in a text, taken from the table of shortcuts.
use super::{bindings, hint};

/// The first key that runs `action`, as a guide writes it.
pub fn named(action: &dyn gpui::Action) -> String {
    let names = if cfg!(target_os = "macos") {
        ["⌃", "⌥", "Shift+", "⌘"]
    } else {
        ["Ctrl+", "Alt+", "Shift+", "Super+"]
    };
    spelled(action, names)
}
/// The same key as a screen reader says it.
pub fn said(action: &dyn gpui::Action) -> String {
    let option = hint("Option ", "Alt ");
    spelled(action, ["Control ", option, "Shift ", "Command "])
}
fn spelled(action: &dyn gpui::Action, names: [&str; 4]) -> String {
    let all = bindings();
    let Some(key) = all
        .iter()
        .find(|b| b.action().partial_eq(action))
        .and_then(|b| b.keystrokes().first())
    else {
        return String::new();
    };
    let m = key.modifiers();
    let mut text: String = [m.control, m.alt, m.shift, m.platform]
        .into_iter()
        .zip(names)
        .filter_map(|(held, name)| held.then_some(name))
        .collect();
    text.push_str(match key.key() {
        "enter" => hint("Return", "Enter"),
        other => other,
    });
    text
}

#[cfg(test)]
mod tests {
    use super::super::tests::{action, bound};
    use super::*;
    use crate::AskAgent;
    use crate::prompt::send_key::{NewLine, SendMessage};

    /// Every other text keeps its Return, and the other key sends in both settings.
    #[test]
    fn return_sends_only_from_a_message_box_that_is_set_to_it() {
        for (key, name) in [
            ("enter", "SendMessage"),
            ("shift-enter", "NewLine"),
            ("alt-enter", "NewLine"),
        ] {
            for place in ["AgentComposer", "Prompt", "AgentComposer Holding"] {
                let sends = format!("{place} ReturnSends");
                assert_eq!(bound(key, &["Axio", &sends]), action(name), "{key} {place}");
                assert_eq!(bound(key, &["Axio", place]), None, "{key} {place}");
            }
            for place in ["FileEditor", "PullRequest", "Terminal TerminalGrid", "Page"] {
                assert_eq!(bound(key, &["Axio", place]), None, "{key} {place}");
            }
        }
        for place in ["Picker", "Picker DraftPicker"] {
            assert_eq!(bound("enter", &["Axio", place]), action("PickSelected"));
        }
        for place in ["AgentComposer", "AgentComposer ReturnSends"] {
            assert_eq!(bound("cmd-enter", &["Axio", place]), action("AskAgent"));
        }
    }

    #[test]
    fn the_names_of_keys_come_from_the_table() {
        for (found, mac, other) in [
            (named(&SendMessage), "Return", "Enter"),
            (named(&NewLine), "Shift+Return", "Shift+Enter"),
            (named(&AskAgent), "⌘Return", "Ctrl+Enter"),
            (said(&SendMessage), "Return", "Enter"),
            (said(&AskAgent), "Command Return", "Control Enter"),
        ] {
            assert_eq!(found, hint(mac, other));
        }
    }

    #[test]
    fn return_follows_a_link_only_in_the_conversation() {
        assert_eq!(
            bound("enter", &["Axio", "Transcript"]),
            action("ActivateLink")
        );
        assert_eq!(bound("enter", &["Axio"]), None);
        assert_eq!(bound("tab", &["Axio", "Transcript"]), action("FocusNext"));
    }
}
