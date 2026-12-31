//! Somebody types in the chat while a file is beside it, and the window gets
//! too narrow for both. The keyboard stays in the chat, and the file comes back
//! with the room. Every step compares what was there before and after it, and
//! the end lists all that went wrong.
use super::{AsyncApp, Axio, Command, WindowHandle, keyboard, list_key};
use crate::keys::hint;
use crate::notify::{Kind, Permission};
use crate::project::Dock;
use crate::runner::stand_in::{Turn, act, until};
use crate::{activity, changes, chats, files, find, prompt, settings};
use gpui::{AnyWindowHandle, Context, Focusable, Keystroke, Pixels, Size, Window, px, size};
use serde_json::json;
use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

#[path = "find_bar.rs"]
mod find_bar;

const SIDEBAR: &str = hint("cmd-b", "ctrl-b");
const NARROW: f32 = 800.;

struct Typing {
    handle: WindowHandle<Axio>,
    size: Size<Pixels>,
    wrong: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
struct Now {
    keyboard: &'static str,
    chat: bool,
    dock: &'static str,
    draft: String,
    answer: String,
    find: String,
    file: String,
    cursor: usize,
}

impl Typing {
    fn now(&self, cx: &mut AsyncApp) -> Now {
        self.handle
            .update(cx, |app, w, cx| Now {
                keyboard: [
                    ("message box", app.editor.focused(w, cx)),
                    ("file", app.document.focused(w, cx)),
                    ("conversation", app.transcript.focused(w, cx)),
                    ("answer", app.answer.focused(w, cx)),
                    ("find", app.find.field.focused(w, cx)),
                    ("list", app.field.focused(w, cx)),
                ]
                .into_iter()
                .find_map(|(name, focused)| focused.then_some(name))
                .unwrap_or("elsewhere"),
                chat: app.has_chat(w),
                dock: match app.project().dock {
                    Some(Dock::Editor) => "file",
                    Some(_) => "another pane",
                    None => "none",
                },
                draft: app.editor.text(),
                answer: app.answer.text(),
                find: app.find.field.text(),
                file: app.document.text(),
                cursor: app.document.cursor(),
            })
            .unwrap()
    }

    fn expect(&mut self, cx: &mut AsyncApp, what: &str, right: bool) {
        eprintln!("{what}: {right}");
        if !right {
            eprintln!("{:?}", self.now(cx));
            self.wrong.push(what.into());
        }
    }

    /// The file beside the chat, the sidebar hidden, and the keyboard in an
    /// empty message box. With the wide sidebar there is no room for both.
    fn beside(&self, cx: &mut AsyncApp) -> Now {
        self.handle
            .update(cx, |app, w, cx| {
                if app.picker.is_some() {
                    app.dismiss_picker(w, cx);
                }
                app.close_page(w, cx);
                app.close_find();
                app.layout.sidebar = false;
                app.layout.sidebar_width = px(420.);
                app.act(
                    Command::Files(files::Command::Open("one.txt".into())),
                    w,
                    cx,
                );
                let chat = app.project_mut().chat_mut();
                (chat.note, chat.cursor) = (String::new(), 0);
                app.display_chat(w, cx);
                app.act(Command::Prompt(prompt::Command::Draft), w, cx);
            })
            .unwrap();
        self.draw(cx);
        let now = self.now(cx);
        assert!(now.chat && now.dock == "file", "{now:?}");
        assert_eq!(now.keyboard, "message box");
        now
    }

    fn open(&self, name: &str, cx: &mut AsyncApp) {
        let open = files::Command::Open(name.into());
        act(self.handle, cx, Command::Files(open));
    }

    fn focus(
        &self,
        cx: &mut AsyncApp,
        put: impl FnOnce(&mut Axio, &mut Window, &mut Context<Axio>),
    ) {
        self.handle.update(cx, put).unwrap();
        self.draw(cx);
    }

    fn draw(&self, cx: &mut AsyncApp) {
        super::interaction::draw(self.handle, cx);
    }

    fn key(&self, key: &'static str, cx: &mut AsyncApp) {
        list_key(self.handle, cx, key);
    }

    // Return alone could send, so this one starts a new line. In a file it
    // does the same.
    fn types(&self, cx: &mut AsyncApp) {
        for key in ["l", "o", "w", "shift-enter", "t"] {
            self.key(key, cx);
        }
    }

