//! Click a control that goes away, then use the keyboard. Both text renderers.
use super::{AsyncApp, Axio, Command, WindowHandle, list_key, output::click, settle};
use crate::{
    changes, changes::Scope, chats, files, keys::hint, runner::prepare_viewport, terminal,
};
use crate::{find, search};
use gpui::{AnyWindowHandle, App, Bounds, ElementId, Pixels, Size, Window, px, size};
use std::{
    cell::RefCell,
    path::Path,
    process::Stdio,
    time::{Duration, Instant},
};

const FILE: &str = "keys.txt";
const OTHER: &str = "keys-other.txt";

thread_local! {
    static BUTTONS: RefCell<Vec<(ElementId, Bounds<Pixels>)>> = const { RefCell::new(Vec::new()) };
    // All that stands in it, not only what comes first.
    static WHOLE: RefCell<Vec<(ElementId, Bounds<Pixels>)>> = const { RefCell::new(Vec::new()) };
    // What a list covers.
    static BELOW: RefCell<Vec<(ElementId, Bounds<Pixels>)>> = const { RefCell::new(Vec::new()) };
}

/// Tells what a list covers from what a press can get to. Both can have a part
/// with the same name.
pub fn below(empty: gpui::Div) -> gpui::Div {
    use gpui::{ParentElement as _, Styled as _};
    let from = std::rc::Rc::new(std::cell::Cell::new(0));
    let start = from.clone();
    let first = gpui::canvas(
        move |_, _, _| start.set(BUTTONS.with_borrow(Vec::len)),
        |_, _, _, _| {},
    );
    empty
        .child(first.size_0())
        .on_children_prepainted(move |_, _, _| {
            BELOW.set(BUTTONS.with_borrow_mut(|all| all.split_off(from.get())));
        })
}

/// Where these are, below the list that is open.
#[cfg(feature = "window-trial")]
pub fn drawn_below<const N: usize>(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    ids: [ElementId; N],
) -> [Option<Bounds<Pixels>>; N] {
    BELOW.take();
    draw(handle, cx);
    BELOW.with_borrow(|all| ids.map(|id| all.iter().find(|(i, _)| *i == id).map(|(_, at)| *at)))
}

pub fn watch(id: ElementId) -> impl Fn(Vec<Bounds<Pixels>>, &mut Window, &mut App) + 'static {
    move |items, _, _| {
        if let Some(first) = items.first() {
            BUTTONS.with_borrow_mut(|all| all.push((id.clone(), *first)));
            let all = items.iter().fold(*first, |all, it| all.union(it));
            // What measures the place of a tip lies over the other parts and
            // leaves out only the edge.
            let covers = items.len() > 1 && items.contains(&all);
            let whole = all.dilate(px(if covers { 2. } else { 9. }));
            WHOLE.with_borrow_mut(|all| all.push((id.clone(), whole)));
        }
    }
}

/// Each whole button, with its edge and the space at both ends.
#[cfg(feature = "window-trial")]
pub fn buttons<const N: usize>(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    ids: [ElementId; N],
) -> [Option<Bounds<Pixels>>; N] {
    WHOLE.take();
    draw(handle, cx);
    WHOLE.with_borrow(|all| ids.map(|id| all.iter().find(|(i, _)| *i == id).map(|(_, at)| *at)))
}

/// Watches the first children, one name for each.
pub fn watch_each(
    ids: &'static [&'static str],
) -> impl Fn(Vec<Bounds<Pixels>>, &mut Window, &mut App) + 'static {
    move |items, _, _| {
        let named = ids.iter().zip(items).map(|(&id, at)| (id.into(), at));
        BUTTONS.with_borrow_mut(|all| all.extend(named));
    }
}

pub fn draw(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        })
        .unwrap();
}

pub fn drawn(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    id: &ElementId,
) -> Option<Bounds<Pixels>> {
    let [at] = drawn_each(handle, cx, [id.clone()]);
    at
}

/// Where these are in one and the same picture.
pub fn drawn_each<const N: usize>(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    ids: [ElementId; N],
) -> [Option<Bounds<Pixels>>; N] {
    BUTTONS.take();
    draw(handle, cx);
    BUTTONS.with_borrow(|all| ids.map(|id| all.iter().find(|(i, _)| *i == id).map(|(_, at)| *at)))
}

fn viewport(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> Size<Pixels> {
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, _| w.viewport_size())
        .unwrap()
}

