// Shows the pull request of a branch through the real buttons.
// A made-up gh stands in for GitHub, so nothing leaves the device.
use super::access::{answer, until};
use super::interaction::draw;
use super::pictures::{act, told};
use super::{AsyncApp, Axio, Command, WindowHandle};
use crate::changes::pull_request::{Action, Pull, State};
use crate::runner::press;
use std::path::{Path, PathBuf};

const BRANCH: &str = "tide-fix";

/// Signed out, a new tab gets the command. Nobody presses Return for you.
async fn sign_in(handle: WindowHandle<Axio>, cx: &mut AsyncApp, bin: &Path) {
    std::fs::write(bin.join("signed-out"), "").unwrap();
    press(handle, cx, "show-pull");
    until(handle, cx, "the way to sign in", |app| {
        let row = app.pulls.row(&app.project().root);
        row.and_then(|row| row.note.as_ref())
            .is_some_and(|note| note.sign_in.is_some())
    })
    .await;
    draw(handle, cx);
    press(handle, cx, "sign-in-gh");
    until(handle, cx, "the command in a new tab", |app| {
        let shell = app.work().shell();
        shell.is_some_and(|shell| {
            let screen = shell.parser.screen().contents();
            screen
                .replace('\n', "")
                .contains("gh auth login --hostname github.example")
        })
    })
    .await;
    let asked = std::fs::read_to_string(bin.join("asked")).unwrap();
    assert!(!asked.contains("auth login"), "the command has run");
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.work().terminals.list().count(), 1);
            app.toggle_terminal(w, cx);
        })
        .unwrap();
    draw(handle, cx);
    std::fs::remove_file(bin.join("signed-out")).unwrap();
    press(handle, cx, "read-pull");
}

/// A look goes on behind another project and ends with its own.
async fn closes(handle: WindowHandle<Axio>, cx: &mut AsyncApp, bin: &Path, root: &Path) {
    std::fs::write(bin.join("slow"), "").unwrap();
    act(handle, cx, Command::PullRequest(Action::Look));
    let waits = bin.join("waits");
    until(handle, cx, "gh to wait", |_| waits.exists()).await;
    act(handle, cx, Command::Project(0));
    let works = |app: &Axio| app.pulls.work(root).is_some();
    assert!(handle.read_with(cx, |app, _| works(app)).unwrap());
    act(handle, cx, Command::Project(1));
    act(handle, cx, Command::CloseProject);
    answer(handle, cx, 1).await;
    let ended = bin.join("ended");
    until(handle, cx, "gh to end", |_| ended.exists()).await;
    draw(handle, cx);
    handle
        .read_with(cx, |app, _| {
            assert!(app.projects.iter().all(|p| p.root != root));
            assert!(!works(app) && app.pulls.row(root).is_none());
        })
        .unwrap();
}

async fn shows(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    what: &str,
    is: impl Fn(&Pull) -> bool,
) {
    until(handle, cx, what, |app| {
        assert_eq!(app.notice.problem, None);
        let row = app.pulls.row(&app.project().root).unwrap();
        row.pull(BRANCH).is_some_and(&is)
    })
    .await;
    draw(handle, cx);
}

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let bin = PathBuf::from(std::env::var_os("AXIO_TRIAL_GH").unwrap());
    let root = handle
        .read_with(cx, |app, _| app.project().root.clone())
        .unwrap();
    act(handle, cx, Command::Changes);
    until(handle, cx, "the changes", |app| {
        !app.project().comparing && !app.project().inspecting
    })
    .await;
    draw(handle, cx);
    assert!(!bin.join("asked").exists(), "gh was asked before a click");

    sign_in(handle, cx, &bin).await;
    shows(handle, cx, "the pull request", |pull| {
        pull.number == 12 && pull.state == State::Draft
    })
    .await;

    // GitHub's own page opens only after a click, here in words alone.
    press(handle, cx, "browse-pull");
    told(handle, cx, "Trial address: https://github.example/example").await;

    // Another look shows what has changed.
    let list = std::fs::read_to_string(bin.join("list.json")).unwrap();
    std::fs::write(bin.join("list.json"), list.replace("true", "false")).unwrap();
    press(handle, cx, "show-pull");
    shows(handle, cx, "the new state", |pull| {
        pull.state == State::Open
    })
    .await;
    closes(handle, cx, &bin, &root).await;
    eprintln!("Pull requests passed.");
}
