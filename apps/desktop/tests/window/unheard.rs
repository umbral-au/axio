// Agents whose folder takes no new file, so that neither an answer nor a stop
// gets to them. No engine runs: this process holds the lock that one would.
use super::access::{answer, choose, next_question, until};
use super::agents::{asks, ready};
use super::interaction::{draw, press_approve, wait_for_answer};
use super::{AsyncApp, Axio, Command, WindowHandle, list_key};
use crate::{chats, turns};
use serde_json::json;
use std::fs::{File, Permissions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn set(dir: &Path, mode: u32) {
    std::fs::set_permissions(dir, Permissions::from_mode(mode)).unwrap();
}

// A turn of an earlier window that waits for a yes to a command.
async fn waits(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    root: &Path,
    n: usize,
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
    let about = json!({"format":1,"mode":"review","prompt":"watch the tide","project":root,
        "session":null,"used":"","started":1});
    file("about", about.to_string());
    let events = [
        json!({"type":"turn.started","session":format!("local-{n}"),"version":1}),
        json!({"type":"desktop.review","request":1,"call_id":"c1","tool":"shell","path":"","preview":"echo tide"}),
    ];
    file("record", events.map(|e| format!("{e}\n")).concat());
    let engine = file("lock", "held\n".into());
    engine.lock().unwrap();
    handle
        .update(cx, |app, w, cx| {
            app.project_mut().chat_mut().agent.attach(&dir).unwrap();
            app.watch_work(w, cx);
        })
        .unwrap();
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
    if std::env::args().nth(5).is_some() {
        return unknown(handle, cx, &root).await;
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
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Chats(chats::Command::New), w, cx)
        })
        .unwrap();
    draw(handle, cx);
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
    eprintln!("Agents passed.");
    eprintln!("Window script completed.");
    choose(handle, cx, 1);
    // Nobody waits for an agent that does not know that it should stop.
    let end = Instant::now() + Duration::from_secs(2);
    while handle.read_with(cx, |_, _| ()).is_ok() {
        assert!(Instant::now() < end, "the window stayed open");
        cx.background_executor()
            .timer(Duration::from_millis(5))
            .await;
    }
    assert!(!dir.join("stop").exists());
    std::process::exit(0);
}

async fn says_why(handle: WindowHandle<Axio>, cx: &mut AsyncApp, after: &str) {
    let what = format!("the reason after {after}");
    until(handle, cx, &what, |app| app.notice.problem.is_some()).await;
}
