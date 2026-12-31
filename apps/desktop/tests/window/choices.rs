// Each choice keeps itself for the next start. Every start is a process of its
// own, with projects whose saved copies have other sizes than the choices.
use super::access::{answer, reset};
use super::interaction::draw;
use super::pictures::act;
use super::place::opened;
use super::{AnyWindowHandle, AsyncApp, Axio, Command, WindowHandle, list_key};
use crate::drafts::{Panes, data_dir};
use crate::{activity, settings, theme::TextSize};
use gpui::{MouseButton, PlatformInput, point, px};
use serde_json::Value;

const COPIED: u64 = 120;

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    match std::env::args().nth(4).unwrap().as_str() {
        "--copies" => copies(handle, cx).await,
        "--first" => first(handle, cx).await,
        "--again" => again(handle, cx).await,
        "--reset" => sizes(handle, cx, (100, 242., true)),
        "--unknown" => unknown(handle, cx),
        mode => panic!("unknown mode {mode}"),
    }
    handle
        .update(cx, |app, w, cx| assert!(app.may_close(w, cx)))
        .unwrap();
    eprintln!("Choices passed.");
}

fn project(name: &str) -> std::path::PathBuf {
    data_dir().unwrap().with_file_name("projects").join(name)
}

/// The settings as the next start will read them.
fn on_disk() -> Value {
    let file = data_dir()
        .unwrap()
        .join("desktop/preferences/local/settings.json");
    let raw = std::fs::read(file).unwrap();
    #[cfg(windows)]
    let raw = crate::storage::windows::protect(raw, false).unwrap();
    serde_json::from_slice(&raw).unwrap()
}

/// Text size, width of the sidebar and whether it is there.
fn sizes(handle: WindowHandle<Axio>, cx: &mut AsyncApp, expected: (u8, f32, bool)) {
    draw(handle, cx);
    let shown = handle
        .read_with(cx, |app, _| {
            let layout = &app.layout;
            let width = f32::from(layout.sidebar_width);
            (app.text_size.percent(), width, layout.sidebar)
        })
        .unwrap();
    assert_eq!(shown, expected);
}

// An earlier version kept sizes only with a project, or at the press of Save.
async fn copies(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let data = data_dir().unwrap();
    handle
        .update(cx, |app, w, cx| {
            app.apply_panes(Panes {
                text_size: TextSize::read(COPIED).unwrap(),
                ..Panes::default()
            });
            for name in ["cove", "shore", "reef"] {
                assert!(app.open(&project(name), w, cx));
                app.display(w, cx);
            }
        })
        .unwrap();
    act(handle, cx, Command::Settings(settings::Command::KeepPlace));
    answer(handle, cx, 1).await;
    handle
        .read_with(cx, |app, _| {
            assert!(app.projects[1..].iter().all(|p| p.panes.is_some()));
        })
        .unwrap();
    assert!(!data.join("desktop/preferences").exists(), "nobody chose");
}

async fn first(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    opened(handle, cx, 3).await;
    // Until somebody chooses, a project brings its sizes along.
    sizes(handle, cx, (COPIED as u8, 242., true));
    list_key(handle, cx, crate::keys::hint("cmd--", "ctrl--"));
    let kept = on_disk();
    assert_eq!(
        (&kept["text_percent"], &kept["sidebar"]),
        (&110.into(), &242.into())
    );
    act(handle, cx, Command::Wider);
    act(handle, cx, Command::Sidebar);
    assert_eq!(on_disk()["visible"], false);
    // Axio shows the sidebar by itself here, which nobody chose.
    handle
        .update(cx, |app, w, cx| {
            assert!(app.open(&project("shore"), w, cx));
            app.display(w, cx);
        })
        .unwrap();
    sizes(handle, cx, (110, 266., true));
    act(handle, cx, Command::LargerText);
    act(handle, cx, Command::SmallerText);
    let kept = on_disk();
    assert_eq!(
        (&kept["visible"], &kept["sidebar"]),
        (&false.into(), &266.into())
    );
    // The hand may slip off the window before it lets go.
    drag(handle, cx, 110, -20.);
}

