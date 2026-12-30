// Chooses who works in a chat, from the real list. Two made-up programs stand
// in for the agents, on a search path that holds nothing else, so the trial
// never finds one that the person who runs it has.
use super::access::until;
use super::interaction::draw;
use super::pictures::{act, says, told};
use super::{AsyncApp, Axio, Command, WindowHandle, list_key};
use crate::{agents, models, terminal};
use std::path::PathBuf;

const DRAFT: &str = "Which reef is this?";

/// The heads of the open list with the state beside each.
fn heads(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> Vec<(String, String)> {
    handle
        .read_with(cx, |app, _| agents::heads(app.picker.as_ref().unwrap()))
        .unwrap()
}

/// Goes down the list with the arrow key and presses Return on one row.
fn pick(handle: WindowHandle<Axio>, cx: &mut AsyncApp, label: &str) {
    let rows = handle
        .read_with(cx, |app, _| app.picker.as_ref().unwrap().matches.len())
        .unwrap();
    for _ in 0..rows {
        if handle.read_with(cx, |app, _| on(app) == label).unwrap() {
            hears(handle, cx, label);
            return list_key(handle, cx, "enter");
        }
        list_key(handle, cx, "down");
    }
    panic!("no row {label:?}");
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

async fn open(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    act(handle, cx, Command::Models(models::Command::Open));
    until(handle, cx, "the agents", |app| {
        app.picker.is_some() && !app.agents.checking
    })
    .await;
    draw(handle, cx);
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

    open(handle, cx).await;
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
    pick(handle, cx, "Sign in with Codex’s own program…");
    told(
        handle,
        cx,
        "Press Return in the terminal to sign in to Codex",
    )
    .await;
    until(handle, cx, "the typed command", |app| {
        let shell = app.work().shell().unwrap();
        shell.parser.screen().contents().contains("codex login")
    })
    .await;
    let before = std::fs::read_to_string(&asked).unwrap();
    assert!(
        !before.lines().any(|line| line == "codex login"),
        "{before}"
    );
    act(handle, cx, Command::Terminal(terminal::Command::Toggle));

    // Once signed in, the list says so after another look.
    std::fs::write(programs.with_file_name("signed-in"), "").unwrap();
    open(handle, cx).await;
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
    act(handle, cx, Command::Terminal(terminal::Command::Toggle));
    act(handle, cx, Command::Terminal(terminal::Command::Toggle));
    eprintln!("Agent choice passed.");
}
