pub mod access;
pub mod agents;
pub mod changes;
pub mod deletion;
pub mod editor;
pub mod history;
pub mod interaction;
pub mod launch;
pub mod notify;
pub mod pictures;
pub mod place;
pub mod pull_requests;
mod reopen;
pub mod sign_in;
pub mod tables;
pub mod traces;
mod voice_settings;
pub mod worktree_removal;
pub mod worktree_setup;
pub mod worktree_trash;
use crate::runner::{checked, list_key, prepare_viewport};
// Dispatch only to the fixture window. No desktop input injection, clipboard
// access, live provider or microphone is needed.
use super::{Axio, Command};
use gpui::{AnyWindowHandle, AsyncApp, EntityInputHandler, Pixels, Size, WindowHandle, px};
use reopen::{refresh_files, workspace};
#[cfg(feature = "voice-local")]
use voice_settings::voice_settings;

pub async fn run(handle: WindowHandle<Axio>, target: Size<Pixels>, cx: &mut AsyncApp) -> bool {
    checked(async {
        prepare_viewport(handle.into(), target, cx).await;
        let option = std::env::args_os().nth(3).unwrap();
        if option == "--test-traces" {
            traces::run(handle, cx).await;
            eprintln!("Window script completed.");
            return;
        }
        if option == "--test-interaction" {
            interaction::decisions(handle, cx);
            interaction::close_tab(handle, cx).await;
            interaction::close_after_deletion(handle, cx).await;
            interaction::scrolling(handle, cx);
            interaction::short_layout(handle, target.width, cx).await;
            agents::part_of_a_change(handle, cx).await;
            notify::run(handle, cx).await;
            eprintln!("Window script completed.");
            return;
        }
        #[cfg(feature = "voice-local")]
        if option == "--test-voice-settings" {
            voice_settings(handle, cx).await;
            eprintln!("Window script completed.");
            return;
        }
        if option == "--test-quit" || option == "--test-after-quit" {
            handle
                .update(cx, |app, w, cx| {
                    let data = std::path::PathBuf::from(std::env::var_os("AXIO_DIR").unwrap());
                    if option == "--test-quit" {
                        app.act(Command::NewFolder, w, cx);
                        app.field.set("tide", 20, 4, "", cx);
                        app.update_picker(0, w, cx);
                        app.choose(w, cx);
                        assert!(app.project().root.join("tide").is_dir());
                        app.act(Command::File("wave.txt".into()), w, cx);
                        app.begin_recovery(&data, false, false, w, cx);
                        app.project_mut()
                            .enable_queues(&data, false, crate::drafts::now())
                            .unwrap();
                        app.editor.raw.borrow_mut().insert("later question");
                        app.act(Command::QueueFollowUp, w, cx);
                        assert!(app.editor.text().is_empty());
                        app.document.raw.borrow_mut().insert("last edit");
                        app.editor.raw.borrow_mut().insert("last question");
                        // Quit in this event, before the next capture or recovery tick.
                    } else {
                        assert!(app.project().recoverable);
                        assert!(app.project().queues_found);
                        app.begin_recovery(&data, true, false, w, cx);
                        assert_eq!(app.editor.text(), "last question");
                        assert!(app.work().chats.iter().all(|c| c.follow_ups.is_empty()));
                        assert_eq!(
                            app.project_mut()
                                .enable_queues(&data, true, crate::drafts::now())
                                .unwrap(),
                            (1, 0)
                        );
                        assert_eq!(app.editor.text(), "last question");
                        assert!(app.work().chats.iter().any(|c| {
                            c.follow_ups
                                .front()
                                .is_some_and(|item| &*item.text == "later question")
                        }));
                        assert!(!app.work().running());
                        app.act(Command::File("wave.txt".into()), w, cx);
                        assert!(app.document.text().contains("last edit"));
                        assert_eq!(app.editor.text(), "last question");
                        eprintln!("Quit recovery passed.");
                    }
                })
                .unwrap();
        } else if option == "--test-tables" {
            tables::run(handle, cx).await;
        } else if option == "--test-resume-all" {
            history::resume_all(handle, cx).await;
        } else if option == "--test-resume" || option == "--test-resume-chat" {
            handle
                .update(cx, |app, w, cx| {
                    assert_eq!(app.index, 0);
                    assert_eq!(app.recent.len(), 1);
                    let entry = app.recent[0].clone();
                    assert!(app.project().root.as_os_str().is_empty());
                    app.act(Command::RecentProjects, w, cx);
                    let list = app.picker.as_ref().unwrap();
                    assert_eq!(list.matches.len(), 1);
                    assert!(matches!(
                        list.entries[list.matches[0]].command,
                        Command::Resume(_)
                    ));
                    app.choose(w, cx);
                    assert_eq!(app.project().root, entry.path);
                    if option == "--test-resume" {
                        assert_eq!(app.project().tabs, ["wave.txt", "New Notes.md"]);
                        assert_eq!(app.document.text(), "qa");
                        assert_eq!(app.editor.text(), "keep my draft");
                        assert_eq!(app.text_size.percent(), 110);
                        assert!(!app.work().busy());
                    } else {
                        // A delayed history response must coexist with a newly focused file.
                        app.act(Command::File("resume.rs".into()), w, cx);
                        app.document.raw.borrow_mut().insert("let answer = 42;");
                        assert!(app.document.focused(w, cx));
                    }
                })
                .unwrap();
            if option == "--test-resume-chat" {
                history::wait_loaded(handle, cx).await;
                handle
                    .update(cx, |app, w, cx| {
                        assert!(app.document.focused(w, cx));
                        assert_eq!(app.document.text(), "let answer = 42;");
                    })
                    .unwrap();
                handle
                    .read_with(cx, |app, _| {
                        assert_eq!(
                            app.project().chat().agent.session.as_deref(),
                            Some("day-00")
                        );
                        assert_eq!(app.project().chat().prompts(), ["island 00"]);
                        assert!(!app.work().busy());
                    })
                    .unwrap();
            }
            handle
                .update(cx, |app, w, cx| {
                    let entry = app.recent[0].clone();
                    app.act(Command::ForgetRecent(entry.clone()), w, cx);
                    assert!(app.recent.is_empty());
                    app.act(Command::Project(0), w, cx);
                    app.act(Command::Resume(entry), w, cx);
                    assert_eq!(app.index, 0, "a stale click reopened a forgotten project");
                })
                .unwrap();
            eprintln!("Recent project passed.");
        } else if option == "--test-history" {
            history::run(handle, cx).await;
        } else if option == "--test-access" {
            access::run(handle, cx).await;
        } else if option == "--test-changes" {
            changes::run(handle, cx).await;
        } else if option == "--test-agents" {
            agents::run(handle, cx).await;
        } else if option == "--test-place" {
            place::run(handle, cx).await;
        } else if option == "--test-launch" {
            launch::run(handle, cx).await;
        } else if option == "--test-pictures" {
            pictures::run(handle, cx).await;
        } else if option == "--test-deletion" {
            deletion::run(handle, cx).await;
        } else if option == "--test-sign-in" {
            sign_in::run(handle, cx).await;
        } else if option == "--test-pull-requests" {
            pull_requests::run(handle, cx).await;
        } else if option == "--test-worktree-removal" {
            worktree_removal::run(handle, cx).await;
        } else if option == "--test-worktree-trash" {
            worktree_trash::run(handle, cx).await;
        } else if option == "--test-worktree-setup" {
            worktree_setup::run(handle, cx).await;
        } else {
            workspace(handle, cx).await;
            if option == "--test-reopen" {
                refresh_files(handle, cx).await;
            }
        }
        eprintln!("Window script completed.");
    })
    .await
}

