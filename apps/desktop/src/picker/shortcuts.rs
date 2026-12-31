//! A read-only view of the bindings installed by this build.
use super::*;
use list::Fill;
use std::borrow::Cow;

pub(super) struct Shortcuts;

impl List for Shortcuts {
    fn title(&self, _: &Axio) -> Cow<'static, str> {
        "Keyboard shortcuts".into()
    }

    fn field(&self) -> (i32, &'static str) {
        (18, "Search keyboard shortcuts")
    }

    fn nothing(&self, _: &Rows, _: &Axio) -> &'static str {
        "Try a shorter search or clear the field."
    }

    fn fill(&self) -> Option<Fill> {
        Some(|app, _, _| {
            let typed = app.field.text();
            if let Some((_, rows)) = app.picker.as_mut().and_then(|p| p.shown_mut::<Self>()) {
                sift(rows, &typed);
            }
        })
    }

    fn choice(&self, _: &Rows) -> Option<Command> {
        None
    }

    fn returns(&self) -> Option<&'static str> {
        None
    }
}

/// Keeps every shortcut with this title or, if there is none, those that have
/// every word.
fn sift(rows: &mut Rows, typed: &str) {
    let words = typed.trim().to_lowercase();
    if rows.query.as_ref() == Some(&words) {
        return;
    }
    let titled = |entry: &Entry| {
        entry
            .label
            .split_once(" · ")
            .is_some_and(|(title, _)| title.eq_ignore_ascii_case(&words))
    };
    let exact = rows.entries.iter().any(titled);
    let fits = |entry: &Entry| {
        if exact {
            titled(entry)
        } else {
            words
                .split_whitespace()
                .all(|word| entry.searchable.contains(word))
        }
    };
    let matches: Vec<_> = (0..rows.entries.len())
        .filter(|&i| fits(&rows.entries[i]))
        .collect();
    let total = matches.len();
    rows.show(words, matches, total);
}

fn title(name: &str) -> String {
    if let Some(title) = areas::title(name) {
        return title.into();
    }
    match name {
        "Open" => "Open project",
        "NextReview" => "Next chat that needs you",
        "NextUnread" => "Next unread reply",
        "AddOutput" => "Add terminal selection to draft",
        "OpenOutput" => "Open selected terminal location",
        "InsertPath" => "Insert file path",
        "CopyTo" => "Save copy",
        "SaveAll" => "Save all files",
        "MoveFile" => "Rename or move file",
        "Sidebar" => "Toggle sidebar",
        "Narrower" => "Narrow sidebar",
        "Wider" => "Widen sidebar",
        "Draft" | "FocusChat" => "Focus prompt",
        "Close" => "Close pane",
        "Review" => "Review edits",
        "Reload" => "Reload from disk",
        "AskAgent" => "Send prompt for review",
        "StopAgent" => "Stop turn",
        "DemoDictate" => "Start or finish dictation",
        "HoldDictate" => "Hold to dictate",
        "DemoQuestion" => "Hold to ask",
        "CancelVoice" => "Cancel voice input",
        "DemoStatus" => "Ask with text",
        "PickSelected" => "Open selected result",
        "PickPageUp" => "Previous page of results",
        "PickPageDown" => "Next page of results",
        "PrioritizeFollowUp" => "Move to front of queue",
        "RemoveFollowUp" => "Remove queued follow-up…",
        "ActivityList" => "Activity",
        "FindChat" => "Search chats",
        "DefaultText" => "Actual size (100%)",
        "LocationBack" => "Go back in editor",
        "LocationForward" => "Go forward in editor",
        _ => {
            let mut words = String::new();
            for c in name.chars() {
                if c.is_uppercase() && !words.is_empty() {
                    words.push(' ');
                    words.push(c.to_ascii_lowercase());
                } else {
                    words.push(c);
                }
            }
            return words;
        }
    }
    .into()
}

