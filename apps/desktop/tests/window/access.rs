// Sends through the real dialog, engine and work loop. The fixture's script
// asks for one file change and one command in every turn.
use super::interaction::{draw, wait_for_answer};
use super::{AsyncApp, Axio, Command, WindowHandle, list_key};
use crate::agent::Mode;
use crate::choice::Catalogue;
#[cfg(unix)]
use crate::terminal;
use crate::work::queue::Flow;
use crate::{chats, prompt, settings, turns};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn send(handle: WindowHandle<Axio>, cx: &mut AsyncApp, prompt: &str) -> bool {
    let asked = handle
        .update(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            app.editor.raw.borrow_mut().insert(prompt);
            app.act(Command::Turns(turns::Command::Ask), w, cx);
            assert_eq!(app.confirming, w.has_active_prompt());
            app.confirming
        })
        .unwrap();
    draw(handle, cx);
    asked
}

// Escape cancels, and Tab reaches each choice in the order it is shown.
pub fn choose(handle: WindowHandle<Axio>, cx: &mut AsyncApp, choice: usize) {
    for _ in 0..choice {
        list_key(handle, cx, "tab");
    }
    list_key(handle, cx, "enter");
}

// For an answer that leads to another question, use `choose` and
// `next_question`. The next one can be there before a look sees this one gone.
pub async fn answer(handle: WindowHandle<Axio>, cx: &mut AsyncApp, choice: usize) {
    choose(handle, cx, choice);
    wait_for_answer(handle, cx).await;
}

/// Waits for the question with this title.
pub async fn next_question(handle: WindowHandle<Axio>, cx: &mut AsyncApp, title: &str) {
    let end = Instant::now() + Duration::from_secs(20);
    while !handle
        .update(cx, |app, w, cx| {
            (app.confirming || app.closing)
                && w.has_active_prompt()
                && crate::decision::latest_title(cx) == title
        })
        .unwrap()
    {
        assert!(Instant::now() < end, "nothing asked: {title}");
        cx.background_executor()
            .timer(Duration::from_millis(5))
            .await;
    }
    draw(handle, cx);
}

/// Takes every setting back to its default.
pub async fn reset(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    super::pictures::act(handle, cx, Command::Settings(settings::Command::Reset));
    next_question(handle, cx, "Reset settings?").await;
    answer(handle, cx, 1).await;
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
        .update(cx, |app, w, cx| {
            app.act(Command::Turns(turns::Command::Ask), w, cx)
        })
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
    clicks_to_the_front(handle, cx).await;
    holds(handle, cx).await;
    clear();

    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Chats(chats::Command::New), w, cx)
        })
        .unwrap();
    assert!(!send(handle, cx, "third"), "a new chat here asked again");
    assert_eq!(finish(handle, cx).await, "Complete");
    clear();

    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Turns(turns::Command::Access), w, cx);
            assert!(app.confirming && w.has_active_prompt());
        })
        .unwrap();
    draw(handle, cx);
    answer(handle, cx, 1).await;
    handle
        .update(cx, |app, w, cx| {
            assert!(app.editor.focused(w, cx), "the question kept the keyboard");
            assert!(app.project().chat().agent.access == Some(Mode::ReadOnly));
            assert!(app.work().chats[0].agent.access == Some(Mode::Alone));
            assert!(!app.work().running(), "changing access sent something");
        })
        .unwrap();
    paused(handle, cx).await;
    assert!(!made.exists() && !seen.exists());
    web_search(handle, cx).await;
    whose(handle, cx).await;
    another_turn_ends(handle, cx).await;
    eprintln!("Access passed.");
    #[cfg(unix)]
    startup(handle, cx).await;
}

