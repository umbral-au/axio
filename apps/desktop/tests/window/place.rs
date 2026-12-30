// Quits and starts the app again, as a person would. Each launch is its own
// process and the fixture supplies two projects and a private data folder.
use super::access::answer;
use super::interaction::draw;
use super::{AsyncApp, Axio, Command, WindowHandle, history, list_key, restarts};
use crate::{chats, files, prompt, settings, turns};
use std::time::{Duration, Instant};

const THOUGHT: &str = "half a thought";
const QUESTION: &str = "and at low tide?";
const LATER: &str = "written later ";
const SECRET: &str = "password: lagoon";
const NAME: &str = "Spring tides";

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    match std::env::args().nth(4).unwrap().as_str() {
        "--keep" => keep(handle, cx).await,
        "--kept" => kept(handle, cx).await,
        "--choose" => choose(handle, cx).await,
        "--next" => next(handle, cx).await,
        "--stopped" => stopped(handle, cx).await,
        "--second" => second(handle, cx),
        "--gone" => gone(handle, cx).await,
        "--folder" => folder(handle, cx).await,
        "--off" => off(handle, cx).await,
        mode => restarts::run(mode, handle, cx).await,
    }
    eprintln!("Place passed.");
}

// Closing with unsent work offers to keep it, for someone who never found the
// setting.
async fn keep(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let data = crate::drafts::data_dir().unwrap();
    let root = data.with_file_name("place");
    let close = |cx: &mut AsyncApp| {
        handle
            .update(cx, |app, w, cx| {
                assert!(!app.may_close(w, cx), "quitting would lose this work");
            })
            .unwrap();
        draw(handle, cx);
    };
    handle
        .update(cx, |app, w, cx| {
            assert!(app.open(&root.join("shore"), w, cx));
            app.display(w, cx);
            app.act(
                Command::Files(files::Command::Open("wave.txt".into())),
                w,
                cx,
            );
            app.act(
                Command::Files(files::Command::Open("tide.txt".into())),
                w,
                cx,
            );
            app.document.raw.borrow_mut().insert("unsaved ");
            app.editor.raw.borrow_mut().insert(THOUGHT);
        })
        .unwrap();
    close(cx);
    answer(handle, cx, 0).await;
    assert!(!data.join("desktop").exists(), "stored before a yes");
    // A likely secret gets no copy, so Axio asks again, without the offer.
    handle
        .update(cx, |app, w, cx| {
            app.capture();
            app.project_mut().new_chat();
            app.project_mut().chat_mut().note = SECRET.into();
            app.display(w, cx);
        })
        .unwrap();
    close(cx);
    for key in ["tab", "tab", "enter"] {
        list_key(handle, cx, key);
    }
    let end = Instant::now() + Duration::from_secs(5);
    while !handle
        .update(cx, |app, w, _| app.place.is_some() && w.has_active_prompt())
        .unwrap()
    {
        assert!(Instant::now() < end, "nothing asked about the secret");
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    draw(handle, cx);
    assert!(
        handle
            .read_with(cx, |app, _| app.keep_offer().is_none())
            .unwrap()
    );
    answer(handle, cx, 0).await;
    handle
        .update(cx, |app, w, cx| {
            app.project_mut().chat_mut().note.clear();
            app.display(w, cx);
            app.act(Command::Chats(chats::Command::Show(1, 0)), w, cx);
            assert_eq!(app.editor.text(), THOUGHT);
            assert!(app.may_close(w, cx), "quitting asked about kept work");
        })
        .unwrap();
}

async fn kept(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    opened(handle, cx, 1).await;
    handle
        .update(cx, |app, w, cx| {
            check_shore(app, 1);
            assert_eq!(app.editor.text(), THOUGHT);
            assert_eq!(notes(app, 1), [THOUGHT]);
            assert!(app.may_close(w, cx));
        })
        .unwrap();
}

async fn choose(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let data = crate::drafts::data_dir().unwrap();
    let ask = |cx: &mut AsyncApp| {
        handle
            .update(cx, |app, w, cx| {
                app.act(Command::Settings(settings::Command::KeepPlace), w, cx);
            })
            .unwrap();
        draw(handle, cx);
    };
    ask(cx);
    list_key(handle, cx, "escape");
    super::interaction::wait_for_answer(handle, cx).await;
    assert!(!data.join("desktop").exists(), "stored before a yes");

    let root = data.with_file_name("place");
    handle
        .update(cx, |app, w, cx| {
            assert!(app.open(&root.join("shore"), w, cx));
            app.display(w, cx);
            app.act(
                Command::Files(files::Command::Open("wave.txt".into())),
                w,
                cx,
            );
            app.act(
                Command::Files(files::Command::Open("tide.txt".into())),
                w,
                cx,
            );
            app.document.raw.borrow_mut().insert("unsaved ");
            app.editor.raw.borrow_mut().insert(THOUGHT);
            assert!(!app.may_close(w, cx), "quitting would lose this work");
        })
        .unwrap();
    draw(handle, cx);
    list_key(handle, cx, "escape");
    super::interaction::wait_for_answer(handle, cx).await;
    ask(cx);
    answer(handle, cx, 1).await;
    handle
        .update(cx, |app, w, cx| {
            // Turning it on covers open projects and moves nothing on screen.
            check_shore(app, 1);
            assert!(app.projects[1].drafts.is_some() && app.index == 1);
            assert_eq!(app.editor.text(), THOUGHT);
            app.capture();
            assert!(app.open(&root.join("reef"), w, cx));
            app.display(w, cx);
        })
        .unwrap();
    history::wait_loaded(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            app.act(
                Command::Chats(chats::Command::Restore(2, "spring-tide".into())),
                w,
                cx,
            );
        })
        .unwrap();
    history::wait_loaded(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            app.project_mut().chat_mut().custom_title = NAME.into();
            app.act(Command::Chats(chats::Command::Pin), w, cx);
            app.project_mut().chat_mut().unread = true;
            app.act(
                Command::Chats(chats::Command::Restore(2, "low-tide".into())),
                w,
                cx,
            );
        })
        .unwrap();
    history::wait_loaded(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            assert!(app.project().chat().agent.session.is_some());
            app.editor.raw.borrow_mut().insert(QUESTION);
            app.act(Command::Chats(chats::Command::Project(1)), w, cx);
            // Everything here is kept, so quitting has nothing to ask.
            assert!(app.may_close(w, cx), "quitting asked about kept work");
        })
        .unwrap();
}

