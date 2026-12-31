// A choice made on a row of Settings leads back to that row, whether it opened
// a list or a question or acted at once. The trial for the sign-in runs these,
// since only there Axio really asks which models apply.
use super::access::{answer, next_question, until};
use super::interaction::{click, draw};
use super::pictures::act;
use super::{AsyncApp, Axio, Command, WindowHandle, list_key};
use crate::question::READ;
use crate::{chats, models, settings};
use gpui::{AnyWindowHandle, Context, Focusable, Keystroke, PlatformInput, Window};
use std::time::Duration;

const MODEL: &str = "Chat model…";

fn commands() -> &'static str {
    crate::keys::hint("cmd-shift-p", "ctrl-shift-p")
}

async fn pause(cx: &mut AsyncApp, time: Duration) {
    cx.background_executor().timer(time).await;
}

/// The row that has the keyboard and its value.
pub fn row(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> (String, String) {
    draw(handle, cx);
    handle
        .update(cx, |app, w, cx| {
            assert!(app.settings_open(), "Settings are no longer there");
            let page = app.page.as_ref().unwrap();
            let at = page.list.focused_index(w, cx).expect("no row has it");
            let title = app.settings_page().unwrap().section;
            let sections = app.setting_sections();
            let section = sections.iter().find(|s| s.title == title).unwrap();
            let mut shown = vec![None];
            shown.extend(section.message.map(|_| None));
            let mut recent = false;
            for row in &section.rows {
                if !recent && row.label.starts_with("Resume ") {
                    shown.push(None);
                    recent = true;
                }
                shown.push(Some((row.label.clone(), row.value.clone())));
            }
            shown[at].clone().expect("a heading has it")
        })
        .unwrap()
}

/// Goes to a row and waits until a press counts there. Returns its value.
pub async fn go(handle: WindowHandle<Axio>, cx: &mut AsyncApp, name: &str) -> String {
    let visit = settings::Command::Visit(name.into());
    act(handle, cx, Command::Settings(visit));
    assert_eq!(row(handle, cx).0, name);
    pause(cx, READ).await;
    row(handle, cx).1
}

/// Opens the list of a row. Settings have to lie under it.
pub async fn list(handle: WindowHandle<Axio>, cx: &mut AsyncApp, name: &str) {
    list_key(handle, cx, "enter");
    let under = |app: &Axio| app.settings_page().is_some();
    assert!(
        handle.read_with(cx, |app, _| under(app)).unwrap(),
        "{name} closed Settings"
    );
    until(handle, cx, name, |app| app.picker.is_some()).await;
    draw(handle, cx);
    assert!(handle.read_with(cx, |app, _| under(app)).unwrap());
}

/// An answer can be handled before the next picture or after it, and which one
/// comes first is up to the system. This is the first case: the list does not
/// know its row any more when `then` runs. The row has to be `name` afterwards.
fn before_a_picture(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    name: &str,
    then: impl FnOnce(&mut Axio, &mut Window, &mut Context<Axio>),
) {
    let own = handle
        .update(cx, |app, w, cx| {
            let own = w.focused(cx).unwrap();
            let elsewhere = &app.settings_page().unwrap().search.view;
            w.focus(&elsewhere.focus_handle(cx), cx);
            own
        })
        .unwrap();
    draw(handle, cx);
    handle
        .update(cx, |app, w, cx| {
            w.focus(&own, cx);
            then(app, w, cx);
        })
        .unwrap();
    assert_eq!(row(handle, cx).0, name);
}

/// The keyboard is in the search field, and not on a row that nobody chose.
fn in_search(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    draw(handle, cx);
    handle
        .update(cx, |app, w, cx| {
            assert!(app.settings_open());
            let search = &app.settings_page().unwrap().search;
            assert!(search.focused(w, cx), "the search lacks the keyboard");
        })
        .unwrap();
}

/// Whether nothing more opens, not even once a look at the models is done.
async fn quiet(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    until(handle, cx, "the check", |app| app.checking.is_none()).await;
    handle
        .update(cx, |app, w, _| {
            assert!(app.picker.is_none() && !app.decision_pending(w));
        })
        .unwrap();
}

pub async fn models(handle: WindowHandle<Axio>, cx: &mut AsyncApp, openai: usize) {
    let before = go(handle, cx, MODEL).await;
    list(handle, cx, MODEL).await;
    list_key(handle, cx, "escape");
    assert_eq!(row(handle, cx), (MODEL.into(), before.clone()));

    // A second Return right after the choice opens nothing, and a later one does.
    for (down, starts) in [(0, "Default"), (openai, "openai:")] {
        pause(cx, READ).await;
        list(handle, cx, MODEL).await;
        for _ in 0..down {
            list_key(handle, cx, "down");
        }
        crate::runner::read_list(handle, cx);
        list_key(handle, cx, "enter");
        let chosen = row(handle, cx);
        assert_eq!(chosen.0, MODEL);
        assert!(chosen.1.starts_with(starts), "{chosen:?}");
        pause(cx, Duration::from_millis(125)).await;
        list_key(handle, cx, "enter");
        quiet(handle, cx).await;
        assert_eq!(row(handle, cx), chosen);
    }

    const LEVEL: &str = "Chat reasoning…";
    let before = go(handle, cx, LEVEL).await;
    list(handle, cx, LEVEL).await;
    list_key(handle, cx, "escape");
    // The first row would be right by chance.
    assert_eq!(row(handle, cx), (LEVEL.into(), before.clone()));
    pause(cx, READ).await;
    list(handle, cx, LEVEL).await;
    list_key(handle, cx, "down");
    crate::runner::read_list(handle, cx);
    list_key(handle, cx, "enter");
    let (label, level) = row(handle, cx);
    assert_eq!(label, LEVEL);
    assert_ne!(level, before);

    // Nobody waits for the list any more once Settings have closed, somebody
    // has opened or searched them again, another chat is there or they opened
    // only after the chat asked for it.
    let again = ["Settings that opened again", "the search"];
    for gone in [
        "Settings",
        again[0],
        again[1],
        "the chat",
        "the chat's own button",
    ] {
        if gone == "the chat's own button" {
            act(handle, cx, Command::Models(models::Command::Open));
            act(handle, cx, Command::Settings(settings::Command::Open));
        } else {
            go(handle, cx, MODEL).await;
            list_key(handle, cx, "enter");
        }
        assert!(
            handle
                .read_with(cx, |app, _| app.checking.is_some())
                .unwrap()
        );
        let own = handle
            .update(cx, |app, w, cx| match gone {
                "Settings" => {
                    app.close_page(w, cx);
                    None
                }
                _ if again.contains(&gone) => {
                    if gone == again[0] {
                        app.close_page(w, cx);
                    }
                    app.act(Command::Settings(settings::Command::Open), w, cx);
                    None
                }
                "the chat" => Some(std::mem::take(app.project_mut().chat_mut())),
                _ => None,
            })
            .unwrap();
        quiet(handle, cx).await;
        if again.contains(&gone) {
            in_search(handle, cx);
        }
        handle
            .update(cx, |app, w, cx| {
                if let Some(own) = own {
                    *app.project_mut().chat_mut() = own;
                }
                app.close_page(w, cx);
            })
            .unwrap();
        draw(handle, cx);
    }
    eprintln!("Lists over Settings passed.");
}

fn recent(handle: WindowHandle<Axio>, cx: &AsyncApp) -> usize {
    handle.read_with(cx, |app, _| app.recent.len()).unwrap()
}

/// Remembers every open project through its row.
async fn remember(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let projects = handle.read_with(cx, |app, _| app.projects.len()).unwrap();
    for project in 1..projects {
        act(handle, cx, Command::Chats(chats::Command::Project(project)));
        let known = recent(handle, cx);
        go(handle, cx, "Remember this project…").await;
        list_key(handle, cx, "enter");
        next_question(handle, cx, "Remember this project?").await;
        answer(handle, cx, 1).await;
        assert_eq!(recent(handle, cx), known + 1);
        // Its name has changed with its value.
        let now = ("Update recent project…".into(), "Remembered".into());
        assert_eq!(row(handle, cx), now);
    }
}

pub async fn rows(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    const ACCESS: &str = "What this chat may do…";
    let short = Duration::from_millis(125);
    let from = handle
        .read_with(cx, |app, _| (app.index, app.project().selected))
        .unwrap();
    let mut value = go(handle, cx, ACCESS).await;
    for (choice, then) in [
        (0, None),
        (2, Some("Review actions")),
        (1, Some("Read only")),
    ] {
        list_key(handle, cx, "enter");
        next_question(handle, cx, "What may this chat do?").await;
        answer(handle, cx, choice).await;
        if let Some(then) = then {
            value = then.into();
        }
        assert_eq!(row(handle, cx), (ACCESS.into(), value.clone()));
        // The key that answered can come once more.
        pause(cx, short).await;
        list_key(handle, cx, "enter");
        quiet(handle, cx).await;
        pause(cx, READ).await;
    }

    before_a_picture(handle, cx, ACCESS, |app, w, cx| app.focus_editor(w, cx));

    const SEARCH: &str = "Search the web in this chat…";
    assert_eq!(go(handle, cx, SEARCH).await, "Off");
    list_key(handle, cx, "enter");
    next_question(handle, cx, "Let this chat search the web?").await;
    answer(handle, cx, 1).await;
    assert_eq!(row(handle, cx), (SEARCH.into(), "On".into()));
    pause(cx, READ).await;
    list_key(handle, cx, "enter");
    assert_eq!(row(handle, cx), (SEARCH.into(), "Off".into()));

    // These act at once.
    handle
        .update(cx, |app, _, _| app.work_mut().panel = true)
        .unwrap();
    for (name, moves) in [
        ("Increase terminal height", true),
        ("Decrease terminal height", true),
        ("Reset window layout", false),
    ] {
        let before = go(handle, cx, name).await;
        list_key(handle, cx, "enter");
        let (label, now) = row(handle, cx);
        assert_eq!(label, name);
        assert_ne!(now, before);
        assert!(moves || now == "Default", "{now}");
    }
    handle
        .update(cx, |app, _, _| app.work_mut().panel = false)
        .unwrap();

    for name in ["Project recovery…", "Follow-up recovery…"] {
        let before = go(handle, cx, name).await;
        list_key(handle, cx, "enter");
        until(handle, cx, name, |app| app.confirming).await;
        draw(handle, cx);
        answer(handle, cx, 0).await;
        assert_eq!(row(handle, cx), (name.into(), before));
    }
    gone(handle, cx).await;
    moved(handle, cx).await;
    remembered(handle, cx).await;
    act(
        handle,
        cx,
        Command::Chats(chats::Command::Show(from.0, from.1)),
    );
    eprintln!("Rows of Settings passed.");
}

// A row can go while a list or a question is over it, such as those of a chat
// once a turn starts. The keyboard then never goes to the row beside it.
async fn gone(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    const ROW: &str = "Increase terminal height";
    let panel = |cx: &mut AsyncApp, there: bool| {
        handle
            .update(cx, |app, _, _| app.work_mut().panel = there)
            .unwrap();
    };
    for over in ["a list", "a question", "the answer"] {
        panel(cx, true);
        go(handle, cx, ROW).await;
        if over == "a list" {
            list_key(handle, cx, commands());
            assert!(handle.read_with(cx, |app, _| app.picker.is_some()).unwrap());
            panel(cx, false);
            list_key(handle, cx, "escape");
            in_search(handle, cx);
            continue;
        }
        let answer = handle
            .update(cx, |_, w, cx| {
                let yes = vec![("Yes", ())];
                crate::decision::ask("Is the tide in?", "It leaves a row out.", yes, w, cx)
            })
            .unwrap();
        draw(handle, cx);
        if over == "a question" {
            panel(cx, false);
            draw(handle, cx);
            list_key(handle, cx, "escape");
        } else {
            // Nothing is drawn between the answer and what it does.
            AnyWindowHandle::from(handle)
                .update(cx, |_, w, cx| {
                    let escape = Keystroke::parse("escape").unwrap();
                    w.dispatch_keystroke(escape, cx);
                })
                .unwrap();
            panel(cx, false);
        }
        assert!(answer.await.is_none());
        in_search(handle, cx);
    }
    // It has no row to go back to here either.
    act(handle, cx, Command::Settings(settings::Command::Open));
    act(handle, cx, Command::Dismiss);
    in_search(handle, cx);
}

fn look_for(handle: WindowHandle<Axio>, cx: &mut AsyncApp, query: &str) {
    act(handle, cx, Command::Settings(settings::Command::Open));
    handle
        .update(cx, |app, _, cx| {
            let search = &app.settings_page().unwrap().search;
            search.set(query, settings::SEARCH, query.len(), "", cx);
        })
        .unwrap();
    draw(handle, cx);
}

// A mouse button can be down while a key takes a row away. What then lies under
// the pointer was not what it went down on.
async fn moved(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    remember(handle, cx).await;
    let last = handle
        .read_with(cx, |app, _| app.recent.last().unwrap().path.clone())
        .unwrap();
    let last = format!("Forget {}", last.display());
    let id: gpui::ElementId = format!("setting-{last}").into();
    let place = |cx: &mut AsyncApp| crate::runner::drawn(handle, cx, &id).unwrap().center();
    let mouse = |cx: &mut AsyncApp, event: PlatformInput| {
        AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| {
                w.dispatch_event(event, cx);
                w.draw(cx).clear(cx);
            })
            .unwrap();
    };
    look_for(handle, cx, "forget");
    pause(cx, READ).await;
    let before = place(cx);
    let down = gpui::MouseDownEvent {
        position: before,
        click_count: 1,
        ..Default::default()
    };
    mouse(cx, PlatformInput::MouseDown(down));
    list_key(handle, cx, "up");
    list_key(handle, cx, "enter");
    assert_eq!(recent(handle, cx), 1);
    let position = place(cx);
    assert!(position.y < before.y, "the row did not move");
    // After a key the pointer counts again only once it moves.
    let there = gpui::MouseMoveEvent {
        position,
        pressed_button: Some(gpui::MouseButton::Left),
        ..Default::default()
    };
    mouse(cx, PlatformInput::MouseMove(there));
    let up = gpui::MouseUpEvent {
        position,
        click_count: 1,
        ..Default::default()
    };
    mouse(cx, PlatformInput::MouseUp(up));
    assert_eq!(recent(handle, cx), 1, "the click forgot another one");

    // With the only result gone no row is left for the keyboard.
    look_for(handle, cx, &last);
    list_key(handle, cx, "down");
    pause(cx, READ).await;
    list_key(handle, cx, "enter");
    assert_eq!(recent(handle, cx), 0);
    in_search(handle, cx);
}

