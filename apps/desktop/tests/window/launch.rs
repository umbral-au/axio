// Sends a prompt in a new worktree through the real dialog, Git, engine and
// work loop. The fixture's script asks for one file change and one command.
use super::access::{answer, choose, finish};
use super::interaction::draw;
use super::{AsyncApp, Axio, Command, WindowHandle};
use crate::agent::Mode;
use crate::chats;
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

const PROMPT: &str = "Fix the tide table";

pub fn write(handle: WindowHandle<Axio>, cx: &mut AsyncApp, prompt: &str) {
    handle
        .update(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            app.editor.raw.borrow_mut().insert(prompt);
            app.capture_prompt();
        })
        .unwrap();
    draw(handle, cx);
}

async fn until(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    what: &str,
    done: impl Fn(&Axio) -> bool,
) {
    let end = Instant::now() + Duration::from_secs(15);
    loop {
        let (ready, notice) = handle
            .read_with(cx, |app, _| {
                let notice = (app.notice.text.clone(), app.notice.problem.clone());
                (done(app), notice)
            })
            .unwrap();
        if ready {
            return;
        }
        assert!(Instant::now() < end, "{what}: {notice:?}");
        cx.background_executor()
            .timer(Duration::from_millis(5))
            .await;
    }
}

// One command leads straight to the review.
async fn review(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let command = "Send in a new worktree";
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Commands, w, cx);
            app.field
                .set(command, (8, "Search commands"), command.len(), "", cx);
            app.update_picker(0, w, cx);
            let p = app.picker.as_ref().unwrap();
            assert!(
                p.matches
                    .first()
                    .is_some_and(|&i| p.entries[i].label.starts_with(command)),
                "Missing {command} in Commands"
            );
            app.choose(w, cx);
        })
        .unwrap();
    until(handle, cx, "no review", |app| app.confirming).await;
    draw(handle, cx);
}

// The prompt is in its first chat and nowhere else.
fn kept(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .read_with(cx, |app, _| {
            let holders: Vec<_> = app
                .projects
                .iter()
                .flat_map(|p| &p.work.chats)
                .filter(|c| c.note == PROMPT)
                .collect();
            assert_eq!(holders.len(), 1, "the prompt was lost or copied");
            assert_eq!(app.projects[1].work.chats[0].note, PROMPT);
            assert!(!app.projects.iter().any(|p| p.work.running()));
            assert!(!app.creating_worktree);
        })
        .unwrap();
}

fn problem(handle: WindowHandle<Axio>, cx: &mut AsyncApp, parts: &[&str]) {
    handle
        .update(cx, |app, w, cx| {
            let text = app.notice.problem.clone().unwrap_or_default();
            for part in parts {
                assert!(text.contains(part), "missing {part:?} in {text:?}");
            }
            assert_eq!(app.index, 1, "a failure must leave the prompt on screen");
            assert_eq!(app.editor.text(), PROMPT);
            app.act(Command::Dismiss, w, cx);
        })
        .unwrap();
}

fn home(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Chats(chats::Command::Show(1, 0)), w, cx);
            assert_eq!(app.editor.text(), "");
            app.editor.raw.borrow_mut().history(false);
            assert_eq!(app.editor.text(), "", "undo brought back a sent prompt");
        })
        .unwrap();
}

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let root = handle
        .read_with(cx, |app, _| app.project().root.clone())
        .unwrap();
    let beside = |name: &str| -> PathBuf { root.with_file_name(name) };
    let edited = std::fs::read(root.join("wave.txt")).unwrap();
    write(handle, cx, PROMPT);

    // Return alone cancels.
    review(handle, cx).await;
    answer(handle, cx, 0).await;
    kept(handle, cx);
    assert!(!beside("fix-the-tide-table").exists());

    // No remembered choice, so the user picks one. It holds in that folder.
    review(handle, cx).await;
    answer(handle, cx, 3).await;
    until(handle, cx, "nothing sent", |app| app.index == 2).await;
    assert_eq!(finish(handle, cx).await, "Complete");
    let made = beside("fix-the-tide-table");
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.project().root, made);
            let agent = &app.project().chat().agent;
            assert_eq!(agent.history.last().unwrap().prompt, PROMPT);
            assert!(agent.access == Some(Mode::Alone));
            assert!(app.projects[1].work.chats[0].agent.access.is_none());
            assert!(app.projects[1].work.chats[0].agent.history.is_empty());
            for chat in app.projects.iter().flat_map(|p| &p.work.chats) {
                assert!(chat.note.is_empty(), "the prompt was sent and kept");
            }
        })
        .unwrap();
    assert!(made.join("made.txt").exists() && !root.join("made.txt").exists());
    assert_eq!(std::fs::read(root.join("wave.txt")).unwrap(), edited);
    assert_ne!(std::fs::read(made.join("wave.txt")).unwrap(), edited);
    home(handle, cx);
    eprintln!("Worktree send passed.");

    failures(handle, cx, &root).await;
    renamed(handle, cx, &beside("high-tide")).await;
    rules(handle, cx, &root).await;
    layout(handle, cx).await;
    eprintln!("Worktree send kept every prompt.");
}

