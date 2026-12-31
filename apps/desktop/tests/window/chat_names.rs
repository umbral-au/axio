//! What is wrong with a chat's name goes once nobody writes that name any more.
use super::pictures::act;
use super::{AsyncApp, Axio, Command, WindowHandle};
use crate::{Field, chats};

const RULE: &str = "Use a single line of 1–80 characters.";

fn problem(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> Option<String> {
    handle
        .read_with(cx, |app, _| app.notice.problem.clone())
        .unwrap()
}

/// Saves a name in the field that is open for it, or tries to.
fn save(handle: WindowHandle<Axio>, cx: &mut AsyncApp, name: &str) {
    handle
        .update(cx, |app, _, cx| {
            assert!(app.input == Some(Field::Rename), "no field for a name");
            app.field.set(name, (5, "Chat name"), name.len(), "", cx);
        })
        .unwrap();
    act(handle, cx, Command::Chats(chats::Command::ApplyTitle));
}

pub fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    for note in ["Watch the tide", "Name the harbours"] {
        act(handle, cx, Command::Chats(chats::Command::New));
        handle
            .update(cx, |app, _, _| app.editor.raw.borrow_mut().insert(note))
            .unwrap();
    }
    act(handle, cx, Command::Chats(chats::Command::Show(1, 0)));
    let refuse = |cx: &mut AsyncApp| {
        act(handle, cx, Command::Chats(chats::Command::Rename));
        save(handle, cx, &"tide ".repeat(20));
        assert_eq!(problem(handle, cx).as_deref(), Some(RULE));
    };
    let title = |cx: &mut AsyncApp| {
        handle
            .read_with(cx, |app, _| app.project().chat().label())
            .unwrap()
    };
    let before = title(cx);
    for (what, then) in [
        ("Cancel", Command::CancelField),
        ("another chat", Command::Chats(chats::Command::Show(1, 1))),
        ("a new chat", Command::Chats(chats::Command::New)),
        ("no project", Command::Chats(chats::Command::Project(0))),
        ("the search", Command::Chats(chats::Command::Search)),
    ] {
        refuse(cx);
        act(handle, cx, then);
        assert_eq!(problem(handle, cx), None, "after {what}");
        handle
            .update(cx, |app, w, cx| app.cancel_field(w, cx))
            .unwrap();
        act(handle, cx, Command::Chats(chats::Command::Show(1, 0)));
        assert_eq!(title(cx), before, "{what} renamed the chat");
    }
    refuse(cx);
    // The next try can be wrong too.
    save(handle, cx, "Low\ntide");
    assert_eq!(problem(handle, cx).as_deref(), Some(RULE));
    save(handle, cx, "Low tide");
    assert_eq!(problem(handle, cx), None, "the name is saved");
    assert_eq!(title(cx), "Low tide");

    // Something else went wrong meanwhile, and nobody has read that yet.
    const OTHER: &str = "Could not reload.";
    refuse(cx);
    handle.update(cx, |app, _, _| app.fail(OTHER)).unwrap();
    save(handle, cx, "High tide");
    assert_eq!(title(cx), "High tide");
    act(handle, cx, Command::Chats(chats::Command::Show(1, 1)));
    assert_eq!(problem(handle, cx).as_deref(), Some(OTHER));
    eprintln!("Chat names passed.");
}
