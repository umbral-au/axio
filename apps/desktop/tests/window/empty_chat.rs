//! The logo of an empty chat is whole or not there, and a message has a line of
//! its own. Neither that nor the greeting moves the message box.
use super::interaction::{composer_and_said, draw};
use super::pictures::act;
use super::{AsyncApp, Axio, Command, WindowHandle, prepare_viewport, px};
use crate::{files, theme::TextSize};
use gpui::{Bounds, Pixels, Window};
use std::cell::RefCell;

/// The logo, the title and the hint, and what of the window can show them.
type Greeting = (Vec<Bounds<Pixels>>, Bounds<Pixels>);

thread_local! {
    static GREETING: RefCell<Option<Greeting>> = const { RefCell::new(None) };
}

pub fn measure_greeting(items: Vec<Bounds<Pixels>>, window: &mut Window, _: &mut gpui::App) {
    GREETING.set(Some((items, window.content_mask().bounds)));
}

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let tide = handle
        .read_with(cx, |app, _| app.project().root.join("tide.txt"))
        .unwrap();
    std::fs::write(tide, "High at noon.\n").unwrap();
    for (width, height, file) in [
        (730., 470., false),
        (1024., 720., false),
        (1024., 720., true),
    ] {
        prepare_viewport(handle.into(), gpui::size(px(width), px(height)), cx).await;
        handle
            .update(cx, |app, _, _| app.layout.sidebar = !file)
            .unwrap();
        if file {
            let open = files::Command::Open("tide.txt".into());
            act(handle, cx, Command::Files(open));
        }
        for percent in [100, 150] {
            let mut place = None;
            for (problem, text) in [
                (None, ""),
                (None, "File unstaged. Working copy kept."),
                (Some("Write a prompt first."), ""),
                (Some("Long file error. "), "Edits kept."),
            ] {
                let case = format!("{width}×{height}, a file {file}, {percent} %, {text:?}");
                handle
                    .update(cx, |app, w, cx| {
                        app.set_text_size(TextSize::read(percent).unwrap());
                        assert_eq!(app.project().editing(), file, "{case}");
                        assert!(app.has_chat(w), "{case}: the chat is not on screen");
                        app.notice.settle();
                        app.notice.problem = problem.map(|text| text.repeat(12));
                        app.notice.text = text.into();
                        cx.notify();
                    })
                    .unwrap();
                // Large text is measured again in the frame after its change.
                draw(handle, cx);
                GREETING.take();
                let (composer, said) = composer_and_said(handle, cx);
                let shown = GREETING.take();
                assert!(!composer.is_empty(), "{case}");
                let expected = usize::from(problem.is_some()) + usize::from(!text.is_empty());
                assert_eq!(said.len(), expected, "{case}");
                let at = *place.get_or_insert(composer[0]);
                assert_eq!(composer[0], at, "{case}: the message box moved");
                let next = said.first().unwrap_or(&composer[0]).top();
                let (items, seen) = shown.unwrap_or_default();
                for item in &items {
                    assert!(
                        item.top() >= seen.top() && item.bottom() <= seen.bottom(),
                        "{case}: {item:?} is cut by {seen:?}"
                    );
                    assert!(item.bottom() <= next, "{case}: {item:?} is under {next:?}");
                }
                for (above, below) in items.iter().zip(items.iter().skip(1)) {
                    assert!(above.bottom() <= below.top(), "{case}: {items:?}");
                }
                // Two messages leave no room for the logo in large text, and in
                // the smallest window the title can go too.
                let least = match (height > 470., percent, expected) {
                    (true, _, 0 | 1) | (_, 100, 0) => 3,
                    (true, ..) => 2,
                    _ => 0,
                };
                assert!(items.len() >= least, "{case}: a part is missing");
            }
        }
    }
    eprintln!("The empty chat passed.");
}
