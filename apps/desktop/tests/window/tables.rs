//! Writes down what a person meets in the window and compares it with the
//! texts in `tests/tables`: the rows of the lists that run commands, and what
//! is open after each command. A made-up project stands in for a real one.
use super::interaction::{draw, wait_for_answer};
use super::{AnyWindowHandle, AsyncApp, Axio, Command, WindowHandle, list_key, px};
use crate::picker::Beside;
use crate::project::{self, Dock};
use crate::tables::{compare::compare, labels::label};
use crate::{
    Field, VoiceMessage, activity, changes, chats, commits, decision, files, find, models, prompt,
    search, settings, terminal, theme, turns, voice, worktrees,
};
use gpui::{Action, App, Context, Window};
use std::time::{Duration, Instant};

const EARLIER: &str = "An earlier message";

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let (name, stored, now) = match std::env::args().nth(4).as_deref() {
        Some("--rows") => (
            "rows.txt",
            include_str!("../tables/rows.txt"),
            commands_and_settings(handle, cx).await,
        ),
        Some("--lists") => (
            "lists.txt",
            include_str!("../tables/lists.txt"),
            lists(handle, cx).await,
        ),
        Some("--act") => (
            "act.txt",
            include_str!("../tables/act.txt"),
            commands(handle, cx).await,
        ),
        mode => panic!("{mode:?} is no table"),
    };
    // The folder of a trial is gone afterwards, so the log carries the text.
    eprintln!("--- {name}\n{now}--- end of {name}");
    compare(name, stored, &now);
    eprintln!("Tables passed.");
}

/// Opens the project again as on its first day and keeps only its terminals.
fn afresh(app: &mut Axio, w: &mut Window, cx: &mut Context<Axio>) {
    app.finish_picker();
    app.close_find();
    app.end_message_search();
    app.page = None;
    app.input = None;
    app.manage = false;
    app.archived = false;
    app.layout.sidebar = true;
    app.layout.sidebar_width = px(242.);
    app.unwrapped = false;
    app.quiet = false;
    app.bare_shell = false;
    app.space_key = false;
    app.layout.terminal_height = None;
    app.writing = Default::default();
    app.voice_message = None;
    app.kept_words = None;
    app.find.options = Default::default();
    app.find.field.set("", (6, "Find"), 0, "", cx);
    app.set_text_size(theme::TextSize::default());
    let root = app.projects[1].root.clone();
    let shells = std::mem::take(&mut app.projects[1].work.terminals);
    app.projects.truncate(1);
    app.index = 0;
    assert!(app.open(&root, w, cx));
    app.project_mut().work.terminals = shells;
    app.editor.forget("chat 1 0");
    app.display(w, cx);
}

/// Two files, of which `tide.rs` has the keyboard, and a prompt not yet sent.
fn with_files(app: &mut Axio, w: &mut Window, cx: &mut Context<Axio>) {
    for name in ["chart.txt", "tide.rs"] {
        app.document.forget(&format!("file 1 {name}"));
        app.act(Command::Files(files::Command::Open(name.into())), w, cx);
    }
    app.project_mut().chat_mut().note = "When is low tide?".into();
    app.display(w, cx);
}

/// Waits until nothing reads or asks any more. `after` says what started it.
async fn settle(handle: WindowHandle<Axio>, cx: &mut AsyncApp, after: &str) {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        // A check of Git can end in another question.
        if handle.update(cx, |_, w, _| w.has_active_prompt()).unwrap() {
            draw(handle, cx);
            list_key(handle, cx, "escape");
            wait_for_answer(handle, cx).await;
        }
        let busy = handle
            .read_with(cx, |app, _| {
                let any = |test: fn(&project::Project) -> bool| app.projects.iter().any(test);
                let list = app.picker.as_ref();
                [
                    ("asks", app.confirming),
                    ("checks Git", app.git_check.is_some()),
                    ("reads a list", list.is_some_and(|p| p.loading.is_some())),
                    ("reads models", app.checking.is_some()),
                    ("reads chats", any(|p| p.history.loading)),
                    ("reads files", any(|p| p.file_scan.is_some())),
                    (
                        "reads Git",
                        any(|p| p.changes.comparing || p.changes.inspecting),
                    ),
                ]
                .into_iter()
                .find_map(|(what, is)| is.then_some(what))
            })
            .unwrap();
        let Some(what) = busy else { return };
        assert!(Instant::now() < end, "still {what} after {after}");
        cx.background_executor()
            .timer(Duration::from_millis(5))
            .await;
    }
}

// ---- The rows of Commands and Settings

