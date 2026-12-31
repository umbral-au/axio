//! The control with the keyboard goes away by itself. Nobody chose the next
//! place, so no shell gets the keyboard, and a file only if the control belonged
//! to it. A click leaves it where it was. The end lists all that went wrong.
use super::interaction::{Answer, answered, draw};
use super::keyboard::{Kept, settled};
use super::names::in_field;
use super::stopping::{shut, to_box, to_file, to_shell, types};
use super::{AsyncApp, Axio, Command, WindowHandle, list_key};
use crate::keys::hint;
use crate::project::{Dock, FollowUp};
use crate::runner::stand_in::{act, mouse, until};
use crate::runner::{drawn, press};
use crate::saved::Part;
use crate::work::queue::Flow;
use crate::{changes, chats, decision, files, find};
use gpui::{Context, Window, point, px};
use std::time::Duration;

const SIDEBAR: &str = hint("cmd-b", "ctrl-b");
const LINE: &str = "echo ebb-tide";

fn letters(kept: &Kept, place: &str) -> usize {
    let text = match place {
        "file" => kept.file.as_deref(),
        "shell" => kept.shell.as_deref().map(str::trim_end),
        _ => Some(&*kept.draft),
    };
    text.expect(place).chars().count()
}

struct Lost {
    handle: WindowHandle<Axio>,
    wrong: Vec<String>,
}

impl Lost {
    fn update<T>(
        &self,
        cx: &mut AsyncApp,
        does: impl FnOnce(&mut Axio, &mut Window, &mut Context<Axio>) -> T,
    ) -> T {
        let result = self.handle.update(cx, does).unwrap();
        draw(self.handle, cx);
        result
    }

