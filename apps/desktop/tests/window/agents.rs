// Leaves agents at work, in each way the app can end, and starts it again.
// Each launch is its own process. The fixture checks the files in between.
use super::access::{answer, choose, click_to_the_front, finish, until};
use super::interaction::draw;
use super::{AsyncApp, Axio, Command, WindowHandle, list_key};
use crate::closing::{Agents, End};
use crate::project::Earlier;
use crate::runner::{answers, drawn, press, stand_in::ready};
use crate::{activity, chats, settings, turns};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::{Duration, Instant};

const THOUGHT: &str = "and then?";

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    match std::env::args().nth(4).unwrap().as_str() {
        "--keep" => keep(handle, cx).await,
        "--next" => next(handle, cx).await,
        "--crashed" => crashed(handle, cx).await,
        "--asked" => asked(handle, cx).await,
        "--place" => place(handle, cx).await,
        "--after" => after(handle, cx).await,
        "--commands" => {
            commands(handle, cx).await;
            tells(handle, cx).await;
            #[cfg(target_os = "linux")]
            saves_a_key(handle, cx).await;
        }
        "--ends" => ends(handle, cx).await,
        "--quit" => quit(handle, cx).await,
        "--back" => back(handle, cx).await,
        #[cfg(unix)]
        "--unheard" => super::unheard::run(handle, cx).await,
        mode => panic!("unknown mode {mode}"),
    }
    eprintln!("Agents passed.");
}

fn folder(name: &str) -> PathBuf {
    crate::drafts::data_dir()
        .unwrap()
        .with_file_name("agents")
        .join(name)
}

fn write(path: &str) -> Value {
    json!({"tool_call":{"id":path,"name":"write_file","arguments":{"path":path,"content":"tide\n"}}})
}

// The steps of a reply run only once all of it is there. So a pause begins a
// new one, or it would come before every step instead of between two.
fn script(calls: Value) {
    let calls = calls.as_array().unwrap();
    let mut replies: Vec<Vec<Value>> = vec![Vec::new()];
    for call in calls {
        if call.get("pause_ms").is_some() && !replies.last().unwrap().is_empty() {
            replies.push(Vec::new());
        }
        replies.last_mut().unwrap().push(call.clone());
    }
    replies.push(vec![json!({"text":"Finished."})]);
    let replies = json!({ "replies": replies });
    let file = std::env::var_os("AXIO_DEV_SCRIPT").unwrap();
    std::fs::write(file, replies.to_string()).unwrap();
}

// Sends in the chat on screen. `choice` is the button that says what the
// turn may do.
async fn send(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    prompt: &str,
    choice: usize,
    calls: Value,
) {
    script(calls);
    handle
        .update(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            app.editor.raw.borrow_mut().insert(prompt);
            app.act(Command::Turns(turns::Command::Ask), w, cx);
            assert!(app.confirming, "sent without asking");
            assert!(w.has_active_prompt(), "the system asked");
        })
        .unwrap();
    draw(handle, cx);
    answer(handle, cx, choice).await;
}

pub(super) async fn asks(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    until(handle, cx, "a question", |app| {
        app.project().chat().agent.pending_review().is_some()
    })
    .await;
}

fn close(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, w, cx| {
            assert!(!app.may_close(w, cx), "closed without asking");
            assert!(app.closing && w.has_active_prompt());
        })
        .unwrap();
    draw(handle, cx);
}

// The app ends with its window, maybe before the script does. So only the end
// of the window says that the script got there.
pub(super) fn passes_once_closed(cx: &mut AsyncApp) {
    cx.update(|cx| {
        cx.on_window_closed(|_, _| {
            eprintln!("Agents passed.");
            eprintln!("Window script completed.");
        })
    })
    .detach();
}

// The window goes with the last answer, and the app with the window.
async fn leaves(handle: WindowHandle<Axio>, cx: &mut AsyncApp, choice: usize) {
    passes_once_closed(cx);
    for _ in 0..choice {
        list_key(handle, cx, "tab");
    }
    list_key(handle, cx, "enter");
    let end = Instant::now() + Duration::from_secs(8);
    while handle.read_with(cx, |_, _| ()).is_ok() {
        assert!(Instant::now() < end, "the window stayed open");
        cx.background_executor()
            .timer(Duration::from_millis(5))
            .await;
    }
    std::process::exit(0);
}

// The first turn is still waiting for an answer. Make its choice
// impossible to save while another turn ends in the last read.
#[cfg(unix)]
fn failed_close(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    use crate::agent::{Mode, Who};
    use crate::project::FollowUp;
    use crate::work::queue::Flow;

    let first = runs();
    assert_eq!(first.len(), 1);
    let keep = first[0].join("keep");
    handle
        .update(cx, |app, w, cx| {
            let empty = std::mem::take(app.project_mut().chat_mut());
            for newer in [false, true] {
                let prompt = "Is it high tide?";
                let who = Who {
                    message: "0e7c1a52-5b0e-4a1f-9a55-3f0d2c6b8e11".into(),
                    id: "harbour-1".into(),
                    kind: "acp".into(),
                    name: "Harbour".into(),
                    program: "/opt/harbour".into(),
                    command: Vec::new(),
                    model: None,
                    effort: None,
                    anew: false,
                };
                let start = json!({"type":"turn.started","session":"bay","version":1});
                let receipt =
                    json!({"type":"agent.delivery","message":who.message,"state":"not_arrived"});
                let mut cmd = std::process::Command::new("/bin/sh");
                cmd.env_clear()
                    .current_dir(&app.project().root)
                    .env("AXIO_DIR", crate::drafts::data_dir().unwrap())
                    .args([
                        "-c",
                        &format!("printf '%s\\n' '{start}' '{receipt}'; exit 1"),
                    ]);
                let chat = app.project_mut().chat_mut();
                let turn = chat
                    .agent
                    .prepare_other(cmd, Mode::Review, who, prompt.into())
                    .unwrap();
                assert!(chat.launch(turn).is_ok());
                chat.agent.ask(true);
                chat.follow_ups
                    .push_back(FollowUp::new("And tomorrow?", crate::drafts::now()));
                app.display_chat(w, cx);
                if newer {
                    app.editor.raw.borrow_mut().insert(THOUGHT);
                }
                assert!(app.editor.focused(w, cx));
                let asked = app.chats().filter_map(|c| c.agent.target()).collect();
                let end = Instant::now() + Duration::from_secs(5);
                // Only the last read when closing can observe this turn ending.
                while app.project().chat().agent.running() {
                    // Each failed attempt moves the damaged choice aside.
                    std::fs::create_dir(&keep).unwrap();
                    assert_eq!(app.finish_closing(&Default::default(), &asked, &Agents::Work, w, cx), End::Open);
                    assert!(!keep.exists());
                    assert!(Instant::now() < end);
                    std::thread::sleep(Duration::from_millis(5));
                }
                let problem = app.notice.problem.as_deref().unwrap();
                assert!(
                    problem.starts_with("Your choice could not be saved"),
                    "{problem}"
                );
                let chat = app.project().chat();
                assert!(matches!(chat.flow, Flow::Held));
                assert_eq!(chat.follow_ups.len(), 1);
                assert_eq!(&*chat.follow_ups[0].text, "And tomorrow?");
                assert_eq!(chat.agent.history.len(), 1);
                assert_eq!(chat.agent.history[0].prompt, prompt);
                let expected = if newer { THOUGHT } else { prompt };
                assert_eq!(app.editor.text(), expected);
                assert_eq!(chat.note, expected);
                assert!(app.editor.focused(w, cx));
                assert_eq!(app.project_mut().chat_mut().take_back(), None);
                *app.project_mut().chat_mut() = Default::default();
                assert_eq!(runs(), first);
                app.notice = Default::default();
            }
            // Two messages have just failed at once, in chats off screen.
            let start = app.work().chats.len();
            let prompts = ["How high?", "How low?"];
            for prompt in prompts {
                let mut chat = crate::project::Chat::default();
                let mut answer = crate::agent::Answer::default();
                answer.prompt = prompt.into();
                chat.agent.history.push(answer);
                chat.agent.undelivered = true;
                app.work_mut().chats.push(chat);
            }
            let asked = app.chats().filter_map(|c| c.agent.target()).collect();
            std::fs::create_dir(&keep).unwrap();
            assert_eq!(app.finish_closing(&Default::default(), &asked, &Agents::Work, w, cx), End::Open);
            assert!(app.notice.problem.is_some());
            for (chat, prompt) in app.work().chats[start..].iter().zip(prompts) {
                assert_eq!(chat.note, prompt);
                assert!(!chat.agent.undelivered);
            }
            assert_eq!(
                app.notice.text,
                "2 messages didn’t arrive. Each is in its conversation. Any newer drafts are unchanged."
            );
            app.work_mut().chats.truncate(start);
            app.notice = Default::default();
            *app.project_mut().chat_mut() = empty;
            app.display_chat(w, cx);
        })
        .unwrap();
}

