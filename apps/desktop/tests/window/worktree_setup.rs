// Sets up new worktrees through the real list, review, Git and shell, and
// sends a prompt after each. The fixture's script asks for one file change.
use super::access::{answer, click_to_the_front, finish, until};
use super::changes::git;
use super::interaction::draw;
use super::launch::write;
use super::pictures::{act, says};
use super::{AsyncApp, Axio, Command, WindowHandle, list_key, stay};
use crate::question::READ;
use crate::worktrees::setup::{Act, Change, Chooser, SetUp};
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
    EarlyKeys {
        handle,
        root: &root,
        gate: root.with_file_name("gate"),
        fails: root.with_file_name("fails"),
        wrong: Vec::new(),
    }
    .run(cx)
    .await;
    eprintln!("Worktree set-up passed.");
}

fn act_on_set_up(handle: WindowHandle<Axio>, cx: &mut AsyncApp, what: Act) {
    let command = worktrees::Command::SetUpAct(what);
    act(handle, cx, Command::Worktrees(command));
}

/// Keys right after the list of steps opened by itself, or right after its rows
/// changed. A set-up ends once the gate is there, and only Cancel keeps the
/// prompt from going out then.
struct EarlyKeys<'a> {
    handle: WindowHandle<Axio>,
    root: &'a Path,
    gate: PathBuf,
    /// With this one there as well, it fails.
    fails: PathBuf,
    wrong: Vec<String>,
}