async fn failures(handle: WindowHandle<Axio>, cx: &mut AsyncApp, root: &Path) {
    // The first name is in use, so the next review suggests another one. It
    // is taken before the user confirms.
    write(handle, cx, PROMPT);
    let taken = root.with_file_name("fix-the-tide-table-2");
    review(handle, cx).await;
    std::fs::create_dir(&taken).unwrap();
    answer(handle, cx, 1).await;
    until(handle, cx, "no failure", |app| app.notice.problem.is_some()).await;
    kept(handle, cx);
    problem(handle, cx, &["already exists", "still in this chat"]);
    std::fs::remove_dir(&taken).unwrap();

    // The engine is gone. The worktree stays open and the prompt stays here.
    let engine = crate::work::executable().unwrap();
    let away = engine.with_extension("away");
    review(handle, cx).await;
    std::fs::rename(&engine, &away).unwrap();
    answer(handle, cx, 1).await;
    until(handle, cx, "no failure", |app| app.notice.problem.is_some()).await;
    std::fs::rename(&away, &engine).unwrap();
    kept(handle, cx);
    problem(
        handle,
        cx,
        &["Created fix-the-tide-table-2", "still in this chat"],
    );
    assert!(taken.join(".git").is_file());

    // The user moves on while Git works. Nothing pulls them back. Git can be
    // done before a look finds it at work, so this acts on its first notice.
    review(handle, cx).await;
    let moved = Rc::new(Cell::new(false));
    let seen = moved.clone();
    let watch = handle
        .update(cx, |_, w, cx| {
            let app = cx.entity();
            cx.observe_in(&app, w, move |app, _, w, cx| {
                if app.creating_worktree && !seen.replace(true) {
                    app.act(Command::Chats(chats::Command::New), w, cx);
                }
            })
        })
        .unwrap();
    choose(handle, cx, 1);
    until(handle, cx, "Git did not finish", |app| {
        moved.get() && !app.creating_worktree
    })
    .await;
    drop(watch);
    kept(handle, cx);
    handle
        .update(cx, |app, w, cx| {
            assert_eq!((app.index, app.project().selected), (1, 1));
            let text = &app.notice.text;
            assert!(text.contains("Nothing sent") && text.contains("its chat"));
            assert!(!text.contains(PROMPT), "{text}");
            app.act(Command::Chats(chats::Command::Show(1, 0)), w, cx);
            assert_eq!(app.editor.text(), PROMPT);
        })
        .unwrap();
    assert!(
        root.with_file_name("fix-the-tide-table-3")
            .join(".git")
            .is_file()
    );
}

// A remembered choice is one button. Changing the name reviews again.
async fn renamed(handle: WindowHandle<Axio>, cx: &mut AsyncApp, made: &Path) {
    let data = crate::drafts::data_dir().unwrap();
    handle
        .update(cx, |app, w, cx| {
            let agent = &mut app.project_mut().chat_mut().agent;
            agent.access = Some(Mode::ReadOnly);
            agent.consent = Some("reef".into());
            app.begin_recovery(&data, false, false, w, cx);
            assert!(app.project().drafts.is_some());
        })
        .unwrap();
    // It was made for another provider, so all three choices are back.
    review(handle, cx).await;
    answer(handle, cx, 4).await;
    handle
        .update(cx, |app, w, cx| {
            assert!(!app.creating_worktree, "a choice for another provider held");
            assert_eq!(app.field.text(), "fix-the-tide-table-4");
            app.dismiss_picker(w, cx);
            app.act(Command::Dismiss, w, cx);
            app.project_mut().chat_mut().agent.consent = Some("".into());
        })
        .unwrap();
    review(handle, cx).await;
    answer(handle, cx, 2).await;
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.field.text(), "fix-the-tide-table-4");
            app.field
                .set("shore-main", (27, "New branch name"), 10, "", cx);
            app.picker.as_ref().unwrap().read();
            app.choose(w, cx);
        })
        .unwrap();
    until(handle, cx, "no name error", |app| {
        let error = app.picker.as_ref().and_then(|p| p.task_error());
        error.is_some_and(|(name, why)| name == "shore-main" && why.contains("exists"))
    })
    .await;
    kept(handle, cx);
    handle
        .update(cx, |app, w, cx| {
            app.field
                .set("high-tide", (27, "New branch name"), 9, "", cx);
            app.picker.as_ref().unwrap().read();
            app.choose(w, cx);
        })
        .unwrap();
    until(handle, cx, "no second review", |app| app.confirming).await;
    draw(handle, cx);
    answer(handle, cx, 1).await;
    until(handle, cx, "nothing sent", |app| app.project().root == made).await;
    assert_eq!(finish(handle, cx).await, "Tool refused");
    handle
        .read_with(cx, |app, _| {
            assert!(app.project().chat().agent.access == Some(Mode::ReadOnly));
            assert!(app.project().drafts.is_some(), "recovery stopped");
            assert!(app.projects[1].work.chats[0].note.is_empty());
        })
        .unwrap();
    assert!(!made.join("made.txt").exists());
    home(handle, cx);
}

