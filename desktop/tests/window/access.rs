// Sends through the real dialog, engine and work loop. The fixture's script
// asks for one file change and one command in every turn.
use super::interaction::{draw, wait_for_answer};
use super::{AsyncApp, Axio, Command, WindowHandle, list_key};
use crate::agent::Mode;
use std::time::{Duration, Instant};

fn send(handle: WindowHandle<Axio>, cx: &mut AsyncApp, prompt: &str) -> bool {
    let asked = handle
        .update(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            app.editor.raw.borrow_mut().insert(prompt);
            app.act(Command::Ask, w, cx);
            assert_eq!(app.confirming, w.has_active_prompt());
            app.confirming
        })
        .unwrap();
    draw(handle, cx);
    asked
}

// Escape cancels, and Tab reaches each choice in the order it is shown.
pub async fn answer(handle: WindowHandle<Axio>, cx: &mut AsyncApp, choice: usize) {
    for _ in 0..choice {
        list_key(handle, cx, "tab");
    }
    list_key(handle, cx, "enter");
    wait_for_answer(handle, cx).await;
}

pub async fn finish(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> &'static str {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let ended = handle
            .read_with(cx, |app, _| {
                let agent = &app.project().chat().agent;
                assert!(
                    agent.pending_review().is_none(),
                    "the work loop left an action waiting"
                );
                (!agent.running()).then(|| agent.history.last().unwrap().status)
            })
            .unwrap();
        if let Some(status) = ended {
            return status;
        }
        assert!(Instant::now() < end, "the turn did not end");
        cx.background_executor()
            .timer(Duration::from_millis(5))
            .await;
    }
}

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let root = handle
        .read_with(cx, |app, _| app.project().root.clone())
        .unwrap();
    let (made, seen) = (root.join("made.txt"), root.join("seen.txt"));
    let clear = || {
        for file in [&made, &seen] {
            std::fs::remove_file(file).unwrap();
        }
    };

    assert!(send(handle, cx, "first"), "a new chat must ask");
    answer(handle, cx, 0).await;
    handle
        .read_with(cx, |app, _| {
            let agent = &app.project().chat().agent;
            assert!(!agent.running() && agent.access.is_none() && agent.consent.is_none());
            assert_eq!(app.editor.text(), "first");
        })
        .unwrap();

    handle
        .update(cx, |app, w, cx| app.act(Command::Ask, w, cx))
        .unwrap();
    draw(handle, cx);
    answer(handle, cx, 3).await;
    assert_eq!(finish(handle, cx).await, "Complete");
    assert_eq!(std::fs::read_to_string(&seen).unwrap(), "tide\n");
    // This session wrote the other file, so it may not go missing under it.
    std::fs::remove_file(&seen).unwrap();

    assert!(!send(handle, cx, "second"), "the chat asked again");
    assert_eq!(finish(handle, cx).await, "Complete");
    clear();

    handle
        .update(cx, |app, w, cx| app.act(Command::NewChat, w, cx))
        .unwrap();
    assert!(!send(handle, cx, "third"), "a new chat here asked again");
    assert_eq!(finish(handle, cx).await, "Complete");
    clear();

    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Access, w, cx);
            assert!(app.confirming && w.has_active_prompt());
        })
        .unwrap();
    draw(handle, cx);
    answer(handle, cx, 1).await;
    handle
        .read_with(cx, |app, _| {
            assert!(app.project().chat().agent.access == Some(Mode::ReadOnly));
            assert!(app.work().chats[0].agent.access == Some(Mode::Alone));
            assert!(!app.work().running(), "changing access sent something");
        })
        .unwrap();
    assert!(!send(handle, cx, "fourth"), "read only asked again");
    assert_eq!(finish(handle, cx).await, "Tool refused");
    assert!(!made.exists() && !seen.exists());
    eprintln!("Access passed.");
    #[cfg(unix)]
    startup(handle, cx).await;
}

#[cfg(unix)]
async fn shows(handle: WindowHandle<Axio>, cx: &mut AsyncApp, text: &str) {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        let screen = handle
            .read_with(cx, |app, _| {
                app.work().shell().unwrap().parser.screen().contents()
            })
            .unwrap();
        if screen.contains(text) {
            return;
        }
        assert!(Instant::now() < end, "missing {text:?} on {screen:?}");
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
}

// The fixture's startup files set this prompt. A clean shell has its own.
#[cfg(unix)]
async fn startup(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, w, cx| app.act(Command::Doctor, w, cx))
        .unwrap();
    shows(handle, cx, "reef> ").await;
    let engine = crate::work::executable().unwrap();
    let typed = crate::work::doctor(&engine).unwrap();
    shows(handle, cx, std::str::from_utf8(&typed).unwrap()).await;
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::ToggleStartup, w, cx);
            app.act(Command::SavePreferences, w, cx);
            app.act(Command::ToggleStartup, w, cx);
            assert!(!app.bare_shell);
            app.load_preferences();
            assert!(app.bare_shell);
            let id = app.work().terminals.current();
            app.act(Command::NewTerminal(app.index, id), w, cx);
        })
        .unwrap();
    shows(handle, cx, "❯").await;
    handle
        .update(cx, |app, w, cx| {
            assert!(
                !app.work()
                    .shell()
                    .unwrap()
                    .parser
                    .screen()
                    .contents()
                    .contains("reef")
            );
            app.act(Command::ClearPreferences, w, cx);
            app.close_shells();
        })
        .unwrap();
    eprintln!("Startup files passed.");
}