    async fn wide(&self, width: f32, cx: &mut AsyncApp) {
        let target = size(px(width), self.size.height);
        let window = AnyWindowHandle::from(self.handle);
        window.update(cx, |_, w, _| w.resize(target)).unwrap();
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            let now = window.update(cx, |_, w, _| w.viewport_size().width);
            if (now.unwrap() - target.width).abs() <= px(1.) {
                return;
            }
            assert!(Instant::now() < end, "the window stays as wide as it was");
            self.wait(2, cx).await;
        }
    }

    async fn wait(&self, ms: u64, cx: &mut AsyncApp) {
        cx.background_executor()
            .timer(Duration::from_millis(ms))
            .await;
    }

    async fn sidebar(&mut self, cx: &mut AsyncApp) {
        let before = self.beside(cx);
        self.key("s", cx);
        self.key(SIDEBAR, cx);
        self.types(cx);
        let now = self.now(cx);
        let kept = now.chat && now.file == before.file && now.draft == "slow\nt";
        self.expect(cx, "Letters after the sidebar came", kept);
        self.key(SIDEBAR, cx);
        self.key("s", cx);
        let now = self.now(cx);
        let back = now.dock == "file"
            && (&now.file, now.cursor) == (&before.file, before.cursor)
            && (now.keyboard, &*now.draft) == ("message box", "slow\nts");
        self.expect(cx, "The file is back when the sidebar went", back);
    }

    async fn resized(&mut self, cx: &mut AsyncApp) {
        let before = self.beside(cx);
        self.wide(NARROW, cx).await;
        self.draw(cx);
        self.types(cx);
        let now = self.now(cx);
        let kept = now.chat && now.file == before.file && now.draft == "low\nt";
        self.expect(cx, "Letters after the window shrank", kept);

        // Somebody drags the edge to and fro.
        for width in [NARROW + 100., NARROW, NARROW + 100., NARROW] {
            self.wide(width, cx).await;
            self.draw(cx);
        }
        self.wide(self.size.width.into(), cx).await;
        self.draw(cx);
        let now = self.now(cx);
        let back = now.dock == "file" && now.keyboard == "message box";
        self.expect(cx, "The file is back when the window grew", back);
    }

    /// Makes the window narrow, and does this once in the same event, before
    /// any frame can show it.
    async fn before_a_frame(
        &self,
        cx: &mut AsyncApp,
        does: impl Fn(&mut Axio, &mut Window, &mut Context<Axio>) + 'static,
    ) {
        let done = Cell::new(false);
        let watch = |_: &mut Axio, w: &mut Window, cx: &mut Context<Axio>| {
            cx.observe_window_bounds(w, move |app, w, cx| {
                if app.compact(w) && !done.replace(true) {
                    does(app, w, cx);
                }
            })
        };
        let watch = self.handle.update(cx, watch).unwrap();
        self.wide(NARROW, cx).await;
        drop(watch);
        self.draw(cx);
    }

    /// The frame on screen takes clicks and keys until the next one is there.
    async fn too_soon(&mut self, cx: &mut AsyncApp) {
        let before = self.beside(cx);
        self.before_a_frame(cx, |_, w, cx| {
            w.defer(cx, |w, cx| {
                w.dispatch_keystroke(Keystroke::parse("t").unwrap(), cx);
            });
        })
        .await;
        let now = self.now(cx);
        let kept = now.chat && now.draft == "t" && now.file == before.file;
        self.expect(cx, "A letter before the next frame", kept);
        self.wide(self.size.width.into(), cx).await;
        self.draw(cx);

        // "Save copy…" beside the file must not take the draft. That is empty
        // here, and Axio would say so.
        self.beside(cx);
        self.focus(cx, |app, w, cx| app.focus_surface(w, cx));
        self.key("x", cx);
        self.focus(cx, |app, w, cx| app.focus_editor(w, cx));
        let before = self.now(cx);
        let file = Rc::new(Cell::new(false));
        let mark = file.clone();
        self.before_a_frame(cx, move |app, w, cx| {
            app.act(Command::Files(files::Command::CopyTo), w, cx);
            mark.set(app.notice.problem.take().is_none());
        })
        .await;
        self.expect(
            cx,
            "A click before the next frame gets the file",
            file.get(),
        );
        self.wide(self.size.width.into(), cx).await;
        self.draw(cx);
        let now = self.now(cx);
        let kept = before.file.contains('x') && now == before;
        self.expect(cx, "Nothing is lost after that click", kept);
    }

