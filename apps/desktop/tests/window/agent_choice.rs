// Chooses who works in a chat, from the real list. Two made-up programs stand
// in for the agents, on a search path that holds nothing else, so the trial
// never finds one that the person who runs it has.
use super::access::{answer, next_question, until};
use super::interaction::{draw, wait_for_answer};
use super::pictures::{act, says, told};
use super::{AsyncApp, Axio, Command, WindowHandle, list_key};
use crate::{agents, models, terminal};
use gpui::{AnyWindowHandle, KeyDownEvent, KeyUpEvent, Keystroke, PlatformInput};
use std::path::PathBuf;

const DRAFT: &str = "Which reef is this?";

/// The heads of the open list with the state beside each.
fn heads(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> Vec<(String, String)> {
    handle
        .read_with(cx, |app, _| agents::heads(app.picker.as_ref().unwrap()))
        .unwrap()
}

/// Goes down the list with the arrow key.
fn select(handle: WindowHandle<Axio>, cx: &mut AsyncApp, label: &str) {
    let rows = handle
        .read_with(cx, |app, _| app.picker.as_ref().unwrap().matches.len())
        .unwrap();
    for _ in 0..rows {
        if handle.read_with(cx, |app, _| on(app) == label).unwrap() {
            hears(handle, cx, label);
            return;
        }
        list_key(handle, cx, "down");
    }
    panic!("no row {label:?}");
}

fn pick(handle: WindowHandle<Axio>, cx: &mut AsyncApp, label: &str) {
    select(handle, cx, label);
    list_key(handle, cx, "enter");
}

fn enter(handle: WindowHandle<Axio>, cx: &mut AsyncApp, held: Option<bool>) {
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| {
            let keystroke = Keystroke::parse("enter").unwrap();
            let event = match held {
                Some(is_held) => PlatformInput::KeyDown(KeyDownEvent {
                    keystroke,
                    is_held,
                    prefer_character_input: false,
                }),
                None => PlatformInput::KeyUp(KeyUpEvent { keystroke }),
            };
            w.dispatch_event(event, cx);
            w.draw(cx).clear(cx);
        })
        .unwrap();
}

/// The words of the selected row, which name its agent for a screen reader.
fn on(app: &Axio) -> &str {
    let picker = app.picker.as_ref().unwrap();
    &picker.entries[picker.matches[picker.selected]].label
}

/// Whoever reads the window hears the selected row by these words.
fn hears(handle: WindowHandle<Axio>, cx: &mut AsyncApp, label: &str) {
    let said = handle.read_with(cx, |app, _| on(app).to_owned()).unwrap();
    assert_eq!(said, label);
    #[cfg(target_os = "macos")]
    super::accessible(handle, cx, label);
}

/// Every button beside the message box stays inside it at this size.
fn fits(handle: WindowHandle<Axio>, cx: &mut AsyncApp, percent: u64) {
    let old = handle
        .update(cx, |app, _, cx| {
            let old = app.text_size;
            app.set_text_size(crate::theme::TextSize::read(percent).unwrap());
            cx.notify();
            old
        })
        .unwrap();
    crate::runner::drawn_controls();
    draw(handle, cx);
    let controls = crate::runner::drawn_controls();
    assert!(!controls.is_empty());
    for pair in controls.windows(2) {
        let apart = pair[0].right() <= pair[1].left() || pair[0].bottom() <= pair[1].top();
        assert!(apart, "{percent} %: {controls:?}");
    }
    handle
        .update(cx, |app, window, cx| {
            let edge = window.viewport_size().width;
            assert!(controls.iter().all(|c| c.right() <= edge));
            app.set_text_size(old);
            cx.notify();
        })
        .unwrap();
    draw(handle, cx);
}

