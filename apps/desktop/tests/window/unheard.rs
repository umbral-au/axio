// Agents whose folder takes no new file, so that neither an answer nor a stop
// gets to them. No engine runs: this process holds the lock that one would.
use super::access::{answer, choose, next_question, until};
use super::agents::{asks, continues, passes_once_closed};
use super::interaction::{draw, press_approve, wait_for_answer};
use super::{AsyncApp, Axio, Command, WindowHandle, list_key};
use crate::closing::{Agents, End};
use crate::runner::stand_in::ready;
use crate::{chats, prompt, turns};
use serde_json::{Value, json};
use std::fs::{File, Permissions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn set(dir: &Path, mode: u32) {
    std::fs::set_permissions(dir, Permissions::from_mode(mode)).unwrap();
}

// A turn of an earlier window, in the chat on screen.
fn begins(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    root: &Path,
    n: usize,
    events: &[Value],
) -> (PathBuf, File) {
    let data = crate::drafts::data_dir().unwrap();
    let dir = data.join(format!("runs/00000000000{n}"));
    let mut folders = std::fs::DirBuilder::new();
    folders.mode(0o700).recursive(true).create(&dir).unwrap();
    let file = |name: &str, text: String| {
        let mut file = crate::disk::create(&dir.join(name)).unwrap();
        file.write_all(text.as_bytes()).unwrap();
        file
    };
    let about = json!({"format":1,"mode":"review","prompt":format!("watch tide {n}"),
        "project":root,"session":null,"used":"","started":1});
    file("about", about.to_string());
    let started = json!({"type":"turn.started","session":format!("local-{n}"),"version":1});
    file("record", format!("{started}\n"));
    writes(&dir, events);
    let engine = file("lock", "held\n".into());
    engine.lock().unwrap();
    handle
        .update(cx, |app, w, cx| {
            app.project_mut().chat_mut().agent.attach(&dir).unwrap();
            app.watch_work(w, cx);
        })
        .unwrap();
    (dir, engine)
}

fn writes(dir: &Path, events: &[Value]) {
    let mut record = File::options()
        .append(true)
        .open(dir.join("record"))
        .unwrap();
    for event in events {
        writeln!(record, "{event}").unwrap();
    }
}

// The turn ends by itself.
fn ends(dir: &Path, n: usize, engine: &File) {
    let events = [
        json!({"type":"turn.ended","outcome":"completed"}),
        json!({"type":"result","version":1,"session":format!("local-{n}"),
            "turn_outcome":"completed","outcome":"completed","exit_code":0,
            "cleanup":"complete"}),
    ];
    writes(dir, &events);
    engine.unlock().unwrap();
}

// One that waits for a yes to a command.
async fn waits(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    root: &Path,
    n: usize,
) -> (PathBuf, File) {
    let event = json!({"type":"desktop.review","request":1,"call_id":"c1","tool":"shell",
        "path":"","preview":"echo tide"});
    let (dir, engine) = begins(handle, cx, root, n, &[event]);
    asks(handle, cx).await;
    ready(handle, cx).await;
    set(&dir, 0o500);
    (dir, engine)
}

// The turn goes on, its question still counts as read, and the window says why.
fn goes_on(handle: WindowHandle<Axio>, cx: &mut AsyncApp, dir: &Path, says: &[&str]) {
    handle
        .update(cx, |app, w, _| {
            assert!(!app.confirming && !app.closing && !w.has_active_prompt());
            let agent = &app.project().chat().agent;
            let (turn, review) = agent.pending_review().expect("the question is gone");
            assert!(app.has_read(turn, review.request), "it has to wait again");
            assert!(!review.open, "it would ask twice");
            assert_eq!(agent.history.last().unwrap().status, "Needs you");
            let problem = app.notice.problem.take().unwrap_or_default();
            for words in says {
                assert!(problem.contains(words), "{words}: {problem}");
            }
        })
        .unwrap();
    assert!(!dir.join("stop").exists() && !dir.join("answer-1").exists());
    draw(handle, cx);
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

async fn stop(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Turns(turns::Command::Stop), w, cx)
        })
        .unwrap();
    draw(handle, cx);
    answer(handle, cx, 1).await;
}

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let root = crate::drafts::data_dir()
        .unwrap()
        .with_file_name("agents")
        .join("shore");
    handle
        .update(cx, |app, w, cx| {
            assert!(app.open(&root, w, cx));
            app.display(w, cx);
        })
        .unwrap();
    match std::env::args().nth(5).as_deref() {
        Some("unknown") => return unknown(handle, cx, &root).await,
        Some("several") => return several(handle, cx, &root).await,
        _ => {}
    }
    let (dir, engine) = waits(handle, cx, &root, 1).await;
    let runs = "so this turn is still running. Check that you may change Axio’s data folder";

    // The same press works again at once, however often it fails.
    for _ in 0..2 {
        for down in [true, false] {
            press_approve(handle, cx, down, 1);
        }
        says_why(handle, cx, "a yes").await;
        goes_on(handle, cx, &dir, &["neither your answer nor a stop", runs]);
    }
    for _ in 0..2 {
        stop(handle, cx).await;
        says_why(handle, cx, "a stop").await;
        // The question about stopping covered this one.
        ready(handle, cx).await;
        let says = ["could not pass on your stop", runs, "press Stop again"];
        goes_on(handle, cx, &dir, &says);
    }

    // The first try to close leaves the window open.
    let stays = ["could not pass on your stop", "Axio stays open"];
    close(handle, cx);
    answer(handle, cx, 1).await;
    ready(handle, cx).await;
    goes_on(handle, cx, &dir, &stays);
    // From then on it can close, and only one of the buttons does.
    let anyway = "Close Axio anyway?";
    for key in ["escape", "enter"] {
        close(handle, cx);
        choose(handle, cx, 1);
        next_question(handle, cx, anyway).await;
        let buttons = handle
            .read_with(cx, |_, cx| crate::decision::latest_buttons(cx).to_vec())
            .unwrap();
        assert_eq!(buttons, ["Keep Axio open", "Close anyway"]);
        list_key(handle, cx, key);
        wait_for_answer(handle, cx).await;
        ready(handle, cx).await;
        goes_on(handle, cx, &dir, &[]);
    }

    // Once the folder takes files again, so does the turn.
    stop(handle, cx).await;
    says_why(handle, cx, "the last stop").await;
    set(&dir, 0o700);
    stop(handle, cx).await;
    handle
        .read_with(cx, |app, _| {
            let agent = &app.project().chat().agent;
            assert_eq!(agent.history.last().unwrap().status, "Stopping");
            assert!(agent.pending_review().is_none());
            let problem = &app.notice.problem;
            assert_eq!(*problem, None, "it still says that the turn runs");
        })
        .unwrap();
    assert!(dir.join("stop").exists());
    engine.unlock().unwrap();
    until(handle, cx, "the end of the turn", |app| {
        !app.project().chat().agent.running()
    })
    .await;

    // The next agent gets a first try of its own.
    chat(handle, cx, chats::Command::New);
    let (dir, _engine) = waits(handle, cx, &root, 2).await;
    close(handle, cx);
    answer(handle, cx, 1).await;
    ready(handle, cx).await;
    goes_on(handle, cx, &dir, &stays);
    leaves(handle, cx, &dir).await;
}

