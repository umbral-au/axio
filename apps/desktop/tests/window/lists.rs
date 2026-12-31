//! A Return that comes right after a list opened was often meant for what was
//! there before. Every step says what the press did, and the end lists all that
//! went wrong.
use super::interaction::draw;
use super::stay;
use super::{AsyncApp, Axio, Command, WindowHandle, list_key};
use crate::activity::Filter;
use crate::keys::hint;
use crate::models::choice::Choice;
use crate::question::READ;
use crate::runner::stand_in::{Turn, act, ready, until};
use crate::runner::{down, press, up};
use crate::{activity, files, prompt, search, turns};
use gpui::AnyWindowHandle;
use serde_json::json;
use std::time::Duration;

const MODEL: &str = "Chat model…";
const FIND: &str = "Find in project";
const OPEN: &str = "Quick open";
const PREVIEW: &str = "Replace “reef”";

struct Lists {
    handle: WindowHandle<Axio>,
    wrong: Vec<String>,
}

/// What a press that does not count leaves alone.
#[derive(Debug, PartialEq)]
struct Kept {
    list: Option<String>,
    field: String,
    draft: String,
    file: Option<String>,
    waits: bool,
    choice: Choice,
}

impl Lists {
    fn read<T>(&self, cx: &AsyncApp, look: impl FnOnce(&Axio) -> T) -> T {
        self.handle.read_with(cx, |app, _| look(app)).unwrap()
    }

    fn list(&self, cx: &AsyncApp) -> Option<String> {
        self.read(cx, |app| Some(app.picker_title(app.picker.as_ref()?)))
    }

    fn kept(&self, cx: &AsyncApp) -> Kept {
        let list = self.list(cx);
        self.read(cx, |app| Kept {
            list,
            field: app.field.text(),
            draft: app.editor.text(),
            file: app.project().active.clone(),
            waits: app
                .picker
                .as_ref()
                .is_some_and(|p| p.pending_open.is_some()),
            choice: app.project().chat().agent.choice.clone(),
        })
    }

    fn expect(&mut self, cx: &AsyncApp, what: &str, right: bool) {
        eprintln!("{what}: {right}");
        if !right {
            eprintln!("{:?}", self.kept(cx));
            self.wrong.push(what.into());
        }
    }

    /// Return right now, which must do nothing, now or once the list is ready.
    async fn too_early(&mut self, what: &str, cx: &mut AsyncApp) {
        let before = self.kept(cx);
        assert!(before.list.is_some(), "{what}: no list is open");
        list_key(self.handle, cx, "enter");
        let at_once = self.kept(cx);
        self.loaded(cx).await;
        let after = self.kept(cx);
        eprintln!("{before:?}\n{at_once:?}\n{after:?}");
        self.expect(cx, what, at_once == before && after == before);
    }

    async fn loaded(&self, cx: &mut AsyncApp) {
        until(self.handle, cx, "the rows", |app| {
            app.picker.as_ref().is_none_or(|p| p.loading.is_none())
        })
        .await;
    }

    /// Since a frame that shows the list, for as long as somebody has to see it.
    async fn seen(&self, cx: &mut AsyncApp) {
        draw(self.handle, cx);
        cx.background_executor()
            .timer(READ + Duration::from_millis(20))
            .await;
    }

    fn close(&self, cx: &mut AsyncApp) {
        let close = |app: &mut Axio, w: &mut gpui::Window, cx: &mut gpui::Context<Axio>| {
            if app.picker.is_some() {
                app.dismiss_picker(w, cx);
            }
        };
        self.handle.update(cx, close).unwrap();
        draw(self.handle, cx);
    }

    /// Chooses a row of Commands with Return.
    fn row(&self, words: &str, cx: &mut AsyncApp) {
        self.close(cx);
        act(self.handle, cx, Command::Commands);
        self.words(words, (8, "Search commands"), cx);
        list_key(self.handle, cx, "enter");
    }