async fn keep(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    open(handle, cx, "shore");
    let calls = json!([write("made.txt"), write("more.txt"), write("last.txt")]);
    send(handle, cx, "first", 2, calls).await;
    asks(handle, cx).await;
    open(handle, cx, "reef");
    #[cfg(unix)]
    failed_close(handle, cx);
    send(
        handle,
        cx,
        "survey",
        3,
        json!([write("early.txt"), {"pause_ms": 1500}, write("late.txt")]),
    )
    .await;
    until(handle, cx, "both engines", |app| {
        app.chats()
            .filter(|c| c.agent.running())
            .all(|c| c.agent.session.is_some())
    })
    .await;
    let running = |app: &Axio| app.chats().filter(|c| c.agent.running()).count();
    // Neither Escape nor Cancel closes, stops or leaves anything, and a
    // stray key is Cancel.
    for key in ["escape", "enter", "space"] {
        close(handle, cx);
        list_key(handle, cx, key);
        super::interaction::wait_for_answer(handle, cx).await;
        handle
            .read_with(cx, |app, _| {
                assert_eq!(running(app), 2);
                assert!(app.chats().all(|c| c.agent.held().is_none()));
                assert!(app.projects[2].chat().agent.alone());
            })
            .unwrap();
        for turn in runs() {
            assert!(!turn.join("keep").exists() && !turn.join("stop").exists());
        }
    }
    // An answer covers only the turns that the question named.
    handle
        .update(cx, |app, w, cx| {
            let anyway = Agents::StopOrWork(Default::default());
            for agents in [Agents::Stop, anyway, Agents::Work] {
                let none = Default::default();
                let end = app.finish_closing(&none, &Default::default(), &agents, w, cx);
                assert_eq!(end, End::Open);
            }
            assert!(running(app) == 2 && app.notice.problem.is_some());
        })
        .unwrap();
    for turn in runs() {
        assert!(!turn.join("keep").exists() && !turn.join("stop").exists());
    }
    // Work that would be lost is asked about first, and then the agents.
    handle
        .update(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            app.editor.raw.borrow_mut().insert(THOUGHT);
        })
        .unwrap();
    close(handle, cx);
    continues(handle, cx, 1).await;
    assert!(runs().iter().all(|turn| !turn.join("keep").exists()));
    leaves(handle, cx, 2).await;
}

// Accepts that unsaved work is lost, and waits for the question about agents.
pub(super) async fn continues(handle: WindowHandle<Axio>, cx: &mut AsyncApp, choice: usize) {
    choose(handle, cx, choice);
    let end = Instant::now() + Duration::from_secs(3);
    loop {
        cx.background_executor()
            .timer(Duration::from_millis(50))
            .await;
        draw(handle, cx);
        let asked = handle
            .update(cx, |app, w, cx| {
                app.closing
                    && w.has_active_prompt()
                    && crate::decision::latest_title(cx).ends_with("keep working?")
            })
            .unwrap();
        if asked {
            break;
        }
        assert!(Instant::now() < end, "nothing asked about the agents");
    }
}