fn rows(app: &Axio) -> Vec<String> {
    if app.settings_open() {
        return super::settings_page::rows(app);
    }
    super::settings_page::check_links(app);
    let entries = &app.picker.as_ref().unwrap().entries;
    entries
        .iter()
        .map(|e| {
            // These follow the machine: its shell, speech model and so on.
            let hint = match e.command {
                Command::Voice(voice::Command::Model)
                | Command::Activity(activity::Command::Notify(_))
                | Command::Terminal(terminal::Command::Select(_))
                | Command::Terminal(terminal::Command::Split(_, Some(_)))
                | Command::Terminal(terminal::Command::Close(_)) => "…",
                _ => &e.hint,
            };
            let hint = if hint.is_empty() {
                String::new()
            } else {
                format!(" ({hint})")
            };
            format!("{}{hint} = {}", e.label, label(&e.command))
        })
        .collect()
}

async fn commands_and_settings(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> String {
    let open = |cx: &mut AsyncApp, prepare: Prepare| {
        let rows = handle
            .update(cx, |app, w, cx| {
                afresh(app, w, cx);
                prepare(app, w, cx);
                rows(app)
            })
            .unwrap();
        draw(handle, cx);
        rows
    };
    handle
        .update(cx, |app, w, cx| {
            afresh(app, w, cx);
            let has = |app: &Axio, name: &str| {
                app.picker
                    .as_ref()
                    .unwrap()
                    .entries
                    .iter()
                    .any(|e| e.label == name)
            };
            for (dock, command) in [
                (Dock::Files, Command::Files(files::Command::Toggle)),
                (Dock::Changes, Command::Changes(changes::Command::Toggle)),
            ] {
                for page in [false, true] {
                    app.project_mut().dock = Some(dock);
                    app.work_mut().panel = true;
                    app.work_mut().expanded = true;
                    if page {
                        app.act(Command::Settings(settings::Command::Open), w, cx);
                    }
                    app.act(command.clone(), w, cx);
                    assert!(app.page.is_none() && !app.work().expanded);
                    assert!(app.project().dock == Some(dock), "a hidden pane must open");
                    app.act(command.clone(), w, cx);
                    assert!(app.project().dock.is_none(), "a visible pane must close");
                }
            }
            afresh(app, w, cx);
            app.apply_panes(crate::drafts::Panes::default());
            for percent in [85, 150, 100] {
                app.set_text_size(theme::TextSize::read(percent).unwrap());
                app.act(Command::Commands, w, cx);
                assert_eq!(has(app, "Larger text"), percent < 150);
                assert_eq!(has(app, "Smaller text"), percent > 85);
                assert_eq!(has(app, "Actual size (100%)"), percent != 100);
                for absent in [
                    "Focus prompt",
                    "Next unread reply",
                    "Next chat that needs you",
                    "Delete chat…",
                    "Save draft copy…",
                    "Add file selection to draft",
                ] {
                    assert!(!has(app, absent), "{absent}");
                }
                assert_eq!(has(app, "Reset window layout"), percent != 100);
                if percent == 100 {
                    app.dismiss_picker(w, cx);
                } else {
                    let menu = app.picker.as_mut().unwrap();
                    menu.search("Reset window layout");
                    let action = menu.choice().unwrap();
                    assert!(matches!(action, Command::ResetLayout));
                    app.select_entry(action, w, cx);
                    assert!(app.picker.is_none() && !app.settings_open());
                    assert!(app.current_panes() == crate::drafts::Panes::default());
                    assert_eq!(
                        app.notice.text,
                        "Restored the default layout and text size."
                    );
                }
            }
            with_files(app, w, cx);
            app.act(Command::Settings(settings::Command::Open), w, cx);
            app.act(Command::Commands, w, cx);
            assert!(!has(app, "Settings…") && !has(app, "Focus prompt"));
            let menu = app.picker.as_mut().unwrap();
            menu.search("Wrap editor lines");
            let wrap = menu.choice().unwrap();
            assert!(matches!(&wrap, Command::Settings(settings::Command::Visit(name)) if name == "Wrap editor lines"));
            app.select_entry(wrap, w, cx);
            assert!(app.settings_open() && !app.unwrapped);
            assert_eq!(app.settings_page().unwrap().section, "Look");
            app.close_page(w, cx);
            app.act(Command::Chats(chats::Command::Project(0)), w, cx);
            app.projects[1].chat_mut().unread = true;
            app.act(Command::Commands, w, cx);
            assert!(has(app, "Next unread reply"));
            assert!(
                !app.picker
                    .as_ref()
                    .unwrap()
                    .entries
                    .iter()
                    .any(|e| matches!(e.command, Command::Terminal(_)))
            );
            app.dismiss_picker(w, cx);
            app.projects[1].chat_mut().unread = false;
        })
        .unwrap();
    settle(handle, cx, "Commands").await;
    let full = open(cx, |app, w, cx| {
        with_files(app, w, cx);
        app.act(Command::Terminal(terminal::Command::Toggle), w, cx);
        let first = app.work().terminals.current();
        app.act(Command::Terminal(terminal::Command::New(1, first)), w, cx);
        assert_eq!(app.work().terminals.list().count(), 2);
        app.act(Command::Commands, w, cx);
        assert!(
            !app.picker
                .as_ref()
                .unwrap()
                .entries
                .iter()
                .any(|e| matches!(
                    e.command,
                    Command::Files(files::Command::EditLines(project::lines::Action::Up, _))
                )),
            "already at the first line"
        );
    });
    let mut out = "\
# The rows of Commands and Settings, in order: the words, the hint beside them
# and the command that the row runs. `…` stands for what follows the machine.
# Without more words a row of Commands is there with the scratchpad open too.
# `with more open` needs a file, a draft or a terminal.

[Commands, with two files, a draft and two terminals open]
"
    .to_owned();
    settle(handle, cx, "a list").await;
    handle
        .update(cx, |app, _, _| {
            app.projects[1].work.terminals = Default::default();
        })
        .unwrap();
    let project = open(cx, |app, w, cx| app.act(Command::Commands, w, cx));
    settle(handle, cx, "a list").await;
    let scratchpad = open(cx, |app, w, cx| {
        app.act(Command::Chats(chats::Command::Project(0)), w, cx);
        app.act(Command::Commands, w, cx);
    });
    assert!(full[0].starts_with("New chat ("));
    assert!(project[0].starts_with("New chat ("));
    for (line, expected) in scratchpad.iter().zip([
        "Open project…",
        "Keyboard shortcuts…",
        "Settings…",
        "Larger text",
        "Smaller text",
        "Activity (",
    ]) {
        assert!(line.starts_with(expected), "{line}: expected {expected}");
    }
    for row in &full {
        let needs = if scratchpad.contains(row) {
            ""
        } else if project.contains(row) {
            ", in a project"
        } else {
            ", with more open"
        };
        out += &format!("{row}{needs}\n");
    }
    for (place, rows) in [("a project", &project), ("the scratchpad", &scratchpad)] {
        let shared = |a: &[String], b: &[String]| -> Vec<String> {
            a.iter().filter(|row| b.contains(row)).cloned().collect()
        };
        assert_eq!(
            shared(&full, rows),
            shared(rows, &full),
            "{place} has another order"
        );
        for row in rows.iter().filter(|row| !full.contains(row)) {
            out += &format!("{row}, only in {place}\n");
        }
    }
    settle(handle, cx, "a list").await;
    let settings = open(cx, |app, w, cx| {
        app.act(Command::Terminal(terminal::Command::Toggle), w, cx);
        app.act(Command::Settings(settings::Command::Open), w, cx);
    });
    out += "\n[Settings in a project, with the terminal open]\n";
    out.extend(settings.iter().map(|row| format!("{row}\n")));
    settle(handle, cx, "a list").await;
    out
}

// ---- What each list says around its rows

enum Then {
    Act(Prepare),
    Key(&'static str),
    Type(&'static str),
}

fn type_key(handle: WindowHandle<Axio>, cx: &mut AsyncApp, key: &'static str) {
    list_key(handle, cx, key);
    // The field tells its list about an edit only a moment later.
    handle
        .update(cx, |app, w, cx| app.update_picker(0, w, cx))
        .unwrap();
}

async fn lists(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> String {
    use crate::activity::Filter;
    use crate::worktrees::branches::Purpose;
    use Then::{Act, Key, Type};
    macro_rules! act {
        ($($command:expr),+) => { &[$(Act(|app, w, cx| app.act($command, w, cx))),+] };
    }
    let lists: &[(&str, &[Then])] = &[
        ("Commands", act!(Command::Commands)),
        ("Settings", act!(Command::Settings(settings::Command::Open))),
        ("Shortcuts", act!(Command::Shortcuts)),
        (
            "Notifications",
            act!(Command::Activity(activity::Command::ChooseNotifications)),
        ),
        (
            "Recent projects",
            act!(Command::Chats(chats::Command::RecentProjects)),
        ),
        (
            "Quick open",
            act!(Command::Files(files::Command::QuickOpen)),
        ),
        (
            "A path for the prompt",
            act!(Command::Prompt(prompt::Command::InsertPath)),
        ),
        (
            "Search in the project",
            act!(Command::ProjectSearch(search::Command::Open)),
        ),
        (
            "Search in the project, with a match",
            &[
                Act(|app, w, cx| app.act(Command::ProjectSearch(search::Command::Open), w, cx)),
                Type("f"),
            ],
        ),
        (
            "Worktrees to open",
            act!(Command::Worktrees(worktrees::Command::Switch)),
        ),
        (
            "Worktrees to remove",
            act!(Command::Worktrees(worktrees::Command::Remove)),
        ),
        (
            "What new worktrees get",
            act!(Command::Worktrees(worktrees::Command::SetUp)),
        ),
        (
            "A new worktree: its start",
            act!(Command::Worktrees(worktrees::Command::Branches(
                Purpose::NewTask
            ))),
        ),
        (
            "A new worktree: its name",
            &[
                Act(|app, w, cx| {
                    app.act(
                        Command::Worktrees(worktrees::Command::Branches(Purpose::NewTask)),
                        w,
                        cx,
                    )
                }),
                Key("enter"),
            ],
        ),
        (
            "A branch to compare with",
            act!(Command::Worktrees(worktrees::Command::Branches(
                Purpose::Compare
            ))),
        ),
        ("Commits", act!(Command::Commits(commits::Command::Open))),
        (
            "Changed lines",
            act!(
                Command::Changes(changes::Command::CompareScope(
                    crate::changes::Scope::Staged
                )),
                Command::Changes(changes::Command::Lines)
            ),
        ),
        (
            "A commit",
            act!(
                Command::Changes(changes::Command::CompareScope(
                    crate::changes::Scope::Staged
                )),
                Command::Changes(changes::Command::CommitStaged)
            ),
        ),
        ("A new file", act!(Command::Files(files::Command::New))),
        (
            "A new folder",
            act!(Command::Files(files::Command::NewFolder)),
        ),
        (
            "Another name for a file",
            act!(Command::Files(files::Command::Move)),
        ),
        (
            "Dictation words",
            act!(Command::Voice(voice::Command::Words)),
        ),
        (
            "A name for a terminal",
            &[Act(|app, w, cx| {
                let shell = app.work().terminals.current().unwrap();
                app.act(Command::Terminal(terminal::Command::Rename(shell)), w, cx);
            })],
        ),
        (
            "A line to go to",
            act!(Command::Files(files::Command::GoToLine)),
        ),
        ("Symbols", act!(Command::Files(files::Command::GoToSymbol))),
        (
            "Activity, with no turn yet",
            act!(Command::Activity(activity::Command::Filter(Filter::All))),
        ),
        (
            "Activity, with one queued",
            act!(
                Command::Prompt(prompt::Command::QueueFollowUp),
                Command::Activity(activity::Command::Filter(Filter::Queued))
            ),
        ),
        (
            "Activity, running",
            act!(
                Command::Prompt(prompt::Command::QueueFollowUp),
                Command::Activity(activity::Command::Filter(Filter::Running))
            ),
        ),
        (
            "Activity, to review",
            act!(
                Command::Prompt(prompt::Command::QueueFollowUp),
                Command::Activity(activity::Command::Filter(Filter::Review))
            ),
        ),
        (
            "Activity, unread",
            act!(
                Command::Prompt(prompt::Command::QueueFollowUp),
                Command::Activity(activity::Command::Filter(Filter::Unread))
            ),
        ),
        (
            "Activity, failed",
            act!(
                Command::Prompt(prompt::Command::QueueFollowUp),
                Command::Activity(activity::Command::Filter(Filter::Failed))
            ),
        ),
        (
            "Chats for the draft, with one chat",
            act!(Command::Prompt(prompt::Command::MoveDraft)),
        ),
        (
            "Chats for the draft, with two chats",
            act!(
                Command::Chats(chats::Command::New),
                Command::Chats(chats::Command::Show(1, 0)),
                Command::Prompt(prompt::Command::MoveDraft)
            ),
        ),
        (
            "Follow-ups, with none",
            act!(Command::Prompt(prompt::Command::FollowUps)),
        ),
        (
            "Follow-ups, with one",
            act!(
                Command::Prompt(prompt::Command::QueueFollowUp),
                Command::Prompt(prompt::Command::FollowUps)
            ),
        ),
        ("Models", act!(Command::Models(models::Command::Open))),
    ];
    let mut out = "\
# What each list says around its rows: its title, which keys work in its field,
# what a screen reader calls the field, and the count. `reading` is the count
# before the rows are there, `qq` the one after typing that. An empty list also
# says what to do. `…` stands for a number that the rows, the keys or the engine
# decide.
#
# Not in this table, as they need more than a project: the preview of edits across
# files, the note with a No, the levels of reasoning, and the steps and choices of
# a new worktree's set-up. They have window trials of their own.
"
    .to_owned();
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Terminal(terminal::Command::Toggle), w, cx)
        })
        .unwrap();
    for (name, steps) in lists {
        settle(handle, cx, name).await;
        out += &format!("\n[{name}]\n");
        handle
            .update(cx, |app, w, cx| {
                afresh(app, w, cx);
                with_files(app, w, cx);
            })
            .unwrap();
        for step in *steps {
            settle(handle, cx, name).await;
            match step {
                Act(act) => handle.update(cx, act).unwrap(),
                Key(key) => {
                    crate::runner::read_list(handle, cx);
                    list_key(handle, cx, key);
                }
                Type(key) => type_key(handle, cx, key),
            }
        }
        if handle.read_with(cx, |app, _| app.settings_open()).unwrap() {
            out += &super::settings_page::describe(handle, cx);
            continue;
        }
        let read = |app: &Axio| {
            let list = app.picker.as_ref().expect("no list opened");
            let empty = if list.matches.is_empty() && list.loading.is_none() {
                format!(" / {}", app.picker_empty(list))
            } else {
                String::new()
            };
            let (Beside::Number(mut count) | Beside::Words(mut count)) = app.picker_count(list);
            if count.is_empty() {
                count = "nothing".into();
            }
            // The other tables hold these rows, and the engine knows the models.
            if ["Commands", "Shortcuts", "Models"].contains(name)
                && let Some(end) = count.find(" of ")
            {
                let rest = count.find(" · ").unwrap_or(count.len());
                count.replace_range(end + 4..rest, "…");
            }
            let (select, enter) = list.hints();
            if list.matches.is_empty() {
                assert!(!select, "{name} offers to select nothing");
                let value = list.list().value_field();
                assert_eq!(enter.is_some(), value, "Return without rows in {name}");
            } else {
                assert_eq!(enter, list.list().returns(), "Return in {name}");
            }
            (list.loading.is_some(), count + &empty)
        };
        let first = handle
            .read_with(cx, |app, _| {
                app.picker.is_some().then(|| read(app)).filter(|r| r.0)
            })
            .unwrap();
        settle(handle, cx, name).await;
        draw(handle, cx);
        out += &handle
            .read_with(cx, |app, _| {
                let list = app
                    .picker
                    .as_ref()
                    .unwrap_or_else(|| panic!("no list for {name}: {}", app.notice.text));
                let field = app.field.raw.borrow();
                format!(
                    "title: {}\nkeys: {}\nfield: {}, {}, {} / {}\n",
                    app.picker_title(list),
                    Axio::picker_keys(list),
                    field.name,
                    if field.field() {
                        "one line"
                    } else {
                        "many lines"
                    },
                    if list.list().value_field() {
                        "value"
                    } else {
                        "search"
                    },
                    list.list().returns().unwrap_or("read only"),
                )
            })
            .unwrap();
        if let Some((_, reading)) = first {
            out += &format!("reading: {reading}\n");
        }
        let count = |cx: &mut AsyncApp| handle.read_with(cx, |app, _| read(app).1).unwrap();
        out += &format!("count: {}\n", count(cx));
        for key in ["q", "q"] {
            type_key(handle, cx, key);
        }
        settle(handle, cx, name).await;
        out += &format!("qq: {}\n", count(cx));
    }
    out
}

// ---- What is open after a command

// The key that a person presses for it, where one works, and the command.
type Pressed = (Option<Box<dyn Action>>, Command);

fn pressed(app: &Axio, cx: &App) -> Vec<Pressed> {
    macro_rules! list {
        ($($command:expr;)+) => {
            vec![$({
                let command = $command;
                (crate::keys::action(&command), command)
            },)+]
        };
    }
    use crate::activity::Filter;
    use crate::worktrees::{branches::Purpose, setup::Act};
    let lines = || {
        app.line_target().unwrap_or(project::lines::Target {
            project: 0,
            path: String::new(),
            revision: 0,
            selection: project::Selection {
                anchor: 0,
                caret: 0,
            },
        })
    };
    let shell = app.projects[1].work.terminals.current().unwrap();
    // Left out: what starts a program, opens a window of the system, ends the
    // app or a project, or needs a turn. Other trials do those.
    #[cfg_attr(windows, expect(unused_mut))]
    let mut all: Vec<Pressed> = list! {
        Command::Settings(settings::Command::Reset);
        Command::Chats(chats::Command::RememberProject(1));
        Command::Settings(settings::Command::KeepPlace);
        Command::Chats(chats::Command::Latest);
        Command::Files(files::Command::QuickOpen);
        Command::Prompt(prompt::Command::InsertPath);
        Command::ProjectSearch(search::Command::Open);
        Command::ProjectSearch(search::Command::Next);
        Command::ProjectSearch(search::Command::Previous);
        Command::Commands;
        Command::Settings(settings::Command::Open);
        Command::Shortcuts;
        Command::Chats(chats::Command::RecentProjects);
        Command::Worktrees(worktrees::Command::Switch);
        Command::Worktrees(worktrees::Command::Remove);
        Command::Worktrees(worktrees::Command::SetUp);
        Command::Worktrees(worktrees::Command::SetUpAct(Act::Hide));
        Command::Worktrees(worktrees::Command::Branches(Purpose::NewTask));
        Command::Worktrees(worktrees::Command::Branches(Purpose::Compare));
        Command::Commits(commits::Command::Open);
        Command::Changes(changes::Command::CommitStaged);
        Command::Files(files::Command::New);
        Command::Files(files::Command::NewFolder);
        Command::Files(files::Command::Move);
        Command::Files(files::Command::MoveRow("chart.txt".into()));
        Command::Files(files::Command::Delete);
        Command::Files(files::Command::DeleteRow("chart.txt".into()));
        Command::Activity(activity::Command::NextReview);
        Command::Activity(activity::Command::NextUnread);
        Command::LargerText;
        Command::SmallerText;
        Command::DefaultText;
        Command::ResetLayout;
        Command::Voice(voice::Command::Input(crate::voice::Input::Cancel));
        Command::Voice(voice::Command::KeptWords(false));
        Command::Voice(voice::Command::Model);
        Command::Voice(voice::Command::ToggleStyle);
        Command::Voice(voice::Command::NextSpelling);
        Command::Voice(voice::Command::Words);
        Command::Find(find::Command::Output);
        Command::Find(find::Command::SelectOutput);
        Command::Find(find::Command::ShowReplace);
        Command::Find(find::Command::ReplaceOne);
        Command::Find(find::Command::ReplaceAll);
        Command::Find(find::Command::Show);
        Command::Find(find::Command::MatchCase);
        Command::Find(find::Command::WholeWord);
        Command::Find(find::Command::Selection);
        Command::Files(files::Command::EditLines(project::lines::Action::Down, lines()));
        Command::Files(files::Command::EditLines(project::lines::Action::Duplicate, lines()));
        Command::Find(find::Command::Next);
        Command::Find(find::Command::Previous);
        Command::Find(find::Command::Close);
        Command::Terminal(terminal::Command::Toggle);
        Command::Terminal(terminal::Command::Taller);
        Command::Terminal(terminal::Command::Shorter);
        Command::Terminal(terminal::Command::Reset);
        Command::Terminal(terminal::Command::Expand);
        Command::Terminal(terminal::Command::Select(shell));
        Command::Terminal(terminal::Command::Rename(shell));
        Command::Turns(turns::Command::Ask);
        Command::Prompt(prompt::Command::AddSelection);
        Command::Terminal(terminal::Command::AddOutput(app.output_target(cx)));
        Command::Terminal(terminal::Command::OpenOutput(app.output_target(cx)));
        Command::Terminal(terminal::Command::OpenOutputAt(app.output_target(cx), "tide.rs:2:1".into()));
        Command::Turns(turns::Command::ForgetAllowed);
        Command::Turns(turns::Command::DeclineNote(0, 0));
        Command::Turns(turns::Command::Stop);
        Command::Turns(turns::Command::StopNow);
        Command::Turns(turns::Command::Access);
        Command::Chats(chats::Command::New);
        Command::Chats(chats::Command::NewHere);
        Command::Chats(chats::Command::Show(1, 0));
        Command::Chats(chats::Command::Pin);
        Command::Chats(chats::Command::ChatOrganization);
        Command::Chats(chats::Command::Archive);
        Command::Chats(chats::Command::Archived);
        Command::Chats(chats::Command::Delete);
        Command::Chats(chats::Command::Rename);
        Command::Chats(chats::Command::ApplyTitle);
        Command::Chats(chats::Command::Search);
        Command::CancelField;
        Command::Chats(chats::Command::LoadSaved(1));
        Command::Chats(chats::Command::ShowMore(1, String::new()));
        Command::Chats(chats::Command::SearchSaved);
        Command::Chats(chats::Command::SearchMessages);
        Command::Chats(chats::Command::SavedPage(1, crate::saved::Direction::Newer));
        Command::Files(files::Command::Toggle);
        Command::Changes(changes::Command::Toggle);
        Command::Changes(changes::Command::Compare);
        Command::Changes(changes::Command::CompareScope(crate::changes::Scope::Staged));
        Command::Changes(changes::Command::Lines);
        Command::Changes(changes::Command::ReviewDraft("chart.txt".into()));
        Command::HideDock;
        Command::Files(files::Command::Editor);
        Command::Chats(chats::Command::Manage);
        Command::Prompt(prompt::Command::QueueFollowUp);
        Command::Prompt(prompt::Command::NextFollowUp);
        Command::Prompt(prompt::Command::SendQueued);
        Command::Prompt(prompt::Command::FollowUps);
        Command::Prompt(prompt::Command::FollowUpRecovery);
        Command::Prompt(prompt::Command::MoveDraft);
        Command::Worktrees(worktrees::Command::Send);
        Command::Dismiss;
        Command::Chats(chats::Command::Project(0));
        Command::Chats(chats::Command::Project(1));
        Command::Files(files::Command::Open("chart.txt".into()));
        Command::Files(files::Command::OpenAt("chart.txt".into(), 2, 1));
        Command::Files(files::Command::Folder("docs".into()));
        Command::Files(files::Command::Save);
        Command::Files(files::Command::SaveAll);
        Command::Files(files::Command::CloseOtherSaved);
        Command::Files(files::Command::ToggleWrap);
        Command::Activity(activity::Command::ToggleAttention);
        Command::Activity(activity::Command::ChooseNotifications);
        Command::Activity(activity::Command::List);
        Command::Activity(activity::Command::Filter(Filter::All));
        Command::Activity(activity::Command::Filter(Filter::Running));
        Command::Prompt(prompt::Command::DraftRecovery);
        Command::Files(files::Command::GoToLine);
        Command::Files(files::Command::GoToSymbol);
        Command::Files(files::Command::LocationBack);
        Command::Files(files::Command::LocationForward);
        Command::Files(files::Command::Next);
        Command::Files(files::Command::Previous);
        Command::Files(files::Command::Close);
        Command::Files(files::Command::Reopen);
        Command::Files(files::Command::Review);
        Command::Prompt(prompt::Command::Draft);
        Command::Sidebar;
        Command::Narrower;
        Command::Wider;
        Command::Close;
        Command::Files(files::Command::Focus);
        Command::Step(true);
        Command::Step(false);
        Command::Region(true);
        Command::Region(false);
        Command::Refresh;
        Command::Files(files::Command::Reload);
    };
    #[cfg(unix)]
    all.push((None, Command::Terminal(terminal::Command::ToggleStartup)));
    all
}

type Prepare = fn(&mut Axio, &mut Window, &mut Context<Axio>);
const STATES: &[(&str, Prepare)] = &[
    ("Nothing is open above the chat and the file", |_, _, _| {}),
    ("Commands is open", |app, w, cx| {
        app.act(Command::Commands, w, cx)
    }),
    ("Settings is open", |app, w, cx| {
        app.act(Command::Settings(settings::Command::Open), w, cx)
    }),
    ("Activity is open, over a terminal", |app, w, cx| {
        app.act(Command::Terminal(terminal::Command::Toggle), w, cx);
        app.act(Command::Activity(activity::Command::List), w, cx);
    }),
    ("Settings replaced Activity over Files", |app, w, cx| {
        app.act(Command::Files(files::Command::Toggle), w, cx);
        app.act(Command::Activity(activity::Command::List), w, cx);
        app.act(Command::Settings(settings::Command::Open), w, cx);
    }),
    ("Find is open in the file", |app, w, cx| {
        app.act(Command::Find(find::Command::Show), w, cx)
    }),
    ("The terminal is open to read and find", |app, w, cx| {
        app.act(Command::Terminal(terminal::Command::Toggle), w, cx);
        app.act(Command::Find(find::Command::Output), w, cx);
    }),
    ("The chat search has words in it", |app, w, cx| {
        app.act(Command::Chats(chats::Command::Search), w, cx);
        app.field.set("tide", (4, "Search chats"), 4, "", cx);
    }),
];

async fn commands(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> String {
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Terminal(terminal::Command::Toggle), w, cx)
        })
        .unwrap();
    let mut out = "\
# What is open after a command, by what was open before it. A person's key runs
# it wherever that key works, otherwise the command itself. A heading is followed
# by everything that is open, each line by what the command changes. Before each
# one the chat's menu is open, and an earlier message and one about dictation are
# shown. Nearly every command ends all three, so a line says which it keeps.
"
    .to_owned();
    let count = handle
        .read_with(cx, |app, cx| pressed(app, cx).len())
        .unwrap();
    for (state, prepare) in STATES {
        out += &format!("\n[{state}]\n");
        for i in 0..count {
            settle(handle, cx, &out[out.trim_end().rfind('\n').unwrap()..]).await;
            // From here to the look at the end nothing waits, so no answer of
            // the background can come between.
            handle
                .update(cx, |app, w, cx| {
                    afresh(app, w, cx);
                    with_files(app, w, cx);
                    prepare(app, w, cx);
                    // The keys go to a list that somebody has read.
                    if let Some(list) = &app.picker {
                        list.read();
                    }
                    app.manage = true;
                    app.notice.confirm(EARLIER.into());
                    app.voice_message = Some(VoiceMessage::Text(EARLIER.into()));
                })
                .unwrap();
            draw(handle, cx);
            let before = look(handle, cx);
            if i == 0 {
                out += &format!("before: {}\n", said(&before, &[]));
            }
            let (key, command) = handle
                .read_with(cx, |app, cx| pressed(app, cx).swap_remove(i))
                .unwrap();
            let name = label(&command);
            let bound = key.and_then(|action| {
                AnyWindowHandle::from(handle)
                    .update(cx, |_, w, _| {
                        w.highest_precedence_binding_for_action(&*action)
                    })
                    .unwrap()
            });
            if let Some(binding) = bound {
                AnyWindowHandle::from(handle)
                    .update(cx, |_, w, cx| {
                        // One that never comes up would be held in every line after it.
                        for stroke in binding.keystrokes() {
                            let keystroke = stroke.inner().clone();
                            crate::runner::as_a_person(&keystroke.key);
                            w.dispatch_keystroke(keystroke.clone(), cx);
                            crate::runner::came_up(&keystroke.key);
                            let up = gpui::KeyUpEvent { keystroke };
                            w.dispatch_event(gpui::PlatformInput::KeyUp(up), cx);
                        }
                    })
                    .unwrap();
            } else {
                handle
                    .update(cx, |app, w, cx| app.act(command, w, cx))
                    .unwrap();
            }
            draw(handle, cx);
            let after = look(handle, cx);
            out += &format!("{name}: {}\n", said(&after, &before));
        }
    }
    settle(handle, cx, "the last command").await;
    out
}