// Nobody can tell whether the agent still runs, so closing takes it for one
// that does.
async fn unknown(handle: WindowHandle<Axio>, cx: &mut AsyncApp, root: &Path) {
    let (dir, _engine) = waits(handle, cx, root, 1).await;
    set(&dir, 0);
    handle
        .update(cx, |app, _, _| {
            app.project_mut().chat_mut().agent.lose_lock()
        })
        .unwrap();
    close(handle, cx);
    answer(handle, cx, 1).await;
    handle
        .update(cx, |app, _, _| {
            let agent = &app.project().chat().agent;
            assert_eq!(agent.history.last().unwrap().status, "May still be working");
            let problem = app.notice.problem.take().unwrap_or_default();
            for words in ["may still be running", "Axio stays open"] {
                assert!(problem.contains(words), "{words}: {problem}");
            }
        })
        .unwrap();
    leaves(handle, cx, &dir).await;
}

// The second try to close can leave the agent at work.
async fn leaves(handle: WindowHandle<Axio>, cx: &mut AsyncApp, dir: &Path) {
    close(handle, cx);
    choose(handle, cx, 1);
    next_question(handle, cx, "Close Axio anyway?").await;
    goes(handle, cx, &[dir]).await;
}

async fn goes(handle: WindowHandle<Axio>, cx: &mut AsyncApp, dirs: &[&Path]) {
    passes_once_closed(cx);
    choose(handle, cx, 1);
    // Nobody waits for an agent that does not know that it should stop, which
    // would take at least 3.5 seconds.
    let end = Instant::now() + Duration::from_secs(3);
    while handle.read_with(cx, |_, _| ()).is_ok() {
        assert!(Instant::now() < end, "the window stayed open");
        cx.background_executor()
            .timer(Duration::from_millis(5))
            .await;
    }
    assert!(dirs.iter().all(|dir| !dir.join("stop").exists()));
    std::process::exit(0);
}

