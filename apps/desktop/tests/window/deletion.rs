// Deletes chats with made-up pictures through the real button, question and
// engine, and looks at every file that Axio keeps.
use super::access::{answer, until};
use super::interaction::draw;
use super::pictures::{act, paste, picture, png, told, waiting};
use super::{AnyWindowHandle, AsyncApp, Axio, Command, WindowHandle};
use crate::decision;
use crate::drafts::fingerprint;
use crate::runner::press;
use crate::saved::delete;
use crate::work;
use crate::{chats, turns};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// What a file says. Windows refuses to read one while it is locked, so what
/// only serves as a lock counts as empty there. Desktop seals what it keeps.
#[cfg(windows)]
fn content(path: &Path) -> String {
    const LOCKED: i32 = 33;
    let name = path.file_name().unwrap().to_string_lossy();
    let lock = [".lease", "lock", "desktop"].contains(&&*name) || name.ends_with(".lock");
    let raw = match std::fs::read(path) {
        Err(e) if lock && e.raw_os_error() == Some(LOCKED) => vec![],
        raw => crate::drafts::unsealed(raw.unwrap()),
    };
    String::from_utf8_lossy(&raw).into_owned()
}

#[cfg(not(windows))]
fn content(path: &Path) -> String {
    String::from_utf8_lossy(&std::fs::read(path).unwrap()).into_owned()
}

/// Every file below `dir`, by its path.
fn files(dir: &Path) -> BTreeMap<PathBuf, String> {
    let mut all = BTreeMap::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                let text = content(&path);
                all.insert(path, text);
            }
        }
    }
    all
}

fn insert(handle: WindowHandle<Axio>, cx: &mut AsyncApp, text: &str) {
    handle
        .update(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            app.editor.raw.borrow_mut().insert(text);
        })
        .unwrap();
}

/// Sends `text` and waits for the reply. Returns the chat's session.
async fn send(handle: WindowHandle<Axio>, cx: &mut AsyncApp, text: &str, access: usize) -> String {
    insert(handle, cx, text);
    act(handle, cx, Command::Turns(turns::Command::Ask));
    if access > 0 {
        answer(handle, cx, access).await;
    }
    until(handle, cx, "a reply", |app| {
        !app.project().chat().agent.running()
    })
    .await;
    draw(handle, cx);
    handle
        .read_with(cx, |app, _| {
            let agent = &app.project().chat().agent;
            assert_eq!(agent.history.last().unwrap().status, "Complete");
            agent.session.clone().unwrap()
        })
        .unwrap()
}

/// Presses the button among the chat's tools and waits for the question, which
/// has to be Axio's own on every system.
async fn ask(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    act(handle, cx, Command::Chats(chats::Command::Manage));
    cx.update(decision::as_shipped);
    press(handle, cx, "delete-chat");
    until(handle, cx, "the question", |app| app.confirming).await;
    cx.update(decision::everywhere);
    draw(handle, cx);
    let asked = AnyWindowHandle::from(handle).update(cx, |_, w, _| w.has_active_prompt());
    assert!(asked.unwrap());
}

