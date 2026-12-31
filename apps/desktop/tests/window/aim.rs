//! Clicks on a button that has only just come to that place, or means something
//! else by now. They were aimed at what was there before, so nothing happens.
//! The end lists all that went wrong.
use super::keyboard::{Kept, asked, by_reader, command, enter, named, settled, walk, withdrawn};
use super::pictures::{paste, picture, png, waiting};
use super::stopping::{to_file, to_shell, types};
use super::{AsyncApp, Axio, Command, WindowHandle, list_key};
use crate::agent::Answer;
use crate::keys::hint;
use crate::project::FollowUp;
use crate::runner::stand_in::{Turn, act, ready, until};
use crate::runner::{drawn, front::FRONT, hold_clock, look};
use crate::work::queue::Flow;
use crate::{changes, chats, files, find, terminal};
use gpui::{
    AnyWindowHandle, Bounds, Context, ElementId, MouseButton, MouseDownEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, Window, point, px,
};
use std::time::{Duration, Instant};

const CLOSE: &str = hint("cmd-w", "ctrl-w");

struct Aim {
    handle: WindowHandle<Axio>,
    wrong: Vec<String>,
}

impl Aim {
    fn expect(&mut self, what: &str, right: bool) {
        eprintln!("{what}: {right}");
        if !right {
            self.wrong.push(what.into());
        }
    }

    fn update<T>(
        &self,
        cx: &mut AsyncApp,
        change: impl FnOnce(&mut Axio, &mut Window, &mut Context<Axio>) -> T,
    ) -> T {
        self.handle.update(cx, change).unwrap()
    }

    fn draw(&self, cx: &mut AsyncApp) {
        super::interaction::draw(self.handle, cx);
    }

    /// The picture on the button, or its first word.
    fn at(&self, id: impl Into<ElementId>, cx: &mut AsyncApp) -> Bounds<Pixels> {
        let id = id.into();
        drawn(self.handle, cx, &id).unwrap_or_else(|| panic!("{id:?} is not drawn"))
    }

    fn mouse(&self, button: MouseButton, position: Point<Pixels>, down: bool, cx: &mut AsyncApp) {
        let event = if down {
            PlatformInput::MouseDown(MouseDownEvent {
                button,
                position,
                click_count: 1,
                ..Default::default()
            })
        } else {
            PlatformInput::MouseUp(MouseUpEvent {
                button,
                position,
                click_count: 1,
                ..Default::default()
            })
        };
        AnyWindowHandle::from(self.handle)
            .update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
    }

    /// The first click on a window behind another one.
    fn click_to_front(&self, at: Point<Pixels>, cx: &mut AsyncApp) {
        FRONT.set(false);
        self.click(at, cx);
        FRONT.set(true);
    }

    fn click(&self, at: Point<Pixels>, cx: &mut AsyncApp) {
        for down in [true, false] {
            self.mouse(MouseButton::Left, at, down, cx);
        }
    }

    /// Whether Send began to send, which is taken back at once.
    fn sent(&self, cx: &mut AsyncApp) -> bool {
        let sent = self.update(cx, |app, _, _| app.checking.take().is_some());
        self.draw(cx);
        sent
    }

    fn draft(&self, text: &str, cx: &mut AsyncApp) {
        self.update(cx, |app, w, cx| {
            let chat = app.project_mut().chat_mut();
            (chat.note, chat.cursor) = (text.into(), 0);
            app.display_chat(w, cx);
        });
        self.draw(cx);
    }

    /// Without a message the window draws no conversation, and nothing there
    /// can have the keyboard.
    fn answered(&self, cx: &mut AsyncApp) {
        self.update(cx, |app, _, _| {
            let mut answer = Answer::default();
            (answer.prompt, answer.status) = ("Look at the tide".into(), "Complete");
            answer.text = "It is low.".into();
            app.project_mut().chat_mut().agent.history.push(answer);
            app.sync_transcript();
        });
        self.draw(cx);
    }