// The switch belongs to one chat, asks before it goes on, and does not
// survive work without asking. Nothing here sends a turn.
async fn web_search(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    async fn choose(
        handle: WindowHandle<Axio>,
        cx: &mut AsyncApp,
        command: Command,
        choice: usize,
    ) {
        handle
            .update(cx, |app, w, cx| {
                app.act(command, w, cx);
                assert!(app.confirming && w.has_active_prompt());
            })
            .unwrap();
        draw(handle, cx);
        answer(handle, cx, choice).await;
    }
    let on = |cx: &mut AsyncApp| {
        handle
            .read_with(cx, |app, _| app.project().chat().agent.web_search())
            .unwrap()
    };

    choose(handle, cx, Command::Turns(turns::Command::WebSearch), 0).await;
    assert!(!on(cx), "Cancel switched web search on");
    choose(handle, cx, Command::Turns(turns::Command::WebSearch), 1).await;
    assert!(on(cx), "web search did not go on");
    draw(handle, cx);

    choose(handle, cx, Command::Turns(turns::Command::Access), 0).await;
    assert!(on(cx), "Cancel switched web search off");
    choose(handle, cx, Command::Turns(turns::Command::Access), 3).await;
    assert!(!on(cx), "a chat that works without asking can search");
    handle
        .update(cx, |app, w, cx| {
            let said = &app.notice.text;
            assert!(said.contains("Web search is off now"), "{said}");
            app.act(Command::Turns(turns::Command::WebSearch), w, cx);
            assert!(!app.confirming && !w.has_active_prompt());
        })
        .unwrap();

    choose(handle, cx, Command::Turns(turns::Command::Access), 1).await;
    assert!(!on(cx), "web search came back by itself");
    choose(handle, cx, Command::Turns(turns::Command::WebSearch), 1).await;
    let searching = handle
        .update(cx, |app, w, cx| {
            let chat = app.project().selected;
            app.act(Command::Chats(chats::Command::New), w, cx);
            chat
        })
        .unwrap();
    assert!(!on(cx), "a new chat can search");
    handle
        .update(cx, |app, w, cx| {
            assert!(app.work().chats[searching].agent.web_search());
            app.act(
                Command::Chats(chats::Command::Show(app.index, searching)),
                w,
                cx,
            );
            // Off needs no question.
            app.act(Command::Turns(turns::Command::WebSearch), w, cx);
            assert!(!app.confirming && !w.has_active_prompt());
            assert!(!app.work().running(), "the switch sent something");
        })
        .unwrap();
    assert!(!on(cx), "web search stayed on");
    eprintln!("Web search switch passed.");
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

pub fn clear_draft(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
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

// The questions about its rights name the chat, whose name can be somebody
// else's text, and an answer never goes to the chat that is there instead.
async fn whose(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    const ELSEWHERE: &str = "Nothing changed. That chat is no longer on screen.";
    handle
        .update(cx, |app, _, _| {
            app.project_mut().chat_mut().custom_title =
                "Tide\ntables\u{202e}” Allows everything.".into();
        })
        .unwrap();
    let ask = |cx: &mut AsyncApp, question| {
        handle
            .update(cx, |app, w, cx| {
                app.notice.problem = None;
                app.act(Command::Turns(question), w, cx);
                assert!(app.confirming && w.has_active_prompt());
                let detail = crate::decision::latest_detail(cx);
                let name = "In this chat: “Tide tables’ Allows everything.”\n\n";
                assert!(detail.starts_with(name), "the chat has no name: {detail}");
            })
            .unwrap();
        draw(handle, cx);
    };
    for (question, choice) in [(turns::Command::Access, 3), (turns::Command::WebSearch, 1)] {
        // Another chat got its place in the list.
        ask(cx, question.clone());
        let own = handle
            .update(cx, |app, _, _| std::mem::take(app.project_mut().chat_mut()))
            .unwrap();
        answer(handle, cx, choice).await;
        handle
            .update(cx, |app, _, _| {
                let agent = &app.project().chat().agent;
                assert!(agent.access.is_none() && !agent.web_search());
                assert_eq!(app.notice.problem.as_deref(), Some(ELSEWHERE));
                *app.project_mut().chat_mut() = own;
            })
            .unwrap();
        // Another one is on screen.
        ask(cx, question);
        let own = handle
            .update(cx, |app, _, _| {
                let own = app.project().selected;
                app.project_mut().new_chat();
                own
            })
            .unwrap();
        answer(handle, cx, choice).await;
        handle
            .update(cx, |app, w, cx| {
                let agent = &app.work().chats[own].agent;
                assert!(agent.access == Some(Mode::ReadOnly) && !agent.web_search());
                let agent = &app.project().chat().agent;
                assert!(agent.access == Some(Mode::ReadOnly) && !agent.web_search());
                assert_eq!(app.notice.problem.take().as_deref(), Some(ELSEWHERE));
                app.act(Command::Chats(chats::Command::Show(app.index, own)), w, cx);
            })
            .unwrap();
    }
    eprintln!("Questions about one chat passed.");
}

// While the question is open, the turn that a queued message waits for ends.
// It is still the same chat, and the message goes with what the user chose.
async fn another_turn_ends(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let made = handle
        .update(cx, |app, w, cx| {
            // One that never saw the file, or the engine would miss it.
            app.act(Command::Chats(chats::Command::New), w, cx);
            let _ = app.project_mut().chat_mut().agent.agree(Mode::Alone);
            app.focus_editor(w, cx);
            app.editor.raw.borrow_mut().insert("the other turn");
            app.act(Command::Turns(turns::Command::Ask), w, cx);
            assert!(app.work().running());
            app.act(Command::Chats(chats::Command::New), w, cx);
            app.focus_editor(w, cx);
            app.editor.raw.borrow_mut().insert("waits for it");
            app.act(Command::Prompt(prompt::Command::QueueFollowUp), w, cx);
            let chat = app.project().chat();
            assert_eq!(chat.follow_ups.len(), 1);
            assert_eq!(chat.queue_state(), "Waiting to send");
            app.act(Command::Turns(turns::Command::Access), w, cx);
            assert!(app.confirming && w.has_active_prompt());
            app.project().root.join("made.txt")
        })
        .unwrap();
    draw(handle, cx);
    until(handle, cx, "the other turn", |app| !app.work().running()).await;
    std::fs::remove_file(&made).unwrap();
    std::fs::remove_file(made.with_file_name("seen.txt")).unwrap();
    // An edit to the waiting message does not change whose rights these are.
    handle
        .update(cx, |app, _, _| {
            let chat = app.project_mut().chat_mut();
            chat.recall_next().unwrap();
            chat.note.push_str(" here");
            chat.queue().unwrap();
            assert_eq!(chat.queue_state(), "Waiting to send");
        })
        .unwrap();
    answer(handle, cx, 1).await;
    until(handle, cx, "the queued message", |app| {
        app.project().chat().follow_ups.is_empty()
    })
    .await;
    finish(handle, cx).await;
    handle
        .read_with(cx, |app, _| {
            let agent = &app.project().chat().agent;
            assert!(agent.access == Some(Mode::ReadOnly));
            assert_eq!(&*agent.history.last().unwrap().prompt, "waits for it here");
            assert_eq!(app.notice.problem, None);
        })
        .unwrap();
    assert!(
        !made.exists(),
        "the message went with the rights from before"
    );
    eprintln!("An answer during another turn passed.");
}

// Messages queued during a turn go out in order, also while another chat is
// on screen. No draft moves.
async fn queue(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    type_and(
        handle,
        cx,
        vec![
            ("opening", Command::Turns(turns::Command::Ask)),
            // The key that sends queues while this chat works.
            ("next", Command::Turns(turns::Command::Ask)),
            ("last", Command::Prompt(prompt::Command::QueueFollowUp)),
            ("still typing", Command::Chats(chats::Command::New)),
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
        .update(cx, |app, w, cx| {
            app.act(Command::Chats(chats::Command::Show(project, 0)), w, cx)
        })
        .unwrap();
    clear_draft(handle, cx);
}

/// The click that brings the window back. macOS and Wayland mark its press.
/// Windows sends the press before it says that the window is in front.
pub fn click_to_the_front(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    position: gpui::Point<gpui::Pixels>,
    marked: bool,
) {
    use crate::runner::front::FRONT;
    let down = gpui::MouseDownEvent {
        position,
        first_mouse: marked,
        click_count: 1,
        ..Default::default()
    };
    let up = gpui::MouseUpEvent {
        position,
        click_count: 1,
        ..Default::default()
    };
    FRONT.set(marked);
    gpui::AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| {
            w.dispatch_event(gpui::PlatformInput::MouseDown(down), cx);
            FRONT.set(true);
            w.dispatch_event(gpui::PlatformInput::MouseUp(up), cx);
        })
        .unwrap();
    draw(handle, cx);
}

// The click that brings the window back sends nothing, queues nothing and runs
// no row of Commands. The next one does. Without a wait the turn can't end here.
async fn clicks_to_the_front(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let write = |cx: &mut AsyncApp, text: &str| {
        handle
            .update(cx, |app, w, cx| {
                app.focus_editor(w, cx);
                app.editor.raw.borrow_mut().insert(text);
                app.capture();
            })
            .unwrap();
        draw(handle, cx);
    };
    // Whether a list is open and a turn runs, the draft and the queue.
    let state = |cx: &AsyncApp| {
        handle
            .read_with(cx, |app, _| {
                let chat = app.project().chat();
                let queue = (chat.follow_ups.len(), chat.queue_state());
                let open = (app.picker.is_some(), chat.agent.running());
                (open, app.editor.text(), queue)
            })
            .unwrap()
    };
    let twice = |cx: &mut AsyncApp, at: gpui::Bounds<gpui::Pixels>, what: &str| {
        let before = state(cx);
        // Only that the window is behind stops these clicks, not that the
        // button is new.
        crate::runner::look();
        for marked in [true, false] {
            click_to_the_front(handle, cx, at.center(), marked);
            assert_eq!(state(cx), before, "a click to the front: {what}");
        }
        super::interaction::click(handle, cx, at.center(), 1);
        draw(handle, cx);
        assert_ne!(state(cx), before, "the next click: {what}");
        state(cx)
    };
    let button = |cx: &mut AsyncApp, id: &'static str| {
        crate::runner::drawn(handle, cx, &id.into()).expect(id)
    };
    let follows = "Sends after this turn";

    write(cx, "working");
    // Where the window draws nothing by itself, only this frame took Stop away,
    // and a click that comes right after that is not meant for Send.
    cx.background_executor().timer(crate::question::READ).await;
    let send = button(cx, "send");
    let now = twice(cx, send, "Send");
    assert_eq!(now, ((false, true), String::new(), (0, follows)));

    write(cx, "later");
    let title = "Queue follow-up in this chat";
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Commands, w, cx);
            app.field.set(title, (12, "Commands"), title.len(), "", cx);
            app.update_picker(0, w, cx);
            assert!(matches!(
                app.picker.as_ref().unwrap().choice(),
                Some(Command::Prompt(prompt::Command::QueueFollowUp))
            ));
        })
        .unwrap();
    draw(handle, cx);
    let row = handle
        .read_with(cx, |app, _| {
            let list = app.picker.as_ref().unwrap();
            assert_eq!(list.matches.len(), 1);
            list.scroll.bounds_for_item(0).unwrap()
        })
        .unwrap();
    let now = twice(cx, row, title);
    assert_eq!(now, ((false, true), String::new(), (1, follows)));

    // Close does nothing that somebody has to be protected from.
    for marked in [true, false] {
        handle
            .update(cx, |app, w, cx| app.act(Command::Commands, w, cx))
            .unwrap();
        draw(handle, cx);
        let close = button(cx, "dismiss-picker");
        click_to_the_front(handle, cx, close.center(), marked);
        assert!(!state(cx).0.0, "Commands stayed open");
    }

    write(cx, "after");
    let queue = button(cx, "queue");
    let now = twice(cx, queue, "Queue");
    assert_eq!(now, ((false, true), String::new(), (2, follows)));

    // The same button says Resume during a turn and Send next after it.
    handle
        .update(cx, |app, _, _| {
            app.project_mut().chat_mut().flow = Flow::Held;
        })
        .unwrap();
    let resume = button(cx, "send-queued");
    let now = twice(cx, resume, "Resume");
    assert_eq!(now, ((false, true), String::new(), (2, follows)));

    until(handle, cx, "the queued drafts", |app| {
        let chat = app.project().chat();
        !chat.agent.running() && chat.follow_ups.is_empty()
    })
    .await;
    handle
        .read_with(cx, |app, _| {
            let sent = prompts(app, app.project().selected);
            assert!(sent.ends_with(&["working", "later", "after"]), "{sent:?}");
        })
        .unwrap();
}