// The folders of the turns, oldest first.
fn runs() -> Vec<PathBuf> {
    let mut found: Vec<_> = std::fs::read_dir(crate::drafts::data_dir().unwrap().join("runs"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    found.sort();
    found
}

fn open(handle: WindowHandle<Axio>, cx: &mut AsyncApp, name: &str) {
    handle
        .update(cx, |app, w, cx| {
            app.capture();
            assert!(app.open(&folder(name), w, cx));
            app.display(w, cx);
        })
        .unwrap();
    draw(handle, cx);
}

// The rows of Activity, in the order of the page.
fn activity(app: &Axio) -> Vec<crate::ui::activity::Row> {
    let groups = crate::ui::activity::groups(&app.projects, &app.returned);
    groups.into_iter().flat_map(|(_, rows)| rows).collect()
}

// Waits for the page with what went on, and returns what the foot of the
// window says about it.
async fn listed(handle: WindowHandle<Axio>, cx: &mut AsyncApp, rows: usize) -> String {
    until(handle, cx, "the list of turns", |app| app.page.is_some()).await;
    draw(handle, cx);
    handle
        .read_with(cx, |app, _| {
            assert!(app.arrivals.is_none());
            assert_eq!(activity(app).len(), rows);
            app.notice.text.clone()
        })
        .unwrap()
}

// No project is open here. One turn finished meanwhile and one waited.
async fn next(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let said = listed(handle, cx, 2).await;
    assert_eq!(
        said,
        "While Axio was closed: 1 waiting for your answer, 1 finished."
    );
    list_key(handle, cx, "enter");
    handle
        .read_with(cx, |app, _| {
            assert!(app.project().root.ends_with("shore"));
            assert_eq!(app.returned.len(), 1);
            let chat = app.project().chat();
            assert_eq!(chat.prompts(), ["first"]);
            assert!(chat.earlier == Earlier::Shown);
            assert!(!app.project().root.join("made.txt").exists());
        })
        .unwrap();
    decide(handle, cx).await;
    assert_eq!(finish(handle, cx).await, "Complete");
    for name in ["made.txt", "more.txt", "last.txt"] {
        assert!(folder("shore").join(name).exists(), "{name}");
    }

    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Activity(activity::Command::List), w, cx)
        })
        .unwrap();
    draw(handle, cx);
    handle
        .update(cx, |app, w, cx| {
            let rows = activity(app);
            let away = rows.iter().find(|row| row.project == "reef");
            let command = away.unwrap().cmd.clone();
            assert!(matches!(
                command,
                Command::Activity(activity::Command::Returned(_))
            ));
            app.act(command.clone(), w, cx);
            assert!(app.project().root.ends_with("reef") && app.returned.is_empty());
            let last = app.project().chat().agent.history.last().unwrap();
            assert_eq!((last.status, last.text.as_str()), ("Complete", "Finished."));
            assert!(app.page.is_none());
            app.act(Command::Chats(chats::Command::Project(1)), w, cx);
            // A list can be older than the chat that now holds the turn.
            app.act(command, w, cx);
            assert!(app.project().root.ends_with("reef"));
            app.act(Command::Chats(chats::Command::Project(1)), w, cx);
        })
        .unwrap();
    draw(handle, cx);
    assert!(runs().is_empty(), "a turn that was read left its folder");

    // Works without asking, and the app crashes in the middle. The pause is
    // long enough for a slow computer to notice the first change in time.
    let calls = json!([write("second.txt"), {"pause_ms": 4000}, write("third.txt")]);
    send(handle, cx, "second", 3, calls).await;
    until(handle, cx, "the first change", |_| {
        folder("shore").join("second.txt").exists()
    })
    .await;
    assert!(
        !folder("shore").join("third.txt").exists(),
        "the crash came too late"
    );
    eprintln!("Agents passed.");
    eprintln!("Window script completed.");
    std::process::exit(0);
}

fn question(handle: WindowHandle<Axio>, cx: &AsyncApp) -> Option<(u64, u64)> {
    handle
        .read_with(cx, |app, _| {
            assert!(!app.confirming, "a second question followed");
            let (turn, review) = app.project().chat().agent.pending_review()?;
            assert!(!review.open, "a short change opened the full view");
            Some((turn, review.request))
        })
        .unwrap()
}

// Answers three questions, one after the other in the same place, and tries
// what must not count as an answer.
async fn decide(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    use super::interaction::{FRONT, hold, press_approve};
    let click = |cx: &mut AsyncApp, count| {
        press_approve(handle, cx, true, count);
        press_approve(handle, cx, false, count);
    };
    let restart = |cx: &mut AsyncApp| {
        handle
            .update(cx, |app, _, cx| {
                app.asked = None;
                cx.notify();
            })
            .unwrap();
        draw(handle, cx);
    };
    let first = question(handle, cx);
    assert!(first.is_some());
    restart(cx);
    click(cx, 1);
    assert_eq!(question(handle, cx), first, "an early click approved it");
    let approve = |cx: &mut AsyncApp| {
        let (turn, request) = first.unwrap();
        handle
            .update(cx, |app, w, cx| {
                app.act(
                    Command::Turns(turns::Command::DecideAction(turn, request, true)),
                    w,
                    cx,
                )
            })
            .unwrap();
        draw(handle, cx);
    };
    // The button is not the only guard.
    approve(cx);
    assert_eq!(question(handle, cx), first, "approved before it was read");
    // Pressed too early, and let go of in time.
    press_approve(handle, cx, true, 1);
    ready(handle, cx).await;
    press_approve(handle, cx, false, 1);
    assert_eq!(question(handle, cx), first, "an early press approved it");
    click(cx, 2);
    assert_eq!(question(handle, cx), first, "a double click approved it");

    FRONT.set(false);
    draw(handle, cx);
    click(cx, 1);
    assert_eq!(question(handle, cx), first, "approved from behind a window");
    FRONT.set(true);
    draw(handle, cx);
    click(cx, 1);
    assert_eq!(question(handle, cx), first, "the time did not start again");
    ready(handle, cx).await;
    // It did not draw while it was behind another window.
    handle
        .update(cx, |app, w, cx| app.switched_window(w, cx))
        .unwrap();
    click(cx, 1);
    assert_eq!(
        question(handle, cx),
        first,
        "a switch of windows was missed"
    );
    ready(handle, cx).await;
    // Commands covers the card, so it no longer counts as read. That
    // must not give Latest a way to take the question off screen.
    handle
        .update(cx, |app, w, cx| {
            assert!(app.asked.is_some());
            app.act(Command::Commands, w, cx);
        })
        .unwrap();
    draw(handle, cx);
    handle
        .update(cx, |app, w, cx| {
            assert!(app.asked.is_none());
            let title = "Jump to latest reply";
            assert!(!app.picker.as_ref().unwrap().entries.iter().any(|e| {
                e.label == title || matches!(e.command, Command::Chats(chats::Command::Latest))
            }));
            // A shortcut reaches Latest directly, even when its row is gone.
            app.act(Command::Chats(chats::Command::Latest), w, cx);
            assert!(app.asked.is_none());
            assert!(app.picker.is_some(), "the shortcut dismissed Commands");
            assert!(!app.editor.focused(w, cx));

            // A list opened before the review arrived can still have its row.
            app.picker
                .as_mut()
                .unwrap()
                .entries
                .push(crate::picker::Entry::new(
                    title.into(),
                    "",
                    Command::Chats(chats::Command::Latest),
                ));
            app.field.set(title, (12, "Commands"), title.len(), "", cx);
            app.update_picker(0, w, cx);
            assert!(matches!(
                app.picker.as_ref().unwrap().choice(),
                Some(Command::Chats(chats::Command::Latest))
            ));
            app.choose(w, cx);
            assert!(
                app.picker.is_some(),
                "Latest dismissed Commands over a card"
            );
            assert!(!app.editor.focused(w, cx));
        })
        .unwrap();
    list_key(handle, cx, "escape");
    draw(handle, cx);
    assert_eq!(question(handle, cx), first);
    ready(handle, cx).await;
    // A picker or a page covers the question.
    for (over, cmd) in [
        ("a picker", Command::Commands),
        ("Activity", Command::Activity(activity::Command::List)),
        ("Settings", Command::Settings(settings::Command::Open)),
    ] {
        handle.update(cx, |app, w, cx| app.act(cmd, w, cx)).unwrap();
        draw(handle, cx);
        approve(cx);
        assert_eq!(question(handle, cx), first, "approved behind {over}");
        // Trying to answer brings the chat back from under the page.
        if handle.read_with(cx, |app, _| app.covered()).unwrap() {
            list_key(handle, cx, "escape");
        }
        draw(handle, cx);
        click(cx, 1);
        assert_eq!(question(handle, cx), first, "{over} did not stop the time");
        ready(handle, cx).await;
    }
    // So does a question of Axio's own. The second click of a double one on its
    // Cancel can land here.
    close(handle, cx);
    list_key(handle, cx, "escape");
    super::interaction::wait_for_answer(handle, cx).await;
    draw(handle, cx);
    click(cx, 1);
    assert_eq!(
        question(handle, cx),
        first,
        "a question did not stop the time"
    );
    ready(handle, cx).await;
    // Another project with the same name changes what the question calls this
    // folder.
    let twin = folder("reef").join("shore");
    std::fs::create_dir(&twin).unwrap();
    let twin = crate::project::Project::open(&twin).unwrap();
    handle
        .update(cx, |app, _, _| app.projects.push(twin))
        .unwrap();
    draw(handle, cx);
    click(cx, 1);
    assert_eq!(question(handle, cx), first, "a new folder name was missed");
    handle
        .update(cx, |app, _, _| drop(app.projects.pop()))
        .unwrap();
    std::fs::remove_dir(folder("reef").join("shore")).unwrap();
    ready(handle, cx).await;

    // The button is the fourth control after the prompt.
    let focus = |cx: &mut AsyncApp| {
        handle
            .update(cx, |app, w, cx| {
                app.focus_editor(w, cx);
                for _ in 0..4 {
                    w.focus_next(cx);
                }
            })
            .unwrap();
        draw(handle, cx);
    };
    // The button keeps the keyboard while another window is in front.
    let pause = Duration::from_millis(150);
    for key in ["enter", "space"] {
        for behind in ["drawn", "not drawn"] {
            ready(handle, cx).await;
            focus(cx);
            if behind == "drawn" {
                FRONT.set(false);
                draw(handle, cx);
                FRONT.set(true);
            }
            handle
                .update(cx, |app, w, cx| app.switched_window(w, cx))
                .unwrap();
            cx.background_executor().timer(pause).await;
            hold(handle, cx, key, 0);
            let why = format!("{key} right after coming back approved it, {behind}");
            assert_eq!(question(handle, cx), first, "{why}");
        }
    }
    held_tab(handle, cx).await;
    quick_tabs(handle, cx).await;
    ready(handle, cx).await;
    focus(cx);
    for key in ["enter", "space"] {
        hold(handle, cx, key, 5);
        assert_eq!(question(handle, cx), first, "a held {key} approved it");
    }

    // The next question takes the place of this one during a press.
    press_approve(handle, cx, true, 1);
    let (turn, request) = first.unwrap();
    handle
        .update(cx, |app, w, cx| {
            app.act(
                Command::Turns(turns::Command::DecideAction(turn, request, true)),
                w,
                cx,
            )
        })
        .unwrap();
    asks(handle, cx).await;
    ready(handle, cx).await;
    let second = question(handle, cx);
    assert!(second.is_some() && second != first);
    press_approve(handle, cx, false, 1);
    assert_eq!(question(handle, cx), second, "an old press approved it");
    // The button that had the keyboard is gone, and no click ended on it. So
    // the conversation has the keyboard, where neither Enter answers, sends or
    // queues anything or changes the draft.
    let state = |cx: &AsyncApp| {
        let of = |app: &Axio, _: &gpui::App| {
            let chat = app.project().chat();
            let sent = (chat.agent.history.len(), chat.follow_ups.len());
            (app.editor.text(), sent)
        };
        handle.read_with(cx, of).unwrap()
    };
    handle
        .update(cx, |app, _, _| {
            app.editor.raw.borrow_mut().insert("a draft")
        })
        .unwrap();
    draw(handle, cx);
    let before = state(cx);
    assert_eq!(before.0, "a draft");
    for key in ["enter", "shift-enter"] {
        hold(handle, cx, key, 0);
        assert_eq!(question(handle, cx), second, "{key} answered it");
        assert_eq!(state(cx), before, "{key} did something");
    }
    handle
        .update(cx, |app, w, cx| {
            assert!(app.transcript.focused(w, cx));
        })
        .unwrap();
    super::access::clear_draft(handle, cx);
    draw(handle, cx);

    focus(cx);
    cx.background_executor()
        .timer(Duration::from_millis(150))
        .await;
    hold(handle, cx, "enter", 0);
    assert_ne!(question(handle, cx), second, "a tap of Enter was lost");
    asks(handle, cx).await;
    ready(handle, cx).await;
    click(cx, 1);
    assert_eq!(question(handle, cx), None, "the click was lost");
}