    /// Nothing but the pane itself keeps what was typed right before.
    async fn last_letter(&mut self, cx: &mut AsyncApp) {
        self.beside(cx);
        self.focus(cx, |app, w, cx| app.focus_surface(w, cx));
        self.key("y", cx);
        self.focus(cx, |app, w, cx| app.focus_editor(w, cx));
        let before = self.now(cx);
        assert!(before.file.contains('y') && before.keyboard == "message box");
        self.wide(NARROW, cx).await;
        self.draw(cx);
        assert_eq!(self.now(cx).dock, "none");
        self.wide(self.size.width.into(), cx).await;
        self.draw(cx);
        let now = self.now(cx);
        let kept = now.dock == "file" && now.file == before.file;
        self.expect(cx, "The last letter in the file is there", kept);
    }

    /// A pane that comes back is read again soon after. By then somebody can
    /// have opened another one, or the same one anew, which must finish what it
    /// reads.
    async fn reads_only_itself(&mut self, cx: &mut AsyncApp) {
        let toggle = || Command::Files(files::Command::Toggle);
        for opened in ["once", "anew", "anew before a frame"] {
            let anew = opened != "once";
            self.beside(cx);
            if anew {
                act(self.handle, cx, toggle());
                self.focus(cx, |app, w, cx| app.focus_editor(w, cx));
            }
            self.key(SIDEBAR, cx);
            assert_eq!(self.now(cx).dock, "none");
            self.key(SIDEBAR, cx);
            if opened == "anew" {
                self.open("one.txt", cx);
            }
            self.focus(cx, |app, w, cx| {
                if opened == "anew before a frame" {
                    let open = files::Command::Open("one.txt".into());
                    app.act(Command::Files(open), w, cx);
                }
                app.act(toggle(), w, cx);
            });
            assert_eq!(self.now(cx).dock, "another pane");
            let reading = Rc::new(());
            let kept = Rc::downgrade(&reading);
            let task = cx.spawn(async move |_| {
                std::future::pending::<()>().await;
                drop(reading);
            });
            self.handle
                .update(cx, |app, _, _| app.project_mut().file_scan = Some(task))
                .unwrap();
            self.wait(400, cx).await;
            let kept = kept.upgrade().is_some();
            let what = format!("A pane finishes what it reads, opened {opened}");
            self.expect(cx, &what, kept);
            self.handle
                .update(cx, |app, _, _| app.project_mut().file_scan = None)
                .unwrap();
            act(self.handle, cx, toggle());
        }
    }

    /// Find and Replace for the file go away and come back with it.
    async fn finds_in_file(&mut self, cx: &mut AsyncApp) {
        self.beside(cx);
        let bars = |app: &mut Axio, _: &mut Window, cx: &mut Context<Axio>| {
            let find = app.find_bar(px(700.), px(40.), cx).is_some();
            (find, app.replace_bar(px(40.), cx).is_some())
        };
        act(self.handle, cx, Command::Find(find::Command::ShowReplace));
        self.focus(cx, |app, w, cx| app.focus_editor(w, cx));
        assert_eq!(self.handle.update(cx, bars).unwrap(), (true, true));
        self.key(SIDEBAR, cx);
        assert_eq!(self.now(cx).dock, "none");
        let away = self.handle.update(cx, bars).unwrap() == (false, false);
        self.expect(cx, "Find and Replace go with the file", away);
        // The last letters in its field can still be on their way.
        let look = |app: &mut Axio, w: &mut Window, cx: &mut Context<Axio>| {
            app.find.field.set("reef", (6, "Find"), 4, "", cx);
            app.update_find(0);
            (app.document.selection().is_none(), app.free(w))
        };
        let (still, free) = self.handle.update(cx, look).unwrap();
        self.expect(cx, "Find selects nothing in a file that is away", still);
        self.expect(cx, "It keeps no notification waiting", free);
        self.key(SIDEBAR, cx);
        let counted = |app: &mut Axio, _: &mut Window, _: &mut Context<Axio>| {
            app.find.count.contains('1') && app.document.selection().is_none()
        };
        let counted = self.handle.update(cx, counted).unwrap();
        self.expect(cx, "Find has counted once the file is back", counted);
        let back = self.handle.update(cx, bars).unwrap() == (true, true);
        self.expect(cx, "Find and Replace come back with it", back);

        // There is nothing to search now, and no field that could take a letter.
        self.key(SIDEBAR, cx);
        self.key(hint("cmd-g", "ctrl-g"), cx);
        self.key("t", cx);
        let now = self.now(cx);
        let kept = now.keyboard == "message box" && now.draft == "t";
        self.expect(cx, "Find next leaves the keyboard in the chat", kept);
    }