pub async fn until(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    what: &str,
    done: impl Fn(&Axio) -> bool,
) {
    let end = Instant::now() + Duration::from_secs(20);
    while !handle.read_with(cx, |app, _| done(app)).unwrap() {
        assert!(Instant::now() < end, "waited too long: {what}");
        cx.background_executor()
            .timer(Duration::from_millis(5))
            .await;
    }
}

// Long enough for the work loop to send what it should not.
async fn stays_put(handle: WindowHandle<Axio>, cx: &mut AsyncApp, state: &str) {
    cx.background_executor()
        .timer(Duration::from_millis(300))
        .await;
    handle
        .read_with(cx, |app, _| {
            let chat = app.project().chat();
            assert!(!chat.agent.running(), "sent while: {state}");
            assert_eq!(chat.follow_ups.len(), 1);
            assert_eq!(chat.queue_state(), state);
        })
        .unwrap();
}

fn models() -> Result<Catalogue, &'static str> {
    Catalogue::parse(
        r#"{"spec":"cove:shell","aliases":[],"credentials":"none","default":true,"reasoning":null}"#,
        r#"{"key":"reasoning","value":null}"#,
    )
}

fn agree(app: &mut Axio, provider: &str) {
    app.project_mut().chat_mut().agent.consent = Some(provider.into());
}