pub(super) async fn opened(handle: WindowHandle<Axio>, cx: &mut AsyncApp, count: usize) {
    let end = Instant::now() + Duration::from_secs(15);
    loop {
        let ready = handle
            .read_with(cx, |app, _| {
                app.projects.iter().filter(|p| p.root.is_absolute()).count() == count
                    && !app
                        .projects
                        .iter()
                        .any(|p| p.history.loading || p.history.listing())
                    && app
                        .projects
                        .iter()
                        .filter(|p| p.root.is_absolute())
                        .all(|p| p.history.catalog.is_some())
            })
            .unwrap();
        if ready {
            return;
        }
        assert!(
            Instant::now() < end,
            "the next launch did not open {count} projects"
        );
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
}

fn notes(app: &Axio, project: usize) -> Vec<&str> {
    app.projects[project]
        .work
        .chats
        .iter()
        .map(|c| c.note.as_str())
        .filter(|note| !note.is_empty())
        .collect()
}

fn check_shore(app: &Axio, project: usize) {
    let p = &app.projects[project];
    assert!(p.root.ends_with("shore"));
    assert_eq!(p.tabs, ["wave.txt", "tide.txt"]);
    assert_eq!(p.active.as_deref(), Some("tide.txt"));
    assert_eq!(p.current().unwrap().text, "unsaved low\n");
    assert!(!p.work.busy() && p.work.shell().is_none());
}

fn check_reef(app: &Axio, project: usize) {
    let p = &app.projects[project];
    assert!(p.root.ends_with("reef"));
    assert_eq!(p.chat().agent.session.as_deref(), Some("low-tide"));
    assert_eq!(p.chat().note, QUESTION, "the draft left its chat");
    assert_eq!(notes(app, project), [QUESTION]);
    assert!(!p.work.busy() && p.work.shell().is_none());
}

// The other chat of the last window is listed as it was left. Nothing opens it.
async fn check_listed(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let end = Instant::now() + Duration::from_secs(15);
    while !handle
        .read_with(cx, |app, _| {
            let p = &app.projects[2];
            let Some(chat) = p.kept_chats().into_iter().find(|c| c.id == "spring-tide") else {
                return false;
            };
            let left = p.left_open(chat).unwrap();
            // No turn ran here, so there is no result to repeat.
            assert_eq!((left.state, left.unread), (None, true));
            assert_eq!(p.saved_label(chat), NAME);
            assert!(p.is_pinned(chat));
            true
        })
        .unwrap()
    {
        assert!(Instant::now() < end, "an open chat was not listed again");
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
}

async fn next(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    opened(handle, cx, 2).await;
    check_listed(handle, cx).await;
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.index, 1);
            check_shore(app, 1);
            check_reef(app, 2);
            assert_eq!(app.document.text(), "unsaved low\n");
            assert_eq!(app.editor.text(), THOUGHT);
            assert_eq!(notes(app, 1), [THOUGHT]);
            assert_eq!(app.notice.problem, None);
            app.editor.raw.borrow_mut().insert(" more");
            app.capture();
        })
        .unwrap();
    // Longer than the save interval. The process then ends with no close,
    // quit or cleanup, as in a crash.
    cx.background_executor()
        .timer(Duration::from_millis(4500))
        .await;
    handle.update(cx, |app, _, _| app.mark_opening()).unwrap();
    eprintln!("Place passed.");
    eprintln!("Window script completed.");
    std::process::exit(0);
}