fn scripted_review(project: &mut super::Project, fixture: &str) -> (u64, u64) {
    let engine =
        std::path::PathBuf::from(std::env::var_os("AXIO_TEST_ENGINE").expect("test engine"));
    let data = std::env::var_os("AXIO_DIR").unwrap();
    let script = std::path::Path::new(&data).join(fixture);
    assert!(script.is_file());
    let mut cmd = super::agent::command(&engine, &project.root, None, super::agent::Mode::Review);
    cmd.env_clear()
        .env("HOME", &data)
        .env("AXIO_DIR", &data)
        .env("AXIO_DEV_SCRIPT", script)
        .env("PATH", "/usr/bin:/bin");
    let a = &mut project.chat_mut().agent;
    let mode = super::agent::Mode::Review;
    a.start(cmd, mode, String::new(), "Check the proposed edit")
        .unwrap();
    pump_until(a, |a| a.pending_review().is_some());
    let (run, r) = a.pending_review().unwrap();
    (run, r.request)
}

fn pump_until(a: &mut super::agent::Agent, done: impl Fn(&super::agent::Agent) -> bool) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(8);
    while !done(a) {
        assert!(
            a.running() && std::time::Instant::now() < end,
            "{}",
            a.activity()
        );
        a.pump();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[cfg(target_os = "macos")]
fn accessible(handle: WindowHandle<Axio>, cx: &mut AsyncApp, label: &str) -> serde_json::Value {
    let json = AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            w.debug_a11y_tree_json()
                .expect("active fixture accessibility tree")
        })
        .unwrap();
    let tree: serde_json::Value = serde_json::from_str(&json).unwrap();
    tree["nodes"]
        .as_object()
        .unwrap()
        .values()
        .map(|node| &node["aria"])
        .find(|node| node["label"].as_str().is_some_and(|s| s.starts_with(label)))
        .unwrap_or_else(|| panic!("missing accessible label {label}"))
        .clone()
}
