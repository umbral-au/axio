use super::{act, grant, start, turn, wait_for_turn};
use crate::agent::{Agent, Mode};
use crate::window_trial::access::{answer, next_question, until};
use crate::work::queue::Flow;
use crate::{Axio, Command, Project, chats, prompt, turns};
use gpui::{AsyncApp, WindowHandle};
use std::{fs, path::Path};

fn untouched(data: &Path, step: &str) {
    assert!(!turn(data).join("stop").exists(), "{step}");
    fs::write(data.join("seen").join(step), format!("{step}: no stop")).unwrap();
}

async fn two_returned(handle: WindowHandle<Axio>, cx: &mut AsyncApp, data: &Path) {
    let first = turn(data);
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Chats(chats::Command::Show(1, 1)), w, cx);
            app.project_mut().chat_mut().agent.consent = Some("bay".into());
            app.act(Command::Turns(turns::Command::Ask), w, cx);
        })
        .unwrap();
    until(handle, cx, "both readers", |_| data.join("second").exists()).await;
    let second = fs::read_dir(data.join("runs"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p != &first)
        .unwrap();
    handle
        .update(cx, |app, w, cx| {
            let root = app.project().root.clone();
            fs::rename(&root, root.with_file_name("gone")).unwrap();
            for chat in &mut app.project_mut().work.chats {
                chat.agent.leave();
                chat.agent = Agent::default();
            }
            app.pick_up_turns(cx);
            app.returned.sort_by_key(|r| r.chat.agent.session.clone());
            assert_eq!(app.returned.len(), 2);
            assert_eq!(app.returned[0].chat.agent.session.as_deref(), Some("A"));
            let id = app.returned[1].chat.agent.target().unwrap();
            app.watch_work(w, cx);
            app.open_returned(id, w, cx);
        })
        .unwrap();
    next_question(handle, cx, "Stop “B draft”?").await;
    answer(handle, cx, 1).await;
    assert!(!first.join("stop").exists());
    assert!(second.join("stop").exists());
    fs::write(data.join("seen/target"), "chosen B: A no stop, B stop").unwrap();
    fs::write(data.join("finish second"), "").unwrap();
    until(handle, cx, "B to stop", |app| {
        !app.returned[1].chat.agent.running()
    })
    .await;
    handle
        .read_with(cx, |app, _| {
            assert!(app.returned[0].chat.agent.target().is_some());
            assert_eq!(
                app.returned[1].chat.agent.history.last().unwrap().status,
                "Stopped"
            );
        })
        .unwrap();
    fs::write(data.join("finish"), "").unwrap();
    until(handle, cx, "A to finish", |app| {
        !app.returned[0].chat.agent.running()
    })
    .await;
    handle
        .read_with(cx, |app, _| {
            assert_eq!(
                app.returned[0].chat.agent.history.last().unwrap().status,
                "Complete"
            );
            fs::write(data.join("seen/status"), "returned A Complete, B Stopped").unwrap();
        })
        .unwrap();
}

