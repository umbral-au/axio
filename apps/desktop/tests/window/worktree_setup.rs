// Sets up new worktrees through the real list, review, Git and shell, and
// sends a prompt after each. The fixture's script asks for one file change.
use super::access::{answer, click_to_the_front, finish, until};
use super::changes::git;
use super::interaction::draw;
use super::launch::write;
use super::pictures::{act, says};
use super::{AsyncApp, Axio, Command, WindowHandle, list_key, stay};
use crate::worktrees::setup::{Act, Change, Chooser};
use crate::worktrees::steps::Steps;
use crate::worktrees::switch::Worktrees;
use crate::{activity, chats, worktrees};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Types into the open list and takes the row that starts with `label`.
async fn pick(handle: WindowHandle<Axio>, cx: &mut AsyncApp, typed: &str, label: &str) {
    handle
        .update(cx, |app, w, cx| {
            app.field
                .set(typed, (34, "What new worktrees get"), typed.len(), "", cx);
            app.update_picker(0, w, cx);
            let list = app.picker.as_ref().unwrap();
            let shown = list.matches.first().map(|&i| list.entries[i].label.clone());
            assert!(
                shown.as_ref().is_some_and(|s| s.starts_with(label)),
                "{shown:?}"
            );
            app.choose(w, cx);
        })
        .unwrap();
    until(handle, cx, "the choice", |app| {
        app.picker.as_ref().is_some_and(|p| p.loading.is_none())
    })
    .await;
}

async fn choices(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    act(handle, cx, Command::Worktrees(worktrees::Command::SetUp));
    until(handle, cx, "the choices", |app| {
        let list = app.picker.as_ref();
        list.is_some_and(|p| p.shown::<Chooser>().is_some() && p.loading.is_none())
    })
    .await;
    draw(handle, cx);
}

async fn run_in_each(handle: WindowHandle<Axio>, cx: &mut AsyncApp, command: &str) {
    choices(handle, cx).await;
    pick(handle, cx, command, "Run ").await;
    act(handle, cx, Command::CancelField);
}

/// Sends a prompt from the first chat and returns the folder it is meant for.
async fn send(handle: WindowHandle<Axio>, cx: &mut AsyncApp, root: &Path, prompt: &str) -> PathBuf {
    act(handle, cx, Command::Chats(chats::Command::Show(1, 0)));
    write(handle, cx, prompt);
    act(handle, cx, Command::Worktrees(worktrees::Command::Send));
    until(handle, cx, "the review", |app| app.confirming).await;
    draw(handle, cx);
    answer(handle, cx, 3).await;
    root.with_file_name(prompt.to_lowercase().replace(' ', "-"))
}

/// Waits until the command runs. Every file was copied before that.
async fn under_way(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let (steps, said) = handle
            .read_with(cx, |app, _| {
                let steps = app.setting_up.as_ref().map(|s| s.steps());
                let said = (app.notice.text.clone(), app.notice.problem.clone());
                (steps.unwrap_or_default(), said)
            })
            .unwrap();
        let mut now = steps.iter().filter(|(_, word)| *word == "Now…");
        if now.any(|(step, _)| step.starts_with("Run ")) {
            break;
        }
        assert!(
            Instant::now() < end,
            "the command never ran: {steps:?} {said:?}"
        );
        cx.background_executor()
            .timer(Duration::from_millis(5))
            .await;
    }
    draw(handle, cx);
}

/// Where the row with this label is in the open list.
pub fn row(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    label: &str,
) -> gpui::Point<gpui::Pixels> {
    draw(handle, cx);
    let place = handle.read_with(cx, |app, _| {
        let list = app.picker.as_ref().unwrap();
        let mut rows = list.matches.iter().map(|&i| &list.entries[i].label);
        let n = rows.position(|it| it == label);
        let n = n.unwrap_or_else(|| panic!("no row says {label}"));
        list.scroll.bounds_for_item(n).unwrap().center()
    });
    place.unwrap()
}

fn mouse(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    position: gpui::Point<gpui::Pixels>,
    down: bool,
) {
    let event = if down {
        gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
            position,
            click_count: 1,
            ..Default::default()
        })
    } else {
        gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
            position,
            click_count: 1,
            ..Default::default()
        })
    };
    gpui::AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| w.dispatch_event(event, cx))
        .unwrap();
    draw(handle, cx);
}