fn chat(handle: WindowHandle<Axio>, cx: &mut AsyncApp, command: chats::Command) {
    handle
        .update(cx, |app, w, cx| app.act(Command::Chats(command), w, cx))
        .unwrap();
    draw(handle, cx);
}

// Takes back the stops of turns that have had their time to stop.
async fn loses(cx: &mut AsyncApp, dirs: &[&Path]) {
    cx.background_executor()
        .timer(Duration::from_millis(3600))
        .await;
    dirs.iter().for_each(|dir| takes_back(dir));
}

fn takes_back(dir: &Path) {
    std::fs::remove_file(dir.join("stop")).unwrap();
    set(dir, 0o500);
}

// Each agent has its own place in the line about them, and closing does to each
// what the user chose for it.
async fn several(handle: WindowHandle<Axio>, cx: &mut AsyncApp, shore: &Path) {
    let (first, engine) = waits(handle, cx, shore, 1).await;
    chat(handle, cx, chats::Command::New);
    let (second, other) = waits(handle, cx, shore, 2).await;
    let at = |app: &Axio| (app.index, app.project().selected);
    let (project, n) = handle.read_with(cx, |app, _| at(app)).unwrap();
    for (dir, show) in [(&second, n), (&first, 0)] {
        chat(handle, cx, chats::Command::Show(project, show));
        set(dir, 0o700);
        stop(handle, cx).await;
        assert!(dir.join("stop").exists());
    }
    // Both fail at once.
    loses(cx, &[&first, &second]).await;
    let both = "Axio could not get through to these turns, so they may still be running: \
        “watch tide 1”, “watch tide 2”. Check";
    says(handle, cx, both).await;
    // A no gets to the first.
    set(&first, 0o700);
    handle
        .update(cx, |app, w, cx| {
            let (turn, request) = app.project().chat().agent.asks().unwrap();
            let no = turns::Command::DecideAction(turn, request, false);
            app.act(Command::Turns(no), w, cx);
        })
        .unwrap();
    assert!(first.join("answer-1").exists());
    says(handle, cx, "watch tide 2: Axio could not pass on your stop").await;
    chat(handle, cx, chats::Command::Show(project, n));
    says(handle, cx, "Axio could not pass on your stop").await;
    set(&second, 0o700);
    ends(&second, 2, &other);
    until(handle, cx, "no line", |app| app.notice.problem.is_none()).await;
    handle
        .read_with(cx, |app, _| {
            let agent = &app.project().chat().agent;
            assert_eq!(agent.history.last().unwrap().status, "Complete");
        })
        .unwrap();
    ends(&first, 1, &engine);
    until(handle, cx, "both ends", |app| !app.work().running()).await;

    // A turn with a message behind it ends while Axio asks whether to stop it.
    let (stays, _engine) = waits_in_a_new_chat(handle, cx, shore, 3).await;
    let reef = shore.with_file_name("reef");
    handle
        .update(cx, |app, w, cx| {
            assert!(app.open(&reef, w, cx));
            app.display(w, cx);
        })
        .unwrap();
    let script = std::env::var_os("AXIO_DEV_SCRIPT").unwrap();
    std::fs::write(script, r#"{"replies":[[{"text":"Low."}]]}"#).unwrap();
    let (dir, engine) = goes_before(handle, cx, &reef, 4);
    close(handle, cx);
    continues(handle, cx, 1).await;
    ends(&dir, 4, &engine);
    until(handle, cx, "the end of the turn", |app| {
        let chat = app.project().chat();
        !chat.agent.running() && !chat.queue_paused()
    })
    .await;
    answer(handle, cx, 1).await;
    says(handle, cx, "watch tide 3: Axio could not pass on your stop").await;
    keeps_its_message(handle, cx).await;
    handle
        .update(cx, |app, _, _| {
            app.project_mut().chat_mut().follow_ups.clear()
        })
        .unwrap();

    // Another turn began behind the question, so nobody tells this one to stop
    // and it ends later.
    chat(handle, cx, chats::Command::New);
    let (dir, engine) = goes_before(handle, cx, &reef, 5);
    handle
        .update(cx, |app, w, cx| {
            let asked = [app.project().chat().agent.latest_id].into();
            let end = app.finish_closing(&Default::default(), &asked, &Agents::Stop, w, cx);
            assert_eq!(end, End::Open);
            let problem = app.notice.problem.take().unwrap();
            assert!(problem.starts_with("Another turn started."), "{problem}");
            assert!(app.project().chat().agent.running());
        })
        .unwrap();
    assert!(!dir.join("stop").exists());
    ends(&dir, 5, &engine);
    until(handle, cx, "the end of the turn", |app| {
        !app.project().chat().agent.running()
    })
    .await;
    keeps_its_message(handle, cx).await;
    resumes_once(handle, cx).await;

    // Closing anyway holds for the turns that its question named. The first
    // question did not name one that the user had just stopped.
    chat(handle, cx, chats::Command::Show(project, 0));
    let (late, _other) = waits_in_a_new_chat(handle, cx, shore, 6).await;
    let (lost, _engine) = waits_in_a_new_chat(handle, cx, shore, 7).await;
    for dir in [&lost, &late] {
        set(dir, 0o700);
    }
    stop(handle, cx).await;
    close(handle, cx);
    names(handle, cx, &[3, 6]);
    choose(handle, cx, 1);
    next_question(handle, cx, "Close Axio anyway?").await;
    names(handle, cx, &[3]);
    assert!(lost.join("stop").exists() && late.join("stop").exists());
    // Their stops get lost while it is open. Axio has noticed only the second.
    for (dir, noticed, named) in [(&lost, 1, &[3, 7][..]), (&late, 3, &[3, 6, 7])] {
        if noticed > 1 {
            loses(cx, &[dir]).await;
        } else {
            takes_back(dir);
        }
        until(handle, cx, "what Axio noticed", |app| {
            let untold = app.chats().filter(|it| it.agent.untold().is_some());
            untold.count() == noticed
        })
        .await;
        choose(handle, cx, 1);
        cx.background_executor()
            .timer(Duration::from_millis(100))
            .await;
        next_question(handle, cx, "Close Axio anyway?").await;
        names(handle, cx, named);
    }
    goes(handle, cx, &[&stays, &lost, &late]).await;
}

// The question on screen is about exactly these turns.
fn names(handle: WindowHandle<Axio>, cx: &mut AsyncApp, turns: &[usize]) {
    handle
        .read_with(cx, |_, cx| {
            let detail = crate::decision::latest_detail(cx);
            let named = (1..10).filter(|n| detail.contains(&format!("watch tide {n}: ")));
            assert_eq!(named.collect::<Vec<_>>(), turns, "{detail}");
        })
        .unwrap();
}

// A turn in the chat on screen, with a message behind it.
fn goes_before(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    root: &Path,
    n: usize,
) -> (PathBuf, File) {
    let turn = begins(handle, cx, root, n, &[]);
    handle
        .update(cx, |app, _, _| {
            let chat = app.project_mut().chat_mut();
            chat.agent.access = Some(crate::agent::Mode::ReadOnly);
            chat.agent.consent = Some(String::new());
            chat.note = "And the low tide?".into();
            chat.queue().unwrap();
        })
        .unwrap();
    turn
}

async fn keeps_its_message(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    cx.background_executor()
        .timer(Duration::from_millis(300))
        .await;
    handle
        .update(cx, |app, _, _| {
            let chat = app.project().chat();
            assert!(chat.queue_paused() && !chat.agent.running());
            assert_eq!(chat.follow_ups.len(), 1, "a message went out");
            assert_eq!(chat.agent.history.len(), 1);
        })
        .unwrap();
}

async fn resumes_once(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, w, cx| {
            // No saved chat stands behind a made-up turn.
            app.project_mut().chat_mut().agent.session = None;
            app.act(Command::Prompt(prompt::Command::SendQueued), w, cx);
        })
        .unwrap();
    until(handle, cx, "the message", |app| {
        let agent = &app.project().chat().agent;
        agent.history.len() > 1 && !agent.running()
    })
    .await;
    cx.background_executor()
        .timer(Duration::from_millis(300))
        .await;
    handle
        .read_with(cx, |app, _| {
            let chat = app.project().chat();
            assert!(chat.follow_ups.is_empty() && !chat.agent.running());
            let [_, sent] = &chat.agent.history[..] else {
                panic!("it went out more than once");
            };
            assert_eq!(sent.prompt, "And the low tide?");
            assert!(sent.complete(), "{}", sent.status);
        })
        .unwrap();
}

async fn waits_in_a_new_chat(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    root: &Path,
    n: usize,
) -> (PathBuf, File) {
    chat(handle, cx, chats::Command::New);
    waits(handle, cx, root, n).await
}

async fn says(handle: WindowHandle<Axio>, cx: &mut AsyncApp, words: &str) {
    until(handle, cx, words, |app| {
        let problem = app.notice.problem.as_deref();
        problem.is_some_and(|it| it.starts_with(words))
    })
    .await;
}

async fn says_why(handle: WindowHandle<Axio>, cx: &mut AsyncApp, after: &str) {
    let what = format!("the reason after {after}");
    until(handle, cx, &what, |app| app.notice.problem.is_some()).await;
}
