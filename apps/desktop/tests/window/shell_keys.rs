//! A Return that is held down goes on in a shell only if it went down there, and
//! only until something else writes to the prompt or takes the keyboard. Else it
//! would run a line that nobody meant to run.
use super::{AsyncApp, Axio, Command, WindowHandle};
use crate::chats;
use crate::runner::stand_in::{act, room, until};
use crate::runner::{down, front::FRONT, read_list, up};
use crate::terminal::{self, composition::Input, retained_text};
use gpui::{AnyWindowHandle, InputHandler, Pixels, Size};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// What comes between a Return on an empty line and the next repeat.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Then {
    Paste,
    Composed,
    Interrupt,
    List,
    Project,
    OtherApp,
}

const ALL: [Then; 6] = [
    Then::Paste,
    Then::Composed,
    Then::Interrupt,
    Then::List,
    Then::Project,
    Then::OtherApp,
];

struct Shells {
    handle: WindowHandle<Axio>,
    projects: [usize; 2],
    lines: usize,
    // All that went wrong, so that one run tells everything.
    wrong: Vec<String>,
}

pub async fn run(handle: WindowHandle<Axio>, target: Size<Pixels>, cx: &mut AsyncApp) {
    let start = Instant::now();
    room(handle, target, cx).await;
    let other = PathBuf::from(std::env::var_os("AXIO_TRIAL_OTHER").unwrap());
    let projects = handle
        .update(cx, |app, w, cx| {
            let first = app.index;
            assert!(app.open(&other, w, cx));
            [first, app.index]
        })
        .unwrap();
    let mut shells = Shells {
        handle,
        projects,
        lines: 0,
        wrong: Vec::new(),
    };
    // Each shell runs one command first. What is typed before it reads can be on
    // screen twice.
    for project in [1, 0] {
        shells.goes_to(project, cx);
        shells.writes("echo low-tide\r", cx);
        shells.says("low-tide", cx).await;
    }
    // Only X11 sends repeats without a mark.
    let x11 = cx.update(|cx| cx.compositor_name()) == "X11";
    for marked in [true, false] {
        if marked || x11 {
            shells.goes_on(marked, cx).await;
            for then in ALL {
                // X11 can't tell this one from a new press. The first one counts.
                if marked || then != Then::OtherApp {
                    shells.ends(then, marked, cx).await;
                }
            }
        }
    }
    let wrong = shells.wrong;
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    eprintln!("{} s in all.", start.elapsed().as_secs());
    eprintln!("Keys in the shell passed.");
}

impl Shells {
    fn goes_to(&self, project: usize, cx: &mut AsyncApp) {
        let project = chats::Command::Project(self.projects[project]);
        act(self.handle, cx, Command::Chats(project));
        self.handle
            .update(cx, |app, w, cx| {
                app.show_terminal(w, cx);
                assert!(app.terminal_focus.is_focused(w));
            })
            .unwrap();
    }

    // As Paste does. No trial reads or changes the clipboard.
    fn writes(&self, text: &str, cx: &mut AsyncApp) {
        self.handle
            .update(cx, |app, w, cx| app.send_keys(text.as_bytes(), w, cx))
            .unwrap();
    }

    // All the shell wrote, since an empty line more can leave the screen as it is.
    fn text(&self, cx: &AsyncApp) -> String {
        self.handle.read_with(cx, |app, _| written(app)).unwrap()
    }

    async fn says(&self, words: &str, cx: &mut AsyncApp) {
        until(self.handle, cx, words, |app| {
            written(app).lines().any(|line| line.trim() == words)
        })
        .await;
        self.settles(cx).await;
    }

    // Until it writes nothing more, and what it wrote by then.
    async fn settles(&self, cx: &mut AsyncApp) -> String {
        let end = Instant::now() + Duration::from_secs(8);
        let (mut last, mut since) = (self.text(cx), Instant::now());
        while since.elapsed() < Duration::from_millis(250) {
            assert!(Instant::now() < end, "the shell went on writing");
            let timer = cx.background_executor().timer(Duration::from_millis(20));
            timer.await;
            let now = self.text(cx);
            if now != last {
                (last, since) = (now, Instant::now());
            }
        }
        last
    }

    async fn writes_after(&self, before: &str, what: &str, cx: &mut AsyncApp) {
        until(self.handle, cx, what, |app| written(app) != before).await;
        self.settles(cx).await;
    }