    fn place(&self, cx: &mut AsyncApp) -> &'static str {
        // The frame that misses a control only says so. The next one shows more.
        draw(self.handle, cx);
        self.update(cx, |app, w, cx| {
            [
                ("message box", app.editor.focused(w, cx)),
                ("file", app.document.focused(w, cx)),
                ("conversation", app.transcript.focused(w, cx)),
                ("shell", app.terminal_focus.is_focused(w)),
                ("field", app.field.focused(w, cx)),
                ("find", app.find.field.focused(w, cx)),
                ("pane", app.dock_focus.is_focused(w)),
                ("window", app.focus.is_focused(w)),
            ]
            .into_iter()
            .find_map(|(name, here)| here.then_some(name))
            .unwrap_or("elsewhere")
        })
    }

    fn expect<T: PartialEq + std::fmt::Debug>(&mut self, what: String, now: T, right: T) {
        eprintln!("{what}: {now:?}");
        if now != right {
            self.wrong.push(format!("{what}: {now:?}, not {right:?}"));
        }
    }

    async fn texts(&self, cx: &mut AsyncApp) -> Kept {
        if self.is(cx, |app| app.work().shell().is_some()) {
            settled(self.handle, cx).await
        } else {
            self.is(cx, Kept::now)
        }
    }

    fn is<T>(&self, cx: &AsyncApp, what: impl Fn(&Axio) -> T) -> T {
        self.handle.read_with(cx, |app, _| what(app)).unwrap()
    }

    /// The next key changes nothing. What it does can come a moment later.
    async fn harmless(&mut self, cx: &mut AsyncApp, what: &str, keys: &[&'static str]) {
        let before = self.texts(cx).await;
        for key in keys {
            list_key(self.handle, cx, key);
            cx.background_executor()
                .timer(Duration::from_millis(30))
                .await;
            let now = self.texts(cx).await;
            self.expect(
                format!("{key} after {what} is harmless"),
                now == before,
                true,
            );
        }
    }

    /// A shell that fills the window with a line that waits for Return, or a
    /// file, with the sidebar beside it.
    async fn surface(&self, large: bool, cx: &mut AsyncApp) {
        shut(self.handle, cx).await;
        if large {
            types(self.handle, cx, LINE).await;
        } else {
            self.open("tide.txt", cx);
        }
        let ready = |app: &Axio| app.layout.sidebar && app.work().expanded == large;
        assert!(self.is(cx, ready));
    }

    fn open(&self, name: &str, cx: &mut AsyncApp) {
        let open = files::Command::Open(name.into());
        act(self.handle, cx, Command::Files(open));
        to_file(self.handle, cx);
    }

    /// The keyboard is on the first row of the chats.
    fn to_row(&self, cx: &mut AsyncApp) {
        self.update(cx, |app, w, cx| {
            w.focus(&app.chat_browser.focus, cx);
            w.focus_next(cx);
        });
        let there = self.update(cx, |app, w, cx| {
            app.chat_browser.focus.contains_focused(w, cx)
        });
        assert!(there, "no row has the keyboard");
    }

    async fn with_the_sidebar(&mut self, cx: &mut AsyncApp) {
        for large in [true, false] {
            let right = if large { "window" } else { "conversation" };
            for button in [false, true] {
                self.surface(large, cx).await;
                if button {
                    // It is the first control in the window.
                    self.update(cx, |app, w, cx| w.focus(&app.focus, cx));
                    list_key(self.handle, cx, "tab");
                    list_key(self.handle, cx, "enter");
                } else {
                    self.to_row(cx);
                    list_key(self.handle, cx, SIDEBAR);
                }
                assert!(!self.is(cx, |app| app.layout.sidebar), "it is still there");
                let what = format!("the sidebar went, large shell {large}, on its button {button}");
                let place = self.place(cx);
                self.expect(format!("Once {what}"), place, right);
                self.harmless(cx, &what, &["enter"]).await;
            }
        }
    }

    /// What had the keyboard before a list or a question is gone behind it.
    async fn no_way_back(&mut self, cx: &mut AsyncApp) {
        for large in [true, false] {
            let right = if large { "window" } else { "conversation" };
            for front in ["a list", "a question"] {
                self.surface(large, cx).await;
                self.to_row(cx);
                let mut answer = None;
                if front == "a list" {
                    act(self.handle, cx, Command::Commands);
                } else {
                    answer = Some(self.update(cx, |_, w, cx| {
                        let answers = vec![("Look", 1usize)];
                        let ask =
                            decision::ask_or("Cancel", "Look at the tide?", "", answers, w, cx);
                        Box::pin(ask) as Answer
                    }));
                }
                self.update(cx, |app, _, cx| {
                    app.layout.sidebar = false;
                    cx.notify();
                });
                list_key(self.handle, cx, "escape");
                if let Some(mut answer) = answer {
                    assert_eq!(answered(&mut answer), Some(None));
                }
                assert!(self.is(cx, |app| app.picker.is_none()));
                let what = format!("{front} without a way back, large shell {large}");
                let place = self.place(cx);
                self.expect(format!("After {what}"), place, right);
                self.harmless(cx, &what, &["enter"]).await;
            }
        }
    }

    /// A control that no frame ever had belongs to no pane. A chat without
    /// messages has no conversation that could take the keyboard.
    async fn never_drawn(&mut self, talks: bool, cx: &mut AsyncApp) {
        self.surface(false, cx).await;
        self.update(cx, |app, _, _| app.layout.sidebar = false);
        let nowhere = cx.update(|cx| cx.focus_handle());
        self.update(cx, |_, w, cx| w.focus(&nowhere, cx));
        let right = if talks { "conversation" } else { "window" };
        let what = format!("a control without a frame, messages {talks}");
        let place = self.place(cx);
        self.expect(format!("After {what}"), place, right);
        self.harmless(cx, &what, &["enter"]).await;
    }

    /// The field in the sidebar gives the keyboard back itself.
    async fn after_the_field(&mut self, cx: &mut AsyncApp) {
        for (large, right) in [(true, "window"), (false, "file")] {
            for (name, key) in [(false, "escape"), (true, "escape"), (true, "enter")] {
                self.surface(large, cx).await;
                let what = format!("{key} in the field, a name {name}, large shell {large}");
                let field = if name {
                    chats::Command::Rename
                } else {
                    chats::Command::Search
                };
                act(self.handle, cx, Command::Chats(field));
                in_field(self.handle, cx).await;
                list_key(self.handle, cx, key);
                assert!(self.is(cx, |app| app.input.is_none()), "{what}");
                let place = self.place(cx);
                self.expect(format!("After {what}"), place, right);
                if large {
                    self.harmless(cx, &what, &["enter"]).await;
                }
            }
        }
    }

    /// Whoever writes somewhere and clicks goes on writing there.
    async fn clicks(&mut self, cx: &mut AsyncApp) {
        for place in ["file", "message box", "shell"] {
            if place == "message box" {
                shut(self.handle, cx).await;
            } else {
                self.surface(place == "shell", cx).await;
            }
            for button in ["hide", "reopen", "dismiss"] {
                match place {
                    "file" => to_file(self.handle, cx),
                    "shell" => to_shell(self.handle, cx),
                    _ => to_box(self.handle, cx),
                }
                if button == "dismiss" {
                    self.update(cx, |app, _, cx| {
                        app.fail("Synthetic problem");
                        cx.notify();
                    });
                }
                self.texts(cx).await;
                press(self.handle, cx, button);
                assert!(drawn(self.handle, cx, &button.into()).is_none());
                let now = self.place(cx);
                self.expect(
                    format!("In the {place} after a click on {button}"),
                    now,
                    place,
                );
                let before = letters(&self.texts(cx).await, place);
                list_key(self.handle, cx, "t");
                let after = letters(&self.texts(cx).await, place);
                let what = format!("A letter in the {place} after a click on {button}");
                self.expect(what, after, before + 1);
            }
        }
    }

    /// The same for buttons whose click would copy, send or read something. Here
    /// the button of the mouse comes up beside them, so they do nothing.
    async fn presses(&mut self, cx: &mut AsyncApp) {
        for button in ["copy-id", "send-queued", "search-saved"] {
            shut(self.handle, cx).await;
            let place = if button == "search-saved" {
                act(self.handle, cx, Command::Chats(chats::Command::Search));
                in_field(self.handle, cx).await;
                self.update(cx, |app, w, cx| {
                    app.field.set("reef", (4, "Search chats"), 4, "", cx);
                    app.type_in_field(w, cx);
                });
                "field"
            } else {
                "message box"
            };
            self.update(cx, |app, _, cx| {
                // "Send next" shows only beside an empty message box.
                app.editor.select_all();
                app.editor.raw.borrow_mut().insert("");
                let copies = button == "copy-id";
                app.manage = copies;
                let chat = app.project_mut().chat_mut();
                chat.agent.session = copies.then(|| "reef-one".into());
                if button == "send-queued" {
                    chat.flow = Flow::Held;
                    let next = FollowUp::new("Name the reefs", crate::drafts::now());
                    chat.follow_ups.push_back(next);
                }
                cx.notify();
            });
            assert_eq!(self.place(cx), place, "{button}");
            let at = drawn(self.handle, cx, &button.into()).expect(button);
            mouse(self.handle, cx, at.center(), true, 1);
            let now = self.place(cx);
            mouse(
                self.handle,
                cx,
                at.center() - point(px(0.), px(200.)),
                false,
                1,
            );
            self.expect(
                format!("In the {place} after a press on {button}"),
                now,
                place,
            );
            act(self.handle, cx, Command::CancelField);
            self.update(cx, |app, _, _| {
                app.manage = false;
                let chat = app.project_mut().chat_mut();
                assert!(chat.follow_ups.len() < 2 && !chat.agent.running());
                chat.follow_ups.clear();
                chat.agent = Default::default();
            });
        }
    }

    /// Find and the tabs belong to the file, so it keeps the keyboard.
    async fn in_the_file(&mut self, cx: &mut AsyncApp) {
        for way in ["escape", "Wider", "a tab"] {
            self.surface(false, cx).await;
            self.update(cx, |app, _, _| app.layout.sidebar = false);
            if way == "a tab" {
                self.open("notes.txt", cx);
                press(self.handle, cx, "close-file");
            } else {
                act(self.handle, cx, Command::Find(find::Command::Show));
                assert_eq!(self.place(cx), "find");
                if way == "escape" {
                    list_key(self.handle, cx, way);
                } else {
                    act(self.handle, cx, Command::Wider);
                }
                assert!(self.is(cx, |app| app.find.surface.is_none()));
            }
            let place = self.place(cx);
            self.expect(format!("In the file after {way}"), place, "file");
            let before = letters(&self.texts(cx).await, "file");
            list_key(self.handle, cx, "t");
            let after = letters(&self.texts(cx).await, "file");
            self.expect(
                format!("A letter in the file after {way}"),
                after,
                before + 1,
            );
        }
    }

    /// Changes keeps the keyboard, and there Return and Space do nothing.
    async fn in_changes(&mut self, cx: &mut AsyncApp) {
        let compared = |app: &Axio| {
            let changes = &app.project().changes;
            app.project().dock == Some(Dock::Changes) && !changes.comparing && !changes.inspecting
        };
        let unsaved = |app: &Axio| app.project().buffers.values().any(|b| b.dirty());
        for button in ["recheck", "save-all"] {
            shut(self.handle, cx).await;
            if button == "save-all" {
                self.open("notes.txt", cx);
                list_key(self.handle, cx, "t");
            }
            act(self.handle, cx, Command::Changes(changes::Command::Toggle));
            until(self.handle, cx, "the comparison", compared).await;
            assert_eq!(self.is(cx, unsaved), button == "save-all");
            press(self.handle, cx, button);
            let place = self.place(cx);
            self.expect(format!("After {button}"), place, "pane");
            until(self.handle, cx, "the next comparison", compared).await;
            assert!(!self.is(cx, unsaved), "{button} left something unsaved");
            let place = self.place(cx);
            self.expect(format!("A moment after {button}"), place, "pane");
            for key in ["enter", "space"] {
                let what = format!("{button}, in Changes");
                self.harmless(cx, &what, &[key]).await;
                let still = self.is(cx, |app| {
                    compared(app) && app.picker.is_none() && !app.confirming && app.input.is_none()
                });
                let still = still && self.place(cx) == "pane";
                self.expect(format!("{key} after {what} starts nothing"), still, true);
            }
        }
    }
}

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let wrong = Vec::new();
    let mut lost = Lost { handle, wrong };
    // The files are as they were for these two.
    lost.in_changes(cx).await;
    lost.in_the_file(cx).await;
    lost.never_drawn(false, cx).await;
    lost.update(cx, |app, w, cx| {
        let said = vec![Part::Question("Which tide is it?".into())];
        app.project_mut().chat_mut().transcript = Some(said);
        app.display_chat(w, cx);
    });
    lost.never_drawn(true, cx).await;
    lost.with_the_sidebar(cx).await;
    lost.no_way_back(cx).await;
    lost.after_the_field(cx).await;
    lost.clicks(cx).await;
    lost.presses(cx).await;
    shut(handle, cx).await;
    assert!(lost.wrong.is_empty(), "wrong: {:#?}", lost.wrong);
    eprintln!("Lost keyboard passed.");
}