async fn sent(handle: WindowHandle<Axio>, cx: &mut AsyncApp, folder: &Path, prompt: &str) {
    until(handle, cx, "the agent", |app| app.project().root == folder).await;
    assert_eq!(finish(handle, cx).await, "Complete");
    until(handle, cx, "the end", |app| app.setting_up.is_none()).await;
    handle
        .read_with(cx, |app, _| {
            let turn = app.project().chat().agent.history.last().unwrap();
            assert_eq!(turn.prompt, prompt);
            assert!(app.projects[1].work.chats[0].note.is_empty());
        })
        .unwrap();
    assert!(folder.join("made.txt").is_file());
}

/// What the list of worktrees says about the one on `branch`.
async fn hint(handle: WindowHandle<Axio>, cx: &mut AsyncApp, branch: &str) -> String {
    act(handle, cx, Command::Worktrees(worktrees::Command::Switch));
    until(handle, cx, "the list", |app| {
        let list = app.picker.as_ref();
        list.is_some_and(|p| {
            matches!(p.shown::<Worktrees>(), Some((Worktrees::Switch, rows)) if rows.loading.is_none())
        })
    })
    .await;
    draw(handle, cx);
    let label = format!("{branch} ·");
    let hint = handle.read_with(cx, |app, _| {
        let mut rows = app.picker.as_ref().unwrap().entries.iter();
        rows.find(|row| row.label.starts_with(&label))
            .unwrap()
            .hint
            .clone()
    });
    act(handle, cx, Command::CancelField);
    hint.unwrap()
}

// The prompt is in its first chat and no agent works.
fn kept(handle: WindowHandle<Axio>, cx: &mut AsyncApp, prompt: &str) {
    handle
        .update(cx, |app, _, _| {
            app.capture_prompt();
            assert_eq!(app.projects[1].work.chats[0].note, prompt);
            assert!(!app.projects.iter().any(|p| p.work.running()));
        })
        .unwrap();
}