// A Tab that is held moves the keyboard once. The step after it could end on
// another button than the one somebody counted, so the time starts again.
async fn held_tab(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    use crate::runner::{down, up};
    let focused = |cx: &mut AsyncApp| {
        draw(handle, cx);
        gpui::AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| w.focused(cx))
            .unwrap()
    };
    let counts = |cx: &AsyncApp| {
        handle
            .read_with(cx, |app, _| app.asked.as_ref().is_some_and(|it| it.ready))
            .unwrap()
    };
    ready(handle, cx).await;
    handle
        .update(cx, |app, w, cx| app.focus_editor(w, cx))
        .unwrap();
    let before = focused(cx);
    down(handle, cx, "tab", false);
    let first = focused(cx);
    assert_ne!(first, before, "Tab moved nothing");
    for _ in 0..3 {
        down(handle, cx, "tab", false);
    }
    assert_eq!(focused(cx), first, "a held Tab moved the keyboard");
    up(handle, cx, "tab");
    assert!(!counts(cx), "the time did not start with the held Tab");
    ready(handle, cx).await;
    list_key(handle, cx, "tab");
    assert_ne!(focused(cx), first, "the next Tab was lost");
    assert!(!counts(cx), "the time did not start again");
    ready(handle, cx).await;
    list_key(handle, cx, "tab");
    draw(handle, cx);
    assert!(counts(cx), "a Tab alone started the time again");
}

// Tab and Shift+Tab right after it end where they began. On X11 the second can
// look like a repeat, and leaves the keyboard on the button that approves.
async fn quick_tabs(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    if cx.update(|cx| cx.compositor_name()) != "X11" {
        return;
    }
    let first = question(handle, cx);
    ready(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            for _ in 0..3 {
                w.focus_next(cx);
            }
        })
        .unwrap();
    draw(handle, cx);
    let keys = [("tab", 0, 60), ("shift-tab", 80, 140), ("enter", 350, 410)];
    crate::runner::timed(handle, cx, &keys, |_, cx| draw(handle, cx));
    assert_eq!(
        question(handle, cx),
        first,
        "it was approved after two Tabs"
    );
}

