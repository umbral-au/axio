// Changes is open while an agent works. The list follows the files, and what
// a person reads there stays where it is.
use super::access::{answer, until};
use super::interaction::{click, draw, next_lines, patch_actions, wait_for_answer};
use super::{AsyncApp, Axio, Command, WindowHandle, list_key};
use crate::changes::{Scope, Snapshot};
use crate::{changes, chats, turns};
use gpui::{AnyWindowHandle, Pixels, point, px};
use serde_json::{Value, json};
use std::path::Path;

fn list(app: &Axio) -> &Snapshot {
    app.project()
        .changes
        .snapshot
        .as_ref()
        .unwrap()
        .as_ref()
        .unwrap()
}

fn row(app: &Axio, path: &str) -> Option<usize> {
    list(app).files.iter().position(|f| f.path == path)
}

fn settled(app: &Axio) -> bool {
    let p = app.project();
    !p.changes.comparing && !p.changes.inspecting && !p.work.running()
}

// Where the file's row is in the window.
fn top(handle: WindowHandle<Axio>, cx: &mut AsyncApp, path: &str) -> Pixels {
    draw(handle, cx);
    handle
        .read_with(cx, |app, _| {
            let scroll = &app.project().changes.scroll;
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
            app.act(Command::Turns(turns::Command::Ask), w, cx);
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
    act(handle, cx, Command::Changes(changes::Command::Toggle));
    until(handle, cx, "the first list", settled).await;
    handle
        .read_with(cx, |app, _| {
            assert!(app.project().changes.scope == Scope::All && list(app).nothing());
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
            assert!(row(app, "second.txt").is_some() && !app.project().changes.stale);
        })
        .unwrap();

    let long: String = (1..=900).map(|n| format!("tide {n}\n")).collect();
    std::fs::write(root.join("long.txt"), long).unwrap();
    act(handle, cx, Command::Changes(changes::Command::Compare));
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
        .read_with(cx, |app, _| app.project().changes.scroll.bounds().left())
        .unwrap();
    click(handle, cx, at + point(left + px(60.), px(0.)), 1);
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.project().changes.patch, row(app, "long.txt"));
            let why = app.project().index_refusal();
            let working = "Can’t stage long.txt while an agent is working.";
            assert_eq!(why.as_deref(), Some(working));
            let page = app.project().page_target(app.index, 1).unwrap();
            app.act(Command::Changes(changes::Command::PatchPage(page)), w, cx);
            let scroll = &app.project().changes.scroll;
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
                assert_eq!((p.changes.patch, p.patch_page()), (row(app, "long.txt"), 1));
            })
            .unwrap();
    }
    until(handle, cx, "the end of the turn", settled).await;
    assert_eq!(top(handle, cx, "long.txt"), before);
    // The keyboard is still on the row that was clicked.
    list_key(handle, cx, "enter");
    handle
        .read_with(cx, |app, _| assert_eq!(app.project().changes.patch, None))
        .unwrap();

    // A file that changes again waits until its patch is closed.
    let open = handle.read_with(cx, |app, _| row(app, "long.txt")).unwrap();
    act(
        handle,
        cx,
        Command::Changes(changes::Command::Patch(open.unwrap())),
    );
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
            assert_eq!(app.project().changes.patch, Some(file));
            assert_eq!(list(app).files[file].added, 900);
            assert!(app.project().changes.stale);
        })
        .unwrap();
    act(
        handle,
        cx,
        Command::Changes(changes::Command::Patch(open.unwrap())),
    );
    until(handle, cx, "the newer patch", settled).await;
    handle
        .update(cx, |app, w, cx| {
            let file = row(app, "long.txt").unwrap();
            assert_eq!(list(app).files[file].added, 1);
            assert!(!app.project().changes.stale);
            // Another view chosen during a refresh waits for that one to end.
            app.project_mut().changes.stale = true;
            app.refresh_changes(w, cx);
            assert!(app.project().changes.inspecting && !app.project().changes.comparing);
            app.act(
                Command::Changes(changes::Command::CompareScope(Scope::Staged)),
                w,
                cx,
            );
            assert!(app.project().changes.comparing);
        })
        .unwrap();
    until(handle, cx, "the staged files", settled).await;
    // It stays chosen after the pane was closed.
    act(handle, cx, Command::Changes(changes::Command::Toggle));
    act(handle, cx, Command::Changes(changes::Command::Toggle));
    until(handle, cx, "the same view", settled).await;
    handle
        .read_with(cx, |app, _| {
            assert!(app.project().changes.scope == Scope::Staged && list(app).nothing());
        })
        .unwrap();
    back_by_name(handle, cx);
    opened_rows(handle, cx, &root).await;
    long_change(handle, cx, &root).await;
    stage_and_commit(handle, cx, &root).await;
    eprintln!("Live changes passed. New files, an open patch, focus and one reader at a time.");
}

