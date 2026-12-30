//! A read-only view of the bindings installed by this build.
use super::*;

fn title(name: &str) -> String {
    match name {
        "Open" => "Open project",
        "NextReview" => "Next chat that needs you",
        "NextUnread" => "Next unread reply",
        "NextResult" => "Next project search result",
        "PreviousResult" => "Previous project search result",
        "ShowReplace" => "Find and replace",
        "PreviewProjectReplace" => "Preview replacements",
        "ApplyProjectReplace" => "Review selected edits",
        "ShowFind" => "Find",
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
        "ActivityList" => "Agent activity",
        "DefaultText" => "Actual text size",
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
    match context {
        "" | "Axio" => "Window",
        "!Terminal" | "!TerminalGrid" => "Outside terminal",
        "!Terminal && !Picker" => "Outside terminal or picker",
        "!Terminal && !FileEditor && !Picker" => "Outside terminal, editor or picker",
        "!Picker" => "Outside picker",
        "Picker && !DraftPicker && !ProjectReplace" => "Openable picker results",
        "ProjectFind" => "Find in project",
        "ProjectReplace" => "Project replacement preview",
        "TerminalGrid" => "Terminal",
        "ProjectFiles" => "Files list",
        "TerminalReader" => "Terminal reader",
        "TerminalGrid || TerminalReader || TerminalFind" => "Terminal or output search",
        "FileEditor || FindBar || ReplaceBar" => "Editor, find or replace",
        "FileEditor || FileReview" => "Editor or review",
        "FileEditor" => "File editor",
        "FindBar" => "Find bar",
        "DocumentFind || ProjectFind" => "Find in file, review or project",
        "FindBar || DocumentFind" => "Find in document",
        "ReplaceBar" => "Replace bar",
        "Page" => "Page in place of the chat",
        "FollowUps" => "Follow-up picker",
        "ChatField" => "Chat field",
        "VoicePrompt" => "Voice prompt",
        "AgentComposer" => "Project prompt",
        "Holding" => "While holding to speak",
        "SpaceKey" => "Prompt",
        "VoicePrompt && AgentDraft && !Holding" => "Idle agent draft",
        _ => context,
    }
}

fn stroke(key: &gpui::KeybindingKeystroke) -> (String, String) {
    let m = key.modifiers();
    let mut raw = if m.platform {
        String::from("cmd-")
    } else {
        String::new()
    };
    let mut label = String::new();
    for (active, name, mac, pc) in [
        (m.control, "ctrl-", "⌃", "Ctrl+"),
        (m.alt, "alt-", "⌥", "Alt+"),
        (m.shift, "shift-", "⇧", "Shift+"),
        (m.platform, "", "⌘", "Super+"),
    ] {
        if active {
            raw.push_str(name);
            label.push_str(keys::hint(mac, pc));
        }
    }
    let key = key.key();
    raw.push_str(key);
    if matches!(key, "pageup" | "pagedown") {
        label.push_str(if key == "pageup" {
            "Page Up"
        } else {
            "Page Down"
        });
        return (label, raw);
    }
    if key == "-" {
        raw.push_str(" minus");
    }
    let mut letters = key.chars();
    if let Some(first) = letters.next() {
        label.push(first.to_ascii_uppercase());
        label.push_str(letters.as_str());
    }
    (label, raw)
}

impl Picker {
    pub(super) fn shortcuts() -> Self {
        let mut picker = Self {
            shortcuts: true,
            ..Default::default()
        };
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
            let (labels, raw): (Vec<_>, Vec<_>) = binding.keystrokes().iter().map(stroke).unzip();
            let mut entry = Entry::new(
                format!("{name} · {}", scope(&context)),
                "",
                Command::Shortcuts,
            );
            entry.hint = labels.join(" ");
            entry.searchable =
                format!("{} {} {}", entry.label, entry.hint, raw.join(" ")).to_lowercase();
            picker.entries.push(entry);
        }
        picker.entries.sort_by(|a, b| a.label.cmp(&b.label));
        picker.search("");
        picker
    }
}