type Seen = Vec<(&'static str, String)>;

fn said(now: &Seen, before: &[(&'static str, String)]) -> String {
    let changed: Vec<_> = now
        .iter()
        .filter(|(what, how)| match *what {
            "keeps" => !how.is_empty(),
            _ => !before.contains(&(what, how.clone())),
        })
        .map(|(what, how)| format!("{what}={how}"))
        .collect();
    if changed.is_empty() {
        "nothing".into()
    } else {
        changed.join(", ")
    }
}

fn look(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> Seen {
    let keyboard = AnyWindowHandle::from(handle)
        .update(cx, |_, w, _| {
            let stack = w.context_stack();
            let names: Vec<_> = stack.iter().skip(1).map(|c| format!("{c:?}")).collect();
            if names.is_empty() {
                "elsewhere".into()
            } else {
                names.join(" > ")
            }
        })
        .unwrap();
    handle
        .update(cx, |app, w, cx| {
            let (p, work) = (app.project(), app.work());
            let or_none = |text: Option<String>| text.unwrap_or_else(|| "none".into());
            let open = |open: bool| if open { "open" } else { "closed" }.to_owned();
            let quoted = |text: &str| format!("“{text}”");
            let list = app.picker.as_ref().map(|list| {
                let first = list.matches.first().map(|&i| &list.entries[i].label);
                match first {
                    Some(first) => format!("{} from {}", list.matches.len(), quoted(first)),
                    None if list.loading.is_some() => "reading".into(),
                    None => "empty".into(),
                }
            });
            let mut kept = vec![];
            if app.manage {
                kept.push("menu");
            }
            if app.notice.text == EARLIER {
                kept.push("message");
            }
            if matches!(&app.voice_message, Some(VoiceMessage::Text(text)) if text == EARLIER) {
                kept.push("dictation");
            }
            let message = match (&app.notice.problem, &*app.notice.text) {
                (Some(problem), _) => format!("problem {}", quoted(problem)),
                (None, "" | EARLIER) => "none".into(),
                (None, text) => quoted(text),
            };
            vec![
                ("list", or_none(list)),
                (
                    "page",
                    if app.settings_page().is_some() {
                        "Settings".into()
                    } else {
                        open(app.page.is_some())
                    },
                ),
                (
                    "find",
                    or_none(app.find.surface.map(|surface| {
                        let place = match surface {
                            find::Surface::Terminal => "terminal",
                            find::Surface::Document => "file",
                            find::Surface::Conversation => "chat",
                            find::Surface::Prompt => "prompt",
                        };
                        let replace = app.find.replacement.as_ref().map_or("", |_| " and replace");
                        format!("{place}{replace}")
                    })),
                ),
                ("reader", open(app.find.output.is_some())),
                (
                    "field",
                    or_none(app.input.map(|field| {
                        let name = match field {
                            Field::Search => "search",
                            Field::Rename => "rename",
                        };
                        format!("{name} {}", quoted(&app.field.text()))
                    })),
                ),
                (
                    "question",
                    or_none(
                        w.has_active_prompt()
                            .then(|| quoted(decision::latest_title(cx))),
                    ),
                ),
                ("message", message),
                ("keeps", kept.join(" ")),
                (
                    "project",
                    if app.index == 0 { "scratchpad" } else { "open" }.into(),
                ),
                ("folded", p.collapsed.to_string()),
                (
                    "chat",
                    format!("{} of {}", p.selected + 1, work.chats.len()),
                ),
                ("draft", quoted(&p.chat().note)),
                ("queued", p.chat().follow_ups.len().to_string()),
                (
                    "pane",
                    match p.dock {
                        None => "none",
                        Some(Dock::Files) => "files",
                        Some(Dock::Editor) => "editor",
                        Some(Dock::Changes) => "changes",
                    }
                    .into(),
                ),
                ("file", or_none(p.active.clone())),
                ("review", p.review.to_string()),
                (
                    "unsaved",
                    p.buffers.values().any(project::Buffer::dirty).to_string(),
                ),
                (
                    "terminal",
                    match (work.panel, work.expanded) {
                        (false, _) => "closed",
                        (true, false) => "open",
                        (true, true) => "large",
                    }
                    .into(),
                ),
                ("sidebar", open(app.layout.sidebar)),
                ("archived", app.archived.to_string()),
                ("text", format!("{}%", app.text_size.percent())),
                ("keyboard", keyboard),
            ]
        })
        .unwrap()
}
