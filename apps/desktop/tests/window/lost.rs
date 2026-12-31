//! The control with the keyboard goes away by itself. Nobody chose the next
//! place, so no shell gets the keyboard, and a file only if the control belonged
//! to it. A click leaves it where it was. The end lists all that went wrong.
use super::interaction::{Answer, answered, draw};
use super::keyboard::{Kept, asked, command, enter, settled, walk};
use super::names::in_field;
use super::stopping::{shut, to_box, to_file, to_shell, types};
use super::{AsyncApp, Axio, Command, WindowHandle, list_key};
use crate::keys::hint;
use crate::project::{Dock, FollowUp};
use crate::runner::stand_in::{Turn, act, mouse, ready, until};
use crate::runner::{as_a_person, came_up, drawn, press};
use crate::saved::Part;
use crate::work::queue::Flow;
use crate::{changes, chats, decision, files, find, settings, terminal};
use gpui::{Context, Window, point, px};
use serde_json::json;
use std::time::{Duration, Instant};

const SIDEBAR: &str = hint("cmd-b", "ctrl-b");
const LINE: &str = "echo ebb-tide";
const SHORTCUTS: &str = "Keyboard shortcuts…";
const NO_LINE: &str = "Open Changes and select a comparison with added lines first.";

fn letters(kept: &Kept, place: &str) -> usize {
    let text = match place {
        "file" => kept.file.as_deref(),
        "shell" => kept.shell.as_deref().map(str::trim_end),
        _ => Some(&*kept.draft),
    };
    text.expect(place).chars().count()
}

/// The list and its chosen row, the sidebar's field, and what the fields hold.
type Front = (Option<(String, String)>, bool, String, Option<String>);

