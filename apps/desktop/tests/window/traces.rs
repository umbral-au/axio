mod answers;
mod queue;
mod stop;

use super::{Axio, Command, access::until};
use crate::{Project, agent::Mode, turns};
use gpui::{AsyncApp, WindowHandle};
use std::fs;
use std::path::{Path, PathBuf};

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let case = std::env::var("AXIO_TRACE_CASE").unwrap();
    let area = std::env::var("AXIO_TRACE_AREA").unwrap();
    let data = crate::drafts::data_dir().unwrap();
    handle.update(cx, |app, _, _| app.quiet = true).unwrap();
    if area == "queue" || case.starts_with("direct ") || case == "checking" {
        queue::run(handle, cx, &data, &case).await;
    } else {
        match area.as_str() {
            "answers" => answers::run(handle, cx, &data, &case).await,
            "stop" => stop::run(handle, cx, &data, &case).await,
            _ => panic!("unknown trace area"),
        }
        until(handle, cx, "the recorder to finish", |app| {
            !app.watching && !app.chats().any(|c| c.moves_on())
        })
        .await;
    }
    report(handle, cx, &data);
}

fn act(handle: WindowHandle<Axio>, cx: &mut AsyncApp, cmd: Command) {
    handle.update(cx, |app, w, cx| app.act(cmd, w, cx)).unwrap();
}

fn start(handle: WindowHandle<Axio>, cx: &mut AsyncApp, data: &Path, mode: Mode) {
    fs::write(data.join("release"), "").unwrap();
    handle
        .update(cx, |app, w, cx| {
            let p = app.project_mut();
            grant(p, "A", "bay", mode);
            p.new_chat();
            grant(p, "B", "reef", Mode::ReadOnly);
            p.chat_mut().note = "B draft".into();
            p.choose_chat(0);
            app.focus_editor(w, cx);
            app.editor.raw.borrow_mut().insert("A message");
            app.act(Command::Turns(turns::Command::Ask), w, cx);
        })
        .unwrap();
}

async fn wait_for_turn(handle: WindowHandle<Axio>, cx: &mut AsyncApp, data: &Path) {
    until(handle, cx, "engine lock", |_| data.join("running").exists()).await;
}

fn turn(data: &Path) -> PathBuf {
    let mut dirs = fs::read_dir(data.join("runs")).unwrap();
    let dir = dirs.next().unwrap().unwrap().path();
    assert!(dirs.next().is_none(), "more than one turn");
    dir
}

fn grant(project: &mut Project, session: &str, provider: &str, mode: Mode) {
    let agent = &mut project.chat_mut().agent;
    agent.session = Some(session.into());
    agent.consent = Some(provider.into());
    assert!(!agent.agree(mode));
}

fn report(handle: WindowHandle<Axio>, cx: &mut AsyncApp, data: &Path) {
    handle.update(cx, |app, _, _| {
        app.capture();
        let visible = app.project().chat().agent.session.as_deref().unwrap_or("-");
        let mut lines = vec![format!("showing {visible} draft {:?}", app.editor.text())];
        for p in &app.projects[1..] {
            for chat in &p.work.chats {
                let a = &chat.agent;
                let session = a.session.as_deref().unwrap_or("-");
                let queued: Vec<_> = chat.follow_ups.iter().map(|f| &*f.text).collect();
                let turns: Vec<_> = a.history.iter().map(|r| (&*r.prompt, r.status)).collect();
                let provider = a.consent.as_deref().unwrap_or("-");
                let mode = a.access.map_or("-", Mode::label);
                let state = if queued.is_empty() { "empty" } else { chat.queue_state() };
                lines.push(format!(
                    "{session} {provider} {mode} web={} queue={queued:?} {state} turns={turns:?} draft={:?} pictures={}",
                    a.web_search(), chat.note, chat.pictures.len()
                ));
            }
        }
        if let Some(problem) = &app.notice.problem {
            lines.push(problem.split(". Could not start").next().unwrap().to_owned());
        }
        fs::write(data.join("result"), lines.join("\n")).unwrap();
    }).unwrap();
}