    /// What changed on disk while the file was away is there soon after.
    async fn reads_again(&mut self, cx: &mut AsyncApp) {
        self.beside(cx);
        self.open("two.txt", cx);
        self.focus(cx, |app, w, cx| app.focus_editor(w, cx));
        self.key(SIDEBAR, cx);
        let root = self
            .handle
            .read_with(cx, |app, _| app.project().root.clone())
            .unwrap();
        std::fs::write(root.join("two.txt"), "reef four\n").unwrap();
        self.key(SIDEBAR, cx);
        for _ in 0..100 {
            if self.now(cx).file == "reef four\n" {
                break;
            }
            self.wait(20, cx).await;
        }
        let now = self.now(cx);
        let fresh = now.file == "reef four\n" && now.keyboard == "message box";
        self.expect(cx, "The file is read again when it is back", fresh);
        std::fs::write(root.join("two.txt"), "reef two\n").unwrap();
    }

    // What is in front gives the keyboard back to where it came from.
    async fn in_front(&mut self, cx: &mut AsyncApp) {
        let before = self.beside(cx);
        self.key(hint("cmd-shift-p", "ctrl-shift-p"), cx);
        assert_eq!(self.now(cx).keyboard, "list");
        self.wide(NARROW, cx).await;
        self.draw(cx);
        self.key("escape", cx);
        self.types(cx);
        let now = self.now(cx);
        let kept = now.chat && now.file == before.file && now.draft == "low\nt";
        self.expect(cx, "Letters after a list closed", kept);
        self.wide(self.size.width.into(), cx).await;
        self.draw(cx);

        let before = self.beside(cx);
        act(self.handle, cx, Command::Settings(settings::Command::Open));
        self.key(SIDEBAR, cx);
        let open = |app: &Axio| app.page.is_some();
        assert!(self.handle.read_with(cx, |app, _| open(app)).unwrap());
        self.key("escape", cx);
        self.types(cx);
        let now = self.now(cx);
        let kept = now.chat && now.file == before.file && now.draft == "low\nt";
        self.expect(cx, "Letters after Settings closed", kept);
    }

    async fn conversation(&mut self, cx: &mut AsyncApp) {
        let before = self.beside(cx);
        self.focus(cx, |app, w, cx| {
            w.focus(&app.transcript.view.focus_handle(cx), cx)
        });
        assert_eq!(self.now(cx).keyboard, "conversation");
        self.key(SIDEBAR, cx);
        self.key("enter", cx);
        let now = self.now(cx);
        let kept = now.chat && now.keyboard == "conversation" && now.file == before.file;
        self.expect(cx, "Return in the conversation", kept);

        for (from, surface) in [
            ("message box", find::Surface::Prompt),
            ("conversation", find::Surface::Conversation),
        ] {
            let before = self.beside(cx);
            if from == "conversation" {
                self.focus(cx, |app, w, cx| {
                    w.focus(&app.transcript.view.focus_handle(cx), cx)
                });
            }
            self.key(hint("cmd-f", "ctrl-f"), cx);
            let is = |app: &Axio| app.find.surface == Some(surface);
            assert!(self.handle.read_with(cx, |app, _| is(app)).unwrap());
            self.key("t", cx);
            self.key(SIDEBAR, cx);
            self.key("i", cx);
            let now = self.now(cx);
            let kept = now.chat && now.find == "ti" && now.file == before.file;
            self.expect(cx, &format!("Letters in Find, opened from: {from}"), kept);
            self.key("escape", cx);
            let now = self.now(cx);
            self.expect(
                cx,
                &format!("Find leads back to: {from}"),
                now.keyboard == from,
            );
        }
    }