// Commands finds a chat by its name from anywhere.
fn back_by_name(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, w, cx| {
            let (project, chat) = (app.index, app.project().selected);
            let name = app.project().chat().label();
            app.act(Command::Chats(chats::Command::New), w, cx);
            assert_ne!(app.project().selected, chat);
            app.act(Command::Commands, w, cx);
            app.field
                .set(&name, (8, "Search commands"), name.len(), "", cx);
            app.update_picker(0, w, cx);
            app.choose(w, cx);
            assert!(app.picker.is_none(), "Commands did not find {name}");
            assert_eq!((app.index, app.project().selected), (project, chat));
        })
        .unwrap();
}

// The next file opens where it was clicked although the long one above it
// closes, and one far down moves up so that its change can be read.
async fn opened_rows(handle: WindowHandle<Axio>, cx: &mut AsyncApp, root: &Path) {
    let long: String = (1..=900).map(|n| format!("tide {n}\n")).collect();
    let names = ["a-coast.txt", "m-reef.txt"];
    // Rows below the second file let it be scrolled up.
    let small: Vec<_> = (10..40).map(|n| format!("z-{n}.txt")).collect();
    for name in names {
        std::fs::write(root.join(name), &long).unwrap();
    }
    for name in &small {
        std::fs::write(root.join(name), "tide\n").unwrap();
    }
    act(
        handle,
        cx,
        Command::Changes(changes::Command::CompareScope(Scope::All)),
    );
    until(handle, cx, "two long files", settled).await;
    let find = |cx: &mut AsyncApp, name: &str| {
        let file = handle.read_with(cx, |app, _| row(app, name));
        file.unwrap().unwrap()
    };
    let (first, last) = (find(cx, names[0]), find(cx, names[1]));
    let view = handle
        .read_with(cx, |app, _| app.project().changes.scroll.bounds())
        .unwrap();
    for (share, stays) in [(0.2, true), (0.8, false)] {
        act(handle, cx, Command::Changes(changes::Command::Patch(first)));
        let shown = view.top() + view.size.height * share;
        let from = top(handle, cx, names[1]);
        handle
            .read_with(cx, |app, _| {
                assert_eq!(app.project().changes.patch, Some(first));
                let scroll = &app.project().changes.scroll;
                scroll.set_offset(scroll.offset() + point(px(0.), shown - from));
            })
            .unwrap();
        assert!((top(handle, cx, names[1]) - shown).abs() <= px(1.));
        act(handle, cx, Command::Changes(changes::Command::Patch(last)));
        let expected = if stays { shown } else { view.top() };
        let now = top(handle, cx, names[1]);
        assert!(
            (now - expected).abs() <= px(1.),
            "a file clicked at {shown:?} opened at {now:?}"
        );
        act(handle, cx, Command::Changes(changes::Command::Patch(last)));
        draw(handle, cx);
    }
    for name in names.into_iter().chain(small.iter().map(String::as_str)) {
        std::fs::remove_file(root.join(name)).unwrap();
    }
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
    act(
        handle,
        cx,
        Command::Changes(changes::Command::CompareScope(Scope::Unstaged)),
    );
    until(handle, cx, "the long change", settled).await;
    let file = handle.read_with(cx, |app, _| row(app, "chart.txt"));
    let file = file.unwrap().unwrap();
    handle
        .read_with(cx, |app, _| {
            let file = &list(app).files[file];
            assert_eq!((file.added, file.removed), (451, 3));
        })
        .unwrap();
    act(handle, cx, Command::Changes(changes::Command::Patch(file)));
    let shown = next_lines(handle, cx);
    handle
        .read_with(cx, |app, _| {
            let file = &list(app).files[file];
            assert_eq!((app.project().patch_page(), file.pages.count()), (1, 2));
            assert_eq!(shown, file.patch.lines().count() - 400);
        })
        .unwrap();
}

