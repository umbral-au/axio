// Changes is open while an agent works. The list follows the files, and what
// a person reads there stays where it is.
use super::access::{answer, until};
use super::interaction::{click, draw, next_lines};
use super::{AsyncApp, Axio, Command, WindowHandle, list_key};
use crate::changes::{Scope, Snapshot};
use gpui::{Pixels, point, px};
use serde_json::{Value, json};
use std::path::Path;

fn list(app: &Axio) -> &Snapshot {
    app.project().snapshot.as_ref().unwrap().as_ref().unwrap()
}

fn row(app: &Axio, path: &str) -> Option<usize> {
    list(app).files.iter().position(|f| f.path == path)
}

fn settled(app: &Axio) -> bool {
    let p = app.project();
    !p.comparing && !p.inspecting && !p.work.running()
}

// Where the file's row is in the window.
fn top(handle: WindowHandle<Axio>, cx: &mut AsyncApp, path: &str) -> Pixels {
    draw(handle, cx);
    handle
        .read_with(cx, |app, _| {
            let scroll = &app.project().change_scroll;
            let bounds = scroll.bounds_for_item(row(app, path).unwrap() + 1);
            bounds.unwrap().top() + scroll.offset().y
        })
        .unwrap()
}

fn write(path: &str) -> Value {
    json!({"tool_call":{"id":path,"name":"write_file","arguments":{"path":path,"content":"tide\n"}}})
}

// The first turn asks what it may do, and the later ones do the same.
// Each reply's calls run once that reply is complete.
async fn send(handle: WindowHandle<Axio>, cx: &mut AsyncApp, mut replies: Vec<Value>) {
    replies.push(json!([{"text":"Finished."}]));
    let replies = json!({"replies":replies});
    let file = std::env::var_os("AXIO_DEV_SCRIPT").unwrap();
    std::fs::write(file, replies.to_string()).unwrap();
    let asks = handle
        .update(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            app.editor.raw.borrow_mut().insert("go on");
            app.act(Command::Ask, w, cx);
            app.confirming
        })
        .unwrap();
    if asks {
        draw(handle, cx);
        answer(handle, cx, 3).await;
    }
}

