//! Use two disposable checkouts with separate composers and editor histories.
use super::{AsyncApp, Axio, Command, WindowHandle, list_key, settle};
use crate::keys::hint;
use crate::{changes, chats, files, prompt};
use gpui::ElementId;
use std::path::PathBuf;

pub async fn run(handle: WindowHandle<Axio>, original: usize, cx: &mut AsyncApp) {
    let shortcut = hint("cmd-shift-x", "ctrl-shift-x");
    #[cfg(feature = "window-trial")]
    {
        use crate::window_trial::interaction::{draw, wait_for_answer};
        handle
            .update(cx, |app, w, cx| {
                if app.index != original {
                    app.act(Command::Chats(chats::Command::Project(original)), w, cx);
                }
            })
            .unwrap();
        list_key(handle, cx, shortcut);
        settle(handle, cx).await;
        let count = handle.read_with(cx, |app, _| app.projects.len()).unwrap();
        for allow in [false, true] {
            handle
                .update(cx, |app, w, cx| {
                    app.field
                        .set("reef-branch", (24, "Branch, folder or commit"), 11, "", cx);
                    app.update_picker(0, w, cx);
                    app.choose(w, cx);
                    assert!(w.has_active_prompt());
                    assert_eq!(app.projects.len(), count);
                })
                .unwrap();
            draw(handle, cx);
            if allow {
                list_key(handle, cx, "tab");
            }
            list_key(handle, cx, "enter");
            wait_for_answer(handle, cx).await;
            settle(handle, cx).await;
            handle
                .read_with(cx, |app, _| {
                    assert_eq!(
                        app.projects.len(),
                        count + usize::from(allow),
                        "{}",
                        app.notice.text
                    );
                    assert_eq!(app.index != original, allow);
                    assert_eq!(app.picker.is_none(), allow);
                    assert!(!app.work().busy());
                })
                .unwrap();
        }
        eprintln!(
            "Opening another worktree required explicit confirmation. Enter alone cancelled."
        );
    }
    let (first, other) = handle
        .update(cx, |app, w, cx| {
            if app.index != original {
                app.act(Command::Chats(chats::Command::Project(original)), w, cx);
            }
            let source = app.project().root.clone();
            let other = source.with_file_name(format!(
                "{}-linked",
                source.file_name().unwrap().to_str().unwrap()
            ));

            app.capture();
            assert!(app.open(&other, w, cx));
            app.display(w, cx);
            app.act(Command::Prompt(prompt::Command::Draft), w, cx);
            assert!(
                app.editor
                    .recover(app.editor.revision(), "Keep this prompt here")
            );
            app.act(Command::Chats(chats::Command::Project(original)), w, cx);
            app.act(
                Command::Files(files::Command::Open("wave.txt".into())),
                w,
                cx,
            );
            assert!(
                app.document
                    .recover(app.document.revision(), "Look after the unsaved tab")
            );
            (source, other)
        })
        .unwrap();
    list_key(handle, cx, shortcut);
    settle(handle, cx).await;
    let old = handle
        .update(cx, |app, w, cx| {
            assert!(
                app.picker.is_some(),
                "Worktree shortcut did not open the picker"
            );
            app.field
                .set("reef-branch", (24, "Branch, folder or commit"), 11, "", cx);
            app.update_picker(0, w, cx);
            let p = app.picker.as_ref().unwrap();
            assert_eq!(p.total, 1, "Find the linked branch");
            let old = p.entries[p.matches[0]].command.clone();
            app.act(Command::CancelField, w, cx);
            old
        })
        .unwrap();
    list_key(handle, cx, shortcut);
    settle(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            app.field
                .set("reef-branch", (24, "Branch, folder or commit"), 11, "", cx);
            app.update_picker(0, w, cx);
            app.act(old, w, cx);
            assert_eq!(app.project().root, first);
            assert!(app.picker.as_ref().is_some_and(|p| p.loading.is_none()));
            app.choose(w, cx);
            app.act(Command::CancelField, w, cx);
            assert!(app.picker.is_none());
        })
        .unwrap();
    list_key(handle, cx, shortcut);
    settle(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            app.field
                .set("reef-branch", (24, "Branch, folder or commit"), 11, "", cx);
            app.update_picker(0, w, cx);
            app.choose(w, cx);
            assert!(app.picker.as_ref().unwrap().loading.is_some());
            app.field
                .set("shore", (24, "Branch, folder or commit"), 5, "", cx);
            app.update_picker(0, w, cx);
        })
        .unwrap();
    settle(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.index, original);
            assert_eq!(app.field.text(), "shore");
            assert_eq!(app.picker.as_ref().unwrap().total, 1);
            assert!(!app.confirming);
            app.act(Command::CancelField, w, cx);
        })
        .unwrap();
    for (branch, path) in [("reef-branch", &other), ("shore-main", &first)] {
        list_key(handle, cx, shortcut);
        settle(handle, cx).await;
        handle
            .update(cx, |app, w, cx| {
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
            })
            .unwrap();
        settle(handle, cx).await;
        handle
            .update(cx, |app, _, _| {
                assert_eq!(&app.project().root, path, "{}", app.notice.text);
                assert!(app.picker.is_none());
                assert!(!app.work().busy());
                if path == &other {
                    assert_eq!(app.editor.text(), "Keep this prompt here")
                } else {
                    assert_eq!(app.document.text(), "Look after the unsaved tab")
                }
            })
            .unwrap();
    }
    handle
        .update(cx, |app, w, cx| {
            super::lines::history(app, false);
            app.capture();
            assert!(!app.project().current().unwrap().dirty());
            let i = app.projects.iter().position(|p| p.root == other).unwrap();
            app.act(Command::Chats(chats::Command::Project(i)), w, cx);
            app.editor.set("", (3, "Agent prompt"), 0, "", cx);
            app.capture();
        })
        .unwrap();
    super::step("Worktree chats");
    grouped(handle, original, other, cx).await;
    super::step("Branch review");
    task_workflow(handle, original, cx).await;
    #[cfg(feature = "window-trial")]
    close_all(handle, original, cx).await;
    eprintln!(
        "Worktree switching passed. Checked branch filtering, cancellation, stale clicks and independent drafts."
    );
}