// What keeps a message back when its turn has come.
async fn holds(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    // Stop works on a message that is about to go, not only on a turn.
    handle
        .update(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            app.editor.raw.borrow_mut().insert("held");
            app.act(Command::Prompt(prompt::Command::QueueFollowUp), w, cx);
            app.act(Command::Prompt(prompt::Command::SendQueued), w, cx);
            assert_eq!(app.project().chat().queue_state(), "Waiting to send");
            app.act(Command::Turns(turns::Command::Stop), w, cx);
        })
        .unwrap();
    stays_put(handle, cx, "Paused").await;

    // The same goes while the engine lists its models. The check can end
    // with the queue stopped, a dialog open or another provider chosen.
    handle
        .update(cx, |app, w, cx| {
            let token = Arc::new(());
            let check = |app: &mut Axio| {
                app.project_mut().chat_mut().flow = Flow::Checking(token.clone());
                assert_eq!(app.project().chat().queue_state(), "Sending…");
            };
            agree(app, "cove");
            check(app);
            app.act(Command::Turns(turns::Command::Stop), w, cx);
            app.checked(&token, models(), w, cx);
            assert_eq!(app.project().chat().queue_state(), "Paused");

            check(app);
            app.confirming = true;
            app.checked(&token, models(), w, cx);
            assert_eq!(app.project().chat().queue_state(), "Waiting to send");
            app.confirming = false;
            app.act(Command::Turns(turns::Command::Stop), w, cx);

            agree(app, "reef");
            check(app);
            app.checked(&token, models(), w, cx);
            assert_eq!(app.project().chat().queue_state(), "Paused");
            let problem = app.notice.problem.take().unwrap();
            assert!(problem.contains("this provider"), "{problem}");
            assert!(!app.work().running());

            // Nothing is lost if the engine cannot start.
            agree(app, "cove");
            check(app);
            let gone = app.project().root.join("gone");
            let root = std::mem::replace(&mut app.project_mut().root, gone);
            app.checked(&token, models(), w, cx);
            app.project_mut().root = root;
            let problem = app.notice.problem.take().unwrap();
            assert!(problem.contains("Could not start"), "{problem}");
            let chat = app.project().chat();
            assert_eq!(&*chat.follow_ups[0].text, "held");
            assert_eq!(chat.queue_state(), "Paused");

            // With nothing in the way it goes, to the model that was checked.
            check(app);
            app.checked(&token, models(), w, cx);
            let chat = app.project().chat();
            assert!(chat.agent.running() && chat.follow_ups.is_empty());
            let answer = chat.agent.history.last().unwrap();
            assert_eq!(&*answer.prompt, "held");
            assert!(answer.used.contains("cove:shell"), "{}", answer.used);
        })
        .unwrap();
    finish(handle, cx).await;

    // A message waits for an open dialog and goes by itself afterwards.
    handle
        .update(cx, |app, w, cx| {
            agree(app, "");
            app.focus_editor(w, cx);
            app.editor.raw.borrow_mut().insert("after the dialog");
            app.act(Command::Prompt(prompt::Command::QueueFollowUp), w, cx);
            app.act(Command::Prompt(prompt::Command::SendQueued), w, cx);
            app.confirming = true;
        })
        .unwrap();
    stays_put(handle, cx, "Waiting to send").await;
    handle
        .update(cx, |app, _, _| app.confirming = false)
        .unwrap();
    until(handle, cx, "a send after a dialog", |app| {
        app.project().chat().follow_ups.is_empty()
    })
    .await;
    assert_eq!(finish(handle, cx).await, "Complete");

    // Another project can be on screen.
    type_and(
        handle,
        cx,
        vec![
            ("away", Command::Turns(turns::Command::Ask)),
            ("follows", Command::Prompt(prompt::Command::QueueFollowUp)),
        ],
    );
    let at = handle
        .update(cx, |app, w, cx| {
            let at = (app.index, app.project().selected);
            app.act(Command::Chats(chats::Command::Show(0, 0)), w, cx);
            assert_eq!(app.index, 0);
            at
        })
        .unwrap();
    until(handle, cx, "a send in another project", |app| {
        let chat = &app.projects[at.0].work.chats[at.1];
        !chat.agent.running() && chat.follow_ups.is_empty()
    })
    .await;
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Chats(chats::Command::Show(at.0, at.1)), w, cx);
            assert!(prompts(app, at.1).ends_with(&["away", "follows"]));
        })
        .unwrap();

    // A chat that never agreed to a provider asks before its first message.
    handle
        .update(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            app.editor.raw.borrow_mut().insert("held");
            app.act(Command::Prompt(prompt::Command::QueueFollowUp), w, cx);
            app.project_mut().chat_mut().agent.consent = None;
            app.act(Command::Prompt(prompt::Command::SendQueued), w, cx);
            assert!(app.confirming && w.has_active_prompt());
            assert_eq!(app.editor.text(), "held");
        })
        .unwrap();
    draw(handle, cx);
    answer(handle, cx, 0).await;

    // Nothing goes once what it may do has changed behind the question.
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Turns(turns::Command::Ask), w, cx);
            assert!(app.confirming && w.has_active_prompt());
            agree(app, "reef");
        })
        .unwrap();
    draw(handle, cx);
    answer(handle, cx, 1).await;
    handle
        .read_with(cx, |app, _| {
            assert!(!app.work().running());
            assert_eq!(app.editor.text(), "held");
            assert_eq!(
                app.notice.text,
                "Nothing sent. What this chat may do changed while Axio asked."
            );
        })
        .unwrap();
    handle
        .update(cx, |app, w, cx| {
            assert!(!app.work().running());
            agree(app, "");
            app.act(Command::Prompt(prompt::Command::QueueFollowUp), w, cx);
        })
        .unwrap();

    // A reply that ends while its queue waits for an edit is news.
    let (project, chat) = handle
        .update(cx, |app, w, cx| {
            app.act(Command::Prompt(prompt::Command::NextFollowUp), w, cx);
            app.act(Command::Turns(turns::Command::Ask), w, cx);
            assert!(app.work().running());
            app.editor.raw.borrow_mut().insert("edited");
            app.act(Command::Prompt(prompt::Command::QueueFollowUp), w, cx);
            app.act(Command::Prompt(prompt::Command::NextFollowUp), w, cx);
            let at = (app.index, app.project().selected);
            app.act(Command::Chats(chats::Command::New), w, cx);
            at
        })
        .unwrap();
    until(handle, cx, "the turn beside an edit", |app| {
        !app.work().running()
    })
    .await;
    handle
        .update(cx, |app, w, cx| {
            let from = &app.work().chats[chat];
            assert_eq!(from.queue_state(), "Waits for your edit");
            assert!(from.unread, "a finished reply went unnoticed");
            app.act(Command::Chats(chats::Command::Show(project, chat)), w, cx);
            assert_eq!(app.editor.text(), "edited");
        })
        .unwrap();
    clear_draft(handle, cx);
}