fn page_stays(handle: WindowHandle<Axio>, cx: &mut AsyncApp, root: &Path) {
    handle
        .read_with(cx, |app, _| {
            assert!(app.page.is_some(), "Activity closed by itself");
            assert_eq!(app.project().root, root);
        })
        .unwrap();
}

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let root = handle
        .read_with(cx, |app, _| app.project().root.clone())
        .unwrap();
    let local = std::fs::read(root.join(".env.local")).unwrap();

    // From Settings the list lies over its row, which then shows the choice.
    let setting = "Set up new worktrees…";
    assert_eq!(stay::go(handle, cx, setting).await, "None");
    stay::list(handle, cx, setting).await;
    until(handle, cx, "the choices", |app| {
        app.picker.as_ref().is_some_and(|p| p.loading.is_none())
    })
    .await;
    pick(handle, cx, ".env.local", "Copy .env.local").await;
    says(handle, cx, "New worktrees get a copy of .env.local.").await;
    list_key(handle, cx, "escape");
    assert_eq!(stay::row(handle, cx), (setting.into(), "1 file".into()));
    list_key(handle, cx, "escape");
    choices(handle, cx).await;
    pick(handle, cx, "cp .env.local seen.txt", "Run ").await;
    act(handle, cx, Command::CancelField);
    let prompt = "Chart the cove";
    let made = send(handle, cx, &root, prompt).await;
    sent(handle, cx, &made, prompt).await;
    for name in [".env.local", "seen.txt"] {
        assert_eq!(std::fs::read(made.join(name)).unwrap(), local, "{name}");
    }

    // A failure sends nothing. The user may start the agent all the same.
    // No later command is a part of this one, or its list would offer to stop
    // running it first.
    run_in_each(handle, cx, "sleep 3; echo last words; exit 3").await;
    let prompt = "Count the gulls";
    let made = send(handle, cx, &root, prompt).await;
    under_way(handle, cx).await;
    let cancel = row(handle, cx, "Cancel the set-up");
    mouse(handle, cx, cancel, true);
    says(handle, cx, "exit code 3").await;
    // The press was for Cancel. The second row is another action by now, and
    // the reason above the list has moved it down.
    let again = row(handle, cx, "Try again");
    mouse(handle, cx, again, false);
    let still = |cx: &AsyncApp, what: &str| {
        let set_up = |app: &Axio, _: &gpui::App| {
            let set_up = app.setting_up.as_ref().unwrap();
            (set_up.running(), set_up.problem().is_some())
        };
        let now = handle.read_with(cx, set_up).unwrap();
        assert_eq!(now, (false, true), "{what}");
    };
    still(cx, "a press on Cancel ran the set-up again");
    // Nor does the click that only brings the window back start anything.
    for label in ["Try again", "Start the agent anyway"] {
        let place = row(handle, cx, label);
        click_to_the_front(handle, cx, place, true);
        still(cx, label);
        kept(handle, cx, prompt);
    }
    handle
        .read_with(cx, |app, _| {
            let set_up = app.setting_up.as_ref().unwrap();
            assert!(
                app.picker
                    .as_ref()
                    .is_some_and(|p| p.shown::<Steps>().is_some())
            );
            assert_eq!(set_up.output(), "last words");
            assert_eq!(app.project().root, root);
        })
        .unwrap();
    assert!(made.join(".env.local").is_file());
    act(
        handle,
        cx,
        Command::Worktrees(worktrees::Command::SetUpAct(Act::Hide)),
    );
    let listed = hint(handle, cx, "count-the-gulls").await;
    assert!(listed.contains("Set-up not finished"), "{listed}");
    let listed = hint(handle, cx, "chart-the-cove").await;
    assert!(!listed.contains("Set-up"), "{listed}");
    // Git may just be writing in another worktree, or taking this one away.
    let writes = |writes| {
        move |app: &mut Axio, _: &mut gpui::Window, _: &mut gpui::Context<Axio>| {
            app.creating_worktree = writes;
        }
    };
    handle.update(cx, writes(true)).unwrap();
    act(
        handle,
        cx,
        Command::Worktrees(worktrees::Command::SetUpAct(Act::Start)),
    );
    says(handle, cx, "Wait for Git to finish").await;
    kept(handle, cx, prompt);
    handle.update(cx, writes(false)).unwrap();
    // An engine that stops before the turn begins leaves the prompt as well.
    let script = PathBuf::from(std::env::var_os("AXIO_DEV_SCRIPT").unwrap());
    let replies = std::fs::read(&script).unwrap();
    std::fs::write(&script, "no replies").unwrap();
    act(
        handle,
        cx,
        Command::Worktrees(worktrees::Command::SetUpAct(Act::Start)),
    );
    says(handle, cx, "did not start on count-the-gulls").await;
    kept(handle, cx, prompt);
    std::fs::write(&script, replies).unwrap();
    act(
        handle,
        cx,
        Command::Worktrees(worktrees::Command::SetUpAct(Act::Start)),
    );
    sent(handle, cx, &made, prompt).await;
    let listed = hint(handle, cx, "count-the-gulls").await;
    assert!(!listed.contains("Set-up"), "{listed}");

    // Whoever goes elsewhere is not pulled back, and nothing goes out.
    run_in_each(handle, cx, "sleep 2").await;
    let prompt = "Watch the seals";
    let made = send(handle, cx, &root, prompt).await;
    under_way(handle, cx).await;
    act(handle, cx, Command::Chats(chats::Command::New));
    until(handle, cx, "the end", |app| {
        app.setting_up.as_ref().is_some_and(|s| !s.running())
    })
    .await;
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.project().root, root);
            assert_ne!(app.project().selected, 0);
            assert!(app.notice.text.contains("you went on elsewhere"));
        })
        .unwrap();
    kept(handle, cx, prompt);
    // The next one may not take its place before the user has decided.
    write(handle, cx, "Mark the reef");
    act(handle, cx, Command::Worktrees(worktrees::Command::Send));
    says(handle, cx, "An earlier set-up waits").await;
    super::access::clear_draft(handle, cx);
    // Another branch there is not what the user agreed to.
    git(&made, &["switch", "-q", "-c", "elsewhere"]);
    act(
        handle,
        cx,
        Command::Worktrees(worktrees::Command::SetUpAct(Act::Start)),
    );
    says(handle, cx, "on another branch now").await;
    kept(handle, cx, prompt);
    assert!(
        handle
            .read_with(cx, |app, _| app.setting_up.is_some())
            .unwrap()
    );
    git(&made, &["switch", "-q", "watch-the-seals"]);
    // Another folder that takes its place right after that look isn't opened.
    let aside = made.with_file_name("aside");
    std::fs::rename(&made, &aside).unwrap();
    std::fs::create_dir(&made).unwrap();
    handle
        .update(cx, |app, w, cx| app.start_looked_at(w, cx))
        .unwrap();
    says(handle, cx, "was moved or replaced").await;
    kept(handle, cx, prompt);
    handle
        .read_with(cx, |app, _| {
            assert!(
                !app.projects.iter().any(|p| p.root == made),
                "it was opened"
            );
        })
        .unwrap();
    std::fs::remove_dir(&made).unwrap();
    std::fs::rename(&aside, &made).unwrap();
    // If no turn starts there, the chat keeps no right from the answer.
    let there = |app: &mut Axio| app.projects.iter().position(|p| p.root == made).unwrap();
    handle
        .update(cx, |app, w, cx| {
            app.capture();
            assert!(app.open(&made, w, cx));
            app.display(w, cx);
            let there = there(app);
            app.projects[there].changes.git_writing = true;
        })
        .unwrap();
    act(handle, cx, Command::Chats(chats::Command::Show(1, 0)));
    act(
        handle,
        cx,
        Command::Worktrees(worktrees::Command::SetUpAct(Act::Start)),
    );
    says(handle, cx, "Another turn is running there").await;
    kept(handle, cx, prompt);
    handle
        .update(cx, |app, _, _| {
            let there = there(app);
            let project = &mut app.projects[there];
            project.changes.git_writing = false;
            let agent = &project.chat().agent;
            let rights = (agent.access.is_some(), agent.consent.is_some());
            assert_eq!(rights, (false, false), "it kept a right");
        })
        .unwrap();
    act(
        handle,
        cx,
        Command::Worktrees(worktrees::Command::SetUpAct(Act::Start)),
    );
    sent(handle, cx, &made, prompt).await;

    // Nor is whoever went on to Activity, which stays as it is. The project
    // still has the command from above.
    let prompt = "Follow the pilot";
    let made = send(handle, cx, &root, prompt).await;
    under_way(handle, cx).await;
    act(handle, cx, Command::Activity(activity::Command::List));
    until(handle, cx, "the end", |app| {
        app.setting_up.as_ref().is_some_and(|s| !s.running())
    })
    .await;
    says(handle, cx, "you went on elsewhere").await;
    kept(handle, cx, prompt);
    page_stays(handle, cx, &root);
    act(
        handle,
        cx,
        Command::Worktrees(worktrees::Command::SetUpAct(Act::Start)),
    );
    sent(handle, cx, &made, prompt).await;

    // While it runs the window stays open and shows where to cancel. After a
    // cancel, a folder in which something was written stays.
    run_in_each(handle, cx, "sleep 30").await;
    let prompt = "Mend the nets";
    let made = send(handle, cx, &root, prompt).await;
    under_way(handle, cx).await;
    act(
        handle,
        cx,
        Command::Worktrees(worktrees::Command::SetUpAct(Act::Hide)),
    );
    handle
        .update(cx, |app, w, cx| {
            assert!(app.picker.is_none());
            assert!(!app.may_close(w, cx));
            assert!(
                app.picker
                    .as_ref()
                    .is_some_and(|p| p.shown::<Steps>().is_some())
            );
        })
        .unwrap();
    act(handle, cx, Command::Activity(activity::Command::List));
    act(
        handle,
        cx,
        Command::Worktrees(worktrees::Command::SetUpAct(Act::Cancel)),
    );
    until(handle, cx, "the cancel", |app| {
        app.setting_up
            .as_ref()
            .is_some_and(|s| s.problem().is_some())
    })
    .await;
    kept(handle, cx, prompt);
    assert!(made.join(".env.local").is_file());
    act(
        handle,
        cx,
        Command::Worktrees(worktrees::Command::SetUpAct(Act::Leave)),
    );
    page_stays(handle, cx, &root);
    act(handle, cx, Command::Activity(activity::Command::List));

    // One in which nothing was written goes again. The prompt never does.
    choices(handle, cx).await;
    act(
        handle,
        cx,
        Command::Worktrees(worktrees::Command::ChangeSetUp(Change::Skip(
            ".env.local".into(),
        ))),
    );
    says(handle, cx, "no longer get .env.local").await;
    act(handle, cx, Command::CancelField);
    act(handle, cx, Command::Chats(chats::Command::Show(1, 0)));
    super::access::clear_draft(handle, cx);
    let prompt = "Paint the buoys";
    let made = send(handle, cx, &root, prompt).await;
    under_way(handle, cx).await;
    assert!(made.is_dir());
    // It takes the click that brings the window back, like every Stop.
    let place = row(handle, cx, "Cancel the set-up");
    click_to_the_front(handle, cx, place, true);
    let cancelled = |app: &Axio, _: &gpui::App| {
        let set_up = app.setting_up.as_ref();
        set_up.is_none_or(|s| !s.steps().iter().any(|(_, word)| *word == "Now…"))
    };
    let cancelled = handle.read_with(cx, cancelled).unwrap();
    assert!(cancelled, "Cancel needs a second click");
    until(handle, cx, "the folder to go", |app| {
        app.setting_up.is_none()
    })
    .await;
    says(handle, cx, "The branch paint-the-buoys stays.").await;
    let trash = PathBuf::from(std::env::var_os("AXIO_TRIAL_TRASH").unwrap());
    assert!(!made.exists() && trash.join("0 paint-the-buoys/wave.txt").is_file());
    kept(handle, cx, prompt);
    super::access::clear_draft(handle, cx);
    early_keys(handle, cx, &root).await;
    eprintln!("Worktree set-up passed.");
}