// Waits until Axio knows which open folders are worktrees of another one.
async fn records(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while handle
        .read_with(cx, |app, _| app.projects.iter().any(|p| p.linking.runs()))
        .unwrap()
    {
        assert!(std::time::Instant::now() < end, "Records were not read");
        cx.background_executor()
            .timer(std::time::Duration::from_millis(10))
            .await;
    }
}

// The project and its worktree share one heading. The keyboard goes through
// their chats in the order of the list.
async fn grouped(handle: WindowHandle<Axio>, original: usize, other: PathBuf, cx: &mut AsyncApp) {
    use super::clicks::{drawn, press};
    use crate::group;
    let on_screen = |app: &Axio| (app.index, app.project().selected);
    records(handle, cx).await;
    let (before, tree, rows) = handle
        .update(cx, |app, w, cx| {
            if app.index != original {
                app.act(Command::Chats(chats::Command::Project(original)), w, cx);
            }
            app.layout.sidebar = true;
            let before = on_screen(app);
            let tree = app.projects.iter().position(|p| p.root == other).unwrap();
            assert_eq!(group::home(&app.projects, tree), original);
            assert_eq!(group::branch(&app.projects, tree), Some("reef-branch"));
            for (i, title) in [(original, "Read the tide table"), (tree, "Mend the lamp")] {
                if app.index != i {
                    app.act(Command::Chats(chats::Command::Project(i)), w, cx);
                }
                app.act(Command::Chats(chats::Command::NewHere), w, cx);
                assert_eq!(app.index, i);
                app.project_mut().chat_mut().custom_title = title.into();
            }
            let rows = group::rows(&app.projects, original, "", false, on_screen(app));
            assert_eq!(rows[0], on_screen(app), "the newest chat comes first");
            assert_eq!(rows[1].0, original);
            w.focus(&app.chat_browser.focus, cx);
            (before, tree, rows)
        })
        .unwrap();
    let heading = |i: usize| ElementId::from(format!("project-{i}"));
    assert!(drawn(handle, cx, &heading(original)).is_some());
    assert!(
        drawn(handle, cx, &heading(tree)).is_none(),
        "the worktree has a heading of its own"
    );
    list_key(handle, cx, "down");
    list_key(handle, cx, "enter");
    handle
        .read_with(cx, |app, _| assert_eq!(on_screen(app), rows[1]))
        .unwrap();
    // The heading folds the whole group, whichever chat of it is on screen.
    handle
        .update(cx, |app, w, cx| {
            app.act(
                Command::Chats(chats::Command::Show(rows[0].0, rows[0].1)),
                w,
                cx,
            );
        })
        .unwrap();
    for folded in [true, false] {
        press(handle, cx, heading(original));
        handle
            .read_with(cx, |app, _| {
                assert_eq!(app.projects[original].collapsed, folded);
                assert_eq!(on_screen(app), rows[0]);
            })
            .unwrap();
    }
    handle
        .update(cx, |app, _, _| {
            let agent = &mut app.project_mut().chat_mut().agent;
            let _ = agent.agree(crate::agent::Mode::Alone);
            agent.consent = Some("openai".into());
        })
        .unwrap();
    branches(handle, "New chat in this worktree", cx).await;
    let unused = handle
        .update(cx, |app, w, cx| {
            assert!(app.index == tree && app.project().chat().untouched());
            let unused = on_screen(app);
            let agent = &app.project().chat().agent;
            assert!(agent.agreed("openai") == Some(crate::agent::Mode::Alone));
            app.act(Command::Chats(chats::Command::New), w, cx);
            assert_eq!(app.index, original, "New chat starts in the main folder");
            let agent = &app.project().chat().agent;
            assert!(agent.access.is_none() && agent.consent.is_none());
            let rows = group::rows(&app.projects, original, "", false, on_screen(app));
            assert!(!rows.contains(&unused), "an unused chat stayed in the list");
            unused
        })
        .unwrap();
    gpui::AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
    handle
        .update(cx, |app, w, cx| {
            let agent = &app.projects[unused.0].work.chats[unused.1].agent;
            assert!(agent.access.is_none(), "a chat without a row kept a right");
            app.act(
                Command::Chats(chats::Command::Show(before.0, before.1)),
                w,
                cx,
            );
            app.act(Command::Chats(chats::Command::Project(tree)), w, cx);
        })
        .unwrap();
    eprintln!("Worktree chats passed. One heading, one order and the main folder for a new chat.");
}