// A refused action pauses the queue. The user starts it again.
async fn paused(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    type_and(
        handle,
        cx,
        vec![
            ("fourth", Command::Turns(turns::Command::Ask)),
            ("fifth", Command::Prompt(prompt::Command::QueueFollowUp)),
            ("sixth", Command::Prompt(prompt::Command::QueueFollowUp)),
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
            app.act(Command::Prompt(prompt::Command::SendQueued), w, cx);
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
            app.act(Command::Prompt(prompt::Command::NextFollowUp), w, cx);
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
        .update(cx, |app, w, cx| {
            app.act(Command::Terminal(terminal::Command::Doctor), w, cx)
        })
        .unwrap();
    shows(handle, cx, "reef> ").await;
    let engine = crate::work::executable().unwrap();
    let typed = crate::terminal::doctor(&engine, crate::places::own_data().as_deref()).unwrap();
    shows(handle, cx, std::str::from_utf8(&typed).unwrap()).await;
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Terminal(terminal::Command::ToggleStartup), w, cx);
            assert!(app.bare_shell);
            app.bare_shell = false;
            app.load_preferences();
            assert!(app.bare_shell);
            let id = app.work().terminals.current();
            app.act(
                Command::Terminal(terminal::Command::New(app.index, id)),
                w,
                cx,
            );
        })
        .unwrap();
    shows(handle, cx, "❯").await;
    handle
        .update(cx, |app, _, _| {
            assert!(
                !app.work()
                    .shell()
                    .unwrap()
                    .parser
                    .screen()
                    .contents()
                    .contains("reef")
            );
            app.close_shells();
        })
        .unwrap();
    reset(handle, cx).await;
    assert!(!handle.read_with(cx, |app, _| app.bare_shell).unwrap());
    eprintln!("Startup files passed.");
}
