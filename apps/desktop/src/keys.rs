//! Keyboard shortcuts and the rules for where focus and ⌘W go.

use super::*;
use prompt::send_key::{CONTEXT, NewLine, SendMessage};

mod names;
pub use names::{named, said};

// Tab belongs to the shell and to a file being edited. Everywhere else,
// the prompt included, it moves focus. In a picker it steps through results.
// A question moves the keyboard itself, because a shortcut does not say whether
// its key repeats.
const MOVES_FOCUS: &str = "!Terminal && !FileEditor && !Picker && !Decision";

const HOLDING: &str = "Holding";

macro_rules! shortcut {
    ($key:literal) => {
        shortcut!($key, cfg!(target_os = "macos"), false)
    };
    (terminal $key:literal) => {
        shortcut!($key, cfg!(target_os = "macos"), true)
    };
    ($key:literal,$mac:expr,$grid:expr) => {{
        if $mac {
            concat!("cmd-", $key)
        } else if $grid && matches!($key, "c" | "v" | "f") {
            concat!("ctrl-shift-", $key)
        } else {
            concat!("ctrl-", $key)
        }
    }};
}
pub(crate) use shortcut;

// Windows reports AltGr as Ctrl+Alt, so in the shell these shortcuts would
// take characters that some layouts type, such as ą on AltGr+A.
fn takes_typed_text(key: &str) -> bool {
    key.strip_prefix("ctrl-alt-")
        .is_some_and(|key| key.chars().count() == 1)
}
pub fn bind(key: &'static str, action: impl gpui::Action, context: Option<&str>) -> KeyBinding {
    let context = if !cfg!(target_os = "macos")
        && key.starts_with("ctrl-")
        && (!key.contains("shift") || key == "ctrl-shift-f")
        && (!key.contains("alt") || cfg!(windows) && takes_typed_text(key))
        && context.is_none()
        && key != "ctrl-tab"
    {
        Some("!TerminalGrid")
    } else {
        context
    };
    KeyBinding::new(key, action, context)
}
pub const fn hint(mac: &'static str, pc: &'static str) -> &'static str {
    if cfg!(target_os = "macos") { mac } else { pc }
}
// Leave Ctrl+Shift+U to input methods that use it for Unicode entry.
#[cfg(feature = "voice-local")]
pub const fn question_hint(
    mac: &'static str,
    windows: &'static str,
    linux: &'static str,
) -> &'static str {
    if cfg!(target_os = "linux") {
        linux
    } else {
        hint(mac, windows)
    }
}