// The project closes with its worktrees after one question. Folders stay.
#[cfg(feature = "window-trial")]
async fn close_all(handle: WindowHandle<Axio>, original: usize, cx: &mut AsyncApp) {
    use crate::group;
    use crate::window_trial::interaction::{draw, wait_for_answer};
    super::step("Close project and worktrees");
    records(handle, cx).await;
    let roots: Vec<_> = handle
        .update(cx, |app, w, cx| {
            app.act(Command::Chats(chats::Command::Project(original)), w, cx);
            let members = group::members(&app.projects, original);
            assert!(members.len() > 2, "{members:?}");
            members
                .iter()
                .map(|&i| app.projects[i].root.clone())
                .collect()
        })
        .unwrap();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while handle
        .read_with(cx, |app, _| {
            app.projects.iter().any(|p| p.changes.inspecting)
        })
        .unwrap()
    {
        assert!(std::time::Instant::now() < end, "Git did not finish");
        cx.background_executor()
            .timer(std::time::Duration::from_millis(10))
            .await;
    }
    for allow in [false, true] {
        handle
            .update(cx, |app, w, cx| {
                app.act(Command::Chats(chats::Command::CloseProject), w, cx);
                assert!(w.has_active_prompt(), "{:?}", app.notice.problem);
            })
            .unwrap();
        draw(handle, cx);
        if allow {
            list_key(handle, cx, "tab");
        }
        list_key(handle, cx, "enter");
        wait_for_answer(handle, cx).await;
        handle
            .read_with(cx, |app, _| {
                let open = |root: &PathBuf| app.projects.iter().any(|p| p.root == *root);
                assert!(roots.iter().all(|root| open(root) != allow));
                assert!(roots.iter().all(|root| root.is_dir()));
            })
            .unwrap();
    }
    eprintln!("Closing a project with its worktrees passed.");
}

