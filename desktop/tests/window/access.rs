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
async fn answer(handle: WindowHandle<Axio>, cx: &mut AsyncApp, choice: usize) {
    for _ in 0..choice {
        list_key(handle, cx, "tab");
    }
    list_key(handle, cx, "enter");
    wait_for_answer(handle, cx).await;
}

async fn finish(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> &'static str {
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
    queue(handle, cx).await;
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
    paused(handle, cx).await;
    assert!(!made.exists() && !seen.exists());
    eprintln!("Access passed.");
    #[cfg(unix)]
    startup(handle, cx).await;
}

fn type_and(handle: WindowHandle<Axio>, cx: &mut AsyncApp, steps: Vec<(&str, Command)>) {
    handle
        .update(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            for (text, command) in steps {
                app.editor.raw.borrow_mut().insert(text);
                app.act(command, w, cx);
            }
            assert!(app.work().running());
        })
        .unwrap();
}

fn clear_draft(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, _, _| {
            app.editor.select_all();
            app.editor.raw.borrow_mut().insert("");
        })
        .unwrap();
}

fn prompts(app: &Axio, chat: usize) -> Vec<&str> {
    let history = &app.work().chats[chat].agent.history;
    history.iter().map(|answer| &*answer.prompt).collect()
}

// Messages queued during a turn go out in order, also while another chat is
// on screen. No draft moves.
async fn queue(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    type_and(
        handle,
        cx,
        vec![
            ("opening", Command::Ask),
            ("next", Command::QueueFollowUp),
            ("last", Command::QueueFollowUp),
            ("still typing", Command::NewChat),
        ],
    );
    let project = handle
        .update(cx, |app, _, _| {
            assert_ne!(app.project().selected, 0);
            assert_eq!(app.work().chats[0].follow_ups.len(), 2);
            assert_eq!(app.work().chats[0].queue_state(), "Sends after this turn");
            app.editor.raw.borrow_mut().insert("elsewhere");
            app.index
        })
        .unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    while handle.read_with(cx, |app, _| app.work().running()).unwrap() {
        assert!(Instant::now() < end, "the queue did not end");
        cx.background_executor()
            .timer(Duration::from_millis(5))
            .await;
    }
    handle
        .read_with(cx, |app, _| {
            assert_eq!(prompts(app, 0)[2..], ["opening", "next", "last"]);
            let chat = &app.work().chats[0];
            assert!(chat.agent.history.iter().all(|a| a.complete()));
            assert!(chat.follow_ups.is_empty() && chat.unread);
            assert_eq!(chat.note, "still typing");
            assert_eq!(app.editor.text(), "elsewhere");
        })
        .unwrap();
    clear_draft(handle, cx);
    handle
        .update(cx, |app, w, cx| app.act(Command::Chat(project, 0), w, cx))
        .unwrap();
    clear_draft(handle, cx);
}

// A refused action pauses the queue. The user starts it again.
async fn paused(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    type_and(
        handle,
        cx,
        vec![
            ("fourth", Command::Ask),
            ("fifth", Command::QueueFollowUp),
            ("sixth", Command::QueueFollowUp),
        ],
    );
    assert_eq!(finish(handle, cx).await, "Tool refused");
    // Long enough for the work loop to send what it should not.
    cx.background_executor()
        .timer(Duration::from_millis(300))
        .await;
    handle
        .update(cx, |app, w, cx| {
            let chat = app.project().chat();
            assert!(!chat.agent.running(), "a refusal did not pause the queue");
            assert_eq!(chat.follow_ups.len(), 2);
            assert_eq!(chat.queue_state(), "Paused");
            app.act(Command::SendQueued, w, cx);
        })
        .unwrap();
    let end = Instant::now() + Duration::from_secs(5);
    while handle
        .read_with(cx, |app, _| app.project().chat().follow_ups.len() == 2)
        .unwrap()
    {
        assert!(Instant::now() < end, "Send next sent nothing");
        cx.background_executor()
            .timer(Duration::from_millis(5))
            .await;
    }
    assert_eq!(finish(handle, cx).await, "Tool refused");
    handle
        .read_with(cx, |app, _| {
            let chat = app.project().selected;
            assert!(prompts(app, chat).ends_with(&["fourth", "fifth"]));
            assert_eq!(app.project().chat().follow_ups.len(), 1);
        })
        .unwrap();
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::NextFollowUp, w, cx);
            assert_eq!(app.editor.text(), "sixth");
        })
        .unwrap();
    clear_draft(handle, cx);
    eprintln!("Queued sends passed.");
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