// A long command and one that runs another open in full, and then ask again.
async fn commands(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    use super::interaction::{press_approve, wait_for_answer};
    let shell = |command: &str| json!({"tool_call":{"id":command,"name":"shell","arguments":{"command":command}}});
    let long = format!("echo {}> long.txt", "tide ".repeat(200));
    let calls = [&long, "echo low > low.txt && echo tide > tide.txt"].map(shell);
    until(handle, cx, "the last chat", |app| {
        !app.projects.iter().any(|p| p.history.loading)
    })
    .await;
    send(handle, cx, "commands", 2, calls.into_iter().collect()).await;
    for (file, reason) in [
        ("long.txt", "did not fit"),
        ("tide.txt", "more than one command"),
    ] {
        asks(handle, cx).await;
        draw(handle, cx);
        press(handle, cx, "review-action");
        ready(handle, cx).await;
        let request = handle
            .read_with(cx, |app, _| {
                let shown = crate::transcript::blocks(app.project().chat(), false);
                let mut runs = shown.iter().flat_map(|b| &b.runs);
                assert!(runs.any(|r| r.text.contains(reason)), "{reason}");
                let (_, review) = app.project().chat().agent.pending_review().unwrap();
                assert!(review.open);
                review.request
            })
            .unwrap();
        for accept in [false, true] {
            press_approve(handle, cx, true, 1);
            press_approve(handle, cx, false, 1);
            handle
                .update(cx, |app, w, _| {
                    assert!(app.confirming && w.has_active_prompt(), "asked only once");
                    let (_, review) = app.project().chat().agent.pending_review().unwrap();
                    assert_eq!(review.request, request);
                })
                .unwrap();
            assert!(!folder("shore").join(file).exists());
            draw(handle, cx);
            answer(handle, cx, usize::from(accept)).await;
            wait_for_answer(handle, cx).await;
            if !accept {
                ready(handle, cx).await;
            }
        }
        until(handle, cx, "the command", |app| {
            let review = app.project().chat().agent.pending_review();
            review.is_none_or(|(_, review)| review.request != request)
        })
        .await;
    }
    assert_eq!(finish(handle, cx).await, "Complete");
    for file in ["long.txt", "low.txt", "tide.txt"] {
        assert!(folder("shore").join(file).exists(), "{file}");
        std::fs::remove_file(folder("shore").join(file)).unwrap();
    }
    allows(handle, cx).await;
}

// A command that the user allows runs again by itself, until they take that
// back.
async fn allows(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    use super::interaction::wait_for_answer;
    let shell = |id: &str, command: &str| json!({"tool_call":{"id":id,"name":"shell","arguments":{"command":command}}});
    let same = "echo tide >> again.txt";
    let calls = json!([
        shell("a", same),
        shell("b", same),
        shell("c", "echo reef"),
        shell("d", same)
    ]);
    script(calls);
    handle
        .update(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            app.editor.raw.borrow_mut().insert("again");
            app.act(Command::Turns(turns::Command::Ask), w, cx);
        })
        .unwrap();
    asks(handle, cx).await;
    draw(handle, cx);
    let (turn, request) = question(handle, cx).unwrap();
    let allow = gpui::ElementId::Name(format!("allow-command-{turn}-{request}").into());
    press(handle, cx, allow.clone());
    assert!(
        handle.read_with(cx, |app, _| !app.confirming).unwrap(),
        "allowed before it was read"
    );
    ready(handle, cx).await;
    // The button is the fourth control after the prompt.
    handle
        .update(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            for _ in 0..4 {
                w.focus_next(cx);
            }
        })
        .unwrap();
    draw(handle, cx);
    let confirming = |cx: &mut AsyncApp| handle.read_with(cx, |app, _| app.confirming).unwrap();
    for key in ["enter", "space"] {
        super::interaction::hold(handle, cx, key, 5);
        assert!(!confirming(cx), "a held {key} counted");
    }
    cx.background_executor()
        .timer(Duration::from_millis(150))
        .await;
    super::interaction::hold(handle, cx, "enter", 0);
    assert!(confirming(cx), "a tap of Enter was lost");
    draw(handle, cx);
    answer(handle, cx, 0).await;
    wait_for_answer(handle, cx).await;
    ready(handle, cx).await;
    for accept in [false, true] {
        press(handle, cx, allow.clone());
        handle
            .update(cx, |app, w, _| {
                assert!(app.confirming && w.has_active_prompt())
            })
            .unwrap();
        assert!(!folder("shore").join("again.txt").exists());
        draw(handle, cx);
        answer(handle, cx, usize::from(accept)).await;
        wait_for_answer(handle, cx).await;
        if !accept {
            ready(handle, cx).await;
        }
    }
    until(handle, cx, "the other command", |app| {
        let review = app.project().chat().agent.pending_review();
        review.is_some_and(|(_, review)| review.preview == "echo reef")
    })
    .await;
    let written = || std::fs::read_to_string(folder("shore").join("again.txt")).unwrap();
    assert_eq!(written().lines().count(), 2);
    let (turn, request) = question(handle, cx).unwrap();
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Turns(turns::Command::ForgetAllowed), w, cx);
            app.act(
                Command::Turns(turns::Command::DecideAction(turn, request, false)),
                w,
                cx,
            );
        })
        .unwrap();
    until(handle, cx, "the question again", |app| {
        let review = app.project().chat().agent.pending_review();
        review.is_some_and(|(_, review)| review.preview == same)
    })
    .await;
    let (turn, request) = question(handle, cx).unwrap();
    handle
        .update(cx, |app, w, cx| {
            app.act(
                Command::Turns(turns::Command::DecideAction(turn, request, false)),
                w,
                cx,
            )
        })
        .unwrap();
    finish(handle, cx).await;
    assert_eq!(written().lines().count(), 2);
    std::fs::remove_file(folder("shore").join("again.txt")).unwrap();
}

// What the helper says beside the work: which instruction file it follows and
// that a file it wrote has changed since. Each once, and the name opens the file.
async fn tells(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let ask = |cx: &mut AsyncApp, prompt: &str, calls: Value| {
        script(calls);
        handle
            .update(cx, |app, w, cx| {
                app.focus_editor(w, cx);
                app.editor.raw.borrow_mut().insert(prompt);
                app.act(Command::Turns(turns::Command::Ask), w, cx);
                assert!(app.project().chat().agent.running());
            })
            .unwrap();
    };
    let said = |cx: &mut AsyncApp, line: &str| {
        draw(handle, cx);
        handle
            .read_with(cx, |app, _| {
                let shown = crate::transcript::blocks(app.project().chat(), false);
                shown.iter().filter(|block| block.text() == line).count()
            })
            .unwrap()
    };
    let follows = "Following the instructions in AGENTS.md.";
    let changed = "Changed since Axio’s last edit: ebb.txt.";
    let [rules, file] = ["AGENTS.md", "ebb.txt"].map(|name| folder("shore").join(name));
    std::fs::write(&rules, "Write little.\n").unwrap();
    ask(cx, "write", json!([write("ebb.txt")]));
    asks(handle, cx).await;
    ready(handle, cx).await;
    for down in [true, false] {
        super::interaction::press_approve(handle, cx, down, 1);
    }
    until(handle, cx, "the approved change", |app| {
        app.project().chat().agent.pending_review().is_none()
    })
    .await;
    assert_eq!(finish(handle, cx).await, "Complete");
    assert_eq!((said(cx, follows), said(cx, changed)), (1, 0));

    std::fs::write(&file, "low\n").unwrap();
    for prompt in ["look", "look again"] {
        ask(cx, prompt, json!([{"text":"Low."}]));
        assert_eq!(finish(handle, cx).await, "Complete");
        assert_eq!((said(cx, follows), said(cx, changed)), (1, 1), "{prompt}");
    }
    assert!(offers(handle, cx, "./ebb.txt"));
    handle
        .update(cx, |app, w, cx| {
            app.follow("./ebb.txt", w, cx);
            assert_eq!(app.document.text().trim(), "low");
        })
        .unwrap();
    for file in [rules, file] {
        std::fs::remove_file(file).unwrap();
    }
}