    async fn question(&mut self, turn: &mut Turn, cx: &mut AsyncApp) {
        turn.says(json!({"type":"desktop.question","request":1,"questions":[
            {"text":"Which reef?","free":true,"options":[{"label":"North"},{"label":"South"}]}]}));
        until(self.handle, cx, "the question", |app| {
            app.project().chat().agent.questions().is_some()
        })
        .await;
        let before = self.beside(cx);
        self.focus(cx, |app, w, cx| {
            w.focus(&app.answer.view.focus_handle(cx), cx)
        });
        self.key("t", cx);
        self.key(SIDEBAR, cx);
        self.key("i", cx);
        let now = self.now(cx);
        let kept = now.chat && now.answer == "ti" && now.file == before.file;
        self.expect(cx, "Letters in an answer", kept);
        assert_eq!(turn.answer(1), None);

        self.beside(cx);
        self.focus(cx, |app, w, cx| w.focus(&app.card.choices, cx));
        self.key(SIDEBAR, cx);
        let on = |app: &mut Axio, w: &mut Window, cx: &mut Context<Axio>| {
            app.has_chat(w) && app.card.choices.contains_focused(w, cx)
        };
        let kept = self.handle.update(cx, on).unwrap();
        self.expect(cx, "The choices of a question", kept);

        turn.says(json!({"type":"request.withdrawn","request":1}));
        turn.says(keyboard::command(2));
        until(self.handle, cx, "the command", keyboard::asked(Some(2))).await;
        let on = |app: &mut Axio, w: &mut Window, cx: &mut Context<Axio>| {
            app.has_chat(w) && app.card.buttons.contains_focused(w, cx)
        };
        // With room for both, and without.
        for width in [self.size.width.into(), NARROW] {
            let before = self.beside(cx);
            keyboard::walk(self.handle, cx, 0);
            assert!(self.handle.update(cx, on).unwrap());
            self.key(hint("cmd-shift-p", "ctrl-shift-p"), cx);
            assert_eq!(self.now(cx).keyboard, "list");
            self.wide(width, cx).await;
            self.draw(cx);
            self.key("escape", cx);
            let kept = self.handle.update(cx, on).unwrap();
            self.key("t", cx);
            let kept = kept && self.now(cx).file == before.file;
            let what = format!("The buttons of an approval behind a list, {width} wide");
            self.expect(cx, &what, kept);
            self.wide(self.size.width.into(), cx).await;
            self.draw(cx);
        }
        assert_eq!(turn.answer(2), None);
    }

    /// A click on a notification waits for Find in a file. It goes on waiting
    /// once the file is away, because somebody types in the chat by then.
    async fn waiting_click(&mut self, turn: &mut Turn, cx: &mut AsyncApp) {
        turn.says(json!({"type":"request.withdrawn","request":2}));
        until(self.handle, cx, "no request", keyboard::asked(None)).await;
        let notify = || Command::Activity(activity::Command::Notify(Kind::Needs));
        let on = |app: &Axio| app.tell_me.hint(Kind::Needs) == "On";
        let there = self
            .handle
            .update(cx, |app, w, cx| {
                app.tell_me.starts(Permission::Allowed);
                app.act(notify(), w, cx);
                let there = app.project().selected;
                let chat = app.project_mut().chat_mut();
                (chat.note, chat.cursor) = (String::new(), 0);
                app.display_chat(w, cx);
                app.act(Command::Chats(chats::Command::New), w, cx);
                there
            })
            .unwrap();
        until(self.handle, cx, "notifications", on).await;
        self.beside(cx);
        turn.says(keyboard::command(3));
        until(self.handle, cx, "the notification", |app| {
            app.tell_me.system.shows() > 0
        })
        .await;
        let log = self
            .handle
            .read_with(cx, |app, _| app.tell_me.system.log())
            .unwrap();
        let mut shown = log.iter().filter_map(|line| line.strip_prefix("show "));
        let tag = shown.next().unwrap().split_once(": ").unwrap().0;
        let at = |app: &Axio| app.project().selected;
        let here = self.handle.read_with(cx, |app, _| at(app)).unwrap();
        assert_ne!(here, there);

        self.focus(cx, |app, w, cx| app.focus_surface(w, cx));
        self.key(hint("cmd-f", "ctrl-f"), cx);
        assert_eq!(self.now(cx).keyboard, "find");
        let click = |app: &mut Axio, w: &mut Window, cx: &mut Context<Axio>| {
            app.follow_notification(tag, w, cx);
        };
        self.focus(cx, click);
        self.focus(cx, |app, w, cx| app.focus_editor(w, cx));
        let stays = self.handle.read_with(cx, |app, _| at(app)).unwrap() == here;
        assert!(stays, "a click ended Find");
        self.wide(NARROW, cx).await;
        self.draw(cx);
        self.key("l", cx);
        self.key("o", cx);
        let now = self.now(cx);
        let (at_end, other) = self
            .handle
            .read_with(cx, |app, _| {
                (at(app), app.project().work.chats[there].note.clone())
            })
            .unwrap();
        let kept = at_end == here && now.draft == "lo" && other.is_empty();
        self.expect(cx, "A click that waits leaves the chat alone", kept);

        self.focus(cx, click);
        let opened = self.handle.read_with(cx, |app, _| at(app)).unwrap() == there;
        self.expect(cx, "A new click opens its chat without the file", opened);
        self.wide(self.size.width.into(), cx).await;
        self.focus(cx, |app, w, cx| {
            app.act(notify(), w, cx);
            app.tell_me.starts(Permission::Unavailable);
            let show = chats::Command::Show(app.index, there);
            app.act(Command::Chats(show), w, cx);
        });
        assert_eq!(turn.answer(3), None);
    }