pub(super) async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp, data: &Path, case: &str) {
    handle
        .update(cx, |app, _, _| {
            app.project_mut()
                .enable_queues(data, false, crate::drafts::now())
                .unwrap();
        })
        .unwrap();
    if case == "two returned turns" {
        start(handle, cx, data, Mode::ReadOnly);
        wait_for_turn(handle, cx, data).await;
        return two_returned(handle, cx, data).await;
    }
    start(handle, cx, data, Mode::Review);
    wait_for_turn(handle, cx, data).await;
    let id = handle
        .read_with(cx, |app, _| app.project().chat().agent.target().unwrap())
        .unwrap();
    let finish = || fs::write(data.join("finish"), "").unwrap();

    match case {
        "missing folder" => {
            let returned = handle
                .update(cx, |app, w, cx| {
                    let root = app.project().root.clone();
                    fs::rename(&root, root.with_file_name("gone")).unwrap();
                    let a = &mut app.project_mut().chat_mut().agent;
                    a.leave();
                    *a = Agent::default();
                    app.pick_up_turns(cx);
                    assert_eq!(app.returned.len(), 1);
                    app.watch_work(w, cx);
                    app.returned[0].chat.agent.target().unwrap()
                })
                .unwrap();
            for choice in [0, 1] {
                handle
                    .update(cx, |app, w, cx| app.open_returned(returned, w, cx))
                    .unwrap();
                next_question(handle, cx, "Stop “A message”?").await;
                answer(handle, cx, choice).await;
                if choice == 0 {
                    untouched(data, "cancel returned stop");
                }
            }
            assert!(turn(data).join("stop").exists());
            finish();
            until(handle, cx, "the returned turn", |app| {
                !app.returned[0].chat.agent.running()
            })
            .await;
            handle
                .read_with(cx, |app, _| {
                    let chat = &app.returned[0].chat;
                    let last = chat.agent.history.last().unwrap();
                    fs::write(
                        data.join("seen/returned"),
                        format!(
                            "returned {:?} {} unread={}",
                            last.prompt, last.status, chat.unread
                        ),
                    )
                    .unwrap();
                })
                .unwrap();
        }
        "old target" => {
            finish();
            until(handle, cx, "first turn", |app| !app.watching).await;
            handle
                .update(cx, |app, w, cx| {
                    app.editor.raw.borrow_mut().insert("next turn");
                    app.act(Command::Turns(turns::Command::Ask), w, cx);
                })
                .unwrap();
            until(handle, cx, "successor", |_| data.join("second").exists()).await;
            handle
                .update(cx, |app, w, cx| {
                    let chat = app.project_mut().chat_mut();
                    assert_ne!(chat.agent.target().unwrap(), id);
                    let late = chat.stop_turn(id).unwrap();
                    assert_eq!(late, Some("That turn has already ended."));
                    app.confirm_stop(id, w, cx);
                    assert!(!app.confirming);
                })
                .unwrap();
            untouched(data, "late stop");
            fs::write(data.join("finish second"), "").unwrap();
        }
        "change chat" | "change project" => {
            if case == "change chat" {
                act(handle, cx, Command::Chats(chats::Command::Show(1, 1)));
                act(handle, cx, Command::Turns(turns::Command::Stop));
                untouched(data, "idle B");
                act(handle, cx, Command::Prompt(prompt::Command::QueueFollowUp));
                act(handle, cx, Command::Chats(chats::Command::Show(1, 0)));
            }
            act(handle, cx, Command::Turns(turns::Command::Stop));
            next_question(handle, cx, "Stop this turn?").await;
            // A modal blocks ordinary clicks. Change selection underneath
            // it, keeping the new queue due until the answer is delivered.
            handle
                .update(cx, |app, w, cx| {
                    app.capture();
                    if case == "change chat" {
                        app.project_mut().choose_chat(1);
                    } else {
                        let mut p = Project::open(&data.with_file_name("inlet")).unwrap();
                        grant(&mut p, "C", "bay", Mode::Review);
                        p.changes.git_writing = true;
                        p.chat_mut().note = "C follow-up".into();
                        p.chat_mut().queue().unwrap();
                        p.chat_mut().flow = Flow::Due;
                        app.projects.push(p);
                        app.index = 2;
                    }
                    app.display_chat(w, cx);
                    assert_eq!(app.project().chat().queue_state(), "Waiting to send");
                })
                .unwrap();
            answer(handle, cx, 1).await;
            handle
                .update(cx, |app, w, cx| {
                    let p = app.project();
                    assert_eq!(p.chat().queue_state(), "Waiting to send");
                    let session = p.chat().agent.session.as_deref().unwrap();
                    untouched(data, &format!("accept in {session}, queue still due"));
                    app.act(Command::Turns(turns::Command::Stop), w, cx);
                    app.project_mut().changes.git_writing = false;
                })
                .unwrap();
            finish();
        }
        "due" => {
            act(handle, cx, Command::Chats(chats::Command::Show(1, 1)));
            act(handle, cx, Command::Prompt(prompt::Command::QueueFollowUp));
            assert_eq!(
                handle
                    .read_with(cx, |app, _| app.project().chat().queue_state())
                    .unwrap(),
                "Waiting to send"
            );
            act(handle, cx, Command::Turns(turns::Command::Stop));
            untouched(data, "pause B while A runs");
            finish();
        }
        "failed with queue" | "stop twice" | "stop after last word" | "late with queue" => {
            handle
                .update(cx, |app, w, cx| {
                    app.editor.raw.borrow_mut().insert("A follow-up");
                    app.act(Command::Turns(turns::Command::Ask), w, cx);
                    assert_eq!(app.project().chat().queue_state(), "Sends after this turn");
                })
                .unwrap();
            if case == "failed with queue" {
                finish();
                return;
            }
            if case == "stop after last word" {
                until(handle, cx, "last word", |app| {
                    app.project()
                        .chat()
                        .agent
                        .history
                        .last()
                        .is_some_and(|a| a.text == "done")
                })
                .await;
                fs::write(data.join("seen/last"), "last word on screen").unwrap();
            }
            act(handle, cx, Command::Turns(turns::Command::Stop));
            next_question(handle, cx, "Stop this turn?").await;
            if case == "late with queue" {
                finish();
                until(handle, cx, "the waiting queue", |app| {
                    app.project().chat().queue_state() == "Waiting to send"
                })
                .await;
                answer(handle, cx, 1).await;
                return;
            }
            answer(handle, cx, 0).await;
            untouched(data, "cancel");
            act(handle, cx, Command::Turns(turns::Command::Stop));
            next_question(handle, cx, "Stop this turn?").await;
            answer(handle, cx, 1).await;
            assert!(turn(data).join("stop").exists());
            act(handle, cx, Command::Turns(turns::Command::Stop));
            handle
                .read_with(cx, |app, _| {
                    assert!(!app.confirming);
                    let a = &app.project().chat().agent;
                    assert!(a.target().is_none());
                    assert_eq!(a.history.last().unwrap().status, "Stopping");
                })
                .unwrap();
            finish();
        }
        _ => panic!("unknown stop case"),
    }
}