// A remembered permission was given with the project's own rules in force, so
// it holds only while the new folder gets the same rules.
async fn rules(handle: WindowHandle<Axio>, cx: &mut AsyncApp, root: &Path) {
    let local = root.join(".axio/local-settings.json");
    let exclude = root.join(".git/info/exclude");
    std::fs::create_dir_all(local.parent().unwrap()).unwrap();
    std::fs::create_dir_all(exclude.parent().unwrap()).unwrap();
    std::fs::write(&exclude, ".axio/\n").unwrap();
    write(handle, cx, PROMPT);
    handle
        .update(cx, |app, _, _| {
            let agent = &mut app.project_mut().chat_mut().agent;
            agent.access = Some(Mode::Alone);
            agent.consent = Some("".into());
        })
        .unwrap();
    // The rules appear after the review, which offered the remembered choice.
    // So the answer holds for nothing, and no folder is made.
    let made = root.with_file_name("fix-the-tide-table-4");
    review(handle, cx).await;
    std::fs::write(&local, "{\"permissions\": {\"deny\": [\"shell\"]}}").unwrap();
    answer(handle, cx, 1).await;
    until(handle, cx, "no failure", |app| app.notice.problem.is_some()).await;
    kept(handle, cx);
    assert!(!made.exists(), "made under rules that nobody saw");
    problem(handle, cx, &["The project changed", "still in this chat"]);
    // Now the review finds them, so all three choices are back.
    review(handle, cx).await;
    answer(handle, cx, 4).await;
    handle
        .update(cx, |app, w, cx| {
            assert!(!app.creating_worktree, "a choice held without its rules");
            assert_eq!(app.field.text(), "fix-the-tide-table-4");
            app.dismiss_picker(w, cx);
            app.act(Command::Dismiss, w, cx);
            app.project_mut().chat_mut().note.clear();
            app.display(w, cx);
        })
        .unwrap();
    std::fs::remove_file(&local).unwrap();
}

async fn layout(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    write(handle, cx, PROMPT);
    let mut shown = 0;
    // From the widest this display allows to the smallest window Axio allows.
    let widest = handle
        .update(cx, |_, w, _| w.viewport_size().width)
        .unwrap();
    for width in [widest, gpui::px(900.), gpui::px(730.)] {
        let size = gpui::size(width, gpui::px(720.));
        super::prepare_viewport(handle.into(), size, cx).await;
        for scale in [85, 100, 150] {
            handle
                .update(cx, |app, _, cx| {
                    app.set_text_size(crate::theme::TextSize::read(scale).unwrap());
                    cx.notify();
                })
                .unwrap();
            draw(handle, cx);
            // Insert path, Add picture, choices, space, the shortcut if there
            // is room, this button and Send.
            let hint = crate::runner::drawn(handle, cx, &"send-hint".into()).is_some();
            let controls = crate::runner::drawn_controls();
            let send = *controls.last().expect("Send is missing");
            let at = 5 + usize::from(hint);
            let button = (controls.len() == at + 1).then(|| controls[at - 1]);
            assert!(send.right() <= size.width, "{width} at {scale}%: {send:?}");
            if let Some(button) = button {
                shown += 1;
                assert!(
                    button.right() <= send.left() && button.size.width >= gpui::px(28.),
                    "{width} at {scale}%: {button:?} {send:?}"
                );
            }
        }
    }
    assert!(
        (6..9).contains(&shown),
        "the button showed at {shown} of 9 sizes"
    );
}