    // A simpler repair would break these.
    async fn stays(&mut self, cx: &mut AsyncApp) {
        self.beside(cx);
        self.key(SIDEBAR, cx);
        let toggle = || Command::Files(files::Command::Toggle);
        act(self.handle, cx, toggle());
        assert_eq!(self.now(cx).dock, "another pane");
        act(self.handle, cx, toggle());
        self.key(SIDEBAR, cx);
        let none = self.now(cx).dock == "none";
        self.expect(cx, "Nothing comes back once a pane was closed", none);

        // Two shortcuts can come before a frame shows what the first one did.
        self.beside(cx);
        self.focus(cx, |app, w, cx| {
            app.act(Command::Sidebar, w, cx);
            app.act(Command::Changes(changes::Command::Toggle), w, cx);
        });
        let now = self.now(cx);
        let front = !now.chat && now.dock == "another pane";
        self.expect(
            cx,
            "A pane opened right after the sidebar is in front",
            front,
        );

        self.beside(cx);
        self.focus(cx, |app, w, cx| app.focus_surface(w, cx));
        self.key(SIDEBAR, cx);
        let now = self.now(cx);
        let front = !now.chat && now.keyboard == "file" && now.dock == "file";
        self.expect(cx, "The file stays in front of the chat", front);

        self.beside(cx);
        self.key(SIDEBAR, cx);
        self.open("one.txt", cx);
        let now = self.now(cx);
        let front = !now.chat && now.keyboard == "file" && now.dock == "file";
        self.expect(cx, "A file opened in a narrow window is in front", front);
    }

    /// Each project keeps its own text, also while its file is not on screen.
    async fn projects(&mut self, cx: &mut AsyncApp) {
        self.beside(cx);
        // The last letters in the file, right before the message box.
        self.focus(cx, |app, w, cx| app.focus_surface(w, cx));
        self.key("z", cx);
        self.focus(cx, |app, w, cx| app.focus_editor(w, cx));
        let before = self.now(cx);
        assert!(before.file.contains('z') && before.keyboard == "message box");
        let here = self.handle.read_with(cx, |app, _| app.index).unwrap();
        self.key(SIDEBAR, cx);
        self.handle
            .update(cx, |app, w, cx| {
                let other = app.project().root.join("bay");
                assert!(app.open(&other, w, cx) && app.index != here);
            })
            .unwrap();
        self.open("sand.txt", cx);
        assert_eq!(self.now(cx).file, "sand\n");
        let other = self.handle.read_with(cx, |app, _| app.index).unwrap();
        act(
            self.handle,
            cx,
            Command::Chats(chats::Command::Project(here)),
        );
        self.key(SIDEBAR, cx);
        self.key("s", cx);
        let now = self.now(cx);
        let own = self
            .handle
            .read_with(cx, |app, _| {
                let text = |i: usize, name| app.projects[i].buffers[name].text.clone();
                app.index == here
                    && text(here, "one.txt") == before.file
                    && text(other, "sand.txt") == "sand\n"
            })
            .unwrap();
        let right = own && now.dock == "file" && now.file == before.file;
        self.expect(cx, "Each project has its own text", right);
    }