// Only where the key goes to the trial's own data folder. Elsewhere it would
// reach the user's key store.
#[cfg(target_os = "linux")]
async fn saves_a_key(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let provider = crate::api_key::provider("opencode-go").unwrap();
    let asks = async |cx: &mut AsyncApp| {
        handle
            .update(cx, |app, w, cx| {
                app.act(
                    Command::Settings(settings::Command::ApiKey(provider)),
                    w,
                    cx,
                )
            })
            .unwrap();
        until(handle, cx, "the key question", |app| app.confirming).await;
        draw(handle, cx);
    };
    asks(cx).await;
    answer(handle, cx, 0).await;
    handle
        .update(cx, |app, w, cx| {
            let made_up = "test-0123456789-abcdef".to_owned();
            app.change_key(provider, Some(made_up), w, cx);
        })
        .unwrap();
    until(handle, cx, "the saved key", |app| {
        app.notice.text.contains("OpenCode Go key saved")
    })
    .await;
    asks(cx).await;
    answer(handle, cx, 2).await;
    until(handle, cx, "the removed key", |app| {
        app.notice.text.contains("OpenCode Go key removed")
    })
    .await;
}

// A turn worked alone, Axio crashed, and its next change is too long to show
// whole. No engine runs: the record says what one would have written.
pub async fn part_of_a_change(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let dir = crate::drafts::data_dir().unwrap().join("runs/000000000001");
    let mut folders = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut folders, 0o700);
    folders.recursive(true).create(&dir).unwrap();
    let root = handle
        .read_with(cx, |app, _| app.project().root.clone())
        .unwrap();
    let file = |name: &str, text: String| {
        use std::io::Write;
        let mut file = crate::disk::create(&dir.join(name)).unwrap();
        file.write_all(text.as_bytes()).unwrap();
        file
    };
    let about = json!({"format":1,"mode":"alone","prompt":"raise the tide","project":root,
        "session":null,"used":"","started":1});
    file("about", about.to_string());
    let part = "-low\n".repeat(400);
    let events = [
        json!({"type":"turn.started","session":"local-one","version":1}),
        json!({"type":"desktop.review","request":1,"call_id":"c1","tool":"write_file",
            "path":"wave.txt","part":part,"omitted":12_345}),
    ];
    file("record", events.map(|e| format!("{e}\n")).concat());
    let engine = file("lock", "held\n".into());
    engine.lock().unwrap();
    handle
        .update(cx, |app, w, cx| {
            app.project_mut().dock = None;
            app.project_mut().chat_mut().agent.attach(&dir).unwrap();
            app.watch_work(w, cx);
        })
        .unwrap();
    asks(handle, cx).await;
    draw(handle, cx);
    let (turn, request) = question(handle, cx).unwrap();
    let choose = |cx: &mut AsyncApp, command: Command| {
        handle
            .update(cx, |app, w, cx| app.act(command, w, cx))
            .unwrap();
        draw(handle, cx);
    };
    let press = |cx: &mut AsyncApp| {
        for down in [true, false] {
            super::interaction::press_approve(handle, cx, down, 1);
        }
        draw(handle, cx);
    };
    let asked_again = |cx: &AsyncApp| handle.read_with(cx, |app, _| app.confirming).unwrap();
    let answered = || dir.join("answer-1").exists();

    // No card, so there is nothing to approve before the part is open.
    choose(
        cx,
        Command::Turns(turns::Command::DecideAction(turn, request, true)),
    );
    assert!(!asked_again(cx) && !answered());

    choose(
        cx,
        Command::Turns(turns::Command::ReviewAction(turn, request, true)),
    );
    ready(handle, cx).await;
    handle
        .read_with(cx, |app, _| {
            let shown = &app.transcript.raw.borrow().text;
            for words in [
                "Review part of the changes to wave.txt",
                "Its last lines are not shown here",
                "12,345 more lines are not shown.",
            ] {
                assert!(shown.contains(words), "the review does not say: {words}");
            }
        })
        .unwrap();
    press(cx);
    assert!(asked_again(cx) && !answered(), "applied without a warning");
    answer(handle, cx, 0).await;
    assert!(!answered(), "Cancel applied it");

    // Going on approves only what comes after it. The chat offers it, not the
    // open part.
    let open = |open| Command::Turns(turns::Command::ReviewAction(turn, request, open));
    choose(cx, open(false));
    clicks_on_links(handle, cx).await;
    assert!(!asked_again(cx) && !answered(), "going on applied it");
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.project().chat().agent.held(), Some(turn));
        })
        .unwrap();

    choose(cx, open(true));
    ready(handle, cx).await;
    press(cx);
    answer(handle, cx, 1).await;
    let reply: Value =
        serde_json::from_slice(&std::fs::read(dir.join("answer-1")).unwrap()).unwrap();
    assert_eq!(reply, json!({"request":1,"allow":true}));

    handle
        .update(cx, |app, _, _| {
            app.project_mut().chat_mut().agent = Default::default()
        })
        .unwrap();
    engine.unlock().unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    draw(handle, cx);
    eprintln!("Part of a change passed.");
}

/// Where the last link that says `words` is in the conversation.
pub fn link(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    words: &str,
) -> gpui::Point<gpui::Pixels> {
    use gpui::EntityInputHandler;
    // The keyboard goes back from the last link and brings each into view.
    let (view, at) = handle
        .read_with(cx, |app, _| {
            let chosen = || {
                let text = app.transcript.raw.borrow();
                (text.text[text.range()] == *words)
                    .then(|| text.text[..text.range().start].encode_utf16().count() + 2)
            };
            app.transcript.enter(false);
            while chosen().is_none() {
                assert!(app.transcript.step(false), "no link: {words}");
            }
            (app.transcript.view.clone(), chosen().unwrap())
        })
        .unwrap();
    draw(handle, cx);
    gpui::AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| {
            view.update(cx, |pane, cx| {
                let place = pane.bounds_for_range(at..at, Default::default(), w, cx);
                place.expect("a link out of view").center()
            })
        })
        .unwrap()
}