async fn branches(handle: WindowHandle<Axio>, command: &str, cx: &mut AsyncApp) {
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
    settle(handle, cx).await;
}

async fn review_history(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    use std::time::{Duration, Instant};
    branches(handle, "Review a commit", cx).await;
    handle
        .update(cx, |app, w, cx| {
            app.choose(w, cx);
            assert!(app.picker.is_some(), "held Return picked a commit");
            app.field
                .set("record coast", (30, "Commit title, date or ID"), 12, "", cx);
            app.update_picker(0, w, cx);
            let picker = app.picker.as_ref().unwrap();
            assert_eq!(picker.matches.len(), 1);
            let old = picker.entries[picker.matches[0]].command.clone();
            app.field
                .set("start", (30, "Commit title, date or ID"), 5, "", cx);
            app.update_picker(0, w, cx);
            app.act(old, w, cx);
            assert!(app.picker.is_some() && !app.project().changes.comparing);
            app.field
                .set("coast", (30, "Commit title, date or ID"), 5, "", cx);
            app.choose(w, cx);
            assert!(app.project().changes.comparing && app.editor.focused(w, cx));
        })
        .unwrap();
    let end = Instant::now() + Duration::from_secs(5);
    while handle
        .read_with(cx, |app, _| app.project().changes.comparing)
        .unwrap()
    {
        assert!(Instant::now() < end);
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Changes(changes::Command::Patch(0)), w, cx);
            let p = app.project();
            let snap = p.changes.snapshot.as_ref().unwrap().as_ref().unwrap();
            assert_eq!(snap.files.len(), 1);
            assert_eq!(snap.files[0].path, "wave.txt");
            assert_eq!(snap.files[0].added, 3);
            assert!(snap.files[0].location(1).is_none());
            let patch = p.patch_target(app.index).unwrap();
            assert!(
                p.patch_context(app.index, &patch)
                    .unwrap()
                    .contains("Commit ")
            );
            assert!(p.index_target(app.index).is_none() && p.commit_target(app.index).is_none());
            assert!(!p.changes.git_writing && !app.confirming);
        })
        .unwrap();
    gpui::AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
    #[cfg(feature = "window-trial")]
    crate::window_trial::interaction::history_row(handle, cx).await;
    eprintln!("Commit history passed. Selection, stale click, read-only patch and focus.");
}