pub fn press(handle: WindowHandle<Axio>, cx: &mut AsyncApp, id: impl Into<ElementId>) {
    let id = id.into();
    let at = drawn(handle, cx, &id).unwrap_or_else(|| panic!("{id:?} is not drawn"));
    let size = viewport(handle, cx);
    let shown = Bounds::new(Default::default(), size).contains(&at.center());
    assert!(shown, "{id:?} at {at:?} is outside {size:?}");
    crate::runner::look();
    click(handle, cx, at);
    draw(handle, cx);
}

fn act(handle: WindowHandle<Axio>, cx: &mut AsyncApp, command: Command) {
    handle
        .update(cx, |app, w, cx| app.act(command, w, cx))
        .unwrap();
}

async fn compared(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let end = Instant::now() + Duration::from_secs(5);
    while handle
        .read_with(cx, |app, _| app.project().changes.comparing)
        .unwrap()
    {
        assert!(Instant::now() < end, "the comparison did not finish");
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    draw(handle, cx);
}

fn git(root: &Path, args: &[&str]) {
    let mut git = std::process::Command::new("git");
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("GIT_") {
            git.env_remove(name);
        }
    }
    let status = git
        .args(args)
        .current_dir(root)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?}");
}

/// Keys and the menu bar both start from the focused control.
fn reaches(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> bool {
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| w.is_action_available(&crate::Save, cx))
        .unwrap()
}

/// Whether shortcuts still work. Leaves the window as it was.
pub fn answers(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> bool {
    let menu = reaches(handle, cx);
    list_key(handle, cx, hint("cmd-shift-p", "ctrl-shift-p"));
    let opened = handle.read_with(cx, |app, _| app.picker.is_some()).unwrap();
    if opened {
        act(handle, cx, Command::CancelField);
        draw(handle, cx);
    }
    menu && opened
}

struct Trial {
    handle: WindowHandle<Axio>,
    edits: usize,
    failed: Vec<String>,
}
impl Trial {
    /// Unsaved edits in the editor, with the keyboard in the file.
    fn edit(&mut self, cx: &mut AsyncApp) {
        self.edits += 1;
        let text = format!("tide {}\n", self.edits);
        self.handle
            .update(cx, |app, w, cx| {
                app.act(Command::Files(files::Command::Open(FILE.into())), w, cx);
                assert!(app.document.recover(app.document.revision(), &text));
                app.capture();
                assert!(app.project().current().unwrap().dirty());
            })
            .unwrap();
        draw(self.handle, cx);
    }
    fn fail(&mut self, cx: &mut AsyncApp, click: &str, what: &str) {
        self.failed.push(format!("{click}: {what}"));
        self.handle
            .update(cx, |app, w, cx| app.focus_surface(w, cx))
            .unwrap();
        draw(self.handle, cx);
    }
    fn answers(&mut self, cx: &mut AsyncApp, click: &str) {
        if !answers(self.handle, cx) {
            self.fail(cx, click, "no shortcut worked");
        }
    }
    /// Save by shortcut must write the edits, then another shortcut must work.
    fn saves(&mut self, cx: &mut AsyncApp, click: &str) {
        if !reaches(self.handle, cx) {
            return self.fail(cx, click, "no shortcut worked");
        }
        list_key(self.handle, cx, hint("cmd-s", "ctrl-s"));
        let (saved, said) = self
            .handle
            .read_with(cx, |app, _| {
                let saved = std::fs::read_to_string(app.project().root.join(FILE)).unwrap();
                let said = app.notice.problem.clone();
                (saved, said.unwrap_or_else(|| app.notice.text.clone()))
            })
            .unwrap();
        if saved != format!("tide {}\n", self.edits) {
            self.fail(cx, click, &format!("not saved, and it said {said:?}"));
        } else if !said.starts_with("Saved") {
            self.fail(cx, click, &format!("saved, but it said {said:?}"));
        }
        self.answers(cx, click);
    }
}

/// Shows the chat and Changes side by side.
async fn widen(handle: WindowHandle<Axio>, available: Size<Pixels>, cx: &mut AsyncApp) {
    prepare_viewport(handle.into(), available, cx).await;
    handle
        .update(cx, |app, w, _| assert!(!app.compact(w)))
        .unwrap();
}

/// A control that goes away takes nothing from one that is still there.
async fn keeps(handle: WindowHandle<Axio>, available: Size<Pixels>, cx: &mut AsyncApp) {
    let focused = |cx: &mut AsyncApp| {
        AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| w.focused(cx))
            .unwrap()
    };
    widen(handle, available, cx).await;
    act(
        handle,
        cx,
        Command::Changes(changes::Command::CompareScope(Scope::Staged)),
    );
    compared(handle, cx).await;
    let home = std::path::PathBuf::from(std::env::var_os("AXIO_DIR").unwrap());
    handle
        .update(cx, |app, _, _| {
            let shell = crate::terminal::Terminal::launch(&app.project().root, &home, 16, 80);
            app.work_mut().terminals.fixture(shell.unwrap());
            app.work_mut().panel = true;
        })
        .unwrap();
    draw(handle, cx);
    for place in ["prompt", "terminal", "button", "Tab", "picker"] {
        match place {
            "button" => press(handle, cx, "manage"),
            "Tab" => {
                press(handle, cx, "refresh-changes");
                compared(handle, cx).await;
                // The button was gone for a while, so its pane has the keyboard.
                let in_pane = handle.update(cx, |app, w, cx| {
                    let in_pane = app.dock_focus.is_focused(w);
                    app.focus_editor(w, cx);
                    in_pane
                });
                assert!(in_pane.unwrap(), "Refresh took the keyboard elsewhere");
                draw(handle, cx);
                list_key(handle, cx, "tab");
            }
            _ => handle
                .update(cx, |app, w, cx| match place {
                    "terminal" => w.focus(&app.terminal_focus, cx),
                    "picker" => app.act(Command::Commands, w, cx),
                    _ => app.focus_editor(w, cx),
                })
                .unwrap(),
        }
        draw(handle, cx);
        let before = focused(cx);
        assert!(before.is_some());
        handle
            .update(cx, |app, w, cx| {
                app.compare(w, cx);
                assert!(app.project().changes.comparing);
            })
            .unwrap();
        draw(handle, cx);
        assert!(
            focused(cx) == before,
            "a refresh took focus from the {place}"
        );
        compared(handle, cx).await;
        assert!(
            focused(cx) == before,
            "a result took focus from the {place}"
        );
    }
    list_key(handle, cx, "escape");
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Terminal(terminal::Command::Toggle), w, cx);
            app.work_mut().terminals = Default::default();
        })
        .unwrap();
}