fn act(handle: WindowHandle<Axio>, cx: &mut AsyncApp, command: Command) {
    handle
        .update(cx, |app, w, cx| app.act(command, w, cx))
        .unwrap();
}

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let root = handle
        .read_with(cx, |app, _| app.project().root.clone())
        .unwrap();
    act(handle, cx, Command::Changes);
    until(handle, cx, "the first list", settled).await;
    handle
        .read_with(cx, |app, _| {
            assert!(app.project().change_scope == Scope::All && list(app).nothing());
        })
        .unwrap();

    // Nobody presses Refresh in this trial.
    send(
        handle,
        cx,
        vec![
            json!([write("first.txt")]),
            json!([{"pause_ms": 1500}, write("second.txt")]),
        ],
    )
    .await;
    until(handle, cx, "a new file in Changes during the turn", |app| {
        assert!(!settled(app) || row(app, "first.txt").is_some());
        row(app, "first.txt").is_some()
    })
    .await;
    handle
        .read_with(cx, |app, _| {
            assert!(app.work().running() && row(app, "second.txt").is_none());
        })
        .unwrap();
    until(handle, cx, "the end of the turn", settled).await;
    handle
        .read_with(cx, |app, _| {
            assert!(row(app, "second.txt").is_some() && !app.project().stale);
        })
        .unwrap();

    let long: String = (1..=900).map(|n| format!("tide {n}\n")).collect();
    std::fs::write(root.join("long.txt"), long).unwrap();
    act(handle, cx, Command::Compare);
    until(handle, cx, "a long file", settled).await;
    send(
        handle,
        cx,
        vec![
            json!([{"pause_ms": 1500}, write("early.txt")]),
            json!([{"pause_ms": 500}, write("later.txt")]),
        ],
    )
    .await;
    let at = point(px(0.), top(handle, cx, "long.txt") + px(16.));
    let left = handle
        .read_with(cx, |app, _| app.project().change_scroll.bounds().left())
        .unwrap();
    click(handle, cx, at + point(left + px(60.), px(0.)), 1);
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.project().patch, row(app, "long.txt"));
            let page = app.project().page_target(app.index, 1).unwrap();
            app.act(Command::PatchPage(page), w, cx);
            let scroll = &app.project().change_scroll;
            scroll.set_offset(point(px(0.), px(-600.)));
        })
        .unwrap();
    let before = top(handle, cx, "long.txt");
    for name in ["early.txt", "later.txt"] {
        until(handle, cx, name, |app| row(app, name).is_some()).await;
        assert_eq!(
            top(handle, cx, "long.txt"),
            before,
            "{name} moved the patch"
        );
        handle
            .read_with(cx, |app, _| {
                let p = app.project();
                assert_eq!((p.patch, p.patch_page()), (row(app, "long.txt"), 1));
            })
            .unwrap();
    }
    until(handle, cx, "the end of the turn", settled).await;
    assert_eq!(top(handle, cx, "long.txt"), before);
    // The keyboard is still on the row that was clicked.
    list_key(handle, cx, "enter");
    handle
        .read_with(cx, |app, _| assert_eq!(app.project().patch, None))
        .unwrap();

    // A file that changes again waits until its patch is closed.
    let open = handle.read_with(cx, |app, _| row(app, "long.txt")).unwrap();
    act(handle, cx, Command::Patch(open.unwrap()));
    until(handle, cx, "an open patch", settled).await;
    let command = json!({"command":"echo tide> long.txt"});
    send(
        handle,
        cx,
        vec![json!([{"tool_call":{"id":"s","name":"shell","arguments":command}}])],
    )
    .await;
    until(handle, cx, "the command", settled).await;
    handle
        .read_with(cx, |app, _| {
            let file = row(app, "long.txt").unwrap();
            assert_eq!(app.project().patch, Some(file));
            assert_eq!(list(app).files[file].added, 900);
            assert!(app.project().stale);
        })
        .unwrap();
    act(handle, cx, Command::Patch(open.unwrap()));
    until(handle, cx, "the newer patch", settled).await;
    handle
        .update(cx, |app, w, cx| {
            let file = row(app, "long.txt").unwrap();
            assert_eq!(list(app).files[file].added, 1);
            assert!(!app.project().stale);
            // Another view chosen during a refresh waits for that one to end.
            app.project_mut().stale = true;
            app.refresh_changes(w, cx);
            assert!(app.project().inspecting && !app.project().comparing);
            app.act(Command::CompareScope(Scope::Staged), w, cx);
            assert!(app.project().comparing);
        })
        .unwrap();
    until(handle, cx, "the staged files", settled).await;
    // It stays chosen after the pane was closed.
    act(handle, cx, Command::Changes);
    act(handle, cx, Command::Changes);
    until(handle, cx, "the same view", settled).await;
    handle
        .read_with(cx, |app, _| {
            assert!(app.project().change_scope == Scope::Staged && list(app).nothing());
        })
        .unwrap();
    long_change(handle, cx, &root).await;
    eprintln!("Live changes passed. New files, an open patch, focus and one reader at a time.");
}

// Three small edits far apart in a file of 3,000 lines, and nothing else.
async fn long_change(handle: WindowHandle<Axio>, cx: &mut AsyncApp, root: &Path) {
    let chart = root.join("chart.txt");
    let old = std::fs::read_to_string(&chart).unwrap();
    let added: String = (1..=450).map(|n| format!("reef {n}\n")).collect();
    let new = old
        .replace("mark 10\n", "shoal 10\n")
        .replace("mark 1000\n", &format!("mark 1000\n{added}"))
        .replace("mark 2001\nmark 2002\n", "");
    std::fs::write(&chart, new).unwrap();
    act(handle, cx, Command::CompareScope(Scope::Unstaged));
    until(handle, cx, "the long change", settled).await;
    let file = handle.read_with(cx, |app, _| row(app, "chart.txt"));
    let file = file.unwrap().unwrap();
    handle
        .read_with(cx, |app, _| {
            let file = &list(app).files[file];
            assert_eq!((file.added, file.removed), (451, 3));
        })
        .unwrap();
    act(handle, cx, Command::Patch(file));
    let shown = next_lines(handle, cx);
    handle
        .read_with(cx, |app, _| {
            let file = &list(app).files[file];
            assert_eq!((app.project().patch_page(), file.pages.count()), (1, 2));
            assert_eq!(shown, file.patch.lines().count() - 400);
        })
        .unwrap();
}
