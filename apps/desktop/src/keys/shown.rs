//! The keys of a command, as somebody reads and hears them.
use super::*;
use gpui::{Action, Global, KeyContext, KeybindingKeystroke, Keymap, SharedString};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub struct Keys {
    pub shown: SharedString,
    pub spoken: SharedString,
}

/// The keys that run a command where the keyboard is now, if there are any. In a shell, Ctrl+J is a
/// new line and does not close the terminal.
pub fn shown(cmd: &Command, cx: &App) -> Option<Keys> {
    let here = cx.try_global::<Here>()?;
    here.keys.get(action(cmd)?.name()).cloned()
}

/// Looks the keys up again if the keyboard is somewhere else than before. The place of what was only
/// just drawn is known after its frame.
pub fn look_up(window: &mut Window, cx: &mut Context<Axio>) {
    cx.defer_in(window, |_, window, cx| {
        let place = window.context_stack();
        if cx
            .try_global::<Here>()
            .is_none_or(|here| here.place != place)
        {
            let keys = keys_in(&cx.key_bindings().borrow(), &place);
            cx.set_global(Here { place, keys });
            cx.notify();
        }
    });
}

#[derive(Default)]
struct Here {
    place: Vec<KeyContext>,
    keys: HashMap<&'static str, Keys>,
}

impl Global for Here {}

// The first key of each action that really runs it there, as another one can take it first.
fn keys_in(map: &Keymap, place: &[KeyContext]) -> HashMap<&'static str, Keys> {
    let mut keys = HashMap::new();
    for binding in map.bindings() {
        let pressed: Vec<_> = binding
            .keystrokes()
            .iter()
            .map(|key| key.inner().clone())
            .collect();
        let (runs, _) = map.bindings_for_input(&pressed, place);
        if runs
            .first()
            .is_some_and(|it| it.action().partial_eq(binding.action()))
        {
            let strokes = binding.keystrokes();
            keys.entry(binding.action().name()).or_insert_with(|| Keys {
                shown: strokes
                    .iter()
                    .map(|key| stroke(key).0)
                    .collect::<Vec<_>>()
                    .join(" ")
                    .into(),
                spoken: strokes
                    .iter()
                    .map(spoken)
                    .collect::<Vec<_>>()
                    .join(", ")
                    .into(),
            });
        }
    }
    keys
}

/// The action that a key sends for a command.
pub fn action(cmd: &Command) -> Option<Box<dyn Action>> {
    macro_rules! table {
        ($($command:pat => $action:expr,)+) => {
            match cmd {
                $($command => Box::new($action),)+
                _ => return None,
            }
        };
    }
    use crate::files::Command as File;
    use crate::project::lines::Action as Lines;
    Some(table! {
        Command::Commands => Commands,
        Command::Shortcuts => Shortcuts,
        Command::LargerText => LargerText,
        Command::SmallerText => SmallerText,
        Command::DefaultText => DefaultText,
        Command::Sidebar => Sidebar,
        Command::Narrower => Narrower,
        Command::Wider => Wider,
        Command::Close => Close,
        Command::CloseWindow => CloseWindow,
        Command::CancelField => CancelField,
        Command::Step(true) => FocusNext,
        Command::Step(false) => FocusPrevious,
        Command::Region(true) => NextRegion,
        Command::Region(false) => PreviousRegion,
        Command::Settings(settings::Command::Open) => Settings,
        Command::Chats(chats::Command::Latest) => JumpLatest,
        Command::Chats(chats::Command::New) => StartChat,
        Command::Chats(chats::Command::Pick) => Open,
        Command::Chats(chats::Command::Search) => FindChat,
        Command::Chats(chats::Command::CloseProject) => CloseProject,
        Command::Chats(chats::Command::RemoveProject) => RemoveProject,
        Command::Files(File::Toggle) => ShowFiles,
        Command::Files(File::QuickOpen) => QuickOpen,
        Command::Files(File::New) => NewFile,
        Command::Files(File::NewFolder) => NewFolder,
        Command::Files(File::Move) => MoveFile,
        Command::Files(File::Delete) => DeleteFile,
        Command::Files(File::Save) => Save,
        Command::Files(File::SaveAll) => SaveAll,
        Command::Files(File::CopyTo) => CopyTo,
        Command::Files(File::CloseOtherSaved) => CloseOtherSaved,
        Command::Files(File::GoToLine) => GoToLine,
        Command::Files(File::GoToSymbol) => GoToSymbol,
        Command::Files(File::LocationBack) => LocationBack,
        Command::Files(File::LocationForward) => LocationForward,
        Command::Files(File::Next) => NextFile,
        Command::Files(File::Previous) => PreviousFile,
        Command::Files(File::Close) => CloseFile,
        Command::Files(File::Reopen) => ReopenFile,
        Command::Files(File::Review) => Review,
        Command::Files(File::Reload) => Reload,
        Command::Files(File::Focus) => FocusFile,
        Command::Files(File::EditLines(Lines::Up, _)) => MoveLinesUp,
        Command::Files(File::EditLines(Lines::Down, _)) => MoveLinesDown,
        Command::Files(File::EditLines(Lines::Duplicate, _)) => DuplicateLines,
        Command::Files(File::EditLines(Lines::Comment, _)) => ToggleLineComment,
        Command::Changes(changes::Command::Toggle) => ShowChanges,
        Command::Worktrees(worktrees::Command::Switch) => SwitchWorktree,
        Command::Activity(activity::Command::List) => ActivityList,
        Command::Activity(activity::Command::NextReview) => NextReview,
        Command::Activity(activity::Command::NextUnread) => NextUnread,
        Command::Prompt(prompt::Command::Draft) => FocusChat,
        Command::Prompt(prompt::Command::InsertPath) => InsertPath,
        Command::Prompt(prompt::Command::SaveDraft) => SaveDraft,
        Command::Prompt(prompt::Command::RecoverDraft) => RecoverDraft,
        Command::Prompt(prompt::Command::Recover) => Recover,
        Command::Prompt(prompt::Command::DraftRecovery) => DraftRecovery,
        Command::Turns(turns::Command::Ask) => AskAgent,
        Command::Turns(turns::Command::Stop) => StopAgent,
        Command::Terminal(terminal::Command::Toggle) => ShowTerminal,
        Command::Terminal(terminal::Command::Taller) => TallerTerminal,
        Command::Terminal(terminal::Command::Shorter) => ShorterTerminal,
        Command::Terminal(terminal::Command::Reset) => ResetTerminal,
        Command::Terminal(terminal::Command::AddOutput(_)) => AddOutput,
        Command::Terminal(terminal::Command::OpenOutput(_)) => OpenOutput,
        Command::ProjectSearch(search::Command::Open) => search::ProjectSearch,
        Command::ProjectSearch(search::Command::Next) => search::NextResult,
        Command::ProjectSearch(search::Command::Previous) => search::PreviousResult,
        Command::Find(find::Command::Show) => find::ShowFind,
        Command::Find(find::Command::ShowReplace) => find::ShowReplace,
        Command::Find(find::Command::ReplaceOne) => find::ReplaceOne,
        Command::Find(find::Command::MatchCase) => find::MatchCase,
        Command::Find(find::Command::WholeWord) => find::WholeWord,
        Command::Find(find::Command::Selection) => find::FindSelection,
        Command::Find(find::Command::Next) => find::FindNext,
        Command::Find(find::Command::Previous) => find::FindPrevious,
        Command::Find(find::Command::Close) => find::CloseFind,
        Command::Voice(voice::Command::Input(voice::Input::Cancel)) => CancelVoice,
    })
}

