use super::{act, start, turn, wait_for_turn};
use crate::agent::{Agent, Mode};
use crate::window_trial::access::{answer, next_question, until};
use crate::window_trial::interaction::{FRONT, draw, hold, press_approve};
use crate::{Axio, Command, chats, files, turns};
use gpui::{AsyncApp, WindowHandle};
use std::{fs, path::Path, time::Duration};

pub(super) async fn request(handle: WindowHandle<Axio>, cx: &mut AsyncApp, n: u64) -> u64 {
    until(handle, cx, "a review", |app| {
        app.project()
            .chat()
            .agent
            .pending_review()
            .is_some_and(|(_, r)| r.request == n)
    })
    .await;
    draw(handle, cx);
    handle
        .read_with(cx, |app, _| {
            app.project().chat().agent.pending_review().unwrap().0
        })
        .unwrap()
}

async fn ready(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    draw(handle, cx);
    until(handle, cx, "the full reading interval", |app| {
        app.asked.as_ref().is_some_and(|shown| shown.ready)
    })
    .await;
    draw(handle, cx);
}

pub(super) fn waiting(handle: WindowHandle<Axio>, cx: &AsyncApp, data: &Path, n: u64, step: &str) {
    assert!(!turn(data).join(format!("answer-{n}")).exists(), "{step}");
    handle
        .read_with(cx, |app, _| {
            let (_, review) = app.project().chat().agent.pending_review().expect(step);
            assert_eq!(review.request, n, "{step}");
            assert!(!app.confirming, "{step}");
        })
        .unwrap();
    fs::write(
        data.join("seen").join(step),
        format!("{step}: request {n} still waiting"),
    )
    .unwrap();
}