// Both links stand side by side under a turn that waits. The click that brings
// the window back never goes on without asking. The link for Stop asks, and its
// buttons take that click without a question.
async fn clicks_on_links(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let alone = |cx: &AsyncApp| {
        handle
            .read_with(cx, |app, _| app.project().chat().agent.alone())
            .unwrap()
    };
    let (go_on, stop) = ("Go on without asking", "Stop");
    for marked in [true, false] {
        let at = link(handle, cx, go_on);
        click_to_the_front(handle, cx, at, marked);
        // A link is followed a moment later.
        let moment = std::time::Duration::from_millis(100);
        cx.background_executor().timer(moment).await;
        assert!(!alone(cx), "a click to the front went on without asking");
        let at = link(handle, cx, stop);
        click_to_the_front(handle, cx, at, marked);
        until(handle, cx, "the question before a stop", |app| {
            app.confirming
        })
        .await;
        answer(handle, cx, 0).await;
        for place in ["stop", "stop-head"] {
            // The header has its own only while the chat is covered. Each has
            // only just come up, so it says that the click came too soon.
            let covers = |cx: &mut AsyncApp, covered| {
                handle
                    .update(cx, |app, _, _| app.work_mut().expanded = covered)
                    .unwrap();
            };
            covers(cx, place == "stop");
            draw(handle, cx);
            covers(cx, place == "stop-head");
            let at = drawn(handle, cx, &place.into()).expect(place).center();
            click_to_the_front(handle, cx, at, marked);
            handle
                .update(cx, |app, w, _| {
                    assert!(!app.confirming && !w.has_active_prompt(), "{place} asked");
                    let turn = app.project().chat().agent.target();
                    assert!(turn.is_some(), "{place} stopped it too soon");
                    let told = &app.notice.text;
                    assert_eq!(told, "Click Stop again to stop this turn.", "{place}");
                    app.notice.settle();
                })
                .unwrap();
            covers(cx, false);
            draw(handle, cx);
        }
    }
    let at = link(handle, cx, go_on);
    super::interaction::click(handle, cx, at, 1);
    let goes_on = |app: &Axio| app.project().chat().agent.alone();
    until(handle, cx, "the turn that goes on", goes_on).await;
    draw(handle, cx);
}

// Started with the project, after a crash while its turn worked alone.
async fn crashed(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let said = listed(handle, cx, 1).await;
    assert_eq!(said, "While Axio was closed: 1 waiting for your answer.");
    list_key(handle, cx, "enter");
    let turn = handle
        .read_with(cx, |app, _| {
            assert!(app.project().root.ends_with("shore") && app.returned.is_empty());
            let chat = app.project().chat();
            assert_eq!(chat.prompts(), ["second"]);
            assert!(chat.earlier == Earlier::Waits && chat.transcript.is_none());
            chat.agent.held().expect("it went on by itself")
        })
        .unwrap();
    still_asks(handle, cx).await;
    // It goes on from its next question. The one that waited comes to the
    // front and stays with the user.
    let link = format!("axio:go-on/{turn}");
    assert!(offers(handle, cx, &link));
    handle
        .update(cx, |app, w, cx| {
            app.follow(&link, w, cx);
            let agent = &app.project().chat().agent;
            let (_, review) = agent.pending_review().unwrap();
            assert!(review.open && agent.alone());
        })
        .unwrap();
    still_asks(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            let (run, review) = app.project().chat().agent.pending_review().unwrap();
            app.act(
                Command::Turns(turns::Command::ReviewAction(run, review.request, false)),
                w,
                cx,
            );
        })
        .unwrap();
    draw(handle, cx);
    assert!(
        !offers(handle, cx, &link),
        "there is nothing left to choose"
    );
    // Kept with the question on screen, which was said to wait.
    close(handle, cx);
    leaves(handle, cx, 2).await;
}

// The work loop has time to answer for the user, and does not.
async fn still_asks(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    cx.background_executor()
        .timer(Duration::from_millis(300))
        .await;
    assert!(!folder("shore").join("third.txt").exists());
    for turn in runs() {
        assert!(!turn.join("answer-2").exists(), "it answered for the user");
    }
    draw(handle, cx);
}

fn offers(handle: WindowHandle<Axio>, cx: &mut AsyncApp, link: &str) -> bool {
    handle
        .read_with(cx, |app, _| {
            let shown = crate::transcript::blocks(app.project().chat(), false);
            let mut runs = shown.iter().flat_map(|b| &b.runs);
            runs.any(|r| r.href.as_deref() == Some(link))
        })
        .unwrap()
}

// The question waits in a project that is not open, and once it is.
async fn asked(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let said = listed(handle, cx, 1).await;
    assert_eq!(said, "While Axio was closed: 1 waiting for your answer.");
    handle
        .read_with(cx, |app, _| assert_eq!(app.returned.len(), 1))
        .unwrap();
    still_asks(handle, cx).await;
    list_key(handle, cx, "enter");
    let turn = handle
        .read_with(cx, |app, _| {
            assert!(app.project().root.ends_with("shore") && app.returned.is_empty());
            let agent = &app.project().chat().agent;
            assert!(agent.alone(), "it forgot that the user let it work on");
            agent.held().expect("it did not keep the question")
        })
        .unwrap();
    still_asks(handle, cx).await;
    assert!(!offers(handle, cx, &format!("axio:go-on/{turn}")));
    assert!(offers(handle, cx, &format!("axio:stop/{turn}")));
    ready(handle, cx).await;
    for down in [true, false] {
        super::interaction::press_approve(handle, cx, down, 1);
    }
    until(handle, cx, "the approved change", |app| {
        app.project().chat().agent.pending_review().is_none()
    })
    .await;
    assert_eq!(finish(handle, cx).await, "Complete");
    assert!(folder("shore").join("third.txt").exists());
    until(handle, cx, "the earlier messages", |app| {
        app.project().chat().transcript.is_some()
    })
    .await;
    draw(handle, cx);
    handle
        .update(cx, |app, w, cx| {
            let chat = app.project().chat();
            assert_eq!(chat.prompts(), ["first", "second"], "shown twice");
            assert_eq!(chat.agent.history.len(), 1);
            app.act(Command::Settings(settings::Command::KeepPlace), w, cx);
        })
        .unwrap();
    draw(handle, cx);
    answer(handle, cx, 1).await;

    // Quit with a draft that is kept, so only the agent is asked about.
    send(handle, cx, "third", 2, json!([write("fourth.txt")])).await;
    asks(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            app.editor.raw.borrow_mut().insert(THOUGHT);
        })
        .unwrap();
    close(handle, cx);
    leaves(handle, cx, 2).await;
}