/// Keys right after the list of steps opened by itself. The set-up works soon
/// after them, once the gate is there, and only Cancel keeps the prompt.
async fn early_keys(handle: WindowHandle<Axio>, cx: &mut AsyncApp, root: &Path) {
    let gate = root.with_file_name("gate");
    run_in_each(handle, cx, "until [ -e ../gate ]; do sleep 0.05; done").await;
    let steps = |app: &Axio| {
        let list = app.picker.as_ref();
        list.is_some_and(|p| p.shown::<Steps>().is_some())
    };
    let cases: [(&str, &[&'static str], bool); 2] = [
        ("Sound the horn", &["enter", "c", "a", "n", "enter"], false),
        ("Haul the lines", &["down", "enter"], true),
    ];
    for (prompt, keys, cancels) in cases {
        let made = send(handle, cx, root, prompt).await;
        until(handle, cx, "the steps", steps).await;
        let shown = Instant::now();
        under_way(handle, cx).await;
        for key in keys {
            list_key(handle, cx, key);
        }
        let took = shown.elapsed();
        assert!(
            took < crate::question::READ,
            "too slow to be early: {took:?}"
        );
        let (open, typed, runs) = handle
            .read_with(cx, |app, _| {
                let set_up = app.setting_up.as_ref();
                let runs = set_up.is_some_and(|s| s.steps().iter().any(|(_, now)| *now == "Now…"));
                (steps(app), app.field.text(), runs)
            })
            .unwrap();
        eprintln!("{keys:?} after {took:?}: open {open}, typed {typed:?}, runs {runs}");
        std::fs::write(&gate, "").unwrap();
        if cancels {
            until(handle, cx, "the end", |app| app.setting_up.is_none()).await;
            let sent = |app: &Axio, _: &gpui::App| app.projects.iter().any(|p| p.root == made);
            assert!(
                !handle.read_with(cx, sent).unwrap(),
                "Cancel was lost and the prompt went out"
            );
            assert!(!runs);
            says(handle, cx, "Cancelled.").await;
            kept(handle, cx, prompt);
        } else {
            assert_eq!((open, &*typed, runs), (true, "can", true));
            sent(handle, cx, &made, prompt).await;
        }
        std::fs::remove_file(&gate).unwrap();
    }
}