async fn compared(handle: WindowHandle<Axio>, command: Command, cx: &mut AsyncApp) {
    use std::time::{Duration, Instant};
    handle
        .update(cx, |app, w, cx| {
            app.act(command, w, cx);
            assert!(app.project().changes.comparing);
        })
        .unwrap();
    let end = Instant::now() + Duration::from_secs(5);
    while handle
        .read_with(cx, |app, _| app.project().changes.comparing)
        .unwrap()
    {
        assert!(Instant::now() < end, "The comparison did not finish");
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    gpui::AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
}

// Read a long patch from the keyboard. A refresh returns to the same page,
// even after an earlier file moves the patch down the list.
async fn long_review(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    use crate::changes::Scope;
    fn row(app: &Axio) -> Option<usize> {
        let snapshot = app
            .project()
            .changes
            .snapshot
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap();
        snapshot.files.iter().position(|f| f.path == "long.txt")
    }
    let root = handle
        .read_with(cx, |app, _| app.project().root.clone())
        .unwrap();
    let (long, earlier) = (root.join("long.txt"), root.join("earlier.txt"));
    assert!(!long.exists() && !earlier.exists());
    let text: String = (1..=900).map(|n| format!("tide {n}\n")).collect();
    std::fs::write(&long, text).unwrap();
    compared(
        handle,
        Command::Changes(changes::Command::CompareScope(Scope::Untracked)),
        cx,
    )
    .await;
    handle
        .update(cx, |app, w, cx| {
            app.act(
                Command::Changes(changes::Command::Patch(row(app).unwrap())),
                w,
                cx,
            );
            assert_eq!(app.project().patch_page(), 0);
        })
        .unwrap();
    for page in [1, 2] {
        branches(handle, "Next patch lines", cx).await;
        handle
            .read_with(cx, |app, _| assert_eq!(app.project().patch_page(), page))
            .unwrap();
    }
    #[cfg(feature = "window-trial")]
    crate::window_trial::interaction::patch_pages(handle, cx).await;
    std::fs::write(&earlier, "one\n").unwrap();
    let reading = gpui::point(gpui::px(0.), gpui::px(-600.));
    handle
        .read_with(cx, |app, _| {
            app.project().changes.scroll.set_offset(reading)
        })
        .unwrap();
    compared(handle, Command::Changes(changes::Command::Compare), cx).await;
    handle
        .read_with(cx, |app, _| {
            let p = app.project();
            assert_eq!((p.changes.patch, p.patch_page()), (row(app), 2));
            assert_eq!(p.changes.scroll.offset(), reading);
            assert!(p.index_target(app.index).is_some() && p.patch_target(app.index).is_none());
        })
        .unwrap();
    branches(handle, "Previous patch lines", cx).await;
    handle
        .read_with(cx, |app, _| assert_eq!(app.project().patch_page(), 1))
        .unwrap();
    std::fs::write(&long, "tide\n").unwrap();
    compared(handle, Command::Changes(changes::Command::Compare), cx).await;
    handle
        .read_with(cx, |app, _| {
            assert!(row(app).is_some() && app.project().changes.patch.is_none());
            assert_eq!(app.project().changes.scroll.offset().y, gpui::px(0.));
        })
        .unwrap();
    std::fs::remove_file(&long).unwrap();
    std::fs::remove_file(&earlier).unwrap();
    compared(handle, Command::Changes(changes::Command::Compare), cx).await;
    eprintln!("Long patch review passed. Paging, refresh and a changed file.");
}

async fn task_workflow(handle: WindowHandle<Axio>, original: usize, cx: &mut AsyncApp) {
    use std::time::{Duration, Instant};
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Chats(chats::Command::Project(original)), w, cx)
        })
        .unwrap();
    branches(handle, "Compare with branch", cx).await;
    handle
        .update(cx, |app, w, cx| {
            app.choose(w, cx);
            assert!(!app.project().changes.comparing);
            assert!(app.picker.is_some());
            app.field
                .set("reef-branch", (26, "Local branch"), 11, "", cx);
            app.choose(w, cx);
            assert!(app.project().changes.comparing);
            assert!(app.editor.focused(w, cx));
        })
        .unwrap();
    let end = Instant::now() + Duration::from_secs(5);
    while handle
        .read_with(cx, |app, _| app.project().changes.comparing)
        .unwrap()
    {
        assert!(Instant::now() < end);
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    handle
        .read_with(cx, |app, _| {
            let snap = app
                .project()
                .changes
                .snapshot
                .as_ref()
                .unwrap()
                .as_ref()
                .unwrap();
            assert_eq!(snap.files.len(), 1);
            assert_eq!(snap.files[0].path, "wave.txt");
            assert_eq!(snap.files[0].added, 3);
        })
        .unwrap();
    eprintln!("Branch review passed.");
    super::step("Commit history");
    review_history(handle, cx).await;
    super::step("Long patch review");
    long_review(handle, cx).await;

    super::step("New task worktree");
    branches(handle, "New task worktree", cx).await;
    let stale = handle
        .update(cx, |app, w, cx| {
            let p = app.picker.as_ref().unwrap();
            let old = p.entries[p.matches[0]].command.clone();
            app.act(Command::CancelField, w, cx);
            old
        })
        .unwrap();
    branches(handle, "New task worktree", cx).await;
    let name = if cfg!(axio_appkit) {
        "mac-tide"
    } else {
        "new-tide"
    };
    handle
        .update(cx, |app, w, cx| {
            app.field
                .set("reef-branch", (26, "Local branch"), 11, "", cx);
            app.update_picker(0, w, cx);
            app.act(stale, w, cx);
            assert_eq!(app.field.text(), "reef-branch");
            app.choose(w, cx);
            assert!(app.field.text().is_empty());
            let used = "shutdown";
            assert!(app.project().root.with_file_name(used).exists());
            app.field
                .set(used, (27, "New branch name"), used.len(), "", cx);
            app.choose(w, cx);
        })
        .unwrap();
    settle(handle, cx).await;
    let destination = handle
        .update(cx, |app, w, cx| {
            assert!(!w.has_active_prompt());
            assert!(
                app.picker
                    .as_ref()
                    .unwrap()
                    .task_error()
                    .is_some_and(|(text, m)| text == "shutdown" && m.contains("exists"))
            );
            app.field
                .set(name, (27, "New branch name"), name.len(), "", cx);
            app.update_picker(0, w, cx);
            let path = app.project().root.with_file_name(name);
            assert!(!path.exists());
            app.choose(w, cx);
            app.act(Command::CancelField, w, cx);
            path
        })
        .unwrap();
    settle(handle, cx).await;
    assert!(!destination.exists());
    #[cfg(feature = "window-trial")]
    {
        use crate::window_trial::interaction::{draw, wait_for_answer};
        branches(handle, "New task worktree", cx).await;
        handle
            .update(cx, |app, w, cx| {
                app.field
                    .set("reef-branch", (26, "Local branch"), 11, "", cx);
                app.choose(w, cx);
                app.field
                    .set(name, (27, "New branch name"), name.len(), "", cx);
            })
            .unwrap();
        for allow in [false, true] {
            handle.update(cx, |app, w, cx| app.choose(w, cx)).unwrap();
            settle(handle, cx).await;
            draw(handle, cx);
            handle
                .update(cx, |app, w, _| {
                    assert!(w.has_active_prompt(), "{}", app.notice.text)
                })
                .unwrap();
            if allow {
                list_key(handle, cx, "tab");
            }
            list_key(handle, cx, "enter");
            wait_for_answer(handle, cx).await;
            if allow {
                handle
                    .update(cx, |app, w, cx| {
                        if app.picker.as_ref().is_some_and(|p| p.loading.is_some()) {
                            assert!(!app.decision_pending(w), "Git must not block Stop");
                            assert!(!app.may_close(w, cx));
                            assert!(app.notice.text.contains("worktree"));
                        }
                    })
                    .unwrap();
            }
            settle(handle, cx).await;
            handle
                .read_with(cx, |app, _| {
                    assert_eq!(destination.exists(), allow, "{}", app.notice.text);
                    assert_eq!(app.index != original, allow);
                    if allow {
                        assert_eq!(app.project().root, destination);
                        assert!(destination.join(".git").is_file());
                        assert!(
                            !destination.join("wave.txt").exists(),
                            "must start at the chosen base"
                        );
                        assert!(!app.work().busy());
                    } else {
                        assert_eq!(app.field.text(), name);
                    }
                })
                .unwrap();
        }
        eprintln!("New task worktree passed.");
        super::step("Local Git review");
        git_actions(handle, cx).await;
    }
}