pub fn bindings() -> Vec<KeyBinding> {
    let mut all = areas::keys();
    all.extend([
        #[cfg(feature = "voice-local")]
        bind(shortcut!("shift-i"), DemoDictate, Some("VoicePrompt")),
        #[cfg(feature = "voice-local")]
        bind(
            question_hint("cmd-shift-u", "ctrl-shift-u", "ctrl-shift-y"),
            DemoQuestion,
            Some("VoicePrompt"),
        ),
        bind("escape", CancelVoice, Some(HOLDING)),
        // The dictation key is still down while Escape is pressed.
        bind("alt-escape", CancelVoice, Some(HOLDING)),
        bind("ctrl-escape", CancelVoice, Some(HOLDING)),
        bind("ctrl-space", HoldDictate, Some("SpaceKey")),
        // Space can come up after Control. Its repeats must not be typed.
        bind("space", HeldSpace, Some("SpaceKey && SpaceDown")),
        bind(
            shortcut!("shift-j"),
            AddOutput,
            Some("TerminalGrid || TerminalReader || TerminalFind"),
        ),
        bind(
            shortcut!("shift-k"),
            OpenOutput,
            Some("TerminalGrid || TerminalReader || TerminalFind"),
        ),
        bind(
            hint("cmd-ctrl-up", "alt-up"),
            MoveLinesUp,
            Some("FileEditor"),
        ),
        bind(
            hint("cmd-ctrl-down", "alt-down"),
            MoveLinesDown,
            Some("FileEditor"),
        ),
        bind(shortcut!("d"), DuplicateLines, Some("FileEditor")),
        bind(shortcut!("/"), ToggleLineComment, Some("FileEditor")),
        bind(shortcut!("p"), QuickOpen, None),
        bind(shortcut!("shift-m"), InsertPath, Some("AgentComposer")),
        bind(shortcut!("shift-o"), GoToLine, Some("!Terminal && !Picker")),
        bind(
            shortcut!("shift-x"),
            SwitchWorktree,
            Some("!Terminal && !Picker"),
        ),
        bind(shortcut!("r"), GoToSymbol, Some("!Terminal && !Picker")),
        bind(shortcut!("shift-p"), Commands, None),
        bind(shortcut!(","), Settings, None),
        bind(shortcut!("="), LargerText, Some("Axio")),
        bind(shortcut!("shift-="), LargerText, Some("Axio")),
        bind(shortcut!("+"), LargerText, Some("Axio")),
        bind(shortcut!("-"), SmallerText, Some("Axio")),
        bind(shortcut!("0"), DefaultText, Some("Axio")),
        bind(shortcut!("alt-n"), NewFile, None),
        bind("f2", MoveFile, Some("ProjectFiles")),
        bind(
            hint("cmd-backspace", "delete"),
            DeleteFile,
            Some("ProjectFiles"),
        ),
        bind(shortcut!("alt-a"), NextReview, None),
        bind(shortcut!("alt-u"), NextUnread, None),
        bind("up", PickPrevious, Some("Picker")),
        bind("down", PickNext, Some("Picker")),
        bind("pageup", PickPageUp, Some("Picker")),
        bind("pagedown", PickPageDown, Some("Picker")),
        bind("shift-enter", PrioritizeFollowUp, Some("FollowUps")),
        bind(
            hint("cmd-shift-backspace", "ctrl-shift-delete"),
            RemoveFollowUp,
            Some("FollowUps"),
        ),
        bind("enter", PickSelected, Some("Picker")),
        bind(
            shortcut!("enter"),
            PickSelected,
            Some("Picker && !DraftPicker && !ProjectReplace"),
        ),
        bind("tab", PickNext, Some("Picker")),
        bind("shift-tab", PickPrevious, Some("Picker")),
        bind("escape", CancelField, Some("Picker")),
        bind(shortcut!("o"), Open, None),
        bind(shortcut!("k"), FindChat, None),
        bind(shortcut!("n"), StartChat, None),
        bind(shortcut!("l"), FocusChat, None),
        bind(shortcut!("shift-l"), JumpLatest, None),
        bind("enter", SubmitField, Some("ChatField")),
        bind("enter", NextQuestion, Some("AnswerField")),
        bind(shortcut!("shift-e"), FocusFile, None),
        bind(shortcut!("1"), ShowFiles, None),
        bind(shortcut!("2"), ShowChanges, None),
        bind("escape", CancelField, Some("ChatField")),
        bind("escape", CancelField, Some("PullRequest")),
        #[cfg(feature = "voice-local")]
        bind(shortcut!("enter"), AskAgent, Some("PullRequest")),
        bind("escape", Close, Some("Page")),
        bind(shortcut!("j"), ShowTerminal, None),
        bind(shortcut!("alt-up"), TallerTerminal, None),
        bind(shortcut!("alt-down"), ShorterTerminal, None),
        #[cfg(not(feature = "voice-local"))]
        // Whoever writes an answer to an agent doesn't mean the message box.
        bind(
            shortcut!("enter"),
            AskAgent,
            Some("!Picker && !AnswerField"),
        ),
        #[cfg(feature = "voice-local")]
        bind(shortcut!("enter"), AskAgent, Some("ChatField")),
        #[cfg(feature = "voice-local")]
        bind(shortcut!("enter"), AskAgent, Some("AgentComposer")),
        #[cfg(feature = "voice-local")]
        bind(
            shortcut!("enter"),
            AskAgent,
            Some("VoicePrompt && AgentDraft && !Holding"),
        ),
        #[cfg(feature = "voice-local")]
        bind(shortcut!("shift-enter"), DemoStatus, Some("VoicePrompt")),
        bind(shortcut!("."), StopAgent, None),
        bind(shortcut!("shift-r"), Reload, None),
        bind(shortcut!("s"), Save, None),
        bind(shortcut!("alt-s"), SaveAll, None),
        bind(shortcut!("shift-s"), CopyTo, None),
        bind(shortcut!("shift-a"), ActivityList, None),
        bind(
            hint("cmd-[", "alt-left"),
            LocationBack,
            Some("!Terminal && !Picker"),
        ),
        bind(
            hint("cmd-]", "alt-right"),
            LocationForward,
            Some("!Terminal && !Picker"),
        ),
        bind(shortcut!("shift-]"), NextFile, None),
        bind(shortcut!("shift-["), PreviousFile, None),
        bind(shortcut!("alt-w"), CloseFile, None),
        bind(shortcut!("shift-t"), ReopenFile, None),
        bind(shortcut!("shift-d"), Review, None),
        bind(shortcut!("b"), Sidebar, None),
        bind(shortcut!("alt-left"), Narrower, None),
        bind(shortcut!("alt-right"), Wider, None),
        bind(shortcut!("w"), Close, None),
        bind(shortcut!("shift-w"), CloseWindow, None),
        bind("tab", FocusNext, Some(MOVES_FOCUS)),
        bind("shift-tab", FocusPrevious, Some(MOVES_FOCUS)),
        bind("enter", ActivateLink, Some("Transcript")),
        bind("enter", SendMessage, Some(CONTEXT)),
        // The text itself makes the line. These are here for the list of keys.
        bind("shift-enter", NewLine, Some(CONTEXT)),
        bind("alt-enter", NewLine, Some(CONTEXT)),
        bind("ctrl-tab", NextRegion, None),
        bind("ctrl-shift-tab", PreviousRegion, None),
        bind(shortcut!("q"), Quit, None),
        bind(shortcut!("x"), Cut, None),
        #[cfg(not(target_os = "macos"))]
        bind(shortcut!(terminal "c"), Copy, Some("TerminalGrid")),
        #[cfg(not(target_os = "macos"))]
        bind(shortcut!(terminal "v"), Paste, Some("TerminalGrid")),
        bind(shortcut!("c"), Copy, None),
        bind(shortcut!("v"), Paste, None),
        bind(shortcut!("a"), SelectAll, None),
        bind(shortcut!("z"), Undo, None),
        bind(shortcut!("shift-z"), Redo, None),
        #[cfg(not(target_os = "macos"))]
        bind("ctrl-y", Redo, None),
    ]);
    all
}

