// Removes Git's record of worktrees whose folders are gone through the real
// list, questions and Git. One record holds nothing of its own and one has a
// staged file.
use super::access::{self, answer, next_question, until};
use super::interaction::draw;
use super::pictures::{act, says};
use super::{AsyncApp, Axio, Command, WindowHandle};
use crate::changes::worktrees::remove::MISSING;
use crate::worktrees;

const SAVED: &str = "Remove Git’s record of saved?";
const UNSAVED: &str = "Git’s record of work holds work that isn’t saved";

/// Opens the list and chooses the worktree on `branch`.
async fn choose(handle: WindowHandle<Axio>, cx: &mut AsyncApp, branch: &str) {
    act(handle, cx, Command::Worktrees(worktrees::Command::Switch));
    until(handle, cx, "the list", |app| {
        app.picker.as_ref().is_some_and(|p| p.loading.is_none())
    })
    .await;
    draw(handle, cx);
    handle
        .update(cx, |app, w, cx| {
            // The branch alone could also find "Remove worktree…".
            let folder = format!("lagoon-{branch}");
            app.field.set(
                &folder,
                (24, "Branch, folder or commit"),
                folder.len(),
                "",
                cx,
            );
            app.update_picker(0, w, cx);
            let list = app.picker.as_ref().unwrap();
            assert_eq!(list.total, 1);
            let label = &list.entries[list.matches[0]].label;
            assert!(label.contains("Folder is gone"), "{label}");
            app.choose(w, cx);
            assert!(app.picker.is_none());
        })
        .unwrap();
}

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let root = handle
        .read_with(cx, |app, _| app.project().root.clone())
        .unwrap();
    let record = |name: &str| root.join(".git/worktrees").join(name).join("HEAD");
    let there = |name: &str| record(name).is_file();
    assert!(there("lagoon-saved") && there("lagoon-work"));
    if let Some(why) = MISSING {
        choose(handle, cx, "saved").await;
        says(handle, cx, why).await;
        let asks = handle.read_with(cx, |app, _| app.confirming || app.git_check.is_some());
        assert!(!asks.unwrap() && there("lagoon-saved"));
        eprintln!("Worktree record removal passed.");
        return;
    }

    // Enter gives the safe answer, to the one question and to each of two.
    choose(handle, cx, "saved").await;
    next_question(handle, cx, SAVED).await;
    answer(handle, cx, 0).await;
    choose(handle, cx, "work").await;
    next_question(handle, cx, UNSAVED).await;
    answer(handle, cx, 0).await;
    choose(handle, cx, "work").await;
    next_question(handle, cx, UNSAVED).await;
    access::choose(handle, cx, 1);
    next_question(handle, cx, "Delete this work for good?").await;
    answer(handle, cx, 0).await;
    assert!(there("lagoon-saved") && there("lagoon-work"));

    // A folder that comes back while the question is open keeps its record.
    let folder = root.with_file_name("lagoon-saved");
    choose(handle, cx, "saved").await;
    next_question(handle, cx, SAVED).await;
    std::fs::create_dir(&folder).unwrap();
    answer(handle, cx, 1).await;
    until(handle, cx, "the refusal", |app| {
        !app.creating_worktree && app.notice.problem.is_some()
    })
    .await;
    act(handle, cx, Command::Dismiss);
    assert!(there("lagoon-saved"));
    std::fs::remove_dir(&folder).unwrap();

    choose(handle, cx, "saved").await;
    next_question(handle, cx, SAVED).await;
    answer(handle, cx, 1).await;
    says(handle, cx, "Removed Git’s record of the worktree.").await;
    assert!(!there("lagoon-saved") && there("lagoon-work"));

    choose(handle, cx, "work").await;
    next_question(handle, cx, UNSAVED).await;
    access::choose(handle, cx, 1);
    next_question(handle, cx, "Delete this work for good?").await;
    answer(handle, cx, 1).await;
    says(handle, cx, "The branch work stays.").await;
    assert!(!there("lagoon-work") && root.join("wave.txt").is_file());
    eprintln!("Worktree record removal passed.");
}