#[cfg(feature = "window-trial")]
async fn git_actions(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    use crate::changes::Scope;
    use crate::window_trial::interaction::{draw, wait_for_answer};
    use std::time::{Duration, Instant};
    async fn ready(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
        let deadline = Instant::now() + Duration::from_secs(12);
        while handle
            .read_with(cx, |app, _| {
                app.git_check.is_some()
                    || app.project().changes.git_writing
                    || app.project().changes.inspecting
            })
            .unwrap()
        {
            assert!(Instant::now() < deadline, "Git did not finish");
            cx.background_executor()
                .timer(Duration::from_millis(10))
                .await;
        }
    }
    async fn answer(handle: WindowHandle<Axio>, cx: &mut AsyncApp, allow: bool) {
        ready(handle, cx).await;
        draw(handle, cx);
        handle
            .update(cx, |app, w, _| {
                assert!(
                    w.has_active_prompt(),
                    "Missing confirmation. {} {:?}",
                    app.notice.text,
                    app.picker
                        .as_ref()
                        .and_then(|p| p.shown::<changes::CommitMessage>())
                        .and_then(|(message, _)| message.error.as_ref())
                );
            })
            .unwrap();
        if allow {
            list_key(handle, cx, "tab");
        }
        list_key(handle, cx, "enter");
        wait_for_answer(handle, cx).await;
        ready(handle, cx).await;
    }
    let path = handle
        .read_with(cx, |app, _| app.project().root.join("entry.txt"))
        .unwrap();
    assert!(!path.exists());
    std::fs::write(&path, "reviewed\n").unwrap();
    for (scope, action) in [
        (Scope::Untracked, "Stage file"),
        (Scope::Staged, "Unstage file"),
        (Scope::Untracked, "Stage file"),
    ] {
        handle
            .update(cx, |app, w, cx| {
                app.act(
                    Command::Changes(changes::Command::CompareScope(scope)),
                    w,
                    cx,
                )
            })
            .unwrap();
        ready(handle, cx).await;
        handle
            .update(cx, |app, w, cx| {
                let snapshot = app
                    .project()
                    .changes
                    .snapshot
                    .as_ref()
                    .unwrap()
                    .as_ref()
                    .unwrap();
                let file = snapshot
                    .files
                    .iter()
                    .position(|f| f.path == "entry.txt")
                    .unwrap();
                app.act(Command::Changes(changes::Command::Patch(file)), w, cx);
            })
            .unwrap();
        branches(handle, action, cx).await;
        answer(handle, cx, false).await;
        handle
            .read_with(cx, |app, _| {
                assert!(app.project().index_target(app.index).is_some())
            })
            .unwrap();
        branches(handle, action, cx).await;
        answer(handle, cx, true).await;
        handle
            .read_with(cx, |app, _| {
                assert!(
                    app.project()
                        .changes
                        .snapshot
                        .as_ref()
                        .unwrap()
                        .as_ref()
                        .unwrap()
                        .files
                        .is_empty(),
                    "{}",
                    app.notice.text
                )
            })
            .unwrap();
    }
    handle
        .update(cx, |app, w, cx| {
            app.act(
                Command::Changes(changes::Command::CompareScope(Scope::Staged)),
                w,
                cx,
            )
        })
        .unwrap();
    ready(handle, cx).await;
    branches(handle, "Commit staged changes", cx).await;
    let text = "test: record reviewed edit";
    handle
        .update(cx, |app, w, cx| {
            app.field
                .set(text, (28, "Commit message"), text.len(), "", cx);
            app.choose(w, cx);
        })
        .unwrap();
    answer(handle, cx, false).await;
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.field.text(), text);
            app.choose(w, cx);
        })
        .unwrap();
    answer(handle, cx, true).await;
    handle
        .read_with(cx, |app, _| {
            assert!(app.picker.is_none(), "{}", app.notice.text);
            assert!(
                app.project()
                    .changes
                    .snapshot
                    .as_ref()
                    .unwrap()
                    .as_ref()
                    .unwrap()
                    .files
                    .is_empty()
            );
            assert_eq!(app.notice.text, "Committed locally.");
        })
        .unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"reviewed\n");
    eprintln!("Local Git review passed.");
}
