use super::{AsyncApp, Axio, Command, WindowHandle, history};
use crate::{chats, files};

pub(super) async fn run(handle: WindowHandle<Axio>, option: &str, cx: &mut AsyncApp) {
    let start = |cx: &mut AsyncApp| {
        crate::runner::drawn_each(handle, cx, ["terminal".into(), "start-hint".into()])
            .map(|b| b.is_some())
    };
    assert_eq!(
        start(cx),
        [false, true],
        "scratchpad before a project opens"
    );
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.index, 0);
            assert_eq!(app.recent.len(), 1);
            let entry = app.recent[0].clone();
            assert!(app.project().root.as_os_str().is_empty());
            app.act(Command::Chats(chats::Command::RecentProjects), w, cx);
            let list = app.picker.as_ref().unwrap();
            assert_eq!(list.matches.len(), 1);
            assert!(matches!(
                list.entries[list.matches[0]].command,
                Command::Chats(chats::Command::Resume(_))
            ));
            list.read();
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
                app.act(
                    Command::Files(files::Command::Open("resume.rs".into())),
                    w,
                    cx,
                );
                app.document.raw.borrow_mut().insert("let answer = 42;");
                assert!(app.document.focused(w, cx));
            }
        })
        .unwrap();
    assert_eq!(start(cx), [true, false], "with a project open");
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
            app.act(
                Command::Chats(chats::Command::ForgetRecent(entry.clone())),
                w,
                cx,
            );
            assert!(app.recent.is_empty());
            app.act(Command::Chats(chats::Command::Project(0)), w, cx);
            app.act(Command::Chats(chats::Command::Resume(entry)), w, cx);
            assert_eq!(app.index, 0, "a stale click reopened a forgotten project");
        })
        .unwrap();
    eprintln!("Recent project passed.");
}