// Opens where it left off, in the chat whose turn still waits.
async fn place(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    // It waited for the projects from the last launch. The question is on
    // screen, so no page opens over it.
    until(handle, cx, "what went on", |app| app.arrivals.is_none()).await;
    handle
        .read_with(cx, |app, _| {
            assert!(!app.covered(), "a page hid the question");
            assert!(app.notice.text.contains("1 waiting for your answer"));
            let rows = activity(app);
            assert!(
                rows.len() == 1 && matches!(rows[0].cmd, Command::Chats(chats::Command::Show(..)))
            );
        })
        .unwrap();
    asks(handle, cx).await;
    handle
        .update(cx, |app, _, _| {
            assert!(app.project().root.ends_with("shore"));
            let chat = app.project().chat();
            assert_eq!(chat.prompts(), ["third"]);
            assert_eq!(app.editor.text(), THOUGHT, "the draft left its chat");
            assert!(chat.agent.held().is_none() && !chat.agent.alone());
            assert_eq!(app.notice.problem, None);
            assert!(
                app.work()
                    .chats
                    .iter()
                    .filter(|c| !c.note.is_empty())
                    .count()
                    <= 1
            );
            app.editor.select_all();
            app.editor.raw.borrow_mut().insert("");
        })
        .unwrap();
    // The click that brings the window back is enough for Stop, once that has
    // been there for a while. It is there from this frame on.
    draw(handle, cx);
    cx.background_executor()
        .timer(Duration::from_millis(750))
        .await;
    let stop = drawn(handle, cx, &"stop".into()).expect("no Stop").center();
    click_to_the_front(handle, cx, stop, true);
    assert_eq!(finish(handle, cx).await, "Stopped");
    // The button that was clicked went with the turn.
    draw(handle, cx);
    assert!(answers(handle, cx), "no shortcut worked after Stop");
    until(handle, cx, "the earlier messages", |app| {
        app.project().chat().transcript.is_some()
    })
    .await;
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.project().chat().prompts(), ["first", "second", "third"]);
        })
        .unwrap();

    // Quitting can also stop them.
    send(
        handle,
        cx,
        "fourth",
        3,
        json!([{"pause_ms": 60000}, write("fourth.txt")]),
    )
    .await;
    until(handle, cx, "the engine", |app| {
        app.project().chat().agent.history.last().unwrap().status == "Thinking"
    })
    .await;
    close(handle, cx);
    leaves(handle, cx, 1).await;
}

// Nothing is left from the turn that the user stopped. The platform then
// ends the app in the middle of another, without a question.
async fn after(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    if std::env::args().nth(5).is_some() {
        let said = listed(handle, cx, 1).await;
        assert_eq!(said, "While Axio was closed: 1 stopped.");
        list_key(handle, cx, "enter");
        handle
            .read_with(cx, |app, _| {
                assert!(app.project().chat().agent.history.last().unwrap().status == "Stopped");
            })
            .unwrap();
        return;
    }
    until(handle, cx, "the last place", |app| {
        app.project().root.ends_with("shore") && !app.project().history.loading
    })
    .await;
    handle
        .read_with(cx, |app, _| {
            assert!(app.returned.is_empty() && app.arrivals.is_none());
            assert!(!app.covered() && !app.work().running());
        })
        .unwrap();
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Chats(chats::Command::New), w, cx)
        })
        .unwrap();
    send(
        handle,
        cx,
        "fifth",
        3,
        json!([{"pause_ms": 60000}, write("fourth.txt")]),
    )
    .await;
    until(handle, cx, "the engine", |app| {
        app.project().chat().agent.history.last().unwrap().status == "Thinking"
            && app.project().chat().agent.alone()
    })
    .await;
}

// Each turn ends while Axio asks about closing, so the answer can come before
// anybody has read what it did. The next launch has to say so.
async fn ends(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    if std::env::args().nth(5).is_some() {
        let said = listed(handle, cx, 2).await;
        assert_eq!(said, "While Axio was closed: 2 finished.");
        list_key(handle, cx, "enter");
        handle
            .read_with(cx, |app, _| {
                let last = app.project().chat().agent.history.last().unwrap();
                assert_eq!((last.status, last.text.as_str()), ("Complete", "Finished."));
            })
            .unwrap();
        return;
    }
    open(handle, cx, "shore");
    send(handle, cx, "sixth", 2, json!([write("sixth.txt")])).await;
    asks(handle, cx).await;
    close(handle, cx);
    ends_now(handle, cx, runs().pop().unwrap()).await;
    list_key(handle, cx, "escape");
    super::interaction::wait_for_answer(handle, cx).await;
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.project().chat().agent.history[0].status, "Complete");
        })
        .unwrap();
    until(handle, cx, "the folder to go", |_| runs().is_empty()).await;

    script(json!([write("seventh.txt")]));
    handle
        .update(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            app.editor.raw.borrow_mut().insert("seventh");
            app.act(Command::Turns(turns::Command::Ask), w, cx);
        })
        .unwrap();
    asks(handle, cx).await;
    open(handle, cx, "reef");
    send(handle, cx, "eighth", 2, json!([write("eighth.txt")])).await;
    asks(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            app.editor.raw.borrow_mut().insert(THOUGHT);
        })
        .unwrap();
    let turns = runs();
    assert_eq!(turns.len(), 2);
    close(handle, cx);
    ends_now(handle, cx, turns[0].clone()).await;
    continues(handle, cx, 1).await;
    ends_now(handle, cx, turns[1].clone()).await;
    leaves(handle, cx, 2).await;
}

// Keep and quit is for someone who would lose a draft. A turn that ended while
// Axio offered it stays for the next launch, also when Axio then has to ask
// about another agent.
async fn quit(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let beside = std::env::args().nth(5).is_some();
    open(handle, cx, "shore");
    let file = if beside { "tenth.txt" } else { "ninth.txt" };
    send(handle, cx, "ninth", 2, json!([write(file)])).await;
    asks(handle, cx).await;
    let turn = runs().pop().unwrap();
    if beside {
        open(handle, cx, "reef");
        send(handle, cx, "tenth", 2, json!([write("eleventh.txt")])).await;
        asks(handle, cx).await;
    }
    handle
        .update(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            app.editor.raw.borrow_mut().insert(THOUGHT);
        })
        .unwrap();
    close(handle, cx);
    ends_now(handle, cx, turn).await;
    if beside {
        continues(handle, cx, 2).await;
        leaves(handle, cx, 1).await;
    }
    leaves(handle, cx, 2).await;
}

async fn back(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let said = listed(handle, cx, 1).await;
    assert_eq!(said, "While Axio was closed: 1 finished.");
    list_key(handle, cx, "enter");
    handle
        .read_with(cx, |app, _| {
            assert!(app.project().root.ends_with("shore"));
            let last = app.project().chat().agent.history.last().unwrap();
            assert_eq!((last.status, last.text.as_str()), ("Complete", "Finished."));
            assert!(app.chats().any(|chat| chat.note == THOUGHT));
        })
        .unwrap();
}

// Answers from outside, as another window would, and waits for the turn.
async fn ends_now(handle: WindowHandle<Axio>, cx: &mut AsyncApp, turn: PathBuf) {
    let running = |app: &Axio| app.chats().filter(|c| c.agent.running()).count();
    let before = handle.read_with(cx, |app, _| running(app)).unwrap();
    std::fs::write(turn.join("answer-1"), "{\"request\":1,\"allow\":true}\n").unwrap();
    until(handle, cx, "the end of the turn", |app| {
        running(app) + 1 == before
    })
    .await;
}
