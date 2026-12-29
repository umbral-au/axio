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
    // A project with a shell stays open, so this one ends before the project.
    let shell = handle
        .read_with(cx, |app, _| {
            assert_eq!(app.work().terminals.list().count(), 1);
            app.work().terminals.current().unwrap()
        })
        .unwrap();
    act(handle, cx, Command::CloseTerminal(shell));
    answer(handle, cx, 1).await;
    draw(handle, cx);
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.work().terminals.list().count(), 0);
        })
        .unwrap();
    std::fs::remove_file(bin.join("signed-out")).unwrap();
    press(handle, cx, "read-pull");
}

/// Waits until Changes has read the project. Before that it can't close.
async fn compared(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    until(handle, cx, "the changes", |app| {
        !app.project().comparing && !app.project().inspecting
    })
    .await;
    draw(handle, cx);
}

/// The made-up gh that waits, once it has written its whole number.
fn waiting(bin: &Path) -> Option<String> {
    let text = std::fs::read_to_string(bin.join("waits")).ok()?;
    Some(text.strip_suffix('\n')?.to_owned())
}

fn lives(process: &str) -> bool {
    let mut ask = std::process::Command::new("sh");
    ask.args(["-c", "kill -0 \"$0\" 2>/dev/null", process]);
    ask.status().unwrap().success()
}

/// A look goes on behind another project and ends with its own.
async fn closes(handle: WindowHandle<Axio>, cx: &mut AsyncApp, bin: &Path, root: &Path) {
    std::fs::write(bin.join("slow"), "").unwrap();
    act(handle, cx, Command::PullRequest(Action::Look));
    until(handle, cx, "gh to wait", |_| waiting(bin).is_some()).await;
    let gh = waiting(bin).unwrap();
    act(handle, cx, Command::Project(0));
    let works = |app: &Axio| app.pulls.work(root).is_some();
    assert!(handle.read_with(cx, |app, _| works(app)).unwrap());
    act(handle, cx, Command::Project(1));
    compared(handle, cx).await;
    assert!(lives(&gh), "gh ended before its project");
    act(handle, cx, Command::CloseProject);
    handle
        .read_with(cx, |app, _| {
            assert!(app.confirming, "not closed: {:?}", app.notice.problem);
        })
        .unwrap();
    answer(handle, cx, 1).await;
    assert!(!handle.read_with(cx, |app, _| works(app)).unwrap());
    until(handle, cx, "gh to end", |_| !lives(&gh)).await;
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
    compared(handle, cx).await;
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