fn checked(app: &Axio) -> bool {
    settled(app) && app.git_check.is_none() && !app.project().changes.git_writing
}

async fn confirm(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    until(handle, cx, "the check before writing", checked).await;
    draw(handle, cx);
    let asked = AnyWindowHandle::from(handle).update(cx, |_, w, _| w.has_active_prompt());
    let notice = handle.read_with(cx, |app, _| app.notice.text.clone());
    assert!(asked.unwrap(), "no question: {}", notice.unwrap());
    list_key(handle, cx, "tab");
    list_key(handle, cx, "enter");
    wait_for_answer(handle, cx).await;
    until(handle, cx, "the new list", checked).await;
}

pub fn git(root: &Path, args: &[&str]) -> String {
    let run = std::process::Command::new("git")
        .args(args)
        .current_dir(root)
        .output();
    let run = run.unwrap();
    assert!(run.status.success(), "git {args:?}");
    String::from_utf8(run.stdout).unwrap()
}

// The open patch of two pages is staged by its button and committed. A file
// with a line that is shortened on screen gets a reason in the same place.
async fn stage_and_commit(handle: WindowHandle<Axio>, cx: &mut AsyncApp, root: &Path) {
    let actions = patch_actions(handle, cx);
    assert_eq!(actions.len(), 2, "no button to stage a long change");
    click(handle, cx, actions[1].center(), 1);
    confirm(handle, cx).await;
    assert_eq!(git(root, &["diff", "--name-only"]), "");
    act(
        handle,
        cx,
        Command::Changes(changes::Command::CompareScope(Scope::Staged)),
    );
    until(handle, cx, "the staged change", checked).await;

    std::fs::write(root.join("wide.json"), "7,".repeat(600)).unwrap();
    git(root, &["add", "wide.json"]);
    act(handle, cx, Command::Changes(changes::Command::Compare));
    until(handle, cx, "both staged files", checked).await;
    act(handle, cx, Command::Changes(changes::Command::CommitStaged));
    let why = "Can’t commit here because wide.json has a line too long to show whole.";
    handle
        .read_with(cx, |app, _| {
            // Said beside the button and again before a message is typed.
            assert_eq!(app.project().commit_refusal().unwrap(), why);
            let said = app
                .picker
                .as_ref()
                .unwrap()
                .shown::<changes::CommitMessage>()
                .unwrap()
                .0
                .error
                .as_ref();
            assert_eq!(said.unwrap(), &(app.field.revision(), why.to_owned()));
        })
        .unwrap();
    act(handle, cx, Command::CancelField);
    git(root, &["reset", "-q", "--", "wide.json"]);
    act(handle, cx, Command::Changes(changes::Command::Compare));
    until(handle, cx, "one staged file", checked).await;
    act(handle, cx, Command::Changes(changes::Command::CommitStaged));
    handle
        .update(cx, |app, w, cx| {
            let text = "feat: chart the reef";
            app.field.set(text, (0, "Draft"), text.len(), "", cx);
            app.choose(w, cx);
        })
        .unwrap();
    confirm(handle, cx).await;
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.notice.text, "Committed locally.")
        })
        .unwrap();
    assert_eq!(
        git(root, &["show", "--format=%s", "--numstat"]),
        "feat: chart the reef\n\n451\t3\tchart.txt\n"
    );

    act(
        handle,
        cx,
        Command::Changes(changes::Command::CompareScope(Scope::All)),
    );
    until(handle, cx, "the last list", checked).await;
    let wide = handle.read_with(cx, |app, _| row(app, "wide.json"));
    act(
        handle,
        cx,
        Command::Changes(changes::Command::Patch(wide.unwrap().unwrap())),
    );
    // The reason takes the place of the button, inside the pane.
    let actions = patch_actions(handle, cx);
    handle
        .read_with(cx, |app, _| {
            assert!(app.project().index_target(app.index).is_none());
            let why = app.project().index_refusal().unwrap();
            assert!(why.starts_with("Can’t stage wide.json here"), "{why}");
            let pane = app.project().changes.scroll.bounds();
            assert_eq!(actions.len(), 2, "no reason was drawn");
            assert!(actions[1].size.width > px(100.) && actions[1].right() <= pane.right());
        })
        .unwrap();
}