/// The parts of the window that ⌃Tab moves between, in reading order.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Region {
    Sidebar,
    Chat,
    Dock,
    Terminal,
}

pub fn next_region(current: Region, shown: &[Region], forward: bool) -> Option<Region> {
    let at = shown.iter().position(|r| *r == current);
    let count = shown.len();
    let next = match (at, forward) {
        (Some(i), true) => (i + 1) % count.max(1),
        (Some(i), false) => (i + count - 1) % count.max(1),
        (None, true) => 0,
        (None, false) => count.saturating_sub(1),
    };
    shown.get(next).copied()
}

/// What ⌘W closes.
#[derive(PartialEq, Debug)]
pub enum Closes {
    Terminal,
    Dock,
    Window,
}

// The pane holding the keyboard goes first, then the dock, then the terminal.
// The window closes only once it shows nothing but the chat.
pub fn closes(terminal_has_focus: bool, dock: bool, terminal: bool) -> Closes {
    if terminal && terminal_has_focus {
        Closes::Terminal
    } else if dock {
        Closes::Dock
    } else if terminal {
        Closes::Terminal
    } else {
        Closes::Window
    }
}

impl Axio {
    pub(crate) fn focus_surface(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = &self.page {
            window.focus(&open.list.focus, cx);
        } else if self.work().expanded {
            window.focus(&self.terminal_focus, cx);
        } else if self.project().editing() {
            window.focus(&self.document.view.focus_handle(cx), cx);
            self.document.focus_text();
        } else {
            // In a narrow window the side pane covers the prompt. Use a
            // persistent target there, since the controls in the pane can be
            // replaced on the next draw.
            match self.project().dock.filter(|_| self.compact(window)) {
                Some(Dock::Files) => window.focus(&self.file_browser.focus, cx),
                Some(Dock::Changes) => window.focus(&self.dock_focus, cx),
                _ => self.focus_editor(window, cx),
            }
        }
    }