    /// Right after a switch Axio tries the keyboard once more, one frame later.
    /// By then the file is back, and it must not get the next letter.
    async fn returns(&mut self, cx: &mut AsyncApp) {
        let before = self.beside(cx);
        let (here, chat) = self
            .handle
            .read_with(cx, |app, _| (app.index, app.project().selected))
            .unwrap();
        self.key(SIDEBAR, cx);
        self.handle
            .update(cx, |app, w, cx| {
                let other = app.project().root.join("bay");
                assert!(app.open(&other, w, cx) && app.index != here);
            })
            .unwrap();
        self.draw(cx);
        self.key(SIDEBAR, cx);
        let show = chats::Command::Show(here, chat);
        act(self.handle, cx, Command::Chats(show));
        self.key("l", cx);
        let came = self.next_frame(cx).await;
        eprintln!("A frame came by itself: {came}");
        if !came {
            self.focus(cx, |app, w, cx| {
                let at = Some(app.editor.view.focus_handle(cx));
                app.focus_text_again(at, w, cx);
            });
        }
        self.key("o", cx);
        let now = self.now(cx);
        let kept = now.dock == "file" && now.file == before.file && now.draft == "lo";
        self.expect(cx, "Letters after a switch brought the file back", kept);
    }

    /// Waits until the window has run what waits for its next frame. A hidden
    /// one gets none on macOS and Windows.
    async fn next_frame(&self, cx: &mut AsyncApp) -> bool {
        let came = Rc::new(Cell::new(false));
        let mark = came.clone();
        AnyWindowHandle::from(self.handle)
            .update(cx, |_, w, _| {
                w.on_next_frame(move |_, _| mark.set(true));
                w.refresh();
            })
            .unwrap();
        for _ in 0..50 {
            if came.get() {
                break;
            }
            self.wait(10, cx).await;
        }
        came.get()
    }

    /// The project that shows once another one is closed has what is on disk.
    async fn closes(&mut self, cx: &mut AsyncApp) {
        self.beside(cx);
        self.open("two.txt", cx);
        self.wait(300, cx).await;
        assert_eq!(self.now(cx).file, "reef two\n");
        let root = self
            .handle
            .update(cx, |app, w, cx| {
                let root = app.project().root.clone();
                assert!(app.open(&root.join("bay"), w, cx));
                root
            })
            .unwrap();
        self.draw(cx);
        std::fs::write(root.join("two.txt"), "reef five\n").unwrap();
        let close = chats::Command::CloseProject;
        act(self.handle, cx, Command::Chats(close));
        super::access::answer(self.handle, cx, 1).await;
        let shown = |app: &Axio| app.project().root == root && app.project().editing();
        until(self.handle, cx, "the first project", shown).await;
        for _ in 0..50 {
            if self.now(cx).file == "reef five\n" {
                break;
            }
            self.wait(20, cx).await;
        }
        let fresh = self.now(cx).file == "reef five\n";
        self.expect(cx, "The file is read once the other project closed", fresh);
        std::fs::write(root.join("two.txt"), "reef two\n").unwrap();
    }

