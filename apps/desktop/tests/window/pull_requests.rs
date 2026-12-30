// Pushes a branch and opens its pull request through the real buttons. A
// made-up gh stands in for GitHub, and a made-up ssh leads to a bare
// repository beside the project, so nothing leaves the device.
use super::access::{answer, click_to_the_front, until};
use super::interaction::draw;
use super::pictures::{act, told};
use super::worktree_setup::row;
use super::{AsyncApp, Axio, Command, WindowHandle, list_key};
use crate::changes::pull_request::{Action, says};
use crate::runner::press;
use crate::{activity, changes, chats, terminal, turns};
use gpui::Focusable;
use std::path::{Path, PathBuf};

const BRANCH: &str = "tide-fix";

fn git(root: &Path, args: &[&str]) -> String {
    let run = std::process::Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .unwrap();
    assert!(run.status.success(), "git {args:?}");
    String::from_utf8(run.stdout).unwrap().trim().to_owned()
}

/// Waits for the review of what leaves this computer.
async fn form(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> String {
    until(handle, cx, "the review", |app| {
        assert_eq!(app.notice.problem, None);
        app.pulls.form(&app.project().root).is_some()
    })
    .await;
    draw(handle, cx);
    // The first field takes the keyboard on the next frame.
    draw(handle, cx);
    handle
        .read_with(cx, |app, _| {
            let form = app.pulls.form(&app.project().root).unwrap();
            says(&form.plan, 50).join("\n")
        })
        .unwrap()
}

/// Waits for the question before anything leaves, and agrees or not.
async fn question(handle: WindowHandle<Axio>, cx: &mut AsyncApp, agree: bool) {
    until(handle, cx, "the question", |app| app.confirming).await;
    draw(handle, cx);
    answer(handle, cx, agree.into()).await;
    draw(handle, cx);
}

/// Signed out, a new tab gets the command. Nobody presses Return for you.
async fn sign_in(handle: WindowHandle<Axio>, cx: &mut AsyncApp, bin: &Path) {
    std::fs::write(bin.join("signed-out"), "").unwrap();
    press(handle, cx, "open-pull");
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
    act(
        handle,
        cx,
        Command::Terminal(terminal::Command::Close(shell)),
    );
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

async fn closed(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    until(handle, cx, "the review to close", |app| {
        let root = &app.project().root;
        if let Some(form) = app.pulls.form(root) {
            let said = form.problem.as_ref().map(|note| note.text.as_str());
            assert!(said.is_none() || app.pulls.work(root).is_some(), "{said:?}");
        }
        app.pulls.form(root).is_none() && app.pulls.work(root).is_none()
    })
    .await;
    draw(handle, cx);
}

/// Waits until Changes has read the project. Before that it can't close.
async fn compared(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    until(handle, cx, "the changes", |app| {
        !app.project().changes.comparing && !app.project().changes.inspecting
    })
    .await;
    draw(handle, cx);
}

fn title(app: &Axio) -> String {
    app.pulls.editors().next().unwrap().text()
}

async fn offers(handle: WindowHandle<Axio>, cx: &mut AsyncApp, expected: Option<&str>) {
    until(handle, cx, "the next offer", |app| {
        let row = app.pulls.row(&app.project().root).unwrap();
        row.offer(BRANCH).as_deref() == expected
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

/// The click that brings the window back stops a look from Commands.
async fn stops(handle: WindowHandle<Axio>, cx: &mut AsyncApp, bin: &Path) {
    std::fs::write(bin.join("slow"), "").unwrap();
    act(
        handle,
        cx,
        Command::Changes(changes::Command::PullRequest(Action::Look)),
    );
    until(handle, cx, "gh to wait", |_| waiting(bin).is_some()).await;
    let gh = waiting(bin).unwrap();
    act(handle, cx, Command::Commands);
    let label = "Stop pull request work";
    handle
        .update(cx, |app, w, cx| {
            app.field.set(label, (12, "Commands"), label.len(), "", cx);
            app.update_picker(0, w, cx);
        })
        .unwrap();
    let place = row(handle, cx, label);
    click_to_the_front(handle, cx, place, true);
    let goes_on = |app: &Axio, _: &gpui::App| {
        let work = app.pulls.work(&app.project().root);
        work.is_some_and(|work| !work.stop.asked())
    };
    let goes_on = handle.read_with(cx, goes_on).unwrap();
    assert!(!goes_on, "{label} needs a second click");
    until(handle, cx, "gh to end", |app| {
        !lives(&gh) && app.pulls.work(&app.project().root).is_none()
    })
    .await;
    std::fs::remove_file(bin.join("waits")).unwrap();
}

/// A look goes on behind another project and ends with its own.
async fn closes(handle: WindowHandle<Axio>, cx: &mut AsyncApp, bin: &Path, root: &Path) {
    std::fs::write(bin.join("slow"), "").unwrap();
    act(
        handle,
        cx,
        Command::Changes(changes::Command::PullRequest(Action::Look)),
    );
    until(handle, cx, "gh to wait", |_| waiting(bin).is_some()).await;
    let gh = waiting(bin).unwrap();
    act(handle, cx, Command::Chats(chats::Command::Project(0)));
    let works = |app: &Axio| app.pulls.work(root).is_some();
    assert!(handle.read_with(cx, |app, _| works(app)).unwrap());
    act(handle, cx, Command::Chats(chats::Command::Project(1)));
    compared(handle, cx).await;
    assert!(lives(&gh), "gh ended before its project");
    act(handle, cx, Command::Chats(chats::Command::CloseProject));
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
            assert!(app.pulls.form(root).is_none());
        })
        .unwrap();
}

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let bin = PathBuf::from(std::env::var_os("AXIO_TRIAL_GH").unwrap());
    let bare = bin.with_file_name("remote.git");
    let there = || git(&bare, &["rev-parse", BRANCH]);
    let root = handle
        .read_with(cx, |app, _| app.project().root.clone())
        .unwrap();
    act(handle, cx, Command::Changes(changes::Command::Toggle));
    compared(handle, cx).await;
    assert!(!bin.join("asked").exists(), "gh was asked before a click");

    sign_in(handle, cx, &bin).await;

    // The review names what leaves. Escape keeps the words for the next one.
    let says = form(handle, cx).await;
    assert!(says.contains("1 commit goes out:"), "{says}");
    assert!(says.contains("example/project on github.example, which is public."));
    handle
        .update(cx, |app, w, cx| {
            let fields: Vec<_> = app.pulls.editors().collect();
            assert!(fields[0].focused(w, cx), "the title has no keyboard");
            assert_eq!(fields[0].text(), "feat: follow the tide");
            fields[0].raw.borrow_mut().insert(" twice");
        })
        .unwrap();
    list_key(handle, cx, "tab");
    handle
        .update(cx, |app, w, cx| {
            assert!(app.pulls.editors().nth(1).unwrap().focused(w, cx));
        })
        .unwrap();
    list_key(handle, cx, "escape");
    closed(handle, cx).await;
    // Typing on in the prompt while GitHub answers keeps the keyboard there.
    press(handle, cx, "open-pull");
    handle
        .update(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            app.editor.raw.borrow_mut().insert("still typing");
        })
        .unwrap();
    form(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            assert!(app.editor.focused(w, cx), "the review took the keyboard");
            let title = app.pulls.editors().next().unwrap().view.clone();
            w.focus(&title.focus_handle(cx), cx);
        })
        .unwrap();
    draw(handle, cx);
    let kept = handle.read_with(cx, |app, _| title(app)).unwrap();
    assert_eq!(kept, "feat: follow the tide twice");
    press(handle, cx, "pull-draft");

    // The keyboard sends it, and the agent's prompt stays where it is.
    // Without the person's yes, nothing leaves.
    let send = crate::keys::hint("cmd-enter", "ctrl-enter");
    list_key(handle, cx, send);
    question(handle, cx, false).await;
    assert_eq!(git(&bare, &["branch", "--list", BRANCH]), "");
    // A yes given in front of another project is no yes for this one.
    list_key(handle, cx, send);
    until(handle, cx, "the question", |app| app.confirming).await;
    act(handle, cx, Command::Chats(chats::Command::Project(0)));
    answer(handle, cx, 1).await;
    act(handle, cx, Command::Chats(chats::Command::Project(1)));
    handle
        .read_with(cx, |app, _| {
            assert!(app.pulls.form(&root).is_some() && app.pulls.work(&root).is_none());
        })
        .unwrap();
    assert_eq!(git(&bare, &["branch", "--list", BRANCH]), "");
    handle
        .update(cx, |app, w, cx| {
            let title = app.pulls.editors().next().unwrap().view.clone();
            w.focus(&title.focus_handle(cx), cx);
        })
        .unwrap();
    draw(handle, cx);

    // In the released app the question is Axio's own too, and the keyboard is
    // on the button that does nothing.
    for key in ["space", "enter"] {
        handle
            .update(cx, |app, w, cx| {
                app.act(
                    Command::Changes(changes::Command::PullRequest(Action::Send)),
                    w,
                    cx,
                );
                assert!(app.confirming && w.has_active_prompt());
            })
            .unwrap();
        draw(handle, cx);
        list_key(handle, cx, key);
        until(handle, cx, "no to be taken", |app| !app.confirming).await;
        draw(handle, cx);
        assert_eq!(
            git(&bare, &["branch", "--list", BRANCH]),
            "",
            "{key} pushed"
        );
    }

    // Pushing works and opening doesn't, so only that is tried again.
    std::fs::write(bin.join("refuse"), "").unwrap();
    list_key(handle, cx, send);
    question(handle, cx, true).await;
    until(handle, cx, "the first result", |app| {
        let form = app.pulls.form(&app.project().root).unwrap();
        let said = form.problem.as_ref().map(|note| note.text.as_str());
        said.is_some_and(|said| said.starts_with("Pushed. The pull request couldn’t be opened:"))
    })
    .await;
    draw(handle, cx);
    assert_eq!(there(), git(&root, &["rev-parse", "HEAD"]));
    std::fs::remove_file(bin.join("refuse")).unwrap();
    press(handle, cx, "send-pull");
    let asks = handle.read_with(cx, |app, _| app.confirming).unwrap();
    assert!(!asks, "the same thing was asked twice");
    closed(handle, cx).await;
    told(handle, cx, "Opened pull request #12 in example/project").await;
    assert_eq!(there(), git(&root, &["rev-parse", "HEAD"]));
    let sent = std::fs::read(bin.join("sent")).unwrap();
    let sent: serde_json::Value = serde_json::from_slice(&sent).unwrap();
    assert_eq!(sent["title"], "feat: follow the tide twice");
    assert_eq!(sent["draft"], false);
    handle
        .read_with(cx, |app, _| {
            assert!(!app.project().changes.git_writing && !app.work().running());
            assert_eq!(app.editor.text(), "still typing");
        })
        .unwrap();

    // GitHub's own page opens only after a click, here in words alone.
    press(handle, cx, "browse-pull");
    told(handle, cx, "Trial address: https://github.example/example").await;

    // Another commit is offered, reviewed and joins the same pull request.
    let commit = ["commit", "-q", "--allow-empty", "-m", "fix: mind the ebb"];
    git(&root, &commit);
    let view = std::fs::read_to_string(bin.join("view.json")).unwrap();
    let head = git(&root, &["rev-parse", "HEAD~1"]);
    std::fs::write(bin.join("view.json"), view.replace(&"a".repeat(40), &head)).unwrap();
    act(
        handle,
        cx,
        Command::Changes(changes::Command::PullRequest(Action::Read)),
    );
    act(handle, cx, Command::Changes(changes::Command::Compare));
    offers(handle, cx, Some("Push 1 commit…")).await;
    // Whoever went on to Activity gets no question over it.
    press(handle, cx, "open-pull");
    act(handle, cx, Command::Activity(activity::Command::List));
    form(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            assert!(!app.confirming, "the push was asked for over a page");
            let page = app.page.as_ref().unwrap();
            assert!(
                page.list.focus.is_focused(w),
                "the review took the keyboard"
            );
            // Escape and Send stay off the review, even if the keyboard is
            // left in what the page covers.
            for cmd in [Command::CancelField, Command::Turns(turns::Command::Ask)] {
                w.focus(&app.dock_focus, cx);
                app.act(cmd, w, cx);
                assert!(!app.confirming, "a covered review was sent");
                let folder = &app.project().root;
                assert!(
                    app.pulls.form(folder).is_some(),
                    "a covered review was put away"
                );
            }
        })
        .unwrap();
    act(
        handle,
        cx,
        Command::Changes(changes::Command::PullRequest(Action::Cancel)),
    );
    closed(handle, cx).await;
    press(handle, cx, "open-pull");
    let says = form(handle, cx).await;
    assert!(says.contains("They join pull request #12 into main."));
    question(handle, cx, true).await;
    closed(handle, cx).await;
    told(handle, cx, "Pushed 1 commit to example/project").await;
    assert_eq!(there(), git(&root, &["rev-parse", "HEAD"]));

    // A failed check is named, and its page opens after a click.
    let view = std::fs::read_to_string(bin.join("view.json")).unwrap();
    let now = git(&root, &["rev-parse", "HEAD"]);
    let view = view.replace(&head, &now).replace("SUCCESS", "FAILURE");
    std::fs::write(bin.join("view.json"), view).unwrap();
    act(
        handle,
        cx,
        Command::Changes(changes::Command::PullRequest(Action::Read)),
    );
    until(handle, cx, "the failed check", |app| {
        let row = app.pulls.row(&app.project().root).unwrap();
        row.pull(BRANCH).is_some_and(|p| p.checks.failed == 1)
    })
    .await;
    offers(handle, cx, None).await;
    press(handle, cx, ("failed-check", 0usize));
    told(handle, cx, "/example/project/runs/1").await;
    stops(handle, cx, &bin).await;
    closes(handle, cx, &bin, &root).await;
    eprintln!("Pull requests passed.");
}
