// Removes disposable worktrees through the real list, questions and Git. The
// project has two: one with nothing of its own and one with a new file. They
// go to a folder that stands in for the Trash.
use super::access::{self, answer, next_question, until};
use super::interaction::draw;
use super::pictures::{act, says, told};
use super::{AsyncApp, Axio, Command, WindowHandle};
use crate::changes::worktrees::lost;
use crate::changes::worktrees::remove::MISSING;
use crate::worktrees::switch::Worktrees;
use crate::{chats, files, prompt, worktrees};
use std::path::{Path, PathBuf};
use std::time::Duration;

const SAVED: &str = "Move the folder lagoon-saved to the Trash?";
const UNSAVED: &str = "work has work that isn’t saved";

/// Opens the list from Commands and chooses the worktree on `branch`.
async fn choose(handle: WindowHandle<Axio>, cx: &mut AsyncApp, branch: &str) {
    let command = "Remove worktree";
    act(handle, cx, Command::Commands);
    handle
        .update(cx, |app, w, cx| {
            app.field
                .set(command, (8, "Search commands"), command.len(), "", cx);
            app.update_picker(0, w, cx);
            app.choose(w, cx);
            assert!(
                app.picker.as_ref().is_some_and(|p| matches!(
                    p.shown::<Worktrees>(),
                    Some((Worktrees::Remove, _))
                ))
            );
        })
        .unwrap();
    until(handle, cx, "the list", |app| {
        app.picker.as_ref().is_some_and(|p| p.loading.is_none())
    })
    .await;
    draw(handle, cx);
    handle
        .update(cx, |app, w, cx| {
            let list = app.picker.as_ref().unwrap();
            assert!(!list.entries.iter().any(|e| e.label.contains("shore-main")));
            app.field.set(
                branch,
                (24, "Branch, folder or commit"),
                branch.len(),
                "",
                cx,
            );
            app.update_picker(0, w, cx);
            assert_eq!(app.picker.as_ref().unwrap().total, 1);
            app.choose(w, cx);
            assert!(app.picker.is_none());
        })
        .unwrap();
}

/// Says yes to the first question about unsaved work and waits for the second.
async fn agree_once(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    next_question(handle, cx, UNSAVED).await;
    access::choose(handle, cx, 1);
    next_question(handle, cx, "Move this work to the Trash?").await;
}