async fn done(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    until(handle, cx, "the deletion", |app| !app.confirming).await;
    draw(handle, cx);
}

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let root = handle
        .read_with(cx, |app, _| app.project().root.clone())
        .unwrap();
    let data = crate::drafts::data_dir().unwrap();
    let script = PathBuf::from(std::env::var_os("AXIO_DEV_SCRIPT").unwrap());
    std::fs::write(root.join("tide.txt"), "Not a chat").unwrap();
    let project = files(&root);
    let stored = |folder: &str| -> Vec<String> {
        let list = std::fs::read_dir(data.join(folder)).unwrap();
        let mut names: Vec<_> = list
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|name| !name.starts_with('.') && !name.ends_with(".lock"))
            .collect();
        names.sort();
        names
    };

    handle
        .update(cx, |app, w, cx| {
            app.begin_recovery(&data, false, false, w, cx);
            app.focus_editor(w, cx);
        })
        .unwrap();
    // The app has finished what was cut off, without a list of chats.
    let left = data.join("sessions/cut.deleting");
    until(handle, cx, "an earlier deletion", |_| !left.exists()).await;
    assert!(stored("sessions").is_empty());
    // Nothing is saved yet, so there is nothing to delete.
    act(handle, cx, Command::Chats(chats::Command::Delete));
    told(handle, cx, "nothing saved").await;

    // Two chats have one picture in common, and the first has another.
    paste(handle, cx, vec![picture(png(320, 180))]);
    waiting(handle, cx, 1).await;
    paste(handle, cx, vec![picture(png(200, 90))]);
    waiting(handle, cx, 2).await;
    let reef = send(handle, cx, "Which reef is this?", 2).await;
    handle
        .update(cx, |app, _, _| {
            app.project_mut().chat_mut().custom_title = "Coral corner".into();
            app.project_mut().chat_mut().pinned = true;
            app.remember_current(0);
        })
        .unwrap();
    act(handle, cx, Command::Chats(chats::Command::New));
    paste(handle, cx, vec![picture(png(320, 180))]);
    waiting(handle, cx, 1).await;
    let bay = send(handle, cx, "Which bay is this?", 0).await;
    assert_eq!(stored("blobs").len(), 2);
    act(handle, cx, Command::Chats(chats::Command::Show(1, 0)));

    // A turn that waits for an answer is at work.
    let turn = std::fs::read(&script).unwrap();
    std::fs::write(
        &script,
        r#"{"replies":[[{"tool_call":{"id":"w","name":"write_file","arguments":{"path":"new.txt","content":"x"}}}]]}"#,
    )
    .unwrap();
    insert(handle, cx, "Make a file");
    act(handle, cx, Command::Turns(turns::Command::Ask));
    until(handle, cx, "an action to review", |app| {
        app.project().chat().agent.pending_review().is_some()
    })
    .await;
    act(handle, cx, Command::Chats(chats::Command::Delete));
    told(handle, cx, "Stop this chat first").await;
    act(handle, cx, Command::Turns(turns::Command::Stop));
    answer(handle, cx, 1).await;
    until(handle, cx, "the turn to stop", |app| {
        !app.project().chat().agent.running()
    })
    .await;
    std::fs::write(&script, turn).unwrap();
    insert(handle, cx, "Unsent coral words");

    // The safe answer is the one that Enter gives, and it changes nothing.
    let before = files(&data.join("sessions"));
    ask(handle, cx).await;
    answer(handle, cx, 0).await;
    done(handle, cx).await;
    assert_eq!(files(&data.join("sessions")), before);
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.project().chat().label(), "Coral corner");
            assert_eq!(app.editor.text(), "Unsent coral words");
        })
        .unwrap();

    // Another program takes up the chat while the question is open.
    ask(handle, cx).await;
    let held = std::fs::File::open(data.join(format!("sessions/{reef}.lock"))).unwrap();
    held.try_lock().unwrap();
    answer(handle, cx, 1).await;
    done(handle, cx).await;
    told(handle, cx, "in use").await;
    drop(held);
    assert_eq!(files(&data.join("sessions")), before);
    handle
        .read_with(cx, |app, _| {
            let chat = &app.project().work.chats[0];
            assert!(chat.label() == "Coral corner" && chat.pinned && !chat.deleted);
            assert_eq!(chat.note, "Unsent coral words");
            assert_eq!(app.project().matching("", false), [0, 1]);
        })
        .unwrap();
    act(handle, cx, Command::Chats(chats::Command::Show(1, 0)));
    // Long enough for a copy of the draft.
    cx.background_executor()
        .timer(Duration::from_millis(2500))
        .await;
    let key = fingerprint(reef.as_bytes());
    let words = [
        "Coral corner",
        "Unsent coral words",
        "Which reef",
        "Make a file",
        &reef,
        &key,
    ];
    let holds = |word: &str| -> Vec<PathBuf> {
        let named = |(path, text): &(PathBuf, String)| {
            path.to_string_lossy().contains(word) || text.contains(word)
        };
        let found = files(&data).into_iter().filter(named);
        found.map(|(path, _)| path).collect()
    };
    for word in words {
        assert!(!holds(word).is_empty(), "{word} is not kept to begin with");
    }

    ask(handle, cx).await;
    answer(handle, cx, 1).await;
    done(handle, cx).await;
    told(handle, cx, "Chat deleted.").await;
    // A copy of the draft must not come back either.
    cx.background_executor()
        .timer(Duration::from_millis(2500))
        .await;
    for word in words {
        assert_eq!(holds(word), Vec::<PathBuf>::new(), "{word} is still kept");
    }
    assert_eq!(stored("sessions"), [format!("{bay}.jsonl")]);
    assert_eq!(stored("blobs").len(), 1, "the shared picture has to stay");
    assert_eq!(files(&root), project);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.project().matching("", false), [1]);
            assert_eq!(
                app.project().chat().agent.session.as_deref(),
                Some(&bay[..])
            );
            assert!(app.editor.text().is_empty());
            app.sync_transcript();
            let shown = app.transcript.raw.borrow().text.clone();
            assert!(shown.contains("Which bay") && !shown.contains("reef"));
        })
        .unwrap();
    // The chat that is left goes on, and a list of saved chats has only it.
    assert_eq!(send(handle, cx, "And now?", 0).await, bay);
    act(handle, cx, Command::Chats(chats::Command::LoadSaved(1)));
    super::history::wait_loaded(handle, cx).await;
    handle
        .read_with(cx, |app, _| {
            let rows = &app.project().history.catalog.as_ref().unwrap().rows;
            assert!(rows.len() == 1 && rows[0].id == bay);
        })
        .unwrap();

    ask(handle, cx).await;
    answer(handle, cx, 1).await;
    done(handle, cx).await;
    told(handle, cx, "Chat deleted.").await;
    assert!(stored("sessions").is_empty() && stored("blobs").is_empty());
    assert_eq!(files(&root), project);
    handle
        .read_with(cx, |app, _| {
            let p = app.project();
            assert!(!p.chat().has_messages() && p.chat().agent.session.is_none());
            assert_eq!(p.matching("", false).len(), 1);
            assert!(
                p.history
                    .catalog
                    .as_ref()
                    .is_none_or(|page| page.rows.is_empty())
            );
        })
        .unwrap();

    // A terminal deletes a chat that is open here. The window can let go of it.
    let cove = send(handle, cx, "Which cove is this?", 2).await;
    insert(handle, cx, "Unsent cove words");
    let exe = work::executable().unwrap();
    let shown = delete::contents(&exe, &data, &root, &cove)
        .unwrap()
        .unwrap();
    let outcome = delete::delete(&exe, &data, &root, &cove, &shown);
    assert_eq!(outcome, delete::Outcome::Deleted { all: true });
    ask(handle, cx).await;
    answer(handle, cx, 1).await;
    done(handle, cx).await;
    told(handle, cx, "Chat deleted.").await;
    handle
        .read_with(cx, |app, _| {
            assert!(!app.project().chat().has_messages() && app.editor.text().is_empty());
        })
        .unwrap();
    eprintln!("Deletion passed.");
}