    fn keyboard(&self, cx: &mut AsyncApp) -> &'static str {
        self.update(cx, |app, w, cx| {
            if app.transcript.focused(w, cx) {
                "conversation"
            } else if app.editor.focused(w, cx) {
                "message box"
            } else if app.focus.is_focused(w) {
                "window"
            } else if app.terminal_focus.is_focused(w) {
                "shell"
            } else if app.document.focused(w, cx) {
                "file"
            } else {
                "elsewhere"
            }
        })
    }

    /// Presses too early on a button of a shell or a file. Whoever works there
    /// goes on typing, and that must not get into them or into a message.
    async fn early(&mut self, what: &str, at: Point<Pixels>, cx: &mut AsyncApp) {
        let chat = self.update(cx, |app, w, _| app.has_chat(w));
        assert!(chat, "{what}: there is no conversation it could go to");
        let now = |app: &Axio| {
            let unsaved = app.project().buffers.values().filter(|b| b.dirty()).count();
            let shells = &app.work().terminals;
            let runs = app.work().shell().is_some_and(|shell| shell.running());
            (Kept::now(app), unsaved, shells.current(), runs)
        };
        let before = self.update(cx, |app, _, _| now(app));
        self.click(at, cx);
        self.draw(cx);
        let has = self.keyboard(cx);
        self.expect(
            &format!("{what}: the {has} has the keyboard"),
            has == "window",
        );
        for (when, then) in [("at once", 800), ("after a while", 200)] {
            for key in ["space", "enter", "x"] {
                list_key(self.handle, cx, key);
            }
            // A shell answers and a file is written a moment later.
            self.wait(then, cx).await;
            let same = self.update(cx, |app, _, _| now(app)) == before;
            let kept = !self.sent(cx) && same;
            self.expect(&format!("{what}, then three keys {when}"), kept);
        }
    }

    async fn wait(&self, ms: u64, cx: &mut AsyncApp) {
        let timer = cx.background_executor().timer(Duration::from_millis(ms));
        timer.await;
    }

    /// A file over the chat, so that Send is gone.
    fn cover(&self, cx: &mut AsyncApp) {
        self.update(cx, |app, _, _| {
            (app.layout.sidebar, app.layout.sidebar_width) = (true, px(420.));
            app.notice.text.clear();
        });
        let open = files::Command::Open("one.txt".into());
        act(self.handle, cx, Command::Files(open));
        let gone = drawn(self.handle, cx, &"send".into()).is_none();
        assert!(gone, "the file does not cover the chat");
    }

    /// The shortcut of the file closes it, and Send comes to where somebody
    /// clicks in the file. These steps wait in earnest. Says where Send is.
    async fn uncovered(&mut self, cx: &mut AsyncApp) -> Point<Pixels> {
        self.answered(cx);
        self.draft("Low tide words", cx);
        self.cover(cx);
        list_key(self.handle, cx, CLOSE);
        let send = self.at("send", cx).center();
        for how in ["at once", "held for longer"] {
            let mut tries = 0;
            let kept = loop {
                self.cover(cx);
                let start = Instant::now();
                list_key(self.handle, cx, CLOSE);
                self.mouse(MouseButton::Left, send, true, cx);
                let took = start.elapsed();
                if how != "at once" {
                    self.wait(400, cx).await;
                }
                self.mouse(MouseButton::Left, send, false, cx);
                let said = self.update(cx, |app, _, _| app.notice.text.clone());
                let kept = !self.sent(cx) && said == "Click Send again.";
                eprintln!("The press came {took:?} after the key");
                // Send can have been there for long enough after all.
                if took < Duration::from_millis(300) {
                    break kept;
                }
                tries += 1;
                assert!(tries < 20, "too slow here to click at once");
            };
            self.expect(&format!("Send that a file had covered, {how}"), kept);
        }
        self.wait(400, cx).await;
        self.click(send, cx);
        let sent = self.sent(cx);
        self.expect("Send after 0.4 seconds", sent);
        send
    }

    /// What comes instead of a click there, or right after it.
    async fn uncovered_then(&mut self, send: Point<Pixels>, cx: &mut AsyncApp) {
        self.cover(cx);
        list_key(self.handle, cx, CLOSE);
        by_reader(self.handle, cx, send);
        let sent = self.sent(cx);
        self.expect("Send at once, by a screen reader", sent);
        for (button, early, key) in [
            (MouseButton::Left, true, "space"),
            (MouseButton::Left, true, "enter"),
            (MouseButton::Right, true, "space"),
            (MouseButton::Right, true, "enter"),
            (MouseButton::Right, false, ""),
        ] {
            self.cover(cx);
            list_key(self.handle, cx, CLOSE);
            self.update(cx, |app, w, cx| app.focus_editor(w, cx));
            self.draw(cx);
            if !early {
                look();
            }
            for down in [true, false] {
                self.mouse(button, send, down, cx);
            }
            let sent = self.sent(cx);
            let what = format!("{button:?} on Send, early: {early}");
            let has = self.keyboard(cx);
            let wanted = if early { "window" } else { "message box" };
            self.expect(
                &format!("{what}: the {has} has the keyboard"),
                has == wanted,
            );
            self.expect(&format!("{what}: nothing is sent"), !sent);
            if !early {
                continue;
            }
            // In the message box Return would do nothing for 0.7 seconds anyway.
            for when in ["at once", "after a while"] {
                if when != "at once" {
                    self.wait(800, cx).await;
                }
                list_key(self.handle, cx, key);
                let draft = self.update(cx, |app, _, _| app.editor.text());
                let kept = !self.sent(cx) && draft == "Low tide words";
                self.expect(&format!("{what}, then {key} {when}"), kept);
            }
        }
        self.update(cx, |app, _, _| app.layout.sidebar = false);
        self.draw(cx);
    }

    /// The message box grows by a line, and Send moves with it. It does so only
    /// in a chat without messages, where the box is not at the bottom.
    fn moves(&mut self, cx: &mut AsyncApp) {
        act(self.handle, cx, Command::Chats(chats::Command::New));
        self.draft("Low tide", cx);
        let before = self.at("send", cx);
        look();
        self.draft("Low tide\nHigh tide", cx);
        let after = self.at("send", cx);
        assert_ne!(before, after, "Send stays where it is");
        let both = before.intersect(&after);
        assert!(both.size.height > px(0.), "{before:?}, {after:?}");
        // Send is 32 pixels high, and the picture is in its middle.
        let edge = px(if after.top() > before.top() {
            13.
        } else {
            -13.
        });
        let new = point(after.center().x, after.center().y + edge);
        assert!((new.y - before.center().y).abs() > px(16.), "not new");
        self.click(new, cx);
        let kept = !self.sent(cx);
        self.expect("A place that Send only now came to", kept);
        self.click(both.center(), cx);
        let sent = self.sent(cx);
        self.expect("Send that moved by a line", sent);
    }

    /// Hold the left button on Send and press the right one. Neither counts if
    /// the right one comes up first.
    fn both_buttons(&mut self, cx: &mut AsyncApp) {
        use MouseButton::{Left, Right};
        self.draft("Low tide", cx);
        let at = self.at("send", cx).center();
        look();
        for (button, down) in [(Left, true), (Right, true), (Right, false)] {
            self.mouse(button, at, down, cx);
        }
        let early = self.sent(cx);
        self.mouse(Left, at, false, cx);
        let kept = !early && !self.sent(cx);
        self.expect("Send with both buttons", kept);
        for (button, down) in [(Left, true), (Right, true), (Left, false)] {
            self.mouse(button, at, down, cx);
        }
        let sent = self.sent(cx);
        self.expect("Send with both buttons, the left one up first", sent);
        self.mouse(Right, at, false, cx);
        let kept = !self.sent(cx);
        self.expect("The right button that comes up after that", kept);
        self.click(at, cx);
        let sent = self.sent(cx);
        self.expect("Send after both buttons", sent);
    }

    /// Another chat has its own draft at the same place, and its own Archive.
    fn other_chat(&mut self, cx: &mut AsyncApp) {
        let chat = |app: &Axio| (app.index, app.project().selected);
        self.draft("Low tide", cx);
        let first = self.update(cx, |app, _, _| chat(app));
        act(self.handle, cx, Command::Chats(chats::Command::New));
        self.answered(cx);
        self.draft("High tide", cx);
        let second = self.update(cx, |app, _, _| chat(app));
        assert_ne!(first, second);
        // No frame comes without the button, which would start its time anew.
        let show = |aim: &Self, (project, chat), manage, cx: &mut AsyncApp| {
            let show = Command::Chats(chats::Command::Show(project, chat));
            aim.update(cx, |app, w, cx| {
                app.act(show, w, cx);
                app.manage = manage;
            });
            aim.draw(cx);
        };
        let archived = |app: &Axio| app.projects[second.0].work.chats[second.1].archived;
        for id in ["send", "archive"] {
            show(self, first, id == "archive", cx);
            let at = self.at(id, cx);
            look();
            show(self, second, id == "archive", cx);
            assert_eq!(self.at(id, cx), at, "{id} is elsewhere");
            self.click(at.center(), cx);
            let sent = self.sent(cx);
            let kept = !sent && !self.update(cx, |app, _, _| archived(app));
            self.expect(&format!("Another chat came under the pointer: {id}"), kept);
        }
        let at = self.at("archive", cx).center();
        look();
        self.click_to_front(at, cx);
        let kept = !self.update(cx, |app, _, _| archived(app));
        self.expect("Archive with the click that shows the window", kept);
        self.update(cx, |app, _, _| app.manage = false);
    }

    /// The message box had the keyboard and must not keep it, or the next Return
    /// would send. Without a message no conversation could take it.
    async fn empty_chat(&mut self, cx: &mut AsyncApp) {
        act(self.handle, cx, Command::Chats(chats::Command::New));
        self.draft("Low tide", cx);
        self.update(cx, |app, w, cx| app.focus_editor(w, cx));
        paste(self.handle, cx, vec![picture(png(64, 32))]);
        waiting(self.handle, cx, 1).await;
        let at = self.at(("remove-picture", 0_usize), cx).center();
        self.click(at, cx);
        self.draw(cx);
        let has = self.keyboard(cx);
        let what = format!("Remove in an empty chat: the {has} has the keyboard");
        self.expect(&what, has == "window");
        for when in ["at once", "after a while"] {
            if when != "at once" {
                self.wait(800, cx).await;
            }
            list_key(self.handle, cx, "enter");
            let same = self.update(cx, |app, _, _| {
                app.editor.text() == "Low tide" && app.project().chat().pictures.len() == 1
            });
            let kept = !self.sent(cx) && same;
            self.expect(
                &format!("Remove in an empty chat, then Return {when}"),
                kept,
            );
        }
        look();
        self.click(at, cx);
        self.draw(cx);
        let went = self.update(cx, |app, _, _| app.project().chat().pictures.is_empty());
        self.expect("Remove in an empty chat", went);
    }

    /// The same button for the same chat keeps its time.
    fn send_next(&mut self, turn: &Turn, cx: &mut AsyncApp) {
        assert!(turn.dir.is_dir());
        self.draft("", cx);
        let hold = |app: &mut Axio, _: &mut Window, _: &mut Context<Axio>| {
            app.project_mut().chat_mut().flow = Flow::Held;
        };
        let goes_on = |aim: &Self, cx: &mut AsyncApp| {
            aim.update(cx, |app, _, _| {
                matches!(app.project().chat().flow, Flow::Follows)
            })
        };
        self.update(cx, |app, _, _| {
            let chat = app.project_mut().chat_mut();
            for text in ["low tide", "high tide"] {
                let mut item = FollowUp::new(text, crate::drafts::now());
                let agent = &chat.agent.choice.agent;
                item.agent = agent.as_ref().map(|agent| agent.id.clone());
                chat.follow_ups.push_back(item);
            }
        });
        self.update(cx, hold);
        let at = self.at("send-queued", cx).center();
        self.click(at, cx);
        let kept = !goes_on(self, cx);
        self.expect("A queue that only now can go on", kept);
        look();
        for time in ["first", "second"] {
            self.click(at, cx);
            let went = goes_on(self, cx);
            self.expect(&format!("The {time} click on the same button"), went);
            // The queue is held again before a frame shows anything else.
            self.update(cx, hold);
            self.draw(cx);
        }
        self.update(cx, |app, _, _| {
            let chat = app.project_mut().chat_mut();
            chat.follow_ups.clear();
            chat.flow = Flow::Follows;
        });
    }

    /// Return goes down before the click and comes up after it. How that goes on
    /// a button that has been there is in `keyboard.rs`.
    async fn return_held(&mut self, turn: &mut Turn, cx: &mut AsyncApp) {
        let run = self.update(cx, |app, _, _| app.project().chat().agent.target());
        let run = run.unwrap();
        self.update(cx, |app, w, cx| w.focus(&app.focus, cx));
        self.draw(cx);
        turn.says(command(1));
        until(self.handle, cx, "the command", asked(Some(1))).await;
        let at = self.at(named("decline", run, 1), cx).center();
        enter(self.handle, cx, true);
        self.click(at, cx);
        enter(self.handle, cx, false);
        let kept = turn.answer(1).is_none();
        let has = self.keyboard(cx);
        self.expect("Decline that only now came, with Return held", kept);
        self.expect(
            &format!("After Decline that only now came the {has} has the keyboard"),
            has == "window",
        );
        if kept {
            turn.says(withdrawn(1));
        }
        until(self.handle, cx, "no command", asked(None)).await;

        turn.says(command(2));
        until(self.handle, cx, "the command", asked(Some(2))).await;
        let decline = named("decline", run, 2);
        walk(self.handle, cx, 2);
        let before = self.at(decline.clone(), cx).center();
        look();
        enter(self.handle, cx, true);
        // Decline keeps the keyboard and comes to another place. It was at the
        // first one for long enough, and that must not count at the new one.
        self.update(cx, |app, _, _| {
            (app.layout.sidebar, app.layout.sidebar_width) = (true, px(300.));
        });
        self.draw(cx);
        let at = self.at(decline, cx).center();
        assert!((at.x - before.x).abs() > px(100.), "{before:?}, {at:?}");
        for down in [true, false] {
            self.mouse(MouseButton::Right, at, down, cx);
        }
        enter(self.handle, cx, false);
        let kept = turn.answer(2).is_none();
        self.expect("The right button where Decline only now came", kept);
        if kept {
            turn.says(withdrawn(2));
        }
        until(self.handle, cx, "no command", asked(None)).await;
        self.update(cx, |app, _, _| app.layout.sidebar = false);
        self.draw(cx);
    }

    /// Decline has no wait of its own.
    async fn decline(&mut self, turn: &mut Turn, cx: &mut AsyncApp) {
        use MouseButton::{Left, Right};
        let run = self.update(cx, |app, _, _| app.project().chat().agent.target());
        let run = run.unwrap();
        turn.says(command(3));
        until(self.handle, cx, "the command", asked(Some(3))).await;
        let decline = named("decline", run, 3);
        let at = self.at(decline.clone(), cx).center();
        self.click(at, cx);
        let kept = turn.answer(3).is_none();
        self.expect("Decline that only now came", kept);
        ready(self.handle, cx).await;
        let at = self.at(decline, cx).center();
        look();
        for down in [true, false] {
            self.mouse(Right, at, down, cx);
        }
        list_key(self.handle, cx, "enter");
        let kept = turn.answer(3).is_none();
        self.expect("The right button on Decline, then Return", kept);
        for (button, down) in [(Left, true), (Right, true), (Right, false), (Left, false)] {
            self.mouse(button, at, down, cx);
        }
        let kept = turn.answer(3).is_none();
        self.expect("Decline with both buttons", kept);
        self.click(at, cx);
        let declined = turn.answer(3).is_some();
        self.expect("Decline", declined);
        // Nobody has to say no twice.
        turn.says(command(4));
        until(self.handle, cx, "the command", asked(Some(4))).await;
        let at = self.at(named("decline", run, 4), cx).center();
        look();
        self.click_to_front(at, cx);
        let declined = turn.answer(4).is_some();
        self.expect("Decline with the click that shows the window", declined);
    }

    /// Presses Return on Run once, with a right click at `right` while it is
    /// down, and says whether that answered. A longer press is no answer in any
    /// case, so a slow try is repeated and not judged.
    async fn answers(&self, turn: &Turn, right: Option<Point<Pixels>>, cx: &mut AsyncApp) -> bool {
        for _ in 0..5 {
            self.wait(800, cx).await;
            let start = Instant::now();
            enter(self.handle, cx, true);
            for (at, down) in right.into_iter().flat_map(|at| [(at, true), (at, false)]) {
                self.mouse(MouseButton::Right, at, down, cx);
            }
            enter(self.handle, cx, false);
            let took = start.elapsed();
            eprintln!("Return was down for {took:?}");
            let answered = turn.answer(5).is_some();
            if answered || took < Duration::from_millis(350) {
                return answered;
            }
        }
        panic!("this computer is too slow for a short press");
    }

    /// Return is down on Run once, which keeps the keyboard, and would run the
    /// command when it comes up.
    async fn run_once(&mut self, turn: &mut Turn, cx: &mut AsyncApp) {
        let run = self.update(cx, |app, _, _| app.project().chat().agent.target());
        turn.says(command(5));
        until(self.handle, cx, "the command", asked(Some(5))).await;
        ready(self.handle, cx).await;
        walk(self.handle, cx, 3);
        let at = self.at(named("decline", run.unwrap(), 5), cx).center();
        look();
        let kept = !self.answers(turn, Some(at), cx).await;
        self.expect("The right button on Decline, with Return on Run once", kept);
        let runs = self.answers(turn, None, cx).await
            && turn.answer(5).is_some_and(|answer| answer["allow"] == true);
        self.expect("Return on Run once", runs);
    }

    /// Another open file is under the same Save.
    async fn save(&mut self, cx: &mut AsyncApp) {
        self.answered(cx);
        for name in ["one.txt", "two.txt"] {
            let open = files::Command::Open(name.into());
            act(self.handle, cx, Command::Files(open));
            self.update(cx, |app, _, _| {
                let text = app.document.text() + "shell\n";
                assert!(app.document.recover(app.document.revision(), &text));
                app.capture();
            });
        }
        let dirty = |app: &Axio, name: &str| app.project().buffers[name].dirty();
        for (name, wanted) in [("one.txt", false), ("two.txt", true)] {
            let open = files::Command::Open(name.into());
            act(self.handle, cx, Command::Files(open));
            if !wanted {
                self.at("save", cx);
                look();
            }
        }
        let at = self.at("save", cx).center();
        to_file(self.handle, cx);
        self.early("Save of another file", at, cx).await;
        let kept = self.update(cx, |app, _, _| {
            dirty(app, "one.txt") && dirty(app, "two.txt")
        });
        self.expect("Another file came under Save", kept);
        act(self.handle, cx, Command::Changes(changes::Command::Toggle));
        let all = self.at("save-all", cx).center();
        self.early("Save all that only now came", all, cx).await;
        let open = files::Command::Open("two.txt".into());
        act(self.handle, cx, Command::Files(open));
        self.draw(cx);
        look();
        to_file(self.handle, cx);
        let text = |aim: &Self, cx: &mut AsyncApp| aim.update(cx, |app, _, _| app.document.text());
        let before = text(self, cx);
        for down in [true, false] {
            self.mouse(MouseButton::Right, at, down, cx);
        }
        list_key(self.handle, cx, "x");
        let typed = text(self, cx).len() == before.len() + 1;
        self.expect("The right button on Save, then a letter in the file", typed);
        self.click_to_front(at, cx);
        self.wait(150, cx).await;
        let unsaved = self.update(cx, |app, _, _| dirty(app, "two.txt"));
        self.expect("Save with the click that shows the window", unsaved);
        self.click(at, cx);
        if kept {
            until(self.handle, cx, "Save", |app| !dirty(app, "two.txt")).await;
        }
    }

    /// Replace all goes with its row, and comes back with it.
    async fn replace_all(&mut self, cx: &mut AsyncApp) {
        let text = |aim: &Self, cx: &mut AsyncApp| aim.update(cx, |app, _, _| app.document.text());
        let show = |aim: &Self, cx: &mut AsyncApp| {
            act(aim.handle, cx, Command::Find(find::Command::ShowReplace));
            aim.update(cx, |app, _, cx| {
                app.find.field.set("reef", (6, "Find"), 4, "", cx);
                let field = app.find.replacement.as_ref().unwrap();
                field.set("bay", (7, "Replace with"), 3, "", cx);
                app.update_find(0);
            });
            aim.at("replace-all", cx).center()
        };
        let before = text(self, cx);
        assert!(before.contains("reef"), "{before:?}");
        let at = show(self, cx);
        look();
        act(self.handle, cx, Command::Find(find::Command::Close));
        assert_eq!(show(self, cx), at);
        self.early("Replace all that came back", at, cx).await;
        let kept = text(self, cx) == before;
        self.expect("Replace all that came back", kept);
        look();
        self.click(at, cx);
        let replaced = !text(self, cx).contains("reef");
        self.expect("Replace all", replaced);
        // Unsaved edits would make Axio ask about them.
        for name in ["one.txt", "two.txt"] {
            let open = files::Command::Open(name.into());
            act(self.handle, cx, Command::Files(open));
            self.update(cx, |app, _, _| {
                let saved = app.project().current().unwrap().original.clone();
                assert!(app.document.recover(app.document.revision(), &saved));
                app.capture();
                assert!(!app.project().current().unwrap().dirty());
            });
        }
        self.update(cx, |app, _, _| app.project_mut().dock = None);
        self.draw(cx);
    }

    /// Interrupt comes with the shell, and Restart takes its place once the
    /// shell has ended.
    async fn shell(&mut self, cx: &mut AsyncApp) {
        const LINE: &str = "echo ebb-tide";
        types(self.handle, cx, LINE).await;
        let expand = Command::Terminal(terminal::Command::Expand);
        act(self.handle, cx, expand);
        // The shell writes the line again at its new height.
        until(self.handle, cx, "the line", |app| {
            let shell = Kept::now(app).shell.unwrap();
            shell.trim_end().ends_with(LINE)
        })
        .await;
        settled(self.handle, cx).await;
        let at = self.at("int", cx).center();
        self.early("Interrupt that only now came", at, cx).await;
        look();
        self.click(at, cx);
        let gone = |app: &Axio| !Kept::now(app).shell.unwrap().trim_end().ends_with(LINE);
        until(self.handle, cx, "Interrupt", gone).await;
        settled(self.handle, cx).await;
        let shell = |app: &Axio| {
            let runs = app.work().shell().unwrap().running();
            (app.work().terminals.current(), runs)
        };
        let first = self.update(cx, |app, w, cx| {
            app.send_keys(b"exit\r", w, cx);
            shell(app).0
        });
        until(self.handle, cx, "the end of the shell", |app| !shell(app).1).await;
        settled(self.handle, cx).await;
        to_shell(self.handle, cx);
        let at = self.at("newsh", cx).center();
        self.early("Restart that only now came", at, cx).await;
        look();
        self.click(at, cx);
        let (next, runs) = self.update(cx, |app, _, _| shell(app));
        self.expect("Restart", next != first && runs);
    }

    /// The next picture takes the place of the one that went.
    async fn pictures(&mut self, cx: &mut AsyncApp) {
        paste(self.handle, cx, vec![picture(png(64, 32))]);
        waiting(self.handle, cx, 1).await;
        paste(self.handle, cx, vec![picture(png(62, 31))]);
        waiting(self.handle, cx, 2).await;
        let at = self.at(("remove-picture", 0_usize), cx).center();
        look();
        let left = |aim: &Self, cx: &mut AsyncApp| {
            aim.draw(cx);
            aim.update(cx, |app, _, _| app.project().chat().pictures.len())
        };
        self.click(at, cx);
        let went = left(self, cx) == 1;
        self.expect("Remove on a picture", went);
        let next = self.at(("remove-picture", 0_usize), cx);
        assert!(next.contains(&at), "{next:?} is not at {at:?}");
        self.click(at, cx);
        let kept = left(self, cx) == 1;
        self.expect("The next picture came under Remove", kept);
        look();
        self.click(at, cx);
        let went = left(self, cx) == 0;
        self.expect("Remove on the next picture", went);
    }
}

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    super::history::wait_loaded(handle, cx).await;
    let mut aim = Aim {
        handle,
        wrong: Vec::new(),
    };
    let send = aim.uncovered(cx).await;
    hold_clock();
    aim.uncovered_then(send, cx).await;
    aim.both_buttons(cx);
    aim.other_chat(cx);
    aim.moves(cx);
    aim.empty_chat(cx).await;
    aim.save(cx).await;
    aim.replace_all(cx).await;
    aim.pictures(cx).await;
    let mut turn = Turn::new(handle, "review", cx);
    aim.send_next(&turn, cx);
    aim.return_held(&mut turn, cx).await;
    aim.decline(&mut turn, cx).await;
    aim.run_once(&mut turn, cx).await;
    turn.leave(handle, cx);
    aim.shell(cx).await;
    assert!(aim.wrong.is_empty(), "wrong: {:#?}", aim.wrong);
    eprintln!("Aim passed.");
}
