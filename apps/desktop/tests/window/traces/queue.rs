use super::grant;
use crate::agent::Mode;
use crate::window_trial::access::{answer, until};
use crate::window_trial::interaction::draw;
use crate::work::queue::Flow;
use crate::{Axio, Command, Project, chats, drafts, models, prompt, turns};
use gpui::{AsyncApp, WindowHandle};
use std::{fs, path::Path, sync::Arc};

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp, data: &Path, case: &str) {
    let direct = case.starts_with("direct");
    handle
        .update(cx, |app, w, cx| {
            let root = app.project().root.clone();
            assert_eq!((app.index, app.project().selected), (1, 0));
            let p = app.project_mut();
            p.enable_queues(data, false, drafts::now()).unwrap();
            grant(
                p,
                "A",
                if matches!(
                    case,
                    "wrong grant" | "direct cancel" | "direct yes" | "direct yes after switch"
                ) {
                    "reef"
                } else {
                    "bay"
                },
                Mode::ReadOnly,
            );
            p.new_chat();
            grant(
                p,
                "B",
                if matches!(case, "wrong grant" | "direct blocked") {
                    "bay"
                } else {
                    "reef"
                },
                Mode::Alone,
            );
            p.chat_mut().note = "B draft".into();
            p.choose_chat(0);
            let mut other = Project::open(&root.with_file_name("inlet")).unwrap();
            grant(&mut other, "C", "reef", Mode::Review);
            other.chat_mut().note = "C draft".into();
            app.projects.push(other);
            if matches!(case, "recall" | "edit queued") {
                app.begin_recovery(data, false, false, w, cx);
            }
            app.focus_editor(w, cx);
            app.editor.raw.borrow_mut().insert("A message");
            if direct {
                if case == "direct picture" {
                    let picture = root.join("dot.png");
                    image::RgbImage::new(2, 3).save(&picture).unwrap();
                    let chat = app.project_mut().chat_mut();
                    chat.pictures
                        .put(vec![crate::pictures::load(&picture).unwrap()]);
                    chat.agent.set_web_search(true);
                }
                app.act(Command::Turns(turns::Command::Ask), w, cx);
                app.act(Command::Turns(turns::Command::Ask), w, cx);
            } else {
                app.act(Command::Prompt(prompt::Command::QueueFollowUp), w, cx);
                if case == "recall" {
                    app.act(Command::Prompt(prompt::Command::NextFollowUp), w, cx);
                    return;
                }
                if case == "edit queued" {
                    // Save B before the worker and the catalogue can race each other.
                    app.project().flush_recovery(false).unwrap();
                }
                app.act(Command::Prompt(prompt::Command::SendQueued), w, cx);
            }
        })
        .unwrap();

    if case != "recall" {
        until(handle, cx, "the catalogue", |_| {
            data.join("listing").exists()
        })
        .await;
        // Cancellation can remove Checking before the worker returns. Still wait for
        // the actual callback to give up its copy before recording a non-send.
        let token = handle
            .update(cx, |app, w, cx| {
                let token = if direct {
                    assert!(app.checking.is_some());
                    None
                } else {
                    let Flow::Checking(token) = &app.project().chat().flow else {
                        panic!("no lookup")
                    };
                    Some(Arc::downgrade(token))
                };
                match case {
                    "wrong grant" | "right grant" | "direct switch" => {
                        app.act(Command::Chats(chats::Command::Show(1, 1)), w, cx)
                    }
                    "another project" => app.act(Command::Chats(chats::Command::Show(2, 0)), w, cx),
                    "change provider" | "change model" | "direct model" => {
                        let spec = if case != "change provider" {
                            "bay:red"
                        } else {
                            "reef:blue"
                        };
                        let list = crate::choice::Catalogue::parse(
                            &format!(r#"{{"spec":"{spec}","credentials":"none"}}"#),
                            r#"{"key":"reasoning"}"#,
                        )
                        .unwrap();
                        let pick = crate::choice::Pick::Model(Arc::new(list), Some(spec.into()));
                        app.act(Command::Models(models::Command::Choose(pick)), w, cx);
                    }
                    "change access" | "direct access" | "dialog" => {
                        app.act(Command::Turns(turns::Command::Access), w, cx)
                    }
                    "archive" => {
                        app.act(Command::Chats(chats::Command::Archive), w, cx);
                        assert_eq!(
                            app.notice.text,
                            "Finish queued follow-ups before archiving this chat."
                        );
                    }
                    "close" => app.act(Command::Chats(chats::Command::CloseProject), w, cx),
                    "checking" => {
                        app.act(Command::Chats(chats::Command::Show(1, 1)), w, cx);
                        app.act(Command::Turns(turns::Command::Stop), w, cx);
                        assert!(app.projects[1].work.chats[0].moves_on());
                        app.act(Command::Chats(chats::Command::Show(1, 0)), w, cx);
                        app.act(Command::Turns(turns::Command::Stop), w, cx);
                        app.act(Command::Turns(turns::Command::Stop), w, cx);
                        assert!(app.project().chat().queue_paused());
                    }
                    "pause" => app.act(Command::Turns(turns::Command::Stop), w, cx),
                    "edit queued" => {
                        app.act(Command::Prompt(prompt::Command::NextFollowUp), w, cx);
                        app.editor.raw.borrow_mut().insert(" revised");
                    }
                    "direct edit" => app.editor.raw.borrow_mut().insert(" revised"),
                    "web" | "direct web" => app.project_mut().chat_mut().agent.set_web_search(true),
                    "failed start"
                    | "direct picture"
                    | "direct during"
                    | "direct blocked"
                    | "direct cancel"
                    | "direct yes"
                    | "direct yes after switch"
                    | "direct undecided"
                    | "failed lookup"
                    | "direct failed lookup"
                    | "direct failed start" => (),
                    _ => panic!("unknown queue case {case}"),
                }
                token
            })
            .unwrap();
        if matches!(case, "change access" | "direct access" | "close") {
            draw(handle, cx);
            answer(handle, cx, if case == "close" { 1 } else { 2 }).await;
        }
        fs::write(data.join("release"), "").unwrap();
        until(handle, cx, "model callback", |app| {
            app.checking.is_none() && token.as_ref().is_none_or(|t| t.upgrade().is_none())
        })
        .await;
        if matches!(case, "direct model" | "direct access" | "direct web") {
            let notice = handle
                .read_with(cx, |app, _| app.notice.text.clone())
                .unwrap();
            fs::write(data.join("seen/notice"), notice).unwrap();
        }
        if case == "dialog" {
            handle
                .read_with(cx, |app, _| {
                    assert_eq!(app.project().chat().queue_state(), "Waiting to send");
                    assert!(!app.work().running());
                })
                .unwrap();
            draw(handle, cx);
            answer(handle, cx, 0).await;
        }
        if matches!(
            case,
            "direct cancel" | "direct yes" | "direct yes after switch"
        ) {
            assert!(handle.read_with(cx, |app, _| app.confirming).unwrap());
            if case == "direct yes after switch" {
                // A modal blocks ordinary chat clicks. Exercise the outstanding
                // answer after a different chat has come to the front.
                handle
                    .update(cx, |app, w, cx| {
                        app.capture();
                        app.project_mut().choose_chat(1);
                        app.display_chat(w, cx);
                    })
                    .unwrap();
            }
            draw(handle, cx);
            answer(handle, cx, if case == "direct cancel" { 0 } else { 2 }).await;
        }
        if case == "direct undecided" {
            assert!(handle.read_with(cx, |app, _| app.picker.is_some()).unwrap());
        }
        if matches!(case, "direct during" | "direct blocked") {
            until(handle, cx, "first turn", |_| data.join("running").exists()).await;
            handle
                .update(cx, |app, w, cx| {
                    if case == "direct blocked" {
                        app.act(Command::Chats(chats::Command::Show(1, 1)), w, cx);
                        app.act(Command::Prompt(prompt::Command::QueueFollowUp), w, cx);
                        assert_eq!(app.project().chat().queue_state(), "Waiting to send");
                    } else {
                        app.editor.raw.borrow_mut().insert("A follow-up");
                        app.act(Command::Turns(turns::Command::Ask), w, cx);
                        assert_eq!(app.project().chat().queue_state(), "Sends after this turn");
                        app.act(Command::Chats(chats::Command::Show(1, 1)), w, cx);
                    }
                })
                .unwrap();
            fs::write(data.join("finish"), "").unwrap();
        }
        until(handle, cx, "queue settled", |app| {
            !app.watching && !app.chats().any(|c| c.moves_on())
        })
        .await;
    }
}