fn scope(context: &str) -> &str {
    if let Some(title) = areas::title(context) {
        return title;
    }
    match context {
        "" | "Axio" => "Window",
        "!Terminal" | "!TerminalGrid" => "Outside terminal",
        "!Terminal && !Picker" => "Outside terminal or picker",
        "!Terminal && !FileEditor && !Picker && !Decision" => "Outside terminal, editor or picker",
        "!Picker" => "Outside picker",
        "Picker && !DraftPicker && !ProjectReplace" => "Openable picker results",
        "TerminalGrid" => "Terminal",
        "ProjectFiles" => "Files list",
        "TerminalReader" => "Terminal reader",
        "TerminalGrid || TerminalReader || TerminalFind" => "Terminal or output search",
        "FileEditor || FileReview" => "Editor or review",
        "FileEditor" => "File editor",
        "AgentComposer" => "Project prompt",
        "AgentComposer || FileEditor" => "Project prompt or file editor",
        "Page" => "Page in place of the chat",
        "FollowUps" => "Follow-up picker",
        "ChatField" | "ChatControls" => "Chat field",
        "PullRequest" => "Pull request",
        "AnswerField" => "Reply field",
        "!Picker && !AnswerField" => "Outside lists and reply fields",
        "VoicePrompt" => "Voice prompt",
        "Holding" => "While holding to speak",
        "SpaceKey" => "Prompt",
        prompt::send_key::CONTEXT => "Message box",
        "VoicePrompt && AgentDraft && !Holding" => "Idle agent draft",
        _ => context,
    }
}

impl Shortcuts {
    /// `sends` is whether Return sends from the message box.
    pub(super) fn rows(sends: bool) -> Rows {
        let mut rows = Rows::default();
        for binding in keys::bindings() {
            // It only keeps the dictation key's repeats out of the draft.
            if binding.action().as_any().is::<HeldSpace>() {
                continue;
            }
            let name = binding.action().name();
            let name = title(name.rsplit("::").next().unwrap_or(name));
            let context = binding
                .predicate()
                .map(|p| p.to_string())
                .unwrap_or_default();
            if context == prompt::send_key::CONTEXT && !sends {
                continue;
            }
            let (labels, raw): (Vec<_>, Vec<_>) =
                binding.keystrokes().iter().map(keys::stroke).unzip();
            let mut entry = Entry::new(
                format!("{name} · {}", scope(&context)),
                "",
                Command::Shortcuts,
            );
            entry.hint = labels.join(" ");
            entry.searchable =
                format!("{} {} {}", entry.label, entry.hint, raw.join(" ")).to_lowercase();
            entry.searchable.push_str(match name.as_str() {
                "Activity" => " agent activity",
                "Search chats" => " find chat search chats and prompts",
                "Actual size (100%)" => " actual text size",
                _ => "",
            });
            rows.entries.push(entry);
        }
        rows.entries.sort_by(|a, b| a.label.cmp(&b.label));
        rows
    }
}

#[test]
fn shortcuts_cover_the_keymap_and_never_execute_a_match() {
    // The keys of the message box are listed only while they do that.
    assert_eq!(
        Shortcuts::rows(false).entries.len() + 3,
        Shortcuts::rows(true).entries.len()
    );
    let mut list = Shortcuts::rows(true);
    sift(&mut list, "");
    // The repeats of the dictation key are nothing to press.
    assert_eq!(list.matches.len(), keys::bindings().len() - 1);
    for entry in &list.entries {
        assert!(!entry.label.contains("SpaceDown"));
        assert!(!entry.hint.is_empty());
        assert!(!entry.label.contains("::"));
    }
    sift(&mut list, "save all");
    assert_eq!(list.total, 1);
    assert!(Shortcuts.choice(&list).is_none());
    let save = &list.entries[list.matches[0]];
    assert_eq!(save.hint, keys::hint("⌥⌘S", "Ctrl+Alt+S"));
    for query in [
        keys::hint("cmd-alt-s", "ctrl-alt-s"),
        keys::hint("⌥⌘s", "Ctrl+Alt+S"),
        "terminal find",
        "picker enter",
        "minus",
    ] {
        sift(&mut list, query);
        assert!(list.total > 0, "{query}");
        assert!(Shortcuts.choice(&list).is_none());
    }
    sift(&mut list, "impossible shortcut");
    assert!(list.matches.is_empty());
}

#[test]
fn shortcut_scopes_are_names_a_reader_knows() {
    let rows = Shortcuts::rows(true);
    let internal: std::collections::BTreeSet<_> = rows
        .entries
        .iter()
        .map(|e| e.label.split_once(" · ").unwrap().1)
        .filter(|scope| {
            scope.contains(['!', '&', '|'])
                || scope
                    .as_bytes()
                    .windows(2)
                    .any(|pair| pair[0].is_ascii_lowercase() && pair[1].is_ascii_uppercase())
        })
        .collect();
    assert!(internal.is_empty(), "{internal:?}");
    assert!(
        rows.entries
            .iter()
            .any(|e| e.label == "Cancel field · Pull request")
    );
}