/// The answer belongs only to what the person saw in the question.
async fn asks_first(handle: WindowHandle<Axio>, cx: &mut AsyncApp, programs: &std::path::Path) {
    for changed in [false, true] {
        act(handle, cx, Command::Turns(crate::turns::Command::Ask));
        next_question(handle, cx, "Send to Claude Code?").await;
        draw(handle, cx);
        if changed {
            std::fs::write(programs.with_file_name("changed-plan"), "").unwrap();
            answer(handle, cx, 1).await;
            until(handle, cx, "the change of plan", |app| {
                app.notice
                    .problem
                    .as_deref()
                    .is_some_and(|s| s.contains("account changed"))
            })
            .await;
        } else {
            list_key(handle, cx, "escape");
            wait_for_answer(handle, cx).await;
        }
        handle
            .read_with(cx, |app, _| {
                let chat = app.project().chat();
                assert!(!chat.agent.running() && chat.agent.history.is_empty());
                assert!(chat.agent.consent.is_none() && chat.agent.access.is_none());
                assert_eq!(app.editor.text(), DRAFT);
            })
            .unwrap();
        let log = std::fs::read_to_string(programs.with_file_name("asked")).unwrap();
        assert!(!log.contains("--input-format"));
    }
}

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let programs = PathBuf::from(std::env::var_os("AXIO_TRIAL_AGENTS").unwrap());
    let asked = programs.with_file_name("asked");
    handle
        .update(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            app.editor.raw.borrow_mut().insert(DRAFT);
            // Nobody is asked before the list opens.
            assert!(!asked.exists() && app.agents.found.is_empty());
        })
        .unwrap();

    // Keep Return down while the Settings row opens the next list.
    act(
        handle,
        cx,
        Command::Settings(crate::settings::Command::Open),
    );
    draw(handle, cx);
    select(handle, cx, "Chat model: Default…");
    enter(handle, cx, Some(false));
    until(handle, cx, "the agents after Settings", |app| {
        app.picker.is_some() && !app.settings_open() && !app.agents.checking
    })
    .await;
    draw(handle, cx);
    #[cfg(not(axio_appkit))]
    {
        enter(handle, cx, Some(true));
        #[cfg(target_os = "linux")]
        enter(handle, cx, Some(false));
        assert!(
            handle.read_with(cx, |app, _| app.picker.is_some()).unwrap(),
            "a held Return chose the first model"
        );
    }
    enter(handle, cx, None);
    let pair = |name: &str, state: &str| (name.to_owned(), state.to_owned());
    assert_eq!(
        heads(handle, cx),
        [
            pair("Axio", ""),
            pair("Claude Code", "Ready · 9.8.7"),
            pair("Codex", "Not signed in"),
        ]
    );

    // The command to sign in waits at the prompt of a new tab.
    select(handle, cx, "Sign in with Codex’s own program…");
    enter(handle, cx, Some(false));
    told(
        handle,
        cx,
        "Press Return in the terminal to sign in to Codex",
    )
    .await;
    // The terminal can echo input even before the shell has a prompt.
    until(handle, cx, "the command at the shell prompt", |app| {
        let shell = app.work().shell().unwrap();
        programs.with_file_name("shell-ready").exists()
            && shell
                .parser
                .screen()
                .contents()
                .contains("reef> codex login")
    })
    .await;
    draw(handle, cx);
    enter(handle, cx, Some(true));
    #[cfg(target_os = "linux")]
    {
        // X11 can repeat an unmarked down, with or without a quick up.
        enter(handle, cx, Some(false));
        enter(handle, cx, None);
        enter(handle, cx, Some(false));
    }
    enter(handle, cx, None);
    let before = std::fs::read_to_string(&asked).unwrap();
    assert!(
        !before.lines().any(|line| line == "codex login"),
        "{before}"
    );
    for key in ["space", "a", "g", "a", "i", "n"] {
        list_key(handle, cx, key);
    }
    until(handle, cx, "the edit before Return", |app| {
        app.work()
            .shell()
            .unwrap()
            .parser
            .screen()
            .contents()
            .contains("reef> codex login again")
    })
    .await;
    assert!(
        !std::fs::read_to_string(&asked)
            .unwrap()
            .lines()
            .any(|line| line == "codex login")
    );
    enter(handle, cx, Some(false));
    enter(handle, cx, None);
    until(handle, cx, "the edited command", |_| {
        std::fs::read_to_string(&asked)
            .unwrap()
            .lines()
            .any(|line| line == "codex login again")
    })
    .await;
    act(handle, cx, Command::Terminal(terminal::Command::Toggle));

    // A slow program cannot keep the user in the list or block the
    // other rows. Reopening it still waits for that same answer.
    let wait = programs.with_file_name("wait");
    std::fs::write(&wait, "").unwrap();
    act(handle, cx, Command::Models(models::Command::Open));
    until(handle, cx, "the slow version check", |app| {
        app.picker.is_some() && programs.with_file_name("waiting").exists()
    })
    .await;
    draw(handle, cx);
    assert_eq!(heads(handle, cx)[1], pair("Claude Code", "Checking…"));
    let first = handle.read_with(cx, |app, _| on(app).to_owned()).unwrap();
    list_key(handle, cx, "down");
    assert!(handle.read_with(cx, |app, _| on(app) != first).unwrap());
    for key in ["c", "l", "a", "u", "d", "e"] {
        list_key(handle, cx, key);
    }
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.field.text(), "claude");
            app.update_picker(0, w, cx);
            assert!(app.agents.checking);
        })
        .unwrap();
    select(handle, cx, "Its own default, Claude Code");
    list_key(handle, cx, "escape");
    assert!(
        handle
            .read_with(cx, |app, _| app.picker.is_none() && app.agents.checking)
            .unwrap()
    );
    act(handle, cx, Command::Models(models::Command::Open));
    until(handle, cx, "the list while waiting", |app| {
        app.picker.is_some()
    })
    .await;
    std::fs::remove_file(wait).unwrap();
    until(handle, cx, "the slow program’s answer", |app| {
        !app.agents.checking
    })
    .await;
    draw(handle, cx);

    // The result of Check again replaces its own row, with no selection.
    assert_eq!(heads(handle, cx)[2], pair("Codex", "Not signed in"));
    std::fs::write(programs.with_file_name("signed-in"), "").unwrap();
    pick(handle, cx, "Check again, Codex");
    until(handle, cx, "the new status", |app| {
        app.picker.is_some() && !app.agents.checking
    })
    .await;
    draw(handle, cx);
    handle
        .read_with(cx, |app, _| {
            assert!(app.picker.as_ref().unwrap().choice().is_none());
        })
        .unwrap();
    let log = std::fs::read_to_string(&asked).unwrap();
    let logins: Vec<_> = log
        .lines()
        .filter(|line| line.starts_with("codex login") && *line != "codex login status")
        .collect();
    assert_eq!(logins, ["codex login again"]);
    assert_eq!(
        log.lines()
            .filter(|line| *line == "codex login status")
            .count(),
        3
    );
    assert_eq!(heads(handle, cx)[2], pair("Codex", "Ready · 9.8.7"));

    // Two rows read alike here, one for each agent.
    list_key(handle, cx, "up");
    hears(handle, cx, "Its own default, Codex");
    pick(handle, cx, "Its own default, Claude Code");
    says(handle, cx, "use Claude Code. Nothing sent.").await;
    handle
        .read_with(cx, |app, _| {
            let choice = &app.project().chat().agent.choice;
            assert_eq!(choice.agent.as_ref().unwrap().id, "claude");
            assert_eq!(app.editor.text(), DRAFT);
            assert!(app.project().chat().agent.history.is_empty());
        })
        .unwrap();
    #[cfg(target_os = "macos")]
    super::accessible(handle, cx, "Agent and model for this chat, Claude Code, ");
    for percent in [100, 150] {
        fits(handle, cx, percent);
    }
    asks_first(handle, cx, &programs).await;
    act(handle, cx, Command::Terminal(terminal::Command::Toggle));
    act(handle, cx, Command::Terminal(terminal::Command::Toggle));
    eprintln!("Agent choice passed.");
}
