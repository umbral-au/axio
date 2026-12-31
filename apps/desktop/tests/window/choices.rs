// Each choice keeps itself for the next start. Every start is a process of its
// own, with projects whose saved copies have other sizes than the choices.
use super::access::{answer, next_question, reset};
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
        "--left" => left(handle, cx).await,
        "--first" => first(handle, cx).await,
        "--again" => again(handle, cx).await,
        "--reset" => sizes(handle, cx, (100, 242., true)),
        "--unknown" => unknown(handle, cx),
        #[cfg(unix)]
        "--failed" => failed(handle, cx).await,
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

// Nobody names a project at this start, so the last one comes back by itself.
async fn left(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    opened(handle, cx, 3).await;
    sizes(handle, cx, (COPIED as u8, 242., true));
    let data = data_dir().unwrap();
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
    act(handle, cx, Command::Wider);
    sizes(handle, cx, (110, 290., true));
    act(handle, cx, Command::Narrower);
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
    // A wider one that was away is there from now on.
    act(handle, cx, Command::Wider);
    let kept = on_disk();
    assert_eq!(
        (&kept["visible"], &kept["sidebar"]),
        (&true.into(), &330.into())
    );
    act(handle, cx, Command::Sidebar);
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
    let before = on_disk();
    act(handle, cx, Command::Settings(settings::Command::Reset));
    next_question(handle, cx, "Reset settings?").await;
    answer(handle, cx, 0).await;
    assert_eq!(on_disk(), before);
    sizes(handle, cx, (130, 370., true));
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

/// Nothing can be written in this folder until it goes, also if a check fails.
#[cfg(unix)]
struct Locked<'a>(&'a std::path::Path);

#[cfg(unix)]
impl<'a> Locked<'a> {
    fn new(folder: &'a std::path::Path) -> Self {
        let locked = Self(folder);
        locked.allow(0o500).unwrap();
        locked
    }

    fn allow(&self, mode: u32) -> std::io::Result<()> {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(self.0, PermissionsExt::from_mode(mode))
    }
}

#[cfg(unix)]
impl Drop for Locked<'_> {
    fn drop(&mut self) {
        let _ = self.allow(0o700);
    }
}

// Every window writes a choice once. What it could not write stays in this
// window only, because another one may have chosen since.
#[cfg(unix)]
async fn failed(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let data = data_dir().unwrap();
    let folder = data.join("desktop/preferences");
    let problem = |cx: &mut AsyncApp, start: &str| {
        let said = handle
            .read_with(cx, |app, _| app.notice.problem.clone())
            .unwrap();
        let said = said.unwrap_or_default();
        assert!(
            said.starts_with(start) && said.is_empty() == start.is_empty(),
            "{said}"
        );
    };
    let signals = || Command::Activity(activity::Command::ToggleAttention);
    let text = "Axio couldn’t keep the text size. ";

    // The project has a copy of its own with other sizes.
    handle
        .update(cx, |app, _, _| {
            app.apply_panes(Panes {
                text_size: TextSize::read(COPIED).unwrap(),
                ..Panes::default()
            });
        })
        .unwrap();
    for choice in [1, 2] {
        act(handle, cx, Command::Settings(settings::Command::KeepPlace));
        answer(handle, cx, choice).await;
    }
    std::fs::create_dir(&folder).unwrap();
    let locked = Locked::new(&folder);
    act(handle, cx, Command::LargerText);
    problem(cx, text);
    // The first choice counts in this window, although it is in no file.
    handle
        .update(cx, |app, w, cx| {
            app.begin_recovery(&data, true, true, w, cx);
            let copied = app.project().panes.unwrap().text_size;
            assert_eq!((copied.percent(), app.text_size.percent()), (120, 130));
        })
        .unwrap();
    drop(locked);
    // Nobody ever chose in this file, so it takes all the sizes on screen.
    act(handle, cx, signals());
    problem(cx, "");
    let kept = on_disk();
    assert_eq!(
        (&kept["text_percent"], &kept["quiet"]),
        (&130.into(), &true.into())
    );

    let folder = folder.join("local");
    let locked = Locked::new(&folder);
    act(handle, cx, Command::LargerText);
    act(handle, cx, Command::LargerText);
    act(handle, cx, signals());
    problem(
        cx,
        "Axio couldn’t keep the text size and background signals. ",
    );
    drop(locked);
    assert_eq!(on_disk(), kept);
    // Another choice is kept, and this one still isn't.
    act(handle, cx, signals());
    act(handle, cx, signals());
    let mut now = kept;
    now["quiet"] = false.into();
    assert_eq!(on_disk(), now);
    problem(cx, text);
    // Choosing it again keeps it, although the window has it already.
    act(handle, cx, Command::LargerText);
    now["text_percent"] = 150.into();
    assert_eq!(on_disk(), now);
    problem(cx, "");

    let locked = Locked::new(&folder);
    reset(handle, cx).await;
    drop(locked);
    problem(cx, "Axio couldn’t reset your settings for its next start. ");
    assert_eq!(on_disk(), now);
    // Another window chooses what Return does, and another build mutes.
    now["return_new_line"] = true.into();
    now["muted"] = true.into();
    std::fs::write(folder.join("settings.json"), now.to_string()).unwrap();
    act(handle, cx, signals());
    now["quiet"] = true.into();
    assert_eq!(on_disk(), now);
    problem(cx, "Axio couldn’t reset your settings for its next start. ");
    // This window has every default, and only the file still differs. This
    // build has no spoken replies, so they stay muted.
    act(handle, cx, signals());
    now["quiet"] = false.into();
    assert_eq!(on_disk(), now);
    reset(handle, cx).await;
    problem(cx, "");
    now["text_percent"] = 100.into();
    now["return_new_line"] = false.into();
    assert_eq!(on_disk(), now);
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
