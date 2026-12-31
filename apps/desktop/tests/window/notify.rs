//! Notifications with a made-up system. Nothing reaches the real one, and
//! nothing brings the window on the screen.
use super::access::until;
use super::interaction::draw;
use super::{AsyncApp, Axio, Command, WindowHandle};
use crate::activity::Filter;
use crate::find;
use crate::notify::{Kind, Permission};
use crate::saved::Part;
use crate::voice::Mode;
use crate::{activity, chats, files};
use gpui::{Context, Window};
use serde_json::json;
use std::io::Write;
use std::path::PathBuf;

const WORK: &str = "Fix the tide table";

type Does = fn(&mut Axio, &mut Window, &mut Context<Axio>);
type Busy = (&'static str, Does, fn(&Axio) -> bool, Does);
// What a click must not end: how it begins, whether it goes on, how it ends.
const BUSY: [Busy; 4] = [
    (
        "searching settings",
        |app, w, cx| {
            app.act(Command::Settings(crate::settings::Command::Open), w, cx);
            app.settings_page()
                .unwrap()
                .search
                .set("tide", (15, "Search settings"), 4, "", cx);
        },
        |app| {
            app.settings_page()
                .is_some_and(|s| s.search.text() == "tide")
        },
        |app, w, cx| app.act(Command::Close, w, cx),
    ),
    (
        "typing in a list",
        |app, w, cx| {
            app.act(Command::Files(files::Command::QuickOpen), w, cx);
            app.field.set("tide", (0, "Draft"), 4, "", cx);
        },
        |app| app.picker.is_some() && app.field.text() == "tide",
        |app, w, cx| app.act(Command::CancelField, w, cx),
    ),
    (
        "a search",
        |app, w, cx| {
            // An empty chat has nothing to search.
            let words = vec![Part::Question("High tide".into())];
            app.project_mut().chat_mut().transcript = Some(words);
            app.act(Command::Find(find::Command::Show), w, cx);
            app.find.field.set("tide", (6, "Find"), 4, "", cx);
        },
        |app| app.find.surface.is_some() && app.find.field.text() == "tide",
        |app, w, cx| {
            app.project_mut().chat_mut().transcript = None;
            app.act(Command::Find(find::Command::Close), w, cx);
        },
    ),
    (
        "a recording",
        |app, _, _| {
            let mut here = app.target();
            here.stamp = 1;
            app.voice.begin(Mode::Dictate, here, false).unwrap();
        },
        |app| app.voice.active.is_some(),
        |app, _, cx| {
            app.voice.cancel();
            cx.notify();
        },
    ),
];

fn act(handle: WindowHandle<Axio>, cx: &mut AsyncApp, command: Command) {
    handle
        .update(cx, |app, w, cx| app.act(command, w, cx))
        .unwrap();
    draw(handle, cx);
}

fn log(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> Vec<String> {
    handle
        .read_with(cx, |app, _| app.tell_me.system.log())
        .unwrap()
}

// A turn that will ask. No engine runs: its record says what one would have
// written, and it counts as at work while the lock is held.
fn asking(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> (PathBuf, std::fs::File) {
    let dir = crate::drafts::data_dir().unwrap().join("runs/000000000002");
    let mut folders = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut folders, 0o700);
    folders.recursive(true).create(&dir).unwrap();
    let root = handle
        .read_with(cx, |app, _| app.project().root.clone())
        .unwrap();
    let file = |name: &str, text: String| {
        let mut file = crate::disk::create(&dir.join(name)).unwrap();
        file.write_all(text.as_bytes()).unwrap();
        file
    };
    let about = json!({"format":1,"mode":"review","prompt":WORK,"project":root,
        "session":null,"used":"","started":1});
    file("about", about.to_string());
    let started = json!({"type":"turn.started","session":"local-two","version":1});
    file("record", format!("{started}\n"));
    let engine = file("lock", "held\n".into());
    engine.lock().unwrap();
    (dir, engine)
}

// It asks after Axio began to follow it. What it had asked before is no news.
fn ask(dir: &std::path::Path) {
    let asks =
        json!({"type":"desktop.review","request":1,"tool":"shell","path":"","preview":"make tide"});
    let mut record = std::fs::OpenOptions::new();
    let mut record = record.append(true).open(dir.join("record")).unwrap();
    writeln!(record, "{asks}").unwrap();
}

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    // An offer beside the line at the foot, with a button that leads to the
    // three rows. It asks nothing.
    handle
        .update(cx, |app, w, cx| {
            app.project_mut().dock = None;
            app.notice.problem = None;
            app.notice.settle();
            app.tell_me.system.log();
            app.tell_me.starts(Permission::Unasked);
            app.back_from_another_app(w, cx);
            assert!(!app.notice.offers, "offered without a reason");
            // As after a start that says what happened meanwhile.
            app.tell_me.leaves(true);
            app.tell("1 agent finished.");
            app.back_from_another_app(w, cx);
        })
        .unwrap();
    draw(handle, cx);
    handle
        .update(cx, |app, _, cx| {
            assert!(!app.notice.offers, "the offer took the place of the news");
            app.notice.settle();
            app.editor.set("reef", (3, "Agent prompt"), 4, "hold", cx);
        })
        .unwrap();
    draw(handle, cx);
    handle
        .update(cx, |app, _, cx| {
            assert!(!app.notice.offers, "the next key would clear the offer");
            app.editor.set("", (3, "Agent prompt"), 0, "hold", cx);
        })
        .unwrap();
    draw(handle, cx);
    until(handle, cx, "the offer", |app| app.notice.offers).await;
    handle
        .read_with(cx, |app, _| assert!(app.notice.text.contains("Settings")))
        .unwrap();
    draw(handle, cx);
    act(
        handle,
        cx,
        Command::Activity(activity::Command::ChooseNotifications),
    );
    let rows = |app: &Axio| -> Vec<(String, String)> {
        let title = app.settings_page().unwrap().section;
        assert_eq!(title, "Notifications");
        app.setting_sections()
            .into_iter()
            .filter(|s| s.title == title)
            .flat_map(|s| s.rows)
            .filter(|row| row.label.starts_with("Tell me when"))
            .map(|row| (row.label, row.value))
            .collect()
    };
    handle
        .read_with(cx, |app, _| {
            assert!(!app.notice.offers);
            let rows = rows(app);
            assert_eq!(rows.len(), 3, "{rows:?}");
            assert!(rows.iter().all(|(_, hint)| hint == "Off"), "{rows:?}");
        })
        .unwrap();
    assert!(log(handle, cx).is_empty(), "asked without a press");

    // A no comes long after the press. It shows in the row, which then leads
    // to the system's settings.
    act(
        handle,
        cx,
        Command::Activity(activity::Command::Notify(Kind::Needs)),
    );
    handle
        .read_with(cx, |app, _| {
            assert_eq!(rows(app)[0].1, "Waiting for macOS");
            app.tell_me.system.says(Permission::Denied);
        })
        .unwrap();
    until(handle, cx, "the refusal", |app| {
        rows(app)[0].1 != "Waiting for macOS"
    })
    .await;
    handle
        .read_with(cx, |app, _| {
            assert!(rows(app)[0].1.starts_with("Blocked"), "{:?}", rows(app));
            let mut all = app.setting_sections().into_iter().flat_map(|s| s.rows);
            let row = all.find(|row| row.label == Kind::Needs.row()).unwrap();
            assert_eq!((row.form(), row.on), (crate::settings::Form::Door, None));
            let problem = app.notice.problem.as_ref().unwrap();
            assert!(problem.contains("System Settings"), "{problem}");
        })
        .unwrap();
    act(
        handle,
        cx,
        Command::Activity(activity::Command::Notify(Kind::Needs)),
    );
    assert_eq!(log(handle, cx), ["look", "ask", "settings"]);
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Close, w, cx);
            app.tell_me.system.finds.set(Permission::Allowed);
            app.back_from_another_app(w, cx);
            assert_eq!(app.tell_me.hint(Kind::Needs), "On");
        })
        .unwrap();
    assert_eq!(log(handle, cx), ["look"]);

    // A chat that is not on screen asks something.
    let (dir, engine) = asking(handle, cx);
    let turn = handle
        .update(cx, |app, w, cx| {
            app.project_mut().chat_mut().agent.attach(&dir).unwrap();
            ask(&dir);
            let chat = app.project_mut().chat_mut();
            chat.custom_title = WORK.into();
            let turn = chat.agent.latest_id;
            app.act(Command::Chats(chats::Command::New), w, cx);
            assert!(!app.project().chat().agent.running());
            app.watch_work(w, cx);
            turn
        })
        .unwrap();
    until(handle, cx, "the notification", |app| {
        app.tell_me.system.shows() > 0
    })
    .await;
    let shown = log(handle, cx);
    let [line] = &shown[..] else {
        panic!("not one notification: {shown:?}")
    };
    let (tag, said) = line
        .strip_prefix("show ")
        .unwrap()
        .split_once(": ")
        .unwrap();
    assert_eq!(said, "An agent needs you. It waits for your answer.");

    // The row goes off, and quitting right after it still waits for the
    // system to take away what was up.
    act(
        handle,
        cx,
        Command::Activity(activity::Command::Notify(Kind::Needs)),
    );
    until(handle, cx, "the removal", |app| {
        app.tell_me.system.taken() > 0
    })
    .await;
    assert_eq!(log(handle, cx), [format!("take away {tag}")]);
    let kept = handle.update(cx, |_, _, cx| crate::notify::kept(cx));
    assert_eq!(kept.unwrap(), 1, "a quit would not wait");

    // One from another start of Axio opens Activity, and this one its chat.
    let click = |cx: &mut AsyncApp, tag: &str| {
        handle
            .update(cx, |app, w, cx| app.follow_notification(tag, w, cx))
            .unwrap();
        draw(handle, cx);
    };
    click(cx, "axio-1-1");
    let listed = |cx: &mut AsyncApp| handle.read_with(cx, |app, _| app.lists_activity()).unwrap();
    assert!(listed(cx));
    // An open list stays as it is, and the click is not kept for later.
    act(
        handle,
        cx,
        Command::Activity(activity::Command::Filter(Filter::Review)),
    );
    handle
        .update(cx, |app, _, cx| {
            app.field.set("tide", (0, "Draft"), 4, "", cx)
        })
        .unwrap();
    click(cx, "axio-1-1");
    handle
        .read_with(cx, |app, _| {
            let picker = app.picker.as_ref().unwrap();
            assert!(picker.activity_filter() == Some(Filter::Review) && app.field.text() == "tide");
        })
        .unwrap();
    act(handle, cx, Command::CancelField);
    assert!(listed(cx), "the page under the list closed");
    click(cx, "axio-1-1");
    assert!(listed(cx), "a second click closed the page");
    act(handle, cx, Command::Activity(activity::Command::List));
    draw(handle, cx);
    assert!(!listed(cx), "the page opened again");

    // What the user does goes on until they are done with it.
    for (what, begin, goes_on, end) in BUSY {
        act(handle, cx, Command::Chats(chats::Command::New));
        handle.update(cx, begin).unwrap();
        draw(handle, cx);
        click(cx, tag);
        draw(handle, cx);
        handle
            .read_with(cx, |app, _| {
                let there = app.project().chat().agent.latest_id;
                assert!(goes_on(app) && there != turn, "a click ended {what}");
            })
            .unwrap();
        handle.update(cx, end).unwrap();
        draw(handle, cx);
        until(handle, cx, "the chat of the click", |app| {
            app.project().chat().agent.latest_id == turn
        })
        .await;
    }
    handle
        .read_with(cx, |app, _| {
            assert!(app.picker.is_none());
            assert!(app.project().chat().agent.pending_review().is_some());
        })
        .unwrap();
    // Once for each click: three before these, and one in each of them.
    assert_eq!(log(handle, cx), ["forward"; 3 + BUSY.len()]);
    assert!(!dir.join("answer-1").exists(), "a click answered");

    engine.unlock().unwrap();
    handle
        .update(cx, |app, w, cx| {
            let chats = &mut app.project_mut().work.chats;
            for chat in chats.iter_mut().filter(|c| c.agent.latest_id == turn) {
                chat.agent = Default::default();
            }
            // Nothing of this is left for the next trial.
            for kind in crate::notify::KINDS {
                if app.tell_me.choice().on[kind as usize] {
                    app.act(Command::Activity(activity::Command::Notify(kind)), w, cx);
                }
            }
            app.tell_me.starts(Permission::Unavailable);
            app.notice.settle();
        })
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    draw(handle, cx);
    eprintln!("Notifications passed.");
}
