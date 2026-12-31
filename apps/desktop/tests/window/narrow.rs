//! In a small window, or with large text, every button of the sidebar and of a
//! question stays whole and on its own.
use super::covered::text_size;
use super::interaction::{draw, review_row};
use super::keyboard::{asked, command, named};
use super::{AsyncApp, Axio, Command, WindowHandle};
use crate::runner::stand_in::{Turn, act, until};
use crate::runner::{buttons, prepare_viewport};
use crate::{chats, files};
use gpui::{AnyWindowHandle, Bounds, ElementId, Pixels, px, size};

/// Each one, from left to right, or none if one of them is not drawn.
fn along<const N: usize>(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    ids: [ElementId; N],
) -> Option<Vec<Bounds<Pixels>>> {
    buttons(handle, cx, ids).into_iter().collect()
}

/// None is over an edge or over the next one.
fn apart(all: &[Bounds<Pixels>], left: Pixels, right: Pixels) -> bool {
    all.iter()
        .all(|it| it.left() >= left && it.right() <= right)
        && all.windows(2).all(|two| two[0].right() <= two[1].left())
}

/// A command that can be allowed in this chat. Without its folder it can't, and
/// has a button less.
fn repeated(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> serde_json::Value {
    // As the turn's process names it.
    let folder = |app: &Axio, _: &gpui::App| {
        let root = app.project().root.canonicalize().unwrap();
        axio_files::names::without_prefix(root.to_str().unwrap())
    };
    let mut asks = command(1);
    asks["repeat"] = true.into();
    asks["folder"] = handle.read_with(cx, folder).unwrap().into();
    asks
}

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> Vec<String> {
    let window = AnyWindowHandle::from(handle);
    let before = window.update(cx, |_, w, _| w.viewport_size()).unwrap();
    let mut wrong = Vec::new();
    for (width, height) in [(1024., 720.), (730., 470.)] {
        prepare_viewport(window, size(px(width), px(height)), cx).await;
        for percent in [100, 150] {
            text_size(handle, cx, percent);
            let mut expect = |what: &str, right: bool, all: &[Bounds<Pixels>]| {
                let what = format!("{what} at {width} by {height} and {percent} %");
                eprintln!("{what}: {right}, {all:?}");
                if !right {
                    wrong.push(what);
                }
            };
            let sidebar = handle
                .read_with(cx, |app, _| {
                    crate::ui::sidebar_width(app.layout.sidebar_width, px(width))
                })
                .unwrap();
            let edge = sidebar - px(18.);
            let commands = along(handle, cx, ["commands".into()]).expect("no Commands");
            expect("Commands", apart(&commands, px(12.), edge), &commands);

            act(handle, cx, Command::Chats(chats::Command::Search));
            handle
                .update(cx, |app, _, cx| {
                    app.field.set("zebra", (99, "Search"), 5, "", cx)
                })
                .unwrap();
            draw(handle, cx);
            for id in ["cancel", "search-saved"] {
                let button = along(handle, cx, [id.into()]).expect(id);
                expect(id, apart(&button, px(12.), edge), &button);
            }
            act(handle, cx, Command::CancelField);

            let mut turn = Turn::new(handle, "review", cx);
            turn.says(repeated(handle, cx));
            until(handle, cx, "the command", asked(Some(1))).await;
            let run = handle.read_with(cx, |app, _| app.project().chat().agent.target());
            let run = run.unwrap().unwrap();
            let own = |name| named(name, run, 1);
            // With less height it has to be opened first.
            let [stop, note, decline] = ["stop".into(), own("decline-note"), own("decline")];
            let [allow, approve] = [own("allow-command"), own("approve")];
            let first = [stop.clone(), note.clone(), decline.clone()];
            let whole = along(handle, cx, [stop, note, decline, allow, approve]);
            let [a, b, c] = first;
            let shut = || along(handle, cx, [a, b, c, "review-action".into()]);
            let buttons = whole.or_else(shut).expect("a button is missing");
            let whole = apart(&buttons, sidebar, px(width - 8.));
            expect("A question's buttons", whole, &buttons);
            turn.leave(handle, cx);
        }
    }
    text_size(handle, cx, 100);
    prepare_viewport(window, before, cx).await;

    // Beside a file, a command that can be repeated has the most buttons.
    let mut turn = Turn::new(handle, "review", cx);
    turn.says(repeated(handle, cx));
    until(handle, cx, "the command", asked(Some(1))).await;
    let run = handle.read_with(cx, |app, _| app.project().chat().agent.target());
    act(handle, cx, Command::Files(files::Command::Toggle));
    review_row(handle, cx, run.unwrap().unwrap(), 1);
    act(handle, cx, Command::Files(files::Command::Toggle));
    turn.leave(handle, cx);
    wrong
}