/// Review and Apply share a place in a picker, which keeps the keyboard.
async fn in_picker(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let confirming = |cx: &mut AsyncApp| {
        handle
            .read_with(cx, |app, _| app.replacing().map(|panel| panel.confirming()))
            .unwrap()
    };
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::ProjectSearch(search::Command::Open), w, cx);
            app.field
                .set("low", (12, "Find text in project"), 3, "", cx);
            app.update_picker(0, w, cx);
        })
        .unwrap();
    settle(handle, cx).await;
    draw(handle, cx);
    list_key(handle, cx, hint("cmd-alt-f", "ctrl-alt-f"));
    settle(handle, cx).await;
    press(handle, cx, "review-project");
    assert_eq!(confirming(cx), Some(true));
    list_key(handle, cx, "escape");
    assert_eq!(confirming(cx), Some(false), "Escape stopped after Review");
    list_key(handle, cx, "escape");
    draw(handle, cx);
    act(handle, cx, Command::CancelField);
    draw(handle, cx);
}

// `available` is the size of a new window, which a small display limits. The
// narrowest sidebar leaves room for the chat and Changes at 1024px too.
pub async fn run(
    handle: WindowHandle<Axio>,
    original: usize,
    available: Size<Pixels>,
    cx: &mut AsyncApp,
) {
    let root = handle
        .update(cx, |app, w, cx| {
            if app.index != original {
                app.act(Command::Chats(chats::Command::Project(original)), w, cx);
            }
            app.project().root.clone()
        })
        .unwrap();
    let before = viewport(handle, cx);
    let sidebar = handle
        .update(cx, |app, _, _| {
            std::mem::replace(&mut app.layout.sidebar_width, px(198.))
        })
        .unwrap();
    widen(handle, available, cx).await;
    act(handle, cx, Command::Dismiss);
    std::fs::write(root.join(FILE), "tide 0\n").unwrap();
    std::fs::write(root.join(OTHER), "low\n").unwrap();
    git(&root, &["add", FILE]);
    let mut trial = Trial {
        handle,
        edits: 0,
        failed: Vec::new(),
    };

    // Changes. Refresh is not drawn while it compares.
    trial.edit(cx);
    act(
        handle,
        cx,
        Command::Changes(changes::Command::CompareScope(Scope::Staged)),
    );
    compared(handle, cx).await;
    press(handle, cx, "refresh-changes");
    trial.answers(cx, "Refresh while it compares");
    compared(handle, cx).await;
    press(handle, cx, "refresh-changes");
    compared(handle, cx).await;
    trial.saves(cx, "Refresh in Changes");
    for (id, name) in [
        ("commit-staged", "Commit staged changes…"),
        ("review-history", "History…"),
        ("compare-branch", "Compare…"),
        ("task-worktree", "New worktree…"),
    ] {
        trial.edit(cx);
        act(
            handle,
            cx,
            Command::Changes(changes::Command::CompareScope(Scope::Staged)),
        );
        compared(handle, cx).await;
        press(handle, cx, id);
        settle(handle, cx).await;
        draw(handle, cx);
        handle
            .read_with(cx, |app, _| assert!(app.picker.is_some(), "{name}"))
            .unwrap();
        list_key(handle, cx, "escape");
        handle
            .read_with(cx, |app, _| assert!(app.picker.is_none(), "{name}"))
            .unwrap();
        trial.saves(cx, name);
    }
    trial.edit(cx);
    act(
        handle,
        cx,
        Command::Changes(changes::Command::CompareScope(Scope::Untracked)),
    );
    compared(handle, cx).await;
    let row = handle
        .read_with(cx, |app, _| {
            let snapshot = app
                .project()
                .changes
                .snapshot
                .as_ref()
                .unwrap()
                .as_ref()
                .unwrap();
            format!("delta-New-{}", snapshot.files[0].path)
        })
        .unwrap();
    press(handle, cx, gpui::SharedString::from(row));
    trial.answers(cx, "A file in Changes");
    #[cfg(feature = "window-trial")]
    {
        handle
            .update(cx, |app, w, cx| {
                let snapshot = app
                    .project()
                    .changes
                    .snapshot
                    .as_ref()
                    .unwrap()
                    .as_ref()
                    .unwrap();
                let row = snapshot.files.iter().position(|f| f.path == OTHER);
                app.act(
                    Command::Changes(changes::Command::Patch(row.unwrap())),
                    w,
                    cx,
                );
                app.project().show_patch();
            })
            .unwrap();
        press(handle, cx, "stage-file");
        let end = Instant::now() + Duration::from_secs(5);
        while !AnyWindowHandle::from(handle)
            .update(cx, |_, w, _| w.has_active_prompt())
            .unwrap()
        {
            assert!(Instant::now() < end, "Stage file did not ask");
            cx.background_executor()
                .timer(Duration::from_millis(10))
                .await;
        }
        draw(handle, cx);
        list_key(handle, cx, "tab");
        list_key(handle, cx, "enter");
        let end = Instant::now() + Duration::from_secs(5);
        while handle
            .read_with(cx, |app, _| {
                let p = app.project();
                app.confirming || p.changes.git_writing || p.changes.comparing
            })
            .unwrap()
        {
            assert!(Instant::now() < end, "Stage file did not finish");
            cx.background_executor()
                .timer(Duration::from_millis(10))
                .await;
        }
        assert!(drawn(handle, cx, &"stage-file".into()).is_none());
        trial.saves(cx, "Stage file");
        git(&root, &["rm", "-qf", "--cached", OTHER]);
    }
    trial.edit(cx);
    act(handle, cx, Command::Changes(changes::Command::Toggle));
    compared(handle, cx).await;
    press(handle, cx, "return-file");
    trial.saves(cx, "Back to file");
    trial.edit(cx);
    act(handle, cx, Command::Changes(changes::Command::Toggle));
    compared(handle, cx).await;
    press(handle, cx, "close-dock");
    trial.saves(cx, "Closing Changes");
    trial.edit(cx);
    press(handle, cx, "changes");
    compared(handle, cx).await;
    press(handle, cx, "changes");
    trial.saves(cx, "Changes in the header");
    trial.edit(cx);
    press(handle, cx, "browse");
    trial.saves(cx, "Files");

    // The editor.
    trial.edit(cx);
    let draft = "one\ntwo\nthree\nfour\nTIDE\n";
    let disk = "ONE\ntwo\nthree\nfour\nfive\n";
    handle
        .update(cx, |app, w, cx| {
            let path = root.join(FILE);
            app.act(Command::Files(files::Command::Save), w, cx);
            std::fs::write(&path, "one\ntwo\nthree\nfour\nfive\n").unwrap();
            app.reload_file(w, cx);
            assert!(app.document.recover(app.document.revision(), draft));
            app.capture();
            std::fs::write(&path, disk).unwrap();
            assert!(app.project_mut().check_disk());
        })
        .unwrap();
    press(handle, cx, "combine");
    list_key(handle, cx, hint("cmd-s", "ctrl-s"));
    let saved = std::fs::read_to_string(root.join(FILE)).unwrap();
    if saved != "ONE\ntwo\nthree\nfour\nTIDE\n" {
        trial.fail(cx, "Combine separate edits", "not saved");
        act(handle, cx, Command::Files(files::Command::Save));
    }
    trial.answers(cx, "Combine separate edits");
    act(
        handle,
        cx,
        Command::Files(files::Command::Open(OTHER.into())),
    );
    draw(handle, cx);
    press(handle, cx, "close-file");
    trial.edit(cx);
    trial.saves(cx, "Closing a tab");
    trial.edit(cx);
    handle
        .update(cx, |app, _, cx| {
            app.fail("Synthetic problem");
            cx.notify();
        })
        .unwrap();
    press(handle, cx, "dismiss");
    trial.saves(cx, "Dismiss");
    for (open, id, name) in [
        (
            Command::Find(find::Command::Show),
            "find-close",
            "Done in Find",
        ),
        (
            Command::Find(find::Command::Show),
            "show-replace",
            "Replace in Find",
        ),
    ] {
        trial.edit(cx);
        act(handle, cx, open);
        press(handle, cx, id);
        trial.saves(cx, name);
        act(handle, cx, Command::Find(find::Command::Close));
    }

    // The sidebar and the header.
    trial.edit(cx);
    press(handle, cx, "hide");
    trial.saves(cx, "Hide sidebar");
    trial.edit(cx);
    press(handle, cx, "reopen");
    trial.saves(cx, "Show sidebar");
    trial.edit(cx);
    let editor_focus = handle
        .update(cx, |_, w, cx| w.focused(cx).unwrap())
        .unwrap();
    press(handle, cx, "settings");
    list_key(handle, cx, "escape");
    handle
        .update(cx, |app, w, _| {
            assert!(
                !app.covered() && editor_focus.is_focused(w),
                "the gear took the keyboard"
            );
        })
        .unwrap();
    trial.saves(cx, "Settings");
    trial.edit(cx);
    press(handle, cx, "new");
    trial.saves(cx, "New chat");
    super::rights::keep_chat(handle, cx).await;
    let (empty, count, added) = handle
        .read_with(cx, |app, _| {
            let p = app.project();
            (p.selected, p.work.chats.len(), p.chat().added)
        })
        .unwrap();
    list_key(handle, cx, hint("cmd-n", "ctrl-n"));
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.project().selected, empty);
            assert_eq!(app.work().chats.len(), count);
            assert!(app.project().chat().added > added, "New chat did nothing");
            assert!(app.editor.focused(w, cx) && app.editor.text().is_empty());
            // A recording can still be waiting for its words in an empty prompt.
            let mut here = app.target();
            let recording = app.project().chat().added;
            here.stamp = 1;
            let dictate = crate::voice::Mode::Dictate;
            app.voice.begin(dictate, here, false).unwrap();
            app.voice.release(dictate, here, false).unwrap();
            app.act(Command::Chats(chats::Command::New), w, cx);
            assert_ne!(app.project().selected, here.chat);
            assert!(app.projects[here.project].work.chats[here.chat].added == recording);
            app.voice.cancel();
        })
        .unwrap();
    trial.edit(cx);
    press(handle, cx, "manage");
    press(handle, cx, "archive");
    trial.saves(cx, "Archive");
    press(handle, cx, "scratch");
    trial.answers(cx, "Another project");
    press(handle, cx, format!("project-{original}"));
    trial.answers(cx, "Back to the project");

    // A narrow window shows Changes instead of the chat.
    trial.edit(cx);
    prepare_viewport(handle.into(), size(px(730.), available.height), cx).await;
    act(
        handle,
        cx,
        Command::Changes(changes::Command::CompareScope(Scope::Staged)),
    );
    compared(handle, cx).await;
    handle
        .update(cx, |app, w, _| assert!(app.compact(w)))
        .unwrap();
    press(handle, cx, "refresh-changes");
    compared(handle, cx).await;
    trial.saves(cx, "Refresh in a narrow window");
    keeps(handle, available, cx).await;
    in_picker(handle, cx).await;

    git(&root, &["rm", "-qf", "--cached", FILE]);
    handle
        .update(cx, |app, w, cx| {
            for name in [FILE, OTHER] {
                app.act(Command::Files(files::Command::Open(name.into())), w, cx);
                app.act(Command::Files(files::Command::Close), w, cx);
                std::fs::remove_file(root.join(name)).unwrap();
            }
            app.layout.sidebar_width = sidebar;
        })
        .unwrap();
    prepare_viewport(handle.into(), before, cx).await;
    assert!(
        trial.failed.is_empty(),
        "The keyboard stopped after a click:\n{}",
        trial.failed.join("\n")
    );
    eprintln!("Keys after clicks passed.");
}
