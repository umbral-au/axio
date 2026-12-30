// Pastes, drops, removes and sends made-up pictures through the real prompt,
// engine and work loop. The system clipboard is not used.
use super::access::{answer, finish};
use super::interaction::draw;
use super::{AnyWindowHandle, AsyncApp, Axio, Command, EntityInputHandler, WindowHandle};
use crate::runner::press;
use crate::{prompt, turns};
use gpui::{ClipboardEntry, ClipboardItem, ClipboardString, Image, ImageFormat};
use image::{Rgb, RgbImage};
use std::io::Cursor;
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub fn png(width: u32, height: u32) -> Vec<u8> {
    let mut file = Cursor::new(Vec::new());
    RgbImage::from_fn(width, height, |x, y| {
        let sea = y > height / 2 + x % 9;
        Rgb(if sea { [40, 90, 160] } else { [240, 220, 160] })
    })
    .write_to(&mut file, image::ImageFormat::Png)
    .unwrap();
    file.into_inner()
}

pub fn paste(handle: WindowHandle<Axio>, cx: &mut AsyncApp, entries: Vec<ClipboardEntry>) {
    let view = handle
        .read_with(cx, |app, _| app.editor.view.clone())
        .unwrap();
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| {
            view.update(cx, |pane, cx| pane.paste(ClipboardItem { entries }, w, cx));
        })
        .unwrap();
}

pub fn picture(bytes: Vec<u8>) -> ClipboardEntry {
    ClipboardEntry::Image(Image::from_bytes(ImageFormat::Png, bytes))
}

/// The pictures that wait, once `count` are ready and none is being read.
pub async fn waiting(handle: WindowHandle<Axio>, cx: &mut AsyncApp, count: usize) -> Vec<String> {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let (ready, reading, said) = handle
            .read_with(cx, |app, _| {
                let tray = &app.project().chat().pictures;
                let sizes: Vec<_> = tray.ready().iter().map(|p| p.size()).collect();
                let said = (app.notice.text.clone(), app.notice.problem.clone());
                (sizes, tray.reading(), said)
            })
            .unwrap();
        if ready.len() == count && !reading {
            draw(handle, cx);
            return ready;
        }
        assert!(Instant::now() < end, "{ready:?}, not {count}: {said:?}");
        cx.background_executor()
            .timer(Duration::from_millis(5))
            .await;
    }
}

/// Waits for a message. A paste reaches the app a moment later.
pub async fn told(handle: WindowHandle<Axio>, cx: &mut AsyncApp, part: &str) {
    says(handle, cx, part).await;
    act(handle, cx, Command::Dismiss);
}

/// The same, but leaves the message and an open list alone.
pub async fn says(handle: WindowHandle<Axio>, cx: &mut AsyncApp, part: &str) {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        let said = handle
            .read_with(cx, |app, _| {
                let problem = app.notice.problem.clone().unwrap_or_default();
                [app.notice.text.clone(), problem]
            })
            .unwrap();
        if said.iter().any(|s| s.contains(part)) {
            return;
        }
        assert!(Instant::now() < end, "{part:?}: {said:?}");
        cx.background_executor()
            .timer(Duration::from_millis(5))
            .await;
    }
}

pub fn act(handle: WindowHandle<Axio>, cx: &mut AsyncApp, command: Command) {
    handle
        .update(cx, |app, w, cx| app.act(command, w, cx))
        .unwrap();
    draw(handle, cx);
}

