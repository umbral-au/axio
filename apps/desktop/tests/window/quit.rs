use super::{
    AsyncApp, Axio, Command, Pixels, Size, WindowHandle, agents, interaction, notify, other_agents,
};
use crate::{chats, files, prompt};

pub(super) async fn interact(handle: WindowHandle<Axio>, target: Size<Pixels>, cx: &mut AsyncApp) {
    interaction::decisions(handle, cx);
    interaction::close_tab(handle, cx).await;
    interaction::close_after_deletion(handle, cx).await;
    interaction::scrolling(handle, cx);
    interaction::short_layout(handle, target.width, cx).await;
    agents::part_of_a_change(handle, cx).await;
    other_agents::run(handle, target, cx).await;
    notify::run(handle, cx).await;
}

pub(super) async fn run(handle: WindowHandle<Axio>, option: &str, cx: &mut AsyncApp) {
    // Too narrow for a chat and a file side by side, as on a small screen.
    let narrow = gpui::size(gpui::px(1024.), gpui::px(720.));
    super::prepare_viewport(handle.into(), narrow, cx).await;
    handle
        .update(cx, |app, w, cx| {
            let data = std::path::PathBuf::from(std::env::var_os("AXIO_DIR").unwrap());
            if option == "--test-quit" {
                app.act(Command::Files(files::Command::NewFolder), w, cx);
                app.field.set("tide", (20, "New folder path"), 4, "", cx);
                app.update_picker(0, w, cx);
                app.choose(w, cx);
                assert!(app.project().root.join("tide").is_dir());
                app.act(
                    Command::Files(files::Command::Open("wave.txt".into())),
                    w,
                    cx,
                );
                app.begin_recovery(&data, false, false, w, cx);
                app.project_mut()
                    .enable_queues(&data, false, crate::drafts::now())
                    .unwrap();
                app.editor.raw.borrow_mut().insert("later question");
                app.act(Command::Prompt(prompt::Command::QueueFollowUp), w, cx);
                assert!(app.editor.text().is_empty());
                assert!(app.editor.append_context("first draft"));
                assert!(app.project().chat().note.is_empty());
                assert!(app.project().editing());
                app.document.raw.borrow_mut().insert("early edit");
                app.act(Command::Chats(chats::Command::NewHere), w, cx);
                assert!(app.editor.text().is_empty(), "draft followed the new chat");
                // In a narrow window a new chat closes the files.
                assert!(!app.project().editing());
                app.act(
                    Command::Files(files::Command::Open("wave.txt".into())),
                    w,
                    cx,
                );
                assert!(app.project().editing());
                app.document.raw.borrow_mut().insert("last edit");
                assert!(app.editor.append_context("last question"));
                assert!(app.project().chat().note.is_empty());
                // Quit in this event, before the next capture or recovery tick.
            } else {
                assert!(app.project().recoverable);
                assert!(app.project().queues_found);
                app.begin_recovery(&data, true, false, w, cx);
                assert_eq!(app.editor.text(), "last question");
                let drafts: Vec<_> = app
                    .work()
                    .chats
                    .iter()
                    .map(|chat| chat.note.as_str())
                    .filter(|note| !note.is_empty())
                    .collect();
                assert_eq!(
                    drafts,
                    ["first draft", "last question"],
                    "drafts crossed chats at quit"
                );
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
                app.act(
                    Command::Files(files::Command::Open("wave.txt".into())),
                    w,
                    cx,
                );
                let text = app.document.text();
                assert!(text.contains("early edit"), "the new chat lost an edit");
                assert!(text.contains("last edit"));
                assert_eq!(app.editor.text(), "last question");
                eprintln!("Quit recovery passed.");
            }
        })
        .unwrap();
}