    // A click focuses a control, and what it does can remove that control.
    // Shortcuts and menus start from the focused element, so with nothing
    // drawn there none of them would reach the app. GPUI calls this only then.
    pub(crate) fn keep_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(picker) = &mut self.picker {
            // A Return that still waits for its results counts only while the
            // field keeps the keyboard.
            picker.pending_open = None;
            window.focus(&self.field.view.focus_handle(cx), cx);
            self.field.focus_text();
        } else {
            self.focus_surface(window, cx);
        }
        if !self.focus.contains_focused(window, cx) {
            window.focus(&self.focus, cx);
        }
    }

    // The regions on screen, in reading order.
    pub(crate) fn regions(&self, window: &Window) -> Vec<keys::Region> {
        use keys::Region::*;
        if self.page.is_some() {
            // It takes the place of the chat and of the panes.
            let sidebar = self.layout.sidebar.then_some(Sidebar);
            return sidebar.into_iter().chain([Chat]).collect();
        }
        let expanded = self.work().expanded;
        let dock = self.project().dock.is_some();
        let mut shown = Vec::new();
        if self.layout.sidebar {
            shown.push(Sidebar);
        }
        if !expanded && (!dock || !self.compact(window)) {
            shown.push(Chat);
        }
        if !expanded && dock {
            shown.push(Dock);
        }
        if self.work().panel {
            shown.push(Terminal);
        }
        shown
    }

    pub(crate) fn region(&self, window: &Window, cx: &App) -> keys::Region {
        if self.terminal_focus.is_focused(window) {
            keys::Region::Terminal
        } else if self.sidebar_focus.contains_focused(window, cx) {
            keys::Region::Sidebar
        } else if self.dock_focus.contains_focused(window, cx) {
            keys::Region::Dock
        } else {
            keys::Region::Chat
        }
    }

    pub(crate) fn focus_region(
        &self,
        region: keys::Region,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let first_control = |handle: &gpui::FocusHandle, window: &mut Window, cx: &mut App| {
            // A region's own handle comes just before its controls in tab order.
            window.focus(handle, cx);
            window.focus_next(cx);
        };
        match region {
            keys::Region::Sidebar => first_control(&self.sidebar_focus, window, cx),
            keys::Region::Chat => self.focus_editor(window, cx),
            keys::Region::Dock if self.project().editing() => {
                window.focus(&self.document.view.focus_handle(cx), cx);
                self.document.focus_text();
            }
            keys::Region::Dock => first_control(&self.dock_focus, window, cx),
            keys::Region::Terminal => window.focus(&self.terminal_focus, cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{KeyContext, Keymap, Keystroke};

    // The action a key runs where the given key contexts apply, outermost first.
    pub(super) fn bound(key: &'static str, contexts: &[&str]) -> Option<String> {
        let stack: Vec<_> = contexts
            .iter()
            .map(|c| KeyContext::parse(c).unwrap())
            .collect();
        let mut stroke = Keystroke::parse(key).unwrap();
        if !cfg!(target_os = "macos") && stroke.modifiers.platform {
            stroke.modifiers.platform = false;
            stroke.modifiers.control = true;
            if contexts.iter().any(|s| s.contains("TerminalGrid"))
                && matches!(key, "cmd-c" | "cmd-v" | "cmd-f")
            {
                stroke.modifiers.shift = true;
            }
        }
        let (found, _) = Keymap::new(bindings()).bindings_for_input(&[stroke], &stack);
        found.first().map(|b| b.action().name().to_owned())
    }
    #[cfg(feature = "voice-local")]
    #[test]
    fn the_agent_shortcut_requires_an_enabled_idle_draft() {
        assert_eq!(
            bound("cmd-enter", &["Axio", "VoicePrompt AgentDraft"]),
            action("AskAgent")
        );
        assert_eq!(bound("cmd-enter", &["Axio", "VoicePrompt Holding"]), None);
        assert_eq!(bound("cmd-enter", &["Axio", "VoicePrompt"]), None);
    }

    #[test]
    fn control_space_dictates_only_in_a_prompt_that_uses_it() {
        for prompt in [
            "Prompt SpaceKey",
            "AgentComposer SpaceKey",
            "VoicePrompt AgentDraft SpaceKey",
        ] {
            assert_eq!(
                bound("ctrl-space", &["Axio", prompt]),
                action("HoldDictate")
            );
            assert_eq!(bound("space", &["Axio", prompt]), None, "typing");
            // Repeats of a held Space, after Control came up first.
            let down = format!("{prompt} SpaceDown");
            for (key, name) in [("space", "HeldSpace"), ("ctrl-space", "HoldDictate")] {
                assert_eq!(bound(key, &["Axio", &down]), action(name));
            }
        }
        for area in [
            "Terminal TerminalGrid",
            "TerminalReader",
            "FileEditor",
            "Picker",
            "ChatField",
            "AgentComposer",
            "VoicePrompt",
        ] {
            assert_eq!(bound("ctrl-space", &["Axio", area]), None, "{area}");
        }
    }

    #[test]
    fn escape_cancels_while_the_dictation_key_is_still_down() {
        for key in ["escape", "alt-escape", "ctrl-escape"] {
            for prompt in [
                "Prompt Holding",
                "AgentComposer Holding",
                "VoicePrompt Holding",
            ] {
                assert_eq!(bound(key, &["Axio", prompt]), action("CancelVoice"));
            }
            for prompt in ["Prompt", "AgentComposer", "VoicePrompt"] {
                assert_ne!(bound(key, &["Axio", prompt]), action("CancelVoice"));
            }
        }
    }

    pub(super) fn action(name: &str) -> Option<String> {
        Some(format!("axio::{name}"))
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn redo_also_accepts_control_y_outside_the_shell() {
        assert_eq!(bound("ctrl-y", &["Axio", "FileEditor"]), action("Redo"));
        assert_eq!(bound("ctrl-y", &["Axio", "Terminal TerminalGrid"]), None);
    }

    #[test]
    fn altgr_types_in_the_windows_shell_instead_of_running_a_shortcut() {
        for key in ["ctrl-alt-a", "ctrl-alt-n", "ctrl-alt-s"] {
            assert!(takes_typed_text(key));
        }
        for key in ["ctrl-alt-up", "ctrl-alt-left", "ctrl-a", "ctrl-shift-a"] {
            assert!(!takes_typed_text(key));
        }
        for (key, name) in [
            ("cmd-alt-a", "NextReview"),
            ("cmd-alt-n", "NewFile"),
            ("cmd-alt-s", "SaveAll"),
            ("cmd-alt-u", "NextUnread"),
            ("cmd-alt-w", "CloseFile"),
        ] {
            assert_eq!(bound(key, &["Axio", "FileEditor"]), action(name));
            assert_eq!(
                bound(key, &["Axio", "Terminal TerminalGrid"]),
                if cfg!(windows) { None } else { action(name) }
            );
        }
    }

    #[test]
    fn line_edits_only_belong_to_the_source_editor() {
        for (key, name) in [
            (hint("cmd-ctrl-up", "alt-up"), "MoveLinesUp"),
            (hint("cmd-ctrl-down", "alt-down"), "MoveLinesDown"),
            ("cmd-d", "DuplicateLines"),
            ("cmd-/", "ToggleLineComment"),
        ] {
            for area in ["FileEditor", "FileEditor DocumentFind"] {
                assert_eq!(bound(key, &["Axio", area]), action(name), "{key}");
            }
            for area in [
                "FileReview",
                "AgentComposer",
                "Terminal TerminalGrid",
                "Transcript",
                "Picker",
                "FindBar",
                "ReplaceBar",
                "VoicePrompt",
            ] {
                assert_ne!(bound(key, &["Axio", area]), action(name), "{area}");
            }
        }
    }

    #[test]
    fn insert_path_is_scoped_to_the_project_composer() {
        let picking = &["Axio", "Picker DraftPicker"];
        assert_eq!(bound("enter", picking), action("PickSelected"));
        assert_eq!(bound("cmd-enter", picking), None);
        assert_eq!(
            bound("cmd-enter", &["Axio", "Picker"]),
            action("PickSelected")
        );
        assert_eq!(
            bound("cmd-shift-m", &["Axio", "AgentComposer"]),
            action("InsertPath")
        );
        for area in [
            "FileEditor",
            "Terminal TerminalGrid",
            "Picker",
            "ChatField",
            "VoicePrompt Holding",
            "Transcript",
        ] {
            assert_eq!(bound("cmd-shift-m", &["Axio", area]), None, "{area}");
        }
    }

    #[test]
    fn terminal_location_uses_only_the_grid_and_its_find_controls() {
        for area in [
            "Terminal TerminalGrid",
            "TerminalReader",
            "FindBar TerminalFind",
        ] {
            assert_eq!(
                bound("cmd-shift-k", &["Axio", area]),
                action("OpenOutput"),
                "{area}"
            );
        }
        for area in [
            "FileEditor",
            "FindBar",
            "Picker",
            "VoicePrompt",
            "Transcript",
        ] {
            assert_eq!(bound("cmd-shift-k", &["Axio", area]), None, "{area}");
        }
        assert_eq!(bound("ctrl-k", &["Axio", "Terminal TerminalGrid"]), None);
    }

    #[test]
    fn terminal_excerpt_only_applies_to_the_grid_or_output_search() {
        for area in [
            "Terminal TerminalGrid",
            "TerminalReader",
            "FindBar TerminalFind",
        ] {
            assert_eq!(
                bound("cmd-shift-j", &["Axio", area]),
                action("AddOutput"),
                "{area}"
            );
        }
        for area in ["FileEditor", "FindBar", "Picker", "VoicePrompt"] {
            assert_eq!(bound("cmd-shift-j", &["Axio", area]), None, "{area}");
        }
        assert_eq!(bound("ctrl-j", &["Axio", "Terminal TerminalGrid"]), None);
    }

    #[test]
    fn output_find_is_local_to_the_grid_and_escape_returns_to_live() {
        assert_eq!(
            bound("cmd-f", &["Axio", "Terminal TerminalGrid"]),
            action("ShowFind")
        );
        assert_eq!(
            bound("escape", &["Axio", "TerminalReader"]),
            action("CloseFind")
        );
        assert_eq!(bound("escape", &["Axio", "Terminal TerminalGrid"]), None);
    }

    #[test]
    fn precise_find_shortcuts_are_only_live_inside_file_and_project_search() {
        for (key, name) in [("cmd-shift-c", "MatchCase"), ("cmd-shift-b", "WholeWord")] {
            for context in [
                "FindBar DocumentFind",
                "ReplaceBar DocumentFind",
                "Picker ProjectFind",
                "FileEditor DocumentFind",
                "FileReview DocumentFind",
            ] {
                assert_eq!(bound(key, &["Axio", context]), action(name));
            }
            for context in [
                "FileEditor",
                "FileReview",
                "FindBar",
                "Terminal TerminalGrid",
                "TerminalReader",
                "FindBar TerminalFind",
                "Picker",
                "AgentComposer",
            ] {
                assert_ne!(bound(key, &["Axio", context]), action(name));
            }
        }
    }

    #[test]
    fn find_selection_belongs_to_editor_and_review_only() {
        for area in ["FileEditor", "FileEditor DocumentFind", "FileReview"] {
            assert_eq!(bound("cmd-e", &["Axio", area]), action("FindSelection"));
        }
        for area in [
            "Terminal TerminalGrid",
            "Picker",
            "AgentDraft",
            "FindBar",
            "Transcript",
        ] {
            assert_eq!(bound("cmd-e", &["Axio", area]), None);
        }
    }

    #[test]
    fn location_keys_leave_tabs_the_terminal_and_pickers_alone() {
        for (key, action_name) in [
            ("cmd-shift-o", "GoToLine"),
            ("cmd-r", "GoToSymbol"),
            ("cmd-shift-x", "SwitchWorktree"),
            (hint("cmd-[", "alt-left"), "LocationBack"),
            (hint("cmd-]", "alt-right"), "LocationForward"),
        ] {
            for area in [
                "FileEditor",
                "FileEditor DocumentFind",
                "Transcript",
                "FindBar",
            ] {
                assert_eq!(bound(key, &["Axio", area]), action(action_name));
            }
            for area in ["Terminal TerminalGrid", "Picker"] {
                assert_eq!(bound(key, &["Axio", area]), None);
            }
        }
    }

    #[test]
    fn project_result_keys_leave_the_shell_and_picker_alone() {
        for (key, action_name) in [("f4", "NextResult"), ("shift-f4", "PreviousResult")] {
            for area in [
                "FileEditor",
                "FileEditor DocumentFind",
                "FindBar",
                "Transcript",
            ] {
                assert_eq!(bound(key, &["Axio", area]), action(action_name));
            }
            for area in ["Terminal TerminalGrid", "Picker"] {
                assert_eq!(bound(key, &["Axio", area]), None);
            }
        }
    }

    #[test]
    fn file_navigation_works_from_native_editors() {
        assert_eq!(
            bound("escape", &["Axio", "FileEditor DocumentFind"]),
            action("CloseFind")
        );
        assert_eq!(bound("escape", &["Axio", "FileEditor"]), None);
        for (key, action_name) in [
            ("cmd-shift-]", "NextFile"),
            ("cmd-shift-[", "PreviousFile"),
            ("cmd-shift-t", "ReopenFile"),
            ("cmd-alt-s", "SaveAll"),
            ("cmd-alt-w", "CloseFile"),
        ] {
            assert_eq!(bound(key, &["Axio", "FileEditor"]), action(action_name));
        }
        assert_eq!(bound("cmd-w", &["Axio", "FileEditor"]), action("Close"));
    }

    #[test]
    fn file_management_keys_belong_to_the_files_list_only() {
        for (key, name) in [
            ("f2", "MoveFile"),
            (hint("cmd-backspace", "delete"), "DeleteFile"),
        ] {
            assert_eq!(bound(key, &["Axio", "ProjectFiles"]), action(name));
            for area in ["FileEditor", "Picker", "VoicePrompt", "Transcript"] {
                assert_eq!(bound(key, &["Axio", area]), None);
            }
            assert_eq!(bound(key, &["Axio", "Terminal TerminalGrid"]), None);
        }
    }

    #[test]
    fn activity_is_available_from_all_panes() {
        for area in [
            "FileEditor",
            "Terminal TerminalGrid",
            "Transcript",
            "VoicePrompt",
        ] {
            assert_eq!(
                bound("cmd-shift-a", &["Axio", area]),
                action("ActivityList")
            );
        }
    }

    #[test]
    fn project_replace_keys_only_operate_from_the_correct_picker() {
        let find = &["Axio", "Picker ProjectFind"];
        let preview = &["Axio", "Picker ProjectReplace"];
        assert_eq!(bound("cmd-alt-f", find), action("PreviewProjectReplace"));
        assert_eq!(bound("cmd-enter", find), action("PickSelected"));
        assert_eq!(bound("enter", preview), action("PickSelected"));
        assert_eq!(bound("cmd-enter", preview), action("ApplyProjectReplace"));
        assert_eq!(bound("escape", preview), action("CancelField"));
        assert_eq!(bound("cmd-alt-f", &["Axio", "Picker"]), None);
        assert_eq!(bound("cmd-enter", &["Axio", "Picker DraftPicker"]), None);
    }

    #[test]
    fn replace_shortcut_does_not_steal_shell_or_chat_input() {
        assert_eq!(
            bound("cmd-alt-f", &["Axio", "FileEditor"]),
            action("ShowReplace")
        );
        assert_eq!(bound("cmd-alt-f", &["Axio", "Terminal TerminalGrid"]), None);
        assert_eq!(bound("cmd-alt-f", &["Axio", "Transcript"]), None);
        assert_eq!(
            bound("escape", &["Axio", "ReplaceBar"]),
            action("CloseFind")
        );
        assert_eq!(
            bound("enter", &["Axio", "ReplaceBar"]),
            action("ReplaceOne")
        );
    }

    #[test]
    fn text_size_keys_work_from_editor_search_chat_and_terminal() {
        for area in [
            "FileEditor",
            "VoicePrompt",
            "Picker",
            "Terminal TerminalGrid",
            "Transcript",
        ] {
            for (key, name) in [
                ("cmd-=", "LargerText"),
                ("cmd-shift-=", "LargerText"),
                ("cmd--", "SmallerText"),
                ("cmd-0", "DefaultText"),
            ] {
                assert_eq!(bound(key, &["Axio", area]), action(name), "{key} in {area}");
            }
        }
    }

    #[test]
    fn picker_has_global_shortcuts_and_local_navigation() {
        for area in ["FileEditor", "VoicePrompt", "Terminal", "Transcript"] {
            assert_eq!(bound("cmd-,", &["Axio", area]), action("Settings"));
            assert_eq!(bound("cmd-alt-a", &["Axio", area]), action("NextReview"));
            assert_eq!(bound("cmd-alt-u", &["Axio", area]), action("NextUnread"));
            assert_eq!(bound("cmd-p", &["Axio", area]), action("QuickOpen"));
            assert_eq!(
                bound("cmd-shift-f", &["Axio", area]),
                action("ProjectSearch")
            );
            assert_eq!(bound("cmd-shift-p", &["Axio", area]), action("Commands"));
            for key in ["up", "down", "pageup", "pagedown"] {
                assert_eq!(bound(key, &["Axio", area]), None);
            }
        }
        for (key, name) in [
            ("up", "PickPrevious"),
            ("down", "PickNext"),
            ("pageup", "PickPageUp"),
            ("pagedown", "PickPageDown"),
            ("enter", "PickSelected"),
            ("cmd-enter", "PickSelected"),
            ("tab", "PickNext"),
            ("shift-tab", "PickPrevious"),
            ("escape", "CancelField"),
        ] {
            assert_eq!(bound(key, &["Axio", "Picker"]), action(name));
        }
    }

    #[test]
    fn removing_a_follow_up_is_scoped_to_the_queue_and_leaves_typing_alone() {
        let key = hint("cmd-shift-backspace", "ctrl-shift-delete");
        let queue = &["Axio", "Picker FollowUps"];
        assert_eq!(bound(key, queue), action("RemoveFollowUp"));
        assert_eq!(bound(key, &["Axio", "Picker"]), None);
        for key in ["backspace", "delete"] {
            assert_eq!(bound(key, queue), None);
        }
    }

    #[test]
    fn find_shortcuts_belong_to_content_and_return_stays_local() {
        for area in ["FileEditor", "Transcript", "Axio"] {
            assert_eq!(bound("cmd-f", &[area]), action("ShowFind"));
            assert_eq!(bound("cmd-g", &[area]), action("FindNext"));
            assert_eq!(bound("cmd-shift-g", &[area]), action("FindPrevious"));
        }
        for (key, name) in [
            ("enter", "FindNext"),
            ("shift-enter", "FindPrevious"),
            ("escape", "CloseFind"),
        ] {
            assert_eq!(bound(key, &["Axio", "FindBar"]), action(name));
        }
        assert_eq!(bound("cmd-f", &["Axio", "Terminal"]), None);
        assert_eq!(bound("enter", &["Axio", "FileEditor"]), None);
    }

    #[test]
    fn chat_shortcuts_follow_the_usual_keys() {
        assert_eq!(bound("cmd-shift-l", &["Axio"]), action("JumpLatest"));
        assert_eq!(
            bound("enter", &["Axio", "ChatField"]),
            action("SubmitField")
        );
        assert_eq!(bound("cmd-n", &["Axio"]), action("StartChat"));
        assert_eq!(bound("cmd-l", &["Axio"]), action("FocusChat"));
        assert_eq!(bound("cmd-shift-e", &["Axio"]), action("FocusFile"));
        assert_eq!(bound("cmd-w", &["Axio"]), action("Close"));
        assert_eq!(bound("cmd-shift-w", &["Axio"]), action("CloseWindow"));
        assert_eq!(bound("cmd-shift-n", &["Axio"]), None);
    }

    #[test]
    fn escape_closes_a_page_and_leaves_the_rest_to_its_list() {
        let page = &["Axio", "Page"];
        assert_eq!(bound("escape", page), action("Close"));
        assert_eq!(bound("escape", &["Axio"]), None);
        // A list above the page goes first.
        assert_eq!(
            bound("escape", &["Axio", "Page", "Picker"]),
            action("CancelField")
        );
        assert_eq!(bound("cmd-shift-a", page), action("ActivityList"));
        assert_eq!(bound("tab", page), action("FocusNext"));
        for key in ["up", "down", "home", "end", "enter"] {
            assert_eq!(bound(key, page), None, "{key}");
        }
    }

    #[test]
    fn tab_moves_focus_except_where_it_is_typed() {
        for place in [&["Axio"][..], &["Axio", "ChatField"]] {
            assert_eq!(bound("tab", place), action("FocusNext"));
            assert_eq!(bound("shift-tab", place), action("FocusPrevious"));
        }
        for place in [
            &["Axio", "Terminal"][..],
            &["Axio", "FileEditor"],
            &["Decision"],
        ] {
            assert_eq!(bound("tab", place), None);
            assert_eq!(bound("shift-tab", place), None);
        }
    }

    #[test]
    fn a_pull_request_is_sent_and_put_away_from_the_keyboard() {
        let form = &["Axio", "PullRequest"];
        assert_eq!(bound("cmd-enter", form), action("AskAgent"));
        assert_eq!(bound("escape", form), action("CancelField"));
        assert_eq!(bound("tab", form), action("FocusNext"));
        assert_eq!(bound("enter", form), None);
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

    #[test]
    fn region_keys_work_from_the_terminal_and_the_file_editor() {
        for place in [
            &["Axio"][..],
            &["Axio", "Terminal"],
            &["Axio", "FileEditor"],
        ] {
            assert_eq!(bound("ctrl-tab", place), action("NextRegion"));
            assert_eq!(bound("ctrl-shift-tab", place), action("PreviousRegion"));
        }
    }

    #[test]
    fn regions_cycle_in_reading_order_and_skip_hidden_ones() {
        use Region::*;
        let all = [Sidebar, Chat, Dock, Terminal];
        assert_eq!(next_region(Sidebar, &all, true), Some(Chat));
        assert_eq!(next_region(Terminal, &all, true), Some(Sidebar));
        assert_eq!(next_region(Sidebar, &all, false), Some(Terminal));
        assert_eq!(next_region(Chat, &[Chat, Terminal], true), Some(Terminal));
        // Focus was in a region that has since been hidden.
        assert_eq!(next_region(Dock, &[Sidebar, Chat], true), Some(Sidebar));
        assert_eq!(next_region(Dock, &[Sidebar, Chat], false), Some(Chat));
        assert_eq!(next_region(Chat, &[Chat], true), Some(Chat));
        assert_eq!(next_region(Chat, &[], true), None);
    }

    #[test]
    fn close_takes_a_pane_before_the_window() {
        assert_eq!(closes(true, true, true), Closes::Terminal);
        assert_eq!(closes(false, true, true), Closes::Dock);
        assert_eq!(closes(false, false, true), Closes::Terminal);
        assert_eq!(closes(true, true, false), Closes::Dock);
        assert_eq!(closes(false, false, false), Closes::Window);
    }

    #[cfg(feature = "voice-local")]
    #[test]
    fn demo_keys_stay_in_the_prompt_and_escape_only_cancels_a_hold() {
        assert_eq!(bound("cmd-enter", &["Axio", "VoicePrompt"]), None);
        assert_eq!(
            bound("cmd-shift-enter", &["Axio", "VoicePrompt"]),
            action("DemoStatus")
        );
        assert_eq!(bound("cmd-shift-enter", &["Axio", "Terminal"]), None);
        assert_eq!(
            bound("cmd-enter", &["Axio", "ChatField"]),
            action("AskAgent")
        );
        assert_eq!(
            bound("cmd-shift-i", &["Axio", "VoicePrompt"]),
            action("DemoDictate")
        );
        let question = if cfg!(target_os = "linux") {
            "ctrl-shift-y"
        } else {
            "cmd-shift-u"
        };
        for context in ["VoicePrompt", "VoicePrompt Holding"] {
            assert_eq!(bound(question, &["Axio", context]), action("DemoQuestion"));
        }
        #[cfg(target_os = "linux")]
        assert_eq!(bound("ctrl-shift-u", &["Axio", "VoicePrompt"]), None);
        assert_eq!(bound("cmd-shift-i", &["Axio", "FileEditor"]), None);
        assert_eq!(bound("cmd-shift-u", &["Axio", "Terminal"]), None);
        assert_eq!(bound(question, &["Axio", "Terminal"]), None);
        assert_eq!(bound("escape", &["Axio", "VoicePrompt"]), None);
        assert_eq!(
            bound("escape", &["Axio", "VoicePrompt Holding"]),
            action("CancelVoice")
        );
    }
}

#[test]
fn desktop_shortcuts_leave_control_keys_to_the_shell() {
    assert_eq!(shortcut!("c", false, true), "ctrl-shift-c");
    assert_eq!(shortcut!("v", false, true), "ctrl-shift-v");
    assert_eq!(shortcut!("f", false, false), "ctrl-f");
    assert_eq!(shortcut!("s", true, false), "cmd-s");
}
