// Chooses who works in a chat, from the real list. Two made-up programs stand
// in for the agents, on a search path that holds nothing else, so the trial
// never finds one that the person who runs it has.
use super::access::{answer, next_question, until};
use super::interaction::{draw, wait_for_answer};
use super::pictures::{act, says};
use super::{AsyncApp, Axio, Command, WindowHandle, list_key, stay};
use crate::runner::{down, read_list, up};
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
    read_list(handle, cx);
    list_key(handle, cx, "enter");
}

// X11 can put a quick release just before an unmarked repeat.
fn repeat(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| {
            let keystroke = Keystroke::parse("enter").unwrap();
            w.dispatch_event(
                PlatformInput::KeyUp(KeyUpEvent {
                    keystroke: keystroke.clone(),
                }),
                cx,
            );
            w.dispatch_event(
                PlatformInput::KeyDown(KeyDownEvent {
                    keystroke,
                    is_held: false,
                    prefer_character_input: false,
                }),
                cx,
            );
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

// A reply about access belongs to an agent, even if the list of models
// for the next queued message has not come back yet.
async fn access(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    use crate::{agent::Mode, choice::Catalogue, turns, work::queue::Flow};
    use std::sync::Arc;

    for switch in [false, true] {
        let token = Arc::new(());
        let (home, list) = handle
            .update(cx, |app, w, cx| {
                app.notice.problem = None;
                let home = app.project().selected;
                let list = Catalogue::others(&app.project().root, app.agents.found.clone());
                app.project_mut().new_chat();
                app.switch_to_chat(w, cx);
                let chat = app.project_mut().chat_mut();
                let plan = list.plan(&chat.agent.choice).unwrap();
                let _ = chat.agent.agree(Mode::Alone);
                chat.agent.consent = Some(plan.provider().into());
                chat.note = "After the tide".into();
                chat.queue().unwrap();
                chat.flow = Flow::Checking(token.clone());
                (home, list)
            })
            .unwrap();
        act(handle, cx, Command::Turns(turns::Command::Access));
        next_question(handle, cx, "What may this chat do?").await;
        handle
            .update(cx, |app, _, _| {
                let p = app.project_mut();
                if switch {
                    assert!(!p.choose_for_chat(Default::default()));
                } else {
                    p.chat_mut().agent.choice.model = Some("local:reef".into());
                }
            })
            .unwrap();
        answer(handle, cx, 1).await;
        handle
            .update(cx, |app, w, cx| {
                let agent = &app.project().chat().agent;
                if switch {
                    assert!(agent.access.is_none());
                    assert_eq!(
                        app.notice.problem.as_deref(),
                        Some("Nothing changed. This chat now uses another agent. Access is set to “Asks when you send”. Choose again.")
                    );
                } else {
                    assert!(agent.access == Some(Mode::ReadOnly));
                }
                assert!(agent.consent.is_none());
                app.checked(&token, Ok(list), w, cx);
                let chat = app.project().chat();
                assert!(!chat.agent.running() && chat.agent.history.is_empty());
                assert_eq!(&*chat.follow_ups[0].text, "After the tide");
                if switch {
                    assert!(matches!(chat.flow, Flow::Held));
                } else {
                    assert_eq!(chat.queue_state(), "Paused");
                    assert!(app.notice.problem.as_deref().unwrap().contains("was not sent"));
                }
                app.notice.problem = None;
                app.project_mut().choose_chat(home);
                app.switch_to_chat(w, cx);
            })
            .unwrap();
    }
}

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let programs = PathBuf::from(std::env::var_os("AXIO_TRIAL_AGENTS").unwrap());
    let asked = programs.with_file_name("asked");
    #[cfg(target_os = "macos")]
    super::request_tree();
    handle
        .update(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            app.editor.raw.borrow_mut().insert(DRAFT);
            // Nobody is asked before the list opens.
            assert!(!asked.exists() && app.agents.found.is_empty());
        })
        .unwrap();

    // The setting takes a tap, never a held Return.
    let x11 = cx.update(|cx| cx.compositor_name()) == "X11";
    act(
        handle,
        cx,
        Command::Settings(crate::settings::Command::Open),
    );
    draw(handle, cx);
    let row = "Chat model…";
    super::settings_page::search(handle, cx, row);
    assert_eq!(
        handle
            .read_with(cx, |app, _| super::settings_page::value(app, row))
            .unwrap(),
        "Default"
    );
    super::interaction::hold(handle, cx, "enter", 2);
    draw(handle, cx);
    assert!(
        handle
            .read_with(cx, |app, _| app.settings_open() && app.picker.is_none())
            .unwrap()
    );
    list_key(handle, cx, "enter");
    until(handle, cx, "the agents after Settings", |app| {
        app.picker.is_some() && !app.settings_open() && !app.agents.checking
    })
    .await;
    draw(handle, cx);
    read_list(handle, cx);
    down(handle, cx, "enter", true);
    if x11 {
        down(handle, cx, "enter", false);
    }
    up(handle, cx, "enter");
    draw(handle, cx);
    assert!(
        handle.read_with(cx, |app, _| app.picker.is_some()).unwrap(),
        "a held Return chose the first model"
    );
    let pair = |name: &str, state: &str| (name.to_owned(), state.to_owned());
    assert_eq!(
        heads(handle, cx),
        [
            pair("Axio", ""),
            pair("Claude Code", "Ready · 9.8.7"),
            pair("Codex", "Not signed in"),
        ]
    );

    // Asking again keeps the list, and Settings below it.
    pick(handle, cx, "Check again, Codex");
    let over = |app: &Axio| app.picker.is_some() && app.settings_page().is_some();
    assert!(
        handle.read_with(cx, |app, _| over(app)).unwrap(),
        "Check again closed Settings"
    );
    until(handle, cx, "the second answer", |app| !app.agents.checking).await;
    draw(handle, cx);
    assert!(handle.read_with(cx, |app, _| over(app)).unwrap());

    // The command to sign in waits at the prompt of a new tab, where Settings
    // would cover it.
    select(handle, cx, "Sign in with Codex’s own program…");
    down(handle, cx, "enter", false);
    draw(handle, cx);
    // Dismissing the notice would move focus back to the message box.
    says(
        handle,
        cx,
        "Press Return in the terminal to sign in to Codex",
    )
    .await;
    handle
        .update(cx, |app, w, _| {
            assert!(!app.covered() && app.terminal_focus.is_focused(w));
        })
        .unwrap();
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
    down(handle, cx, "enter", true);
    if x11 {
        down(handle, cx, "enter", false);
        repeat(handle, cx);
    }
    up(handle, cx, "enter");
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
    list_key(handle, cx, "enter");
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
        4
    );
    assert_eq!(heads(handle, cx)[2], pair("Codex", "Ready · 9.8.7"));

    // Two rows read alike here, one for each agent.
    list_key(handle, cx, "up");
    hears(handle, cx, "Its own default, Codex");
    // Bringing the window back must not choose a model under the pointer.
    select(handle, cx, "Its own default, Claude Code");
    let id = handle
        .read_with(cx, |app, _| {
            let picker = app.picker.as_ref().unwrap();
            ("pick", picker.id(picker.matches[picker.selected]))
        })
        .unwrap();
    let at = crate::runner::drawn(handle, cx, &id.into())
        .unwrap()
        .center();
    for marked in [true, false] {
        super::access::click_to_the_front(handle, cx, at, marked);
        handle
            .read_with(cx, |app, _| {
                assert!(app.project().chat().agent.choice.agent.is_none());
                assert_eq!(on(app), "Its own default, Claude Code");
            })
            .unwrap();
    }
    super::interaction::click(handle, cx, at, 1);
    draw(handle, cx);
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
    access(handle, cx).await;
    act(handle, cx, Command::Terminal(terminal::Command::Toggle));
    act(handle, cx, Command::Terminal(terminal::Command::Toggle));
    // A choice from the list that Settings opened leads back to its row.
    stay::go(handle, cx, row).await;
    stay::list(handle, cx, row).await;
    until(handle, cx, "the agents over Settings", |app| {
        !app.agents.checking
    })
    .await;
    draw(handle, cx);
    pick(handle, cx, "Its own default, Codex");
    assert_eq!(stay::row(handle, cx), (row.into(), "Codex".into()));
    eprintln!("Agent choice passed.");
}