pub(super) async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp, data: &Path, case: &str) {
    let partial = case == "partial change";
    start(
        handle,
        cx,
        data,
        if partial { Mode::Alone } else { Mode::Review },
    );
    wait_for_turn(handle, cx, data).await;
    if partial {
        // A fresh unattended turn could answer its own question. Follow the
        // locked record again without a keep file before the question comes.
        handle
            .update(cx, |app, w, cx| {
                let a = &mut app.project_mut().chat_mut().agent;
                a.leave();
                *a = Agent::default();
                a.attach(&turn(data)).unwrap();
                assert!(a.held().is_some());
                app.watch_work(w, cx);
            })
            .unwrap();
    }
    fs::write(data.join("ask"), "").unwrap();
    let id = request(handle, cx, 1).await;
    let decide = |cx: &mut AsyncApp, allow| {
        act(
            handle,
            cx,
            Command::Turns(turns::Command::DecideAction(id, 1, allow)),
        )
    };
    let pending = |cx: &AsyncApp, step| waiting(handle, cx, data, 1, step);
    match case {
        "switch during press" => {
            ready(handle, cx).await;
            press_approve(handle, cx, true, 1);
            for chat in [1, 0] {
                act(handle, cx, Command::Chats(chats::Command::Show(1, chat)));
                draw(handle, cx);
                assert_eq!(
                    handle
                        .read_with(cx, |app, _| app.project().selected)
                        .unwrap(),
                    chat
                );
            }
            decide(cx, true);
            pending(cx, "back before ready");
            ready(handle, cx).await;
            press_approve(handle, cx, false, 1);
            pending(cx, "release of old press");
            FRONT.set(false);
            draw(handle, cx);
            decide(cx, true);
            pending(cx, "behind another window");
            FRONT.set(true);
            ready(handle, cx).await;
            handle
                .update(cx, |app, w, cx| {
                    app.focus_editor(w, cx);
                    for _ in 0..4 {
                        w.focus_next(cx);
                    }
                })
                .unwrap();
            draw(handle, cx);
            hold(handle, cx, "enter", 5);
            pending(cx, "held return");
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            hold(handle, cx, "enter", 0);
        }
        "plain no" => {
            act(
                handle,
                cx,
                Command::Turns(turns::Command::DecideAction(id + 1, 1, false)),
            );
            act(
                handle,
                cx,
                Command::Turns(turns::Command::DecideAction(id, 2, false)),
            );
            pending(cx, "wrong turn and wrong request");
            decide(cx, false);
            decide(cx, true);
        }
        "no with note" => {
            act(
                handle,
                cx,
                Command::Turns(turns::Command::DeclineNote(id, 1)),
            );
            let note = |cx: &mut AsyncApp, text: &str| {
                handle
                    .update(cx, |app, _, cx| {
                        app.field
                            .set(text, (20, "New folder path"), text.len(), "", cx)
                    })
                    .unwrap();
            };
            note(cx, "Wait.");
            let send = |cx: &mut AsyncApp| {
                act(
                    handle,
                    cx,
                    Command::Turns(turns::Command::SendDecline(id, 1)),
                )
            };
            send(cx);
            next_question(handle, cx, "Decline and send your note?").await;
            note(cx, "  Try at high tide.  ");
            answer(handle, cx, 1).await;
            pending(cx, "changed note");
            send(cx);
            next_question(handle, cx, "Decline and send your note?").await;
            answer(handle, cx, 1).await;
        }
        "partial change" | "opened command" => {
            let title = if partial {
                "Apply a change you can’t see in full?"
            } else {
                "Run this command once?"
            };
            act(
                handle,
                cx,
                Command::Turns(turns::Command::ReviewAction(id, 1, true)),
            );
            draw(handle, cx);
            pending(cx, "open");
            ready(handle, cx).await;
            decide(cx, true);
            next_question(handle, cx, title).await;
            answer(handle, cx, 0).await;
            pending(cx, "cancel confirmation");
            ready(handle, cx).await;
            decide(cx, true);
            next_question(handle, cx, title).await;
            answer(handle, cx, 1).await;
        }
        "unsaved edit" => {
            ready(handle, cx).await;
            handle.update(cx, |app, w, cx| {
                app.act(Command::Files(files::Command::Open("wave.txt".into())), w, cx);
                app.document.raw.borrow_mut().insert("unsaved");
                app.act(Command::Turns(turns::Command::DecideAction(id, 1, true)), w, cx);
                assert_eq!(app.notice.problem.as_deref(), Some("The request changed, or its file has unsaved edits. Nothing was approved."));
            }).unwrap();
            pending(cx, "unsaved buffer");
            decide(cx, false);
        }
        "remember" => {
            ready(handle, cx).await;
            for choice in [0, 1] {
                act(
                    handle,
                    cx,
                    Command::Turns(turns::Command::AllowInChat(id, 1)),
                );
                next_question(handle, cx, "Allow this command in this chat?").await;
                answer(handle, cx, choice).await;
                if choice == 0 {
                    pending(cx, "cancel permission");
                    ready(handle, cx).await;
                }
            }
            assert_eq!(request(handle, cx, 3).await, id);
            act(
                handle,
                cx,
                Command::Turns(turns::Command::DecideAction(id, 1, true)),
            );
            waiting(handle, cx, data, 3, "changed command");
            act(
                handle,
                cx,
                Command::Turns(turns::Command::DecideAction(id, 3, false)),
            );
            until(handle, cx, "end of first turn", |app| !app.watching).await;
            handle
                .update(cx, |app, w, cx| {
                    assert_eq!(
                        app.project().chat().agent.allowed().as_deref(),
                        Some("1 command allowed")
                    );
                    assert!(app.project().work.chats[1].agent.allowed().is_none());
                    app.project_mut().chat_mut().agent.set_web_search(true);
                    app.editor.raw.borrow_mut().insert("with web");
                    app.act(Command::Turns(turns::Command::Ask), w, cx);
                })
                .unwrap();
            let next = request(handle, cx, 1).await;
            assert_ne!(id, next);
            ready(handle, cx).await;
            decide(cx, true);
            pending(cx, "same command with web");
            act(
                handle,
                cx,
                Command::Turns(turns::Command::DecideAction(next, 1, false)),
            );
        }
        _ => panic!("unknown review case"),
    }
}