/// With five pictures some are out of sight. A new one and the button that
/// the keyboard reaches come into view, and removing keeps the focus.
async fn in_view(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let whole = |cx: &mut AsyncApp, at: usize| {
        let (row, place) = handle
            .read_with(cx, |app, _| {
                let scroll = &app.shelf.scroll;
                let mut place = scroll.bounds_for_item(at).unwrap();
                place.origin += scroll.offset();
                (scroll.bounds(), place)
            })
            .unwrap();
        row.left() <= place.left() && place.right() <= row.right()
    };
    let focus = |cx: &mut AsyncApp, at: usize| {
        handle
            .update(cx, |app, w, cx| w.focus(&app.shelf.remove[at], cx))
            .unwrap();
        // The row moves while it is drawn.
        draw(handle, cx);
        draw(handle, cx);
    };
    for n in 0..3 {
        paste(handle, cx, vec![picture(png(900 + n, 300))]);
        waiting(handle, cx, 3 + n as usize).await;
        draw(handle, cx);
        assert!(whole(cx, 2 + n as usize), "picture {n} is out of sight");
        // Its preview is read from memory a moment later.
        let wide = |cx: &mut AsyncApp| {
            let item = |app: &Axio, _: &_| app.shelf.scroll.bounds_for_item(2 + n as usize);
            handle.read_with(cx, item).unwrap().unwrap().size.width
        };
        let first = wide(cx);
        cx.background_executor()
            .timer(Duration::from_millis(150))
            .await;
        draw(handle, cx);
        assert_eq!(first, wide(cx), "picture {n} got wider in the row");
    }
    assert!(!whole(cx, 0), "all five fit, so this checks nothing");
    focus(cx, 0);
    assert!(whole(cx, 0) && !whole(cx, 4));
    focus(cx, 4);
    assert!(whole(cx, 4));
    for left in (2..5).rev() {
        press(handle, cx, ("remove-picture", left));
        waiting(handle, cx, left).await;
        handle
            .update(cx, |app, w, _| {
                assert!(app.shelf.remove[left - 1].is_focused(w));
            })
            .unwrap();
        draw(handle, cx);
    }
    told(handle, cx, "Picture removed").await;
}

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let root = handle
        .read_with(cx, |app, _| app.project().root.clone())
        .unwrap();
    let write = |name: &str, bytes: &[u8]| -> PathBuf {
        let path = root.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    };
    handle
        .update(cx, |app, w, cx| app.focus_editor(w, cx))
        .unwrap();
    draw(handle, cx);

    // A large one gets smaller, and the prompt stays as it is.
    paste(handle, cx, vec![picture(png(3_136, 1_000))]);
    assert_eq!(waiting(handle, cx, 1).await, ["1568 × 500"]);
    told(handle, cx, "Picture added").await;
    // Text in the same paste goes first, as from a spreadsheet.
    let words = ClipboardEntry::String(ClipboardString::new("tide".into()));
    paste(handle, cx, vec![words, picture(png(64, 32))]);
    draw(handle, cx);
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.editor.text(), "tide");
            app.editor.raw.borrow_mut().history(false);
            app.focus_editor(w, cx);
        })
        .unwrap();
    // The same one again changes nothing.
    paste(handle, cx, vec![picture(png(3_136, 1_000))]);
    waiting(handle, cx, 1).await;
    told(handle, cx, "already there").await;

    // Files dropped together, one of them only named like a picture.
    let dropped = vec![
        write("reef.png", &png(640, 360)),
        write("notes.png", b"Not a picture at all"),
        write("bay.png", &png(320, 180)),
    ];
    act(
        handle,
        cx,
        Command::Prompt(prompt::Command::DropPaths(dropped)),
    );
    let sizes = ["1568 × 500", "640 × 360", "320 × 180"];
    assert_eq!(waiting(handle, cx, 3).await, sizes);
    told(handle, cx, "notes.png was not added").await;
    // No room for three more.
    let more = (1..4).map(|n| write(&format!("more{n}.png"), &png(20 + n, 9)));
    act(
        handle,
        cx,
        Command::Prompt(prompt::Command::DropPaths(more.collect())),
    );
    told(handle, cx, "up to 5 pictures").await;
    assert_eq!(waiting(handle, cx, 3).await, sizes);

    // Each picture has its own button, and it is inside the window.
    press(handle, cx, ("remove-picture", 1_usize));
    assert_eq!(waiting(handle, cx, 2).await, ["1568 × 500", "320 × 180"]);

    in_view(handle, cx).await;

    // Words are needed, and the draft waits for them.
    act(handle, cx, Command::Turns(turns::Command::Ask));
    told(handle, cx, "few words").await;
    handle
        .update(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            app.editor.raw.borrow_mut().insert("Which bay is this?");
        })
        .unwrap();
    act(handle, cx, Command::Prompt(prompt::Command::QueueFollowUp));
    told(handle, cx, "queue").await;
    waiting(handle, cx, 2).await;

    // Cancel keeps everything. Then it goes, and the prompt is empty.
    act(handle, cx, Command::Turns(turns::Command::Ask));
    answer(handle, cx, 0).await;
    waiting(handle, cx, 2).await;
    act(handle, cx, Command::Turns(turns::Command::Ask));
    answer(handle, cx, 1).await;
    assert_eq!(finish(handle, cx).await, "Complete");
    draw(handle, cx);
    handle
        .update(cx, |app, _, _| {
            let chat = app.project().chat();
            assert!(!chat.has_draft() && app.editor.text().is_empty());
            let turn = chat.agent.history.last().unwrap();
            assert_eq!(turn.shown, [(1568, 500), (320, 180)]);
            app.sync_transcript();
            let shown = app.transcript.raw.borrow().text.clone();
            let line = "Which bay is this?\n\n(With 2 pictures: 1568 × 500, 320 × 180)";
            assert!(shown.contains(line), "{shown}");
        })
        .unwrap();
    eprintln!("Pictures passed.");
}