fn front(app: &Axio) -> Front {
    let list = app.picker.as_ref().map(|list| {
        let row = list.matches.get(list.selected);
        let row = row.map_or(String::new(), |&row| list.entries[row].label.clone());
        (app.picker_title(list), row)
    });
    let find = app.find.surface.map(|_| app.find.field.text());
    (list, app.input.is_some(), app.field.text(), find)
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

    /// A shell of the usual height with a line that waits for Return.
    async fn small_shell(&self, cx: &mut AsyncApp) {
        shut(self.handle, cx).await;
        types(self.handle, cx, LINE).await;
        act(
            self.handle,
            cx,
            Command::Terminal(terminal::Command::Expand),
        );
        assert!(self.is(cx, |app| app.work().panel && !app.work().expanded));
        // The shell writes the line again at its new height.
        let line = |app: &Axio| Kept::now(app).shell.unwrap().trim_end().ends_with(LINE);
        until(self.handle, cx, "the line", line).await;
        self.texts(cx).await;
        assert_eq!(self.place(cx), "shell");
    }

    fn type_letters(&self, letters: &[&'static str], cx: &mut AsyncApp) {
        for letter in letters {
            list_key(self.handle, cx, letter);
        }
    }

    /// Closes whatever is in front.
    fn put_away(&self, cx: &mut AsyncApp) {
        self.update(cx, |app, w, cx| {
            if app.picker.is_some() {
                app.dismiss_picker(w, cx);
            }
            app.close_page(w, cx);
            app.act(Command::CancelField, w, cx);
            app.notice = Default::default();
        });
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

    /// "Dismiss" is only about the message. What somebody writes in stays open and
    /// keeps the keyboard, or the next Return would be for what is behind it.
    async fn dismissed(&mut self, cx: &mut AsyncApp) {
        for place in ["Commands", "a chat's name", "Find"] {
            if place == "Find" {
                self.surface(false, cx).await;
            } else {
                self.small_shell(cx).await;
            }
            self.update(cx, |app, _, _| app.fail("Synthetic problem"));
            match place {
                "Commands" => {
                    act(self.handle, cx, Command::Commands);
                    self.type_letters(&["k", "e", "y"], cx);
                    let rows = self.is(cx, |app| app.picker.as_ref().unwrap().matches.len());
                    let chosen = |app: &Axio| front(app).0.is_some_and(|it| it.1 == SHORTCUTS);
                    for _ in 0..rows {
                        list_key(self.handle, cx, "down");
                        if self.is(cx, chosen) {
                            break;
                        }
                    }
                    assert!(self.is(cx, chosen), "no row for the shortcuts");
                }
                "Find" => {
                    act(self.handle, cx, Command::Find(find::Command::Show));
                    self.type_letters(&["t", "i"], cx);
                }
                _ => {
                    act(self.handle, cx, Command::Chats(chats::Command::Rename));
                    in_field(self.handle, cx).await;
                    self.update(cx, |app, w, cx| {
                        app.field.set("Reefs", (5, "Chat name"), 5, "", cx);
                        app.type_in_field(w, cx);
                    });
                }
            }
            let before = (self.is(cx, front), self.place(cx), self.texts(cx).await);
            assert!(["field", "find"].contains(&before.1), "{before:?}");
            press(self.handle, cx, "dismiss");
            assert!(self.is(cx, |app| app.notice.problem.is_none()));
            let after = (self.is(cx, front), self.place(cx), self.texts(cx).await);
            self.expect(format!("Dismiss with {place} in front"), after, before);
            // It opens the list of shortcuts, names the chat or goes to a match.
            self.harmless(cx, &format!("Dismiss with {place} in front"), &["enter"])
                .await;
            self.put_away(cx);
        }
    }

    /// The last added line can go while Commands is open. Its row only says so
    /// then, and Commands stays for another one.
    async fn no_line(&mut self, cx: &mut AsyncApp) {
        for page in [false, true] {
            // One of the files has a line that Git doesn't have yet.
            shut(self.handle, cx).await;
            act(self.handle, cx, Command::Changes(changes::Command::Toggle));
            let line = |app: &Axio| app.project().has_changed_lines();
            until(self.handle, cx, "an added line", line).await;
            self.small_shell(cx).await;
            if page {
                act(self.handle, cx, Command::Settings(settings::Command::Open));
            }
            act(self.handle, cx, Command::Commands);
            self.update(cx, |app, w, cx| {
                let words = "jump to changed";
                let end = words.len();
                app.field.set(words, (8, "Search commands"), end, "", cx);
                app.update_picker(0, w, cx);
            });
            let before = self.is(cx, front);
            let row = before.0.as_ref().map(|it| &*it.1);
            assert_eq!(row, Some("Jump to changed line"), "{before:?}");
            self.update(cx, |app, _, _| app.project_mut().changes.snapshot = None);
            for time in ["first", "second"] {
                let what = format!("no line to jump to, over a page {page}, {time} time");
                self.harmless(cx, &what, &["enter"]).await;
                let now = (self.is(cx, front), self.place(cx));
                self.expect(format!("After {what}"), now, (before.clone(), "field"));
                // It can be read below the rows.
                let said = drawn(self.handle, cx, &"notice-text".into());
                let shown = self.update(cx, |app, w, _| {
                    let rows = app.picker.as_ref().map(|list| list.scroll.bounds());
                    app.notice.text == NO_LINE
                        && said.is_some_and(|said| {
                            said.size.height >= px(12.)
                                && said.bottom() <= w.viewport_size().height
                                && rows.is_none_or(|rows| rows.bottom() <= said.top())
                        })
                });
                self.expect(format!("The message after {what}"), shown, true);
            }
            if page {
                // The row of Settings that had the keyboard before is gone.
                list_key(self.handle, cx, "escape");
                let place = self.place(cx);
                self.expect("After Escape".into(), place, "conversation");
                self.harmless(cx, "that Escape", &["enter"]).await;
            }
            self.put_away(cx);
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
            // An early press on "Send next" gives the keyboard away.
            crate::runner::look();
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

    /// Return is down on the button that runs a command, and the mouse goes down
    /// somewhere else. That leaves the keyboard there now, but letting go of the
    /// key is no answer any more. The next whole press is one.
    async fn on_an_answer(&mut self, cx: &mut AsyncApp) {
        shut(self.handle, cx).await;
        let mut turn = Turn::new(self.handle, "review", cx);
        for (number, button) in [(1, "copy-id"), (2, "dismiss"), (3, "hide")] {
            turn.says(command(number));
            until(self.handle, cx, "the command", asked(Some(number))).await;
            let on_it = |app: &mut Axio, w: &mut Window, cx: &mut Context<Axio>| {
                app.card.buttons.contains_focused(w, cx)
            };
            for tries in 1.. {
                walk(self.handle, cx, 3);
                // After Tab, which closes the row with "Copy ID".
                self.update(cx, |app, _, cx| {
                    app.layout.sidebar = true;
                    app.manage = button == "copy-id";
                    if button == "dismiss" {
                        app.fail("Synthetic problem");
                    }
                    cx.notify();
                });
                ready(self.handle, cx).await;
                let at = drawn(self.handle, cx, &button.into()).expect(button);
                as_a_person("enter");
                let start = Instant::now();
                enter(self.handle, cx, true);
                if button == "copy-id" {
                    // It comes up beside the button, so nothing is copied.
                    let beside = at.center() - point(px(0.), px(200.));
                    mouse(self.handle, cx, at.center(), true, 1);
                    mouse(self.handle, cx, beside, false, 1);
                    draw(self.handle, cx);
                } else {
                    press(self.handle, cx, button);
                }
                assert!(self.update(cx, on_it), "{button} took the keyboard");
                enter(self.handle, cx, false);
                came_up("enter");
                // A longer press is none in any case.
                if start.elapsed() < Duration::from_millis(350) {
                    break;
                }
                assert!(tries < 5, "this computer is too slow for a short press");
            }
            cx.background_executor()
                .timer(Duration::from_millis(30))
                .await;
            let what = format!("Return let go after a press on {button}");
            self.expect(what, turn.answer(number), None);
            if turn.answer(number).is_none() {
                ready(self.handle, cx).await;
                assert!(self.update(cx, on_it), "{button}: the keyboard went");
                list_key(self.handle, cx, "enter");
            }
            until(self.handle, cx, "the answer", asked(None)).await;
            let yes = json!({"request":number,"allow":true});
            assert_eq!(turn.answer(number), Some(yes));
        }
        self.update(cx, |app, _, _| app.layout.sidebar = true);
        turn.leave(self.handle, cx);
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
    lost.dismissed(cx).await;
    lost.no_line(cx).await;
    lost.presses(cx).await;
    lost.on_an_answer(cx).await;
    shut(handle, cx).await;
    assert!(lost.wrong.is_empty(), "wrong: {:#?}", lost.wrong);
    eprintln!("Lost keyboard passed.");
}