// The last process ended while it was opening projects. This one waits.
async fn stopped(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, w, cx| {
            assert_eq!((app.index, app.absent_projects()), (0, 2));
            assert!(app.projects.iter().all(|p| !p.root.is_absolute()));
            assert!(app.notice.problem.as_deref().unwrap().contains("stopped"));
            app.act(Command::Dismiss, w, cx);
            app.act(Command::Chats(chats::Command::Reopen), w, cx);
            assert_eq!(app.absent_projects(), 0, "offered while opening");
        })
        .unwrap();
    opened(handle, cx, 2).await;
    // A crash and a launch that stopped both leave the list as it was.
    check_listed(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.index, 1);
            check_shore(app, 1);
            check_reef(app, 2);
            // The first click opens it in its own project.
            app.act(
                Command::Chats(chats::Command::Restore(2, "spring-tide".into())),
                w,
                cx,
            );
            assert_eq!(app.index, 2);
        })
        .unwrap();
    history::wait_loaded(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            let chat = app.project().chat();
            assert_eq!(chat.agent.session.as_deref(), Some("spring-tide"));
            assert!(chat.custom_title == NAME && chat.pinned && !chat.unread);
            let low = |c: &crate::project::Chat| c.agent.session.as_deref() == Some("low-tide");
            let first = app.project().work.chats.iter().position(low).unwrap();
            app.project_mut().choose_chat(first);
            app.display(w, cx);
            check_reef(app, 2);
            app.close_project(w, cx);
        })
        .unwrap();
    // Opened again, the chat takes a moment to load. A prompt sent before
    // then would start another chat, without what came before it.
    answer(handle, cx, 1).await;
    let reef = crate::drafts::data_dir()
        .unwrap()
        .with_file_name("place")
        .join("reef");
    handle
        .update(cx, |app, w, cx| {
            assert!(app.open(&reef, w, cx));
            app.display(w, cx);
            assert!(app.project().history.loading && app.project().chat().agent.session.is_none());
            for command in [
                Command::Turns(turns::Command::Ask),
                Command::Prompt(prompt::Command::QueueFollowUp),
            ] {
                app.act(command, w, cx);
                assert_eq!(app.notice.text, "Draft kept. The chat is still loading.");
            }
            assert!(!app.decision_pending(w), "offered to send without the chat");
            assert!(app.project().chat().follow_ups.is_empty());
        })
        .unwrap();
    history::wait_loaded(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            check_reef(app, app.index);
            assert!(app.can_confirm(w), "still refused once loaded");
            app.act(Command::Chats(chats::Command::Project(1)), w, cx);
            assert!(app.may_close(w, cx));
        })
        .unwrap();
}

// Another copy of the app is open.
fn second(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.projects.len(), 1);
            assert!(app.place.is_none() && app.place_unavailable);
            assert!(app.notice.text.contains("another Axio window"));
            assert!(app.may_close(w, cx));
        })
        .unwrap();
}