    fn words(&self, words: &str, field: (i32, &'static str), cx: &mut AsyncApp) {
        self.handle
            .update(cx, |app, w, cx| {
                let end = words.encode_utf16().count();
                app.field.set(words, field, end, "", cx);
                app.update_picker(0, w, cx);
            })
            .unwrap();
        draw(self.handle, cx);
    }

    fn draft(&self, words: &str, cx: &mut AsyncApp) {
        self.handle
            .update(cx, |app, w, cx| {
                let chat = app.project_mut().chat_mut();
                chat.note = words.into();
                chat.cursor = words.encode_utf16().count();
                app.display_chat(w, cx);
                // In a narrow window a file covers the chat.
                app.act(Command::Prompt(prompt::Command::Draft), w, cx);
            })
            .unwrap();
        draw(self.handle, cx);
    }

    fn shows(&self, cx: &mut AsyncApp, name: &str) {
        act(
            self.handle,
            cx,
            Command::Files(files::Command::Open(name.into())),
        );
    }

    // People press these two right after each other. The files are still being
    // looked for the first time, and the list has them all the second.
    async fn shortcuts(&mut self, cx: &mut AsyncApp) {
        for loaded in [false, true] {
            self.shows(cx, "one.txt");
            self.shows(cx, "two.txt");
            list_key(self.handle, cx, hint("cmd-p", "ctrl-p"));
            assert_eq!(self.list(cx).as_deref(), Some(OPEN));
            if loaded {
                self.loaded(cx).await;
            }
            let loads = self.read(cx, |app| app.picker.as_ref().unwrap().loading.is_some());
            assert_eq!(loads, !loaded);
            list_key(self.handle, cx, "enter");
            let back = self.kept(cx).file.as_deref() == Some("one.txt");
            self.expect(
                cx,
                &format!("Quick open, then Return, loaded: {loaded}"),
                back,
            );
        }

        self.close(cx);
        let find = hint("cmd-shift-f", "ctrl-shift-f");
        list_key(self.handle, cx, find);
        self.words("reef one", (12, "Find text in project"), cx);
        self.loaded(cx).await;
        list_key(self.handle, cx, "enter");
        self.shows(cx, "two.txt");
        list_key(self.handle, cx, find);
        assert_eq!(self.kept(cx).field, "reef one", "the last search is gone");
        list_key(self.handle, cx, "enter");
        self.loaded(cx).await;
        let now = self.kept(cx);
        let there = now.list.is_none() && now.file.as_deref() == Some("one.txt");
        self.expect(cx, "Find in project, then Return", there);

        self.close(cx);
        self.draft("Read @mai", cx);
        list_key(self.handle, cx, hint("cmd-shift-m", "ctrl-shift-m"));
        list_key(self.handle, cx, "enter");
        self.loaded(cx).await;
        let there = self.kept(cx).draft == "Read `main.rs`";
        self.expect(cx, "Insert file path, then Return", there);
        self.draft("", cx);
    }

    // The same lists, opened in another way.
    async fn other_ways(&mut self, cx: &mut AsyncApp) {
        self.row(FIND, cx);
        assert_eq!(self.list(cx).as_deref(), Some(FIND));
        self.too_early("Return twice on Find in project", cx).await;
        // Without a row neither press could do anything, early or not.
        self.read(cx, |app| {
            assert_eq!(app.project().buffers["one.txt"].text, "reef one\n");
            assert_eq!(app.picker.as_ref().unwrap().matches.len(), 1);
        });
        self.seen(cx).await;
        list_key(self.handle, cx, "enter");
        let gone = self.list(cx).is_none();
        self.expect(cx, "Return once Find in project was read", gone);

        self.row("quick open file", cx);
        list_key(self.handle, cx, "down");
        list_key(self.handle, cx, "enter");
        let gone = self.list(cx).is_none();
        self.expect(cx, "An arrow, then Return", gone);

        self.row("quick open file", cx);
        for key in ["o", "n", "e"] {
            list_key(self.handle, cx, key);
        }
        self.loaded(cx).await;
        list_key(self.handle, cx, "enter");
        let there = self.kept(cx).file.as_deref() == Some("one.txt");
        self.expect(cx, "Letters, then Return", there);

        // A key that opens nothing, and one that repeats, are over before the
        // button and the row open a list.
        self.close(cx);
        self.draft("Read @mai", cx);
        list_key(self.handle, cx, "f9");
        assert_eq!(self.list(cx), None);
        press(self.handle, cx, "insert-path");
        self.too_early("A key that opens nothing, a button and Return", cx)
            .await;
        self.close(cx);
        self.draft("", cx);

        let key = hint("cmd-p", "ctrl-p");
        list_key(self.handle, cx, key);
        for _ in 0..3 {
            down(self.handle, cx, key, true);
        }
        self.row(FIND, cx);
        self.too_early("A shortcut held down, then Return twice on a row", cx)
            .await;
        up(self.handle, cx, key);

        // As from the menu bar.
        self.close(cx);
        AnyWindowHandle::from(self.handle)
            .update(cx, |_, w, cx| {
                w.dispatch_action(Box::new(crate::QuickOpen), cx)
            })
            .unwrap();
        draw(self.handle, cx);
        self.too_early("Quick open without its key, then Return", cx)
            .await;
        self.close(cx);
    }

    // The list comes once the engine has said which models there are.
    async fn comes_later(&mut self, cx: &mut AsyncApp) {
        let mine = Choice {
            model: Some("openai:gpt-tide".into()),
            reasoning: Some("high"),
            agent: None,
        };
        self.handle
            .update(cx, |app, _, _| {
                app.project_mut().chat_mut().agent.choice = mine;
            })
            .unwrap();
        for letters in [&[][..], &["d", "e"]] {
            self.close(cx);
            stay::go(self.handle, cx, MODEL).await;
            list_key(self.handle, cx, "enter");
            until(self.handle, cx, "the models", |app| app.picker.is_some()).await;
            for key in letters {
                list_key(self.handle, cx, key);
            }
            assert_eq!(self.kept(cx).field, letters.concat());
            let what = format!("{MODEL}, then {letters:?} and Return");
            self.too_early(&what, cx).await;
        }
        self.seen(cx).await;
        list_key(self.handle, cx, "enter");
        let gone = self.list(cx).is_none();
        self.expect(cx, "Return once the models were read", gone);
        self.handle
            .update(cx, |app, w, cx| {
                app.project_mut().chat_mut().agent.choice = Choice::default();
                app.close_page(w, cx);
            })
            .unwrap();
        draw(self.handle, cx);
    }

    async fn note(&mut self, cx: &mut AsyncApp) {
        self.close(cx);
        let mut turn = Turn::new(self.handle, "review", cx);
        turn.says(
            json!({"type":"desktop.review","request":1,"tool":"agent","kind":"run",
            "title":"Run a command","action":"make low","outside":false,"repeat":true,
            "note":true,"why":"To see the tide."}),
        );
        until(self.handle, cx, "the request", |app| {
            app.project().chat().agent.asks().is_some()
        })
        .await;
        ready(self.handle, cx).await;
        let run = self.read(cx, |app| app.project().chat().agent.asks().unwrap().0);
        let note = turns::Command::DeclineNote(run, 1);
        act(self.handle, cx, Command::Turns(note));
        self.too_early("Return on an empty note", cx).await;
        self.seen(cx).await;
        // It never sends one, however long it was there.
        self.too_early("Return on an empty note that was read", cx)
            .await;
        assert_eq!(turn.answer(1), None);
        self.close(cx);
        turn.leave(self.handle, cx);
    }

    async fn preview(&self, cx: &mut AsyncApp) {
        self.close(cx);
        act(
            self.handle,
            cx,
            Command::ProjectSearch(search::Command::Open),
        );
        self.words("reef", (12, "Find text in project"), cx);
        self.loaded(cx).await;
        list_key(self.handle, cx, hint("cmd-alt-f", "ctrl-alt-f"));
        self.loaded(cx).await;
        assert_eq!(self.list(cx).as_deref(), Some(PREVIEW));
        self.words("tide", (11, "Replace with"), cx);
    }

    fn asks(&self, cx: &AsyncApp) -> bool {
        self.read(cx, |app| {
            app.replacing().is_some_and(|panel| panel.confirming())
        })
    }

    // The list shows other files, or asks something, without closing.
    async fn turns_into(&mut self, cx: &mut AsyncApp) {
        let review = hint("cmd-enter", "ctrl-enter");
        self.preview(cx).await;
        list_key(self.handle, cx, review);
        assert!(self.asks(cx));
        self.too_early("Return right after the review began", cx)
            .await;
        if !self.asks(cx) {
            self.undo(cx);
            self.preview(cx).await;
            list_key(self.handle, cx, review);
        }
        list_key(self.handle, cx, "down");
        self.applied(
            "An arrow and Return right after the review began",
            false,
            cx,
        );
        if !self.asks(cx) {
            self.preview(cx).await;
            list_key(self.handle, cx, review);
        }
        self.seen(cx).await;
        self.applied("Return once the review was read", true, cx);

        self.preview(cx).await;
        press(self.handle, cx, "back-to-find");
        assert_eq!(self.list(cx).as_deref(), Some(FIND));
        self.too_early("Return right after going back to the search", cx)
            .await;
        self.close(cx);
    }

    /// Presses Return and says whether it changed the files. Takes that back.
    fn applied(&mut self, what: &str, wanted: bool, cx: &mut AsyncApp) {
        assert!(!self.changed(cx));
        list_key(self.handle, cx, "enter");
        let applied = self.changed(cx);
        self.expect(cx, what, applied == wanted);
        if applied {
            self.undo(cx);
        }
    }

    fn changed(&self, cx: &AsyncApp) -> bool {
        self.read(cx, |app| app.project().search.undo_replace.is_some())
    }

    fn undo(&self, cx: &mut AsyncApp) {
        self.row("undo project replacement", cx);
        assert!(!self.changed(cx));
    }

    async fn filter(&mut self, cx: &mut AsyncApp) {
        self.close(cx);
        let turn = Turn::new(self.handle, "review", cx);
        let filter = |filter| Command::Activity(activity::Command::Filter(filter));
        act(self.handle, cx, filter(Filter::Failed));
        self.seen(cx).await;
        press(self.handle, cx, "All");
        let rows = self.read(cx, |app| app.picker.as_ref().unwrap().matches.len());
        assert_eq!(rows, 1, "the chat is not in Activity");
        self.too_early("Return right after another filter", cx)
            .await;
        self.close(cx);
        turn.leave(self.handle, cx);
    }
}

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let mut lists = Lists {
        handle,
        wrong: Vec::new(),
    };
    lists.shortcuts(cx).await;
    lists.other_ways(cx).await;
    lists.comes_later(cx).await;
    lists.note(cx).await;
    lists.turns_into(cx).await;
    lists.filter(cx).await;
    lists.wrong.extend(super::covered::run(handle, cx).await);
    lists.wrong.extend(super::narrow::run(handle, cx).await);
    assert!(lists.wrong.is_empty(), "wrong: {:#?}", lists.wrong);
    eprintln!("Early keys in lists passed.");
}