    /// Only the listing knows which folder it unfolds, so nothing may replace
    /// it that comes by itself while it is read.
    async fn unfolds(&mut self, cx: &mut AsyncApp) {
        let folded = |app: &Axio| !app.project().files.expanded("bay");
        for closes in [false, true] {
            self.beside(cx);
            act(self.handle, cx, Command::Files(files::Command::Toggle));
            until(self.handle, cx, "the files", |app| {
                app.project().file_scan.is_none()
            })
            .await;
            let read = Rc::new(Cell::new(false));
            let root = self
                .handle
                .update(cx, |app, w, cx| {
                    let (index, p) = (app.index, app.project_mut());
                    if p.files.expanded("bay") {
                        p.open.files.toggle(&p.open.root, "bay").unwrap();
                    }
                    let mut scan = p.files.scan(&p.root);
                    scan.reveal(Path::new("bay"));
                    let read = read.clone();
                    let task = cx.spawn_in(w, async move |this, cx| {
                        while !read.get() {
                            let pause = Duration::from_millis(5);
                            cx.background_executor().timer(pause).await;
                        }
                        let _ = this.update(cx, |app, cx| {
                            let p = &mut app.projects[index];
                            (p.file_scan, p.files) = (None, scan.read().unwrap());
                            cx.notify();
                        });
                    });
                    let p = app.project_mut();
                    p.file_scan = Some(task);
                    p.root.clone()
                })
                .unwrap();
            if closes {
                self.focus(cx, |app, w, cx| {
                    assert!(app.open(&root.join("bay"), w, cx));
                });
                let close = chats::Command::CloseProject;
                act(self.handle, cx, Command::Chats(close));
                super::access::answer(self.handle, cx, 1).await;
                let shown = |app: &Axio| app.project().root == root;
                until(self.handle, cx, "the first project", shown).await;
            } else {
                self.focus(cx, |app, w, cx| app.focus_editor(w, cx));
                self.key(SIDEBAR, cx);
                assert_eq!(self.now(cx).dock, "none");
                self.key(SIDEBAR, cx);
            }
            assert_eq!(self.now(cx).dock, "another pane");
            self.wait(400, cx).await;
            assert!(self.handle.read_with(cx, |app, _| folded(app)).unwrap());
            read.set(true);
            self.wait(200, cx).await;
            let unfolded = !self.handle.read_with(cx, |app, _| folded(app)).unwrap();
            let what = match closes {
                false => "A folder unfolds after Files came back",
                true => "A folder unfolds after another project closed",
            };
            self.expect(cx, what, unfolded);
            act(self.handle, cx, Command::Files(files::Command::Toggle));
        }
    }

    async fn insert_path(&mut self, cx: &mut AsyncApp) {
        for narrow in [true, false] {
            self.beside(cx);
            self.handle
                .update(cx, |app, w, cx| {
                    let words = "Read @mai";
                    let chat = app.project_mut().chat_mut();
                    (chat.note, chat.cursor) = (words.into(), words.len());
                    app.display_chat(w, cx);
                    app.focus_surface(w, cx);
                })
                .unwrap();
            self.draw(cx);
            if narrow {
                self.key(SIDEBAR, cx);
            }
            let before = self.now(cx);
            assert_eq!((before.keyboard, before.chat), ("file", !narrow));
            let insert = hint("cmd-shift-m", "ctrl-shift-m");
            self.key(insert, cx);
            let listed = self.now(cx).keyboard == "list";
            self.expect(cx, &format!("A path from a file, narrow: {narrow}"), listed);
            if !listed {
                continue;
            }
            self.key("escape", cx);
            let now = self.now(cx);
            self.expect(cx, "Escape leads back to the file", now == before);
            self.key(insert, cx);
            until(self.handle, cx, "the files", |app| {
                app.picker.as_ref().is_none_or(|p| p.loading.is_none())
            })
            .await;
            crate::runner::read_list(self.handle, cx);
            self.key("enter", cx);
            let now = self.now(cx);
            let there = now.draft == "Read `main.rs`" && now.file == before.file;
            self.expect(
                cx,
                "The path is in the message box",
                there && now.chat && now.keyboard == "message box",
            );
        }
    }
}

pub async fn run(handle: WindowHandle<Axio>, size: Size<Pixels>, cx: &mut AsyncApp) {
    let mut typing = Typing {
        handle,
        size,
        wrong: Vec::new(),
    };
    typing.sidebar(cx).await;
    typing.resized(cx).await;
    typing.too_soon(cx).await;
    typing.last_letter(cx).await;
    typing.reads_again(cx).await;
    typing.reads_only_itself(cx).await;
    typing.finds_in_file(cx).await;
    typing.goes_round_in_replace(cx).await;
    typing.goes_on_from_a_name(cx).await;
    typing.in_front(cx).await;
    typing.stays(cx).await;
    typing.projects(cx).await;
    typing.returns(cx).await;
    typing.insert_path(cx).await;
    typing.closes(cx).await;
    typing.unfolds(cx).await;
    let mut turn = Turn::new(handle, "review", cx);
    typing.conversation(cx).await;
    typing.keeps_the_chat(cx).await;
    typing.goes_round_in_find(cx).await;
    typing.question(&mut turn, cx).await;
    typing.waiting_click(&mut turn, cx).await;
    turn.leave(handle, cx);
    assert!(typing.wrong.is_empty(), "wrong: {:#?}", typing.wrong);
    eprintln!("Typing beside a file passed.");
}