    // Held in the shell where it went down.
    async fn goes_on(&self, marked: bool, cx: &mut AsyncApp) {
        for is_held in [false, marked, marked] {
            let before = self.settles(cx).await;
            down(self.handle, cx, "enter", is_held);
            self.writes_after(&before, "the next empty line", cx).await;
        }
        up(self.handle, cx, "enter");
    }

    async fn ends(&mut self, then: Then, marked: bool, cx: &mut AsyncApp) {
        let handle = self.handle;
        let what = format!("{then:?}, marked: {marked}");
        eprintln!("A repeat after {what}");
        let before = self.settles(cx).await;
        down(handle, cx, "enter", false);
        self.writes_after(&before, "an empty line", cx).await;
        if matches!(then, Then::List | Then::Project) {
            up(handle, cx, "enter");
        }
        self.lines += 1;
        let words = format!("ebb-{}", self.lines);
        let line = format!("echo {words}");
        match then {
            Then::Paste => self.writes(&line, cx),
            Then::Composed => self.composes(&line, cx),
            Then::Interrupt => {
                let stop = |app: &Axio, _: &gpui::App| app.work().terminals.current().unwrap();
                let shell = handle.read_with(cx, stop).unwrap();
                act(
                    handle,
                    cx,
                    Command::Terminal(terminal::Command::Interrupt(shell)),
                );
            }
            Then::List => self.chooses_the_shell(cx),
            Then::Project => {
                self.goes_to(1, cx);
                let there = self.settles(cx).await;
                down(handle, cx, "enter", false);
                self.writes_after(&there, "an empty line there", cx).await;
                self.goes_to(0, cx);
            }
            Then::OtherApp => {
                for front in [false, true] {
                    FRONT.set(front);
                    handle
                        .update(cx, |app, w, cx| {
                            app.switched_window(w, cx);
                            // The window of a trial is never in front.
                            if front {
                                app.back_from_another_app(w, cx);
                            }
                        })
                        .unwrap();
                }
            }
        }
        let typed = matches!(then, Then::Paste | Then::Composed);
        if typed {
            until(handle, cx, "the line", |app| {
                written(app).trim_end().ends_with(&line)
            })
            .await;
        }
        let before = self.settles(cx).await;
        for _ in 0..2 {
            down(handle, cx, "enter", marked);
        }
        let after = self.settles(cx).await;
        up(handle, cx, "enter");
        if after != before {
            self.wrong.push(format!("{what}: the shell got a repeat"));
            // The line is gone, so there is nothing left to run.
            return;
        }
        down(handle, cx, "enter", false);
        up(handle, cx, "enter");
        if typed {
            self.says(&words, cx).await;
        } else {
            self.writes_after(&before, "a new press", cx).await;
        }
    }

    // Text that an input method puts in at the end.
    fn composes(&self, line: &str, cx: &mut AsyncApp) {
        let handle = self.handle;
        let mut input = handle
            .update(cx, |app, _, cx| Input {
                app: cx.weak_entity(),
                mark: app.work().shell().unwrap().mark.clone(),
                caret: Default::default(),
            })
            .unwrap();
        AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| {
                input.replace_and_mark_text_in_range(None, line, None, w, cx);
                input.replace_text_in_range(None, line, w, cx);
            })
            .unwrap();
    }

    // The Return that chooses it in the list stays down.
    fn chooses_the_shell(&self, cx: &mut AsyncApp) {
        let handle = self.handle;
        act(handle, cx, Command::Commands);
        handle
            .update(cx, |app, w, cx| {
                let row = "Switch to terminal 1";
                app.field
                    .set(row, (8, "Search commands"), row.len(), "", cx);
                app.update_picker(0, w, cx);
                let list = app.picker.as_ref().unwrap();
                assert_eq!(list.entries[list.matches[0]].label, row);
                assert!(!app.terminal_focus.is_focused(w));
            })
            .unwrap();
        read_list(handle, cx);
        down(handle, cx, "enter", false);
        handle
            .update(cx, |app, w, _| {
                assert!(app.picker.is_none() && app.terminal_focus.is_focused(w));
            })
            .unwrap();
    }
}

fn written(app: &Axio) -> String {
    let shell = app.work().shell().unwrap();
    retained_text(shell.parser.screen())
}