/// A key as the lists show it, and as somebody may type it to find it.
pub fn stroke(key: &KeybindingKeystroke) -> (String, String) {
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
            label.push_str(hint(mac, pc));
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

// Signs such as ⌘ are not read aloud everywhere, and neither is a comma.
fn spoken(key: &KeybindingKeystroke) -> String {
    let m = key.modifiers();
    let mut words: Vec<_> = [
        (m.platform, hint("Command", "Super")),
        (m.control, "Control"),
        (m.alt, hint("Option", "Alt")),
        (m.shift, "Shift"),
    ]
    .into_iter()
    .filter(|(active, _)| *active)
    .map(|(_, word)| word.to_owned())
    .collect();
    words.push(match key.key() {
        "," => "comma".into(),
        "." => "period".into(),
        "/" => "slash".into(),
        "-" => "minus".into(),
        "+" => "plus".into(),
        "=" => "equals".into(),
        "[" => "left bracket".into(),
        "]" => "right bracket".into(),
        "pageup" => "Page Up".into(),
        "pagedown" => "Page Down".into(),
        other => {
            let (first, rest) = other.split_at(other.chars().next().map_or(0, char::len_utf8));
            first.to_uppercase() + rest
        }
    });
    words.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tables::labels::samples;

    const SHELL: &str = "Axio > Terminal TerminalGrid";

    fn stack(place: &str) -> Vec<KeyContext> {
        let parts = place.split(" > ");
        parts.map(|it| KeyContext::parse(it).unwrap()).collect()
    }

    fn at(place: &str, cmd: &Command) -> Option<Keys> {
        let keys = keys_in(&Keymap::new(bindings()), &stack(place));
        keys.get(action(cmd)?.name()).cloned()
    }

    #[test]
    fn the_keys_shown_for_a_command_run_it() {
        let map = Keymap::new(bindings());
        for (place, least) in [
            ("Axio", 40),
            ("Axio > AgentComposer", 40),
            ("Axio > Picker", 30),
            ("Axio > FileEditor", 40),
            (SHELL, 10),
        ] {
            let keys = keys_in(&map, &stack(place));
            let mut checked = 0;
            for (label, cmd) in samples() {
                let Some(wanted) = action(&cmd) else { continue };
                let Some(keys) = keys.get(wanted.name()) else {
                    continue;
                };
                // Two bindings can show the same key, and the place decides which one runs.
                let pressed = map.bindings().find(|binding| {
                    let strokes = binding.keystrokes().iter();
                    let labels: Vec<_> = strokes.map(|key| stroke(key).0).collect();
                    labels.join(" ") == *keys.shown
                });
                let pressed = pressed
                    .unwrap_or_else(|| panic!("{label} shows {}, which is no key", keys.shown));
                let pressed: Vec<_> = pressed
                    .keystrokes()
                    .iter()
                    .map(|key| key.inner().clone())
                    .collect();
                let (runs, _) = map.bindings_for_input(&pressed, &stack(place));
                let runs = runs.first().map(|binding| binding.action().name());
                assert_eq!(
                    runs,
                    Some(wanted.name()),
                    "{label} shows {} in {place}",
                    keys.shown
                );
                assert!(!keys.spoken.is_empty(), "{label}");
                checked += 1;
            }
            assert!(
                checked > least,
                "only {checked} commands show keys in {place}"
            );
        }
    }

    #[test]
    fn no_key_is_shown_where_it_does_something_else() {
        let terminal = Command::Terminal(terminal::Command::Toggle);
        assert!(at("Axio", &terminal).is_some());
        // The shell takes Ctrl with a letter, but never Command.
        let mac = cfg!(target_os = "macos");
        assert_eq!(at(SHELL, &terminal).is_some(), mac);
        let files = Command::Files(crate::files::Command::Toggle);
        assert_eq!(at(SHELL, &files).is_some(), mac);
        // Sending belongs to the prompt, and in a list the same key can apply its choice.
        let ask = Command::Turns(turns::Command::Ask);
        assert!(at("Axio > AgentComposer", &ask).is_some());
        assert_eq!(at("Axio > Picker", &ask), None);
        // F2 renames only while the list of files has the keyboard.
        let moves = Command::Files(crate::files::Command::Move);
        assert_eq!(at("Axio", &moves), None);
        assert!(at("Axio > ProjectFiles", &moves).is_some());
        assert_eq!(at("Axio", &Command::ResetLayout), None);
    }

    #[test]
    fn a_key_that_works_in_the_window_belongs_to_a_command() {
        // These act on what has the keyboard, or only move the choice in a list.
        let others = ["Undo", "Redo", "SelectAll", "Cut", "Copy", "Paste", "Quit"];
        let back = [Command::Region(false), Command::Step(false)];
        let known: Vec<_> = samples()
            .iter()
            .map(|(_, cmd)| cmd)
            .chain(&back)
            .filter_map(action)
            .map(|action| action.name())
            .collect();
        for name in keys_in(&Keymap::new(bindings()), &stack("Axio")).keys() {
            let short = name.rsplit("::").next().unwrap();
            assert!(
                known.contains(name) || others.contains(&short),
                "no command says {name}"
            );
        }
    }

    // Written out, as the table of actions above cannot prove itself.
    #[test]
    fn a_command_shows_the_keys_that_the_guide_names() {
        use crate::{activity, changes, chats, files, find, terminal};
        let editing = "Axio > FileEditor";
        for (place, cmd, mac, pc) in [
            ("Axio", Command::Sidebar, "⌘B", "Ctrl+B"),
            (
                "Axio",
                Command::Files(files::Command::Toggle),
                "⌘1",
                "Ctrl+1",
            ),
            (
                "Axio",
                Command::Changes(changes::Command::Toggle),
                "⌘2",
                "Ctrl+2",
            ),
            (
                "Axio",
                Command::Terminal(terminal::Command::Toggle),
                "⌘J",
                "Ctrl+J",
            ),
            (
                "Axio",
                Command::Activity(activity::Command::List),
                "⇧⌘A",
                "Ctrl+Shift+A",
            ),
            ("Axio", Command::Chats(chats::Command::New), "⌘N", "Ctrl+N"),
            (
                "Axio",
                Command::Chats(chats::Command::Search),
                "⌘K",
                "Ctrl+K",
            ),
            (
                "Axio",
                Command::Prompt(prompt::Command::Draft),
                "⌘L",
                "Ctrl+L",
            ),
            ("Axio", Command::Turns(turns::Command::Stop), "⌘.", "Ctrl+."),
            (
                editing,
                Command::Files(files::Command::Save),
                "⌘S",
                "Ctrl+S",
            ),
            (editing, Command::Find(find::Command::Show), "⌘F", "Ctrl+F"),
        ] {
            let shown = at(place, &cmd).map(|keys| keys.shown);
            assert_eq!(shown.as_deref(), Some(hint(mac, pc)), "{mac}");
        }
    }

    #[test]
    fn keys_read_as_people_write_and_say_them() {
        let of = |cmd| at("Axio", &cmd).unwrap();
        let keys = |shown: &str, spoken: &str| Keys {
            shown: shown.to_owned().into(),
            spoken: spoken.to_owned().into(),
        };
        assert_eq!(
            of(Command::Commands),
            keys(
                hint("⇧⌘P", "Ctrl+Shift+P"),
                hint("Command Shift P", "Control Shift P")
            )
        );
        assert_eq!(
            of(Command::Settings(settings::Command::Open)),
            keys(hint("⌘,", "Ctrl+,"), hint("Command comma", "Control comma"))
        );
    }
}