// Once a project is forgotten, the row that forgets the next one is under the
// keyboard and the pointer. The second of two quick presses was not meant for it.
async fn remembered(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    for way in ["the keyboard", "the mouse", "the search"] {
        let (mouse, search) = (way == "the mouse", way == "the search");
        remember(handle, cx).await;
        assert_eq!(recent(handle, cx), 2);
        let first = handle
            .read_with(cx, |app, _| {
                format!("Forget {}", app.recent[0].path.display())
            })
            .unwrap();
        go(handle, cx, &first).await;
        let id = format!("setting-{first}");
        let place = crate::runner::drawn(handle, cx, &id.into()).unwrap();
        let press = |cx: &mut AsyncApp| {
            if mouse {
                click(handle, cx, place.center(), 1);
            } else {
                list_key(handle, cx, "enter");
            }
            draw(handle, cx);
        };
        if search {
            look_for(handle, cx, "forget");
            list_key(handle, cx, "down");
            pause(cx, READ).await;
        }
        press(cx);
        assert_eq!(recent(handle, cx), 1);
        if search {
            // The way over the search makes the next row no better known.
            list_key(handle, cx, crate::keys::hint("cmd-f", "ctrl-f"));
            in_search(handle, cx);
            list_key(handle, cx, "down");
        } else {
            let (next, _) = row(handle, cx);
            assert!(next.starts_with("Forget ") && next != first, "{next}");
            pause(cx, Duration::from_millis(125)).await;
        }
        press(cx);
        assert_eq!(recent(handle, cx), 1, "{way} forgot another one");
        pause(cx, READ).await;
        press(cx);
        assert_eq!(recent(handle, cx), 0, "a later press did nothing");
        assert!(handle.read_with(cx, |app, _| app.settings_open()).unwrap());
    }

    remember(handle, cx).await;
    let kept = handle.read_with(cx, |app, _| app.recent.clone()).unwrap();
    // The same row gets the keyboard back, also in another place.
    let last = format!("Resume {}", kept.last().unwrap().path.display());
    go(handle, cx, &last).await;
    list_key(handle, cx, commands());
    handle
        .update(cx, |app, _, _| {
            assert!(app.picker.is_some());
            app.recent.remove(0);
        })
        .unwrap();
    list_key(handle, cx, "escape");
    assert_eq!(row(handle, cx).0, last);
    handle
        .update(cx, |app, _, _| app.recent = kept.clone())
        .unwrap();
    go(handle, cx, "Update recent project…").await;
    before_a_picture(handle, cx, "Remember this project…", |app, _, _| {
        app.recent.clear();
    });
    handle.update(cx, |app, _, _| app.recent = kept).unwrap();

    // Resuming shows the project, so this row still leaves Settings.
    let last = handle
        .read_with(cx, |app, _| app.recent.last().unwrap().path.clone())
        .unwrap();
    go(handle, cx, &format!("Resume {}", last.display())).await;
    list_key(handle, cx, "enter");
    handle
        .update(cx, |app, _, _| {
            assert!(app.page.is_none());
            assert_eq!(app.project().root, last);
            app.recent.clear();
        })
        .unwrap();
}