async fn gone(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    opened(handle, cx, 1).await;
    let end = Instant::now() + Duration::from_secs(15);
    while handle
        .read_with(cx, |app, _| app.notice.problem.is_none())
        .unwrap()
    {
        assert!(Instant::now() < end, "nothing named the skipped folder");
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.index, 1);
            check_shore(app, 1);
            assert!(notes(app, 1)[0].contains(" more"), "lost work in a crash");
            assert_eq!(notes(app, 1).len(), 1);
            let problem = app.notice.problem.as_deref().unwrap();
            assert!(
                problem.contains("reef") && !problem.contains("shore"),
                "{problem}"
            );
            assert!(app.may_close(w, cx));
        })
        .unwrap();
}

// The folder is back and the app was started with it.
async fn folder(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    opened(handle, cx, 2).await;
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.index, 2);
            check_shore(app, 1);
            check_reef(app, 2);
            assert_eq!(app.editor.text(), QUESTION);
            let copy = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--window-trial", "-", "--test-place", "--second"])
                .output()
                .unwrap();
            let shown = String::from_utf8_lossy(&copy.stderr);
            assert!(shown.contains("Window script completed."), "{shown}");
            // A draft that Axio won't copy is asked about, however new it is.
            app.act(Command::Chats(chats::Command::Project(1)), w, cx);
            app.project_mut().chat_mut().note = SECRET.into();
            app.display(w, cx);
            assert!(!app.project().unkept());
            assert!(!app.may_close(w, cx), "quitting would lose a skipped draft");
        })
        .unwrap();
    draw(handle, cx);
    answer(handle, cx, 0).await;
    handle
        .update(cx, |app, w, cx| {
            app.project_mut().chat_mut().note = THOUGHT.into();
            app.display(w, cx);
            app.act(Command::Chats(chats::Command::Project(2)), w, cx);
            app.manage_drafts(false, w, cx);
        })
        .unwrap();
    draw(handle, cx);
    answer(handle, cx, 1).await;
    handle
        .update(cx, |app, w, cx| {
            assert!(app.project().panes.is_none(), "drafts only was not chosen");
            app.act(Command::Settings(settings::Command::KeepPlace), w, cx);
        })
        .unwrap();
    draw(handle, cx);
    answer(handle, cx, 2).await;
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.notice.problem, None);
            assert_eq!(app.editor.text(), QUESTION, "turning it off lost a draft");
            // Only the project with a choice of its own is still copied.
            assert!(app.projects[2].drafts.is_some());
            assert!(app.projects[1].drafts.is_none() && app.projects[1].recoverable);
            app.act(Command::Chats(chats::Command::Project(1)), w, cx);
            app.editor.raw.borrow_mut().insert(LATER);
            assert!(!app.may_close(w, cx), "nothing keeps the new text");
        })
        .unwrap();
    draw(handle, cx);
    answer(handle, cx, 0).await;
}

fn copies() -> Vec<String> {
    let drafts = crate::drafts::data_dir().unwrap().join("desktop/drafts");
    let mut found: Vec<_> = std::fs::read_dir(drafts)
        .unwrap()
        .filter_map(|dir| std::fs::read_to_string(dir.unwrap().path().join("drafts.json")).ok())
        .collect();
    found.sort_by_key(|text| !text.contains(THOUGHT));
    found
}

async fn off(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    if cfg!(unix) {
        let kept = copies();
        assert_eq!(kept.len(), 2, "keeping copies deleted some");
        assert!(kept[0].contains(THOUGHT) && kept[1].contains(QUESTION));
        assert!(
            !kept[0].contains(LATER),
            "saved text after it was turned off"
        );
    }
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.projects.len(), 1);
            assert!(!app.projects[0].dirty() && app.notice.problem.is_none());
            app.act(Command::Settings(settings::Command::KeepPlace), w, cx);
        })
        .unwrap();
    draw(handle, cx);
    answer(handle, cx, 1).await;
    handle
        .update(cx, |app, w, cx| {
            assert!(app.place.is_some());
            app.act(Command::Settings(settings::Command::KeepPlace), w, cx);
        })
        .unwrap();
    draw(handle, cx);
    // Deleting reaches the two projects that are not open.
    answer(handle, cx, 1).await;
    handle
        .read_with(cx, |app, _| {
            assert!(app.place.is_none() && app.notice.problem.is_none());
        })
        .unwrap();
}