fn projects(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> usize {
    handle
        .read_with(cx, |app, _| {
            let open = app.projects.iter();
            open.filter(|p| !p.root.as_os_str().is_empty()).count()
        })
        .unwrap()
}

fn trash() -> PathBuf {
    std::env::var_os("AXIO_TRIAL_TRASH").unwrap().into()
}

fn root_of(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> PathBuf {
    handle
        .read_with(cx, |app, _| app.project().root.clone())
        .unwrap()
}

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    crate::changes::worktrees::trash::check_trash_guard();
    let root = root_of(handle, cx);
    let (saved, work) = (
        root.with_file_name("lagoon-saved"),
        root.with_file_name("lagoon-work"),
    );
    assert!(saved.is_dir() && work.join("new.txt").is_file());
    assert_eq!(projects(handle, cx), 1);
    if let Some(why) = MISSING {
        choose(handle, cx, "saved").await;
        says(handle, cx, why).await;
        let asks = handle.read_with(cx, |app, _| app.confirming || app.git_check.is_some());
        assert!(!asks.unwrap() && saved.is_dir());
        eprintln!("Worktree removal passed.");
        return;
    }

    // Enter gives the safe answer, to the one question and to each of two.
    choose(handle, cx, "saved").await;
    next_question(handle, cx, SAVED).await;
    answer(handle, cx, 0).await;
    assert!(saved.is_dir());
    choose(handle, cx, "work").await;
    next_question(handle, cx, UNSAVED).await;
    answer(handle, cx, 0).await;
    choose(handle, cx, "work").await;
    agree_once(handle, cx).await;
    answer(handle, cx, 0).await;
    assert!(work.join("new.txt").is_file());

    // An unsent message in the window keeps the folder. There is no yes.
    handle
        .update(cx, |app, w, cx| {
            app.capture();
            assert!(app.open(&work, w, cx));
            app.display(w, cx);
            app.focus_editor(w, cx);
            app.editor.raw.borrow_mut().insert("Not sent yet");
        })
        .unwrap();
    assert_eq!(projects(handle, cx), 2);
    let (here, there) = handle
        .read_with(cx, |app, _| {
            let at = |root: &Path| app.projects.iter().position(|p| p.root == root);
            (at(&root).unwrap(), at(&work).unwrap())
        })
        .unwrap();
    act(
        handle,
        cx,
        Command::Worktrees(worktrees::Command::RemoveThis),
    );
    next_question(handle, cx, "Axio keeps this worktree for now").await;
    answer(handle, cx, 1).await;
    assert!(work.join("new.txt").is_file());
    assert_eq!(projects(handle, cx), 2);
    handle
        .update(cx, |app, _, cx| {
            app.editor.set("", (3, "Agent prompt"), 0, "", cx);
            app.capture();
        })
        .unwrap();

    // A project that has to stay open leaves the one on screen selected, so
    // the text there is not kept for the other one.
    std::fs::write(work.join("lost.txt"), "tide").unwrap();
    act(
        handle,
        cx,
        Command::Files(files::Command::Open("lost.txt".into())),
    );
    act(handle, cx, Command::Chats(chats::Command::Project(here)));
    super::launch::write(handle, cx, "Only for the shore");
    std::fs::remove_file(work.join("lost.txt")).unwrap();
    choose(handle, cx, "work").await;
    agree_once(handle, cx).await;
    answer(handle, cx, 1).await;
    told(handle, cx, "Project kept open").await;
    assert_eq!(projects(handle, cx), 2);
    handle
        .update(cx, |app, _, cx| {
            assert_eq!(app.project().root, root);
            app.capture();
            let note = |root: &Path| {
                let mut open = app.projects.iter();
                let project = open.find(|p| p.root == root).unwrap();
                project.chat().note.to_string()
            };
            assert_eq!(note(&root), "Only for the shore");
            assert_eq!(note(&work), "");
            app.editor.set("", (3, "Agent prompt"), 0, "", cx);
            app.capture();
        })
        .unwrap();
    std::fs::write(work.join("lost.txt"), "tide").unwrap();
    act(handle, cx, Command::Chats(chats::Command::Project(there)));
    act(handle, cx, Command::Files(files::Command::Close));
    std::fs::remove_file(work.join("lost.txt")).unwrap();

    // Another command cancels the check, so nothing is asked later.
    act(
        handle,
        cx,
        Command::Worktrees(worktrees::Command::RemoveThis),
    );
    act(handle, cx, Command::Prompt(prompt::Command::Draft));
    cx.background_executor()
        .timer(Duration::from_millis(1500))
        .await;
    assert!(!handle.read_with(cx, |app, _| app.confirming).unwrap());

    // A file that appears while the question is open stops the removal.
    act(
        handle,
        cx,
        Command::Worktrees(worktrees::Command::RemoveThis),
    );
    agree_once(handle, cx).await;
    std::fs::write(work.join("late.txt"), "tide").unwrap();
    answer(handle, cx, 1).await;
    until(handle, cx, "the refusal", |app| !app.creating_worktree).await;
    told(handle, cx, "nothing was removed").await;
    assert!(work.join("new.txt").is_file() && work.join("late.txt").is_file());
    assert_eq!(projects(handle, cx), 1);

    // Two yeses remove it, and the project on screen is the main one again.
    handle
        .update(cx, |app, w, cx| {
            assert!(app.open(&work, w, cx));
            app.display(w, cx);
        })
        .unwrap();
    act(
        handle,
        cx,
        Command::Worktrees(worktrees::Command::RemoveThis),
    );
    agree_once(handle, cx).await;
    answer(handle, cx, 1).await;
    until(handle, cx, "the removal", |app| !app.creating_worktree).await;
    says(handle, cx, "Moved the worktree to the Trash (").await;
    assert!(!work.exists() && trash().join("0 lagoon-work/late.txt").is_file());
    assert_eq!(projects(handle, cx), 1);
    handle
        .read_with(cx, |app, _| assert_eq!(app.project().root, root))
        .unwrap();

    // If Axio is stopped right after the move, the list says so and only Git's
    // record is left to remove.
    let there = trash().join("1 lagoon-saved");
    std::fs::rename(&saved, &there).unwrap();
    choose(handle, cx, "is gone").await;
    next_question(handle, cx, "Remove Git’s record of saved?").await;
    answer(handle, cx, 1).await;
    says(handle, cx, "Removed Git’s record of the worktree.").await;
    assert!(there.join("wave.txt").is_file() && !saved.exists());
    assert!(root.join("wave.txt").is_file());

    // A folder that comes back out of the Trash says what is missing.
    std::fs::rename(trash().join("0 lagoon-work"), &work).unwrap();
    handle
        .update(cx, |app, w, cx| {
            assert!(app.open(&work, w, cx));
            app.display(w, cx);
        })
        .unwrap();
    next_question(handle, cx, lost::TITLE).await;
    answer(handle, cx, 0).await;
    until(handle, cx, "the answer", |app| !app.confirming).await;
    act(handle, cx, Command::Worktrees(worktrees::Command::GetBack));
    next_question(handle, cx, lost::TITLE).await;
    answer(handle, cx, 0).await;
    until(handle, cx, "the answer", |app| !app.confirming).await;
    assert!(work.join("new.txt").is_file() && work.join("late.txt").is_file());
    eprintln!("Worktree removal passed.");
}