impl EarlyKeys<'_> {
    fn read<T>(&self, cx: &AsyncApp, look: impl FnOnce(&Axio) -> T) -> T {
        self.handle.read_with(cx, |app, _| look(app)).unwrap()
    }

    fn open(app: &Axio) -> bool {
        let list = app.picker.as_ref();
        list.is_some_and(|p| p.shown::<Steps>().is_some())
    }

    fn works(app: &Axio) -> bool {
        let now = |s: &SetUp| s.steps().iter().any(|(_, word)| *word == "Now…");
        app.setting_up.as_ref().is_some_and(now)
    }

    fn copies(app: &Axio) -> bool {
        let step = ("Copy 1 ignored file".into(), "Now…");
        let set_up = app.setting_up.as_ref();
        set_up.is_some_and(|s| s.steps().contains(&step))
    }

    fn failed(app: &Axio) -> bool {
        let stopped = |s: &SetUp| !s.running() && s.problem().is_some();
        Self::open(app) && app.setting_up.as_ref().is_some_and(stopped)
    }

    fn chosen(&self, cx: &AsyncApp) -> String {
        self.read(cx, |app| {
            let list = app.picker.as_ref().unwrap();
            list.entries[list.matches[list.selected]].label.clone()
        })
    }

    fn keys(&self, cx: &mut AsyncApp, keys: &[&'static str]) {
        for key in keys {
            list_key(self.handle, cx, key);
        }
    }

    /// Waits for new rows. No frame showed them before the time that this
    /// returns: the last look without them, or `from`.
    async fn since(
        &self,
        cx: &mut AsyncApp,
        what: &str,
        from: Instant,
        done: impl Fn(&Axio) -> bool,
    ) -> Instant {
        let (start, mut since) = (Instant::now(), from);
        loop {
            let now = Instant::now();
            if self.read(cx, &done) {
                return since;
            }
            assert!(start.elapsed().as_secs() < 20, "waited too long: {what}");
            since = now;
            let wait = cx.background_executor().timer(Duration::from_millis(5));
            wait.await;
        }
    }

    /// Sends a prompt. Returns its folder, and since when the steps can be on
    /// screen.
    async fn send(&self, cx: &mut AsyncApp, prompt: &str) -> (PathBuf, Instant) {
        act(self.handle, cx, Command::Chats(chats::Command::Show(1, 0)));
        super::access::clear_draft(self.handle, cx);
        let from = Instant::now();
        let made = send(self.handle, cx, self.root, prompt).await;
        let since = self.since(cx, "the steps", from, Self::open).await;
        (made, since)
    }

    /// Only where a Return has to wait. One that comes later may count.
    fn early(since: Instant) {
        let took = since.elapsed();
        assert!(took < READ, "too slow to be early: {took:?}");
    }

    /// Lets the set-up end after the keys. What they did not cancel goes on as
    /// if nobody had pressed one.
    async fn end(
        &mut self,
        cx: &mut AsyncApp,
        what: &str,
        (made, prompt): (&Path, &str),
        cancels: bool,
    ) {
        let handle = self.handle;
        let works = self.read(cx, Self::works);
        eprintln!("{what}: cancelled {}", !works);
        if works == cancels {
            self.wrong.push(what.into());
        }
        std::fs::write(&self.gate, "").unwrap();
        if works {
            sent(handle, cx, made, prompt).await;
        } else {
            let over = |app: &Axio| app.setting_up.as_ref().is_none_or(|s| !s.running());
            until(handle, cx, "the cancel", over).await;
            says(handle, cx, "Cancelled.").await;
            kept(handle, cx, prompt);
            assert!(!self.read(cx, |app| app.projects.iter().any(|p| p.root == made)));
            // It is still there if something was written into the folder.
            act_on_set_up(handle, cx, Act::Leave);
        }
        std::fs::remove_file(&self.gate).unwrap();
    }

    async fn run(&mut self, cx: &mut AsyncApp) {
        let handle = self.handle;
        let waits = "until [ -e ../gate ]; do sleep 0.02; done; [ ! -e ../fails ]";
        run_in_each(handle, cx, waits).await;

        let prompt = "Sound the horn";
        let (made, since) = self.send(cx, prompt).await;
        draw(handle, cx);
        self.keys(cx, &["enter"]);
        Self::early(since);
        let what = "Return right after the steps appeared";
        if !self.read(cx, Self::open) {
            self.wrong.push(format!("{what} closed them"));
        }
        self.end(cx, what, (&made, prompt), false).await;

        let cases: [(&str, &[&'static str]); 2] = [
            ("Haul the lines", &["down", "enter"]),
            ("Stow the oars", &["c", "enter"]),
        ];
        for (prompt, keys) in cases {
            let (made, since) = self.send(cx, prompt).await;
            under_way(handle, cx).await;
            self.keys(cx, keys);
            let what = format!("{keys:?} after {:?}", since.elapsed());
            self.end(cx, &what, (&made, prompt), true).await;
        }
        self.other_rows(cx).await;
        self.copying_ends(cx).await;
        self.fails_under_letters(cx).await;
        assert!(self.wrong.is_empty(), "wrong: {:#?}", self.wrong);
    }

    /// Goes down to a row and presses Return, which has to wait.
    fn waits(&mut self, cx: &mut AsyncApp, since: Instant, downs: usize, label: &str) -> bool {
        draw(self.handle, cx);
        self.keys(cx, &["down"; 2][..downs]);
        assert_eq!(self.chosen(cx), label);
        self.keys(cx, &["enter"]);
        Self::early(since);
        let waits = self.read(cx, Self::failed);
        eprintln!("{label} right after a failure: waits {waits}");
        if !waits {
            self.wrong.push(format!("{label} right after a failure"));
        }
        waits
    }

    // A set-up that fails at once. Every failure shows new rows.
    async fn other_rows(&mut self, cx: &mut AsyncApp) {
        for file in [&self.fails, &self.gate] {
            std::fs::write(file, "").unwrap();
        }
        let prompt = "Grease the winch";
        let (made, from) = self.send(cx, prompt).await;
        let since = self.since(cx, "the failure", from, Self::failed).await;
        let from = Instant::now();
        if self.waits(cx, since, 1, "Try again") {
            kept(self.handle, cx, prompt);
            act_on_set_up(self.handle, cx, Act::Again);
        }
        let what = "the second failure";
        let since = self.since(cx, what, from, Self::failed).await;
        if self.waits(cx, since, 2, "Start the agent anyway") {
            kept(self.handle, cx, prompt);
            act_on_set_up(self.handle, cx, Act::Leave);
        } else {
            sent(self.handle, cx, &made, prompt).await;
        }
        for file in [&self.fails, &self.gate] {
            std::fs::remove_file(file).unwrap();
        }
    }

    // Copying one file can be over before anybody sees it. Then this goes
    // again. From the look at it until after the arrow nothing else runs.
    async fn copying_ends(&mut self, cx: &mut AsyncApp) {
        let handle = self.handle;
        act(handle, cx, Command::Chats(chats::Command::Show(1, 0)));
        choices(handle, cx).await;
        let copy = Change::Copy(".env.local".into());
        let copy = worktrees::Command::ChangeSetUp(copy);
        act(handle, cx, Command::Worktrees(copy));
        says(handle, cx, "get a copy of .env.local").await;
        act(handle, cx, Command::CancelField);

        for prompt in ["Furl the sails", "Coil the ropes", "Swab the deck"] {
            let (made, _) = self.send(cx, prompt).await;
            let copies = self.read(cx, Self::copies);
            if copies {
                self.keys(cx, &["down"]);
                assert_eq!(self.chosen(cx), "Cancel the set-up");
            }
            under_way(handle, cx).await;
            if copies {
                self.keys(cx, &["enter"]);
                let what = "Copying ends between an arrow to Cancel and Return";
                return self.end(cx, what, (&made, prompt), true).await;
            }
            act_on_set_up(handle, cx, Act::Cancel);
            let what = "Copying was over too soon, so this goes again";
            self.end(cx, what, (&made, prompt), true).await;
        }
        panic!("copying was always over before the arrow");
    }

    // The letters find Cancel first, and the row that sends the prompt after
    // that. The list has been there for long enough.
    async fn fails_under_letters(&mut self, cx: &mut AsyncApp) {
        let prompt = "Bail the skiff";
        let (made, _) = self.send(cx, prompt).await;
        under_way(self.handle, cx).await;
        self.keys(cx, &["a", "n"]);
        // The rows follow the letters a moment later.
        let end = Instant::now() + Duration::from_secs(20);
        while self.chosen(cx) != "Cancel the set-up" {
            assert!(
                Instant::now() < end,
                "the letters found {}",
                self.chosen(cx)
            );
            let wait = cx.background_executor().timer(Duration::from_millis(5));
            wait.await;
        }
        cx.background_executor().timer(READ).await;
        let from = Instant::now();
        for file in [&self.fails, &self.gate] {
            std::fs::write(file, "").unwrap();
        }
        let since = self.since(cx, "the failure", from, Self::failed).await;
        draw(self.handle, cx);
        assert_eq!(self.chosen(cx), "Start the agent anyway");
        self.keys(cx, &["enter"]);
        Self::early(since);
        let waits = self.read(cx, Self::failed);
        eprintln!("The set-up fails between “an” and Return: waits {waits}");
        if waits {
            kept(self.handle, cx, prompt);
            act_on_set_up(self.handle, cx, Act::Leave);
        } else {
            self.wrong
                .push("The set-up fails between “an” and Return".into());
            sent(self.handle, cx, &made, prompt).await;
        }
        for file in [&self.fails, &self.gate] {
            std::fs::remove_file(file).unwrap();
        }
    }
}