async fn again(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    opened(handle, cx, 3).await;
    // This project's copy came with the old sizes.
    sizes(handle, cx, (110, 306., false));
    act(handle, cx, Command::LargerText);
    act(handle, cx, Command::LargerText);
    // Nor do they come back when somebody takes up a project's own copy later.
    act(handle, cx, Command::Settings(settings::Command::KeepPlace));
    answer(handle, cx, 2).await;
    handle
        .update(cx, |app, w, cx| {
            assert!(app.place.is_none() && app.open(&project("reef"), w, cx));
            app.begin_recovery(&data_dir().unwrap(), true, true, w, cx);
            let copied = app.project().panes.unwrap().text_size;
            assert_eq!((copied.percent(), app.text_size.percent()), (110, 130));
        })
        .unwrap();
    drag(handle, cx, 130, 300.);
    #[cfg(unix)]
    locked(handle, cx);
    reset(handle, cx).await;
    sizes(handle, cx, (100, 242., true));
    let kept = on_disk();
    let defaults = (&100.into(), &242.into(), &true.into());
    assert_eq!(
        (&kept["text_percent"], &kept["sidebar"], &kept["visible"]),
        defaults
    );
}

// The edge of the sidebar counts once somebody lets go of it, at this height.
fn drag(handle: WindowHandle<Axio>, cx: &mut AsyncApp, text: u8, height: f32) {
    let mouse = |cx: &mut AsyncApp, event: PlatformInput| {
        AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| {
                w.dispatch_event(event, cx);
                w.draw(cx).clear(cx);
            })
            .unwrap();
    };
    let before = on_disk()["sidebar"].as_f64().unwrap() as f32;
    // Once the sidebar is drawn, its last six pixels are the edge.
    sizes(handle, cx, (text, before, true));
    let at = |x: f32| point(px(x), px(300.));
    mouse(
        cx,
        PlatformInput::MouseDown(gpui::MouseDownEvent {
            position: at(before - 3.),
            click_count: 1,
            ..Default::default()
        }),
    );
    for x in [before + 20., before + 37.] {
        mouse(
            cx,
            PlatformInput::MouseMove(gpui::MouseMoveEvent {
                position: at(x),
                pressed_button: Some(MouseButton::Left),
                ..Default::default()
            }),
        );
    }
    sizes(handle, cx, (text, before + 40., true));
    assert_eq!(on_disk()["sidebar"], before as u64);
    mouse(
        cx,
        PlatformInput::MouseUp(gpui::MouseUpEvent {
            position: point(px(before + 37.), px(height)),
            click_count: 1,
            ..Default::default()
        }),
    );
    assert_eq!(on_disk()["sidebar"], before as u64 + 40);
}

// The choice counts in this window, and the next one tries both again.
#[cfg(unix)]
fn locked(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    use std::os::unix::fs::PermissionsExt;
    let folder = data_dir().unwrap().join("desktop/preferences/local");
    let allow = |mode| {
        std::fs::set_permissions(&folder, PermissionsExt::from_mode(mode)).unwrap();
    };
    let before = on_disk();
    allow(0o500);
    act(handle, cx, Command::LargerText);
    allow(0o700);
    assert_eq!(on_disk(), before);
    handle
        .read_with(cx, |app, _| {
            let said = app.notice.problem.as_deref().unwrap();
            assert!(said.starts_with("Axio couldn’t keep this choice"), "{said}");
            assert_eq!(app.text_size.percent(), 140);
        })
        .unwrap();
    let signals = Command::Activity(activity::Command::ToggleAttention);
    act(handle, cx, signals);
    let after = on_disk();
    assert_eq!(
        (&after["text_percent"], &after["quiet"]),
        (&140.into(), &true.into())
    );
}

// The script put values there that this version doesn't know, and took the mark
// away that an earlier version doesn't write.
fn unknown(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    sizes(handle, cx, (100, 242., false));
    handle
        .read_with(cx, |app, _| {
            assert!(app.send_key.new_line, "an unknown value sends");
            let said = app.notice.problem.as_deref().unwrap();
            assert!(said.contains("text is 100%"), "{said}");
            assert!(said.contains("makes a new line"), "{said}");
        })
        .unwrap();
    handle
        .update(cx, |app, w, cx| assert!(app.open(&project("reef"), w, cx)))
        .unwrap();
    sizes(handle, cx, (100, 242., true));
    let signals = Command::Activity(activity::Command::ToggleAttention);
    act(handle, cx, signals);
}
