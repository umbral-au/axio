//! Somebody goes through the bars of Find and Replace with Tab. The keyboard
//! goes round in them, and no letter after it reaches the file. From a text
//! field in the sidebar it goes to the buttons of that field.
use super::{AsyncApp, Axio, Command, Context, Focusable, NARROW, SIDEBAR, Typing, Window};
use super::{act, hint};
use crate::picker::{Commands, Picker, Rows};
use crate::{chats, files, find};

const FIND: &str = hint("cmd-f", "ctrl-f");

/// What the key does at a place, with the second of the file's three "e"
/// selected.
struct Place {
    name: &'static str,
    key: &'static str,
    does: fn(&Axio) -> bool,
}

// Replace follows Find, and then the buttons as they are drawn.
const PLACES: [Place; 9] = [
    Place {
        name: "Replace with",
        key: "x",
        does: |app| replacement(app) == "x",
    },
    Place {
        name: "Match case",
        key: "space",
        does: |app| app.find.options.match_case,
    },
    Place {
        name: "Whole word",
        key: "space",
        does: |app| app.find.options.whole_word,
    },
    Place {
        name: "Previous",
        key: "space",
        does: |app| app.find.count == "1 of 3",
    },
    Place {
        name: "Next",
        key: "enter",
        does: |app| app.find.count == "3 of 3",
    },
    Place {
        name: "Done",
        key: "space",
        does: |app| app.find.surface.is_none(),
    },
    Place {
        name: "Replace",
        key: "enter",
        does: |app| app.document.text().matches('e').count() == 2,
    },
    Place {
        name: "Replace all",
        key: "space",
        does: |app| !app.document.text().contains('e'),
    },
    Place {
        name: "Find",
        key: "x",
        does: |app| app.find.field.text() == "ex",
    },
];

fn replacement(app: &Axio) -> String {
    let field = app.find.replacement.as_ref();
    field.map_or("closed".into(), |field| field.text())
}

impl Typing {
    /// The keyboard in Find, with the second of three matches selected.
    fn find_an_e(&self, replace: bool, cx: &mut AsyncApp) {
        self.focus(cx, |app, w, cx| app.focus_surface(w, cx));
        act(self.handle, cx, Command::Find(find::Command::Close));
        let show = match replace {
            true => find::Command::ShowReplace,
            false => find::Command::Show,
        };
        act(self.handle, cx, Command::Find(show));
        self.focus(cx, |app, w, cx| {
            app.find.options = find::Options::default();
            app.find.field.set("e", (6, "Find"), 1, "", cx);
            // It comes back with the text it had for the same word.
            if let Some(field) = &app.find.replacement {
                field.set("", (11, "Replace with"), 0, "", cx);
            }
            app.update_find(0);
            for _ in 0..3 {
                if app.find.count != "2 of 3" {
                    app.act(Command::Find(find::Command::Next), w, cx);
                }
            }
            assert_eq!(app.find.count, "2 of 3");
        });
    }

    /// The file as it was, for the next place.
    async fn undo(&self, file: &str, cx: &mut AsyncApp) {
        if self.now(cx).file == file {
            return;
        }
        self.focus(cx, |app, w, cx| app.focus_surface(w, cx));
        self.key(hint("cmd-z", "ctrl-z"), cx);
        // On a Mac the app hears of it a moment later.
        self.wait(30, cx).await;
        assert_eq!(self.now(cx).file, file);
    }

    fn steps(&self, times: usize, back: bool, cx: &mut AsyncApp) {
        for _ in 0..times {
            self.key(if back { "shift-tab" } else { "tab" }, cx);
        }
    }

    pub(super) async fn goes_round_in_replace(&mut self, cx: &mut AsyncApp) {
        // Earlier steps left letters in it.
        let file = self.beside(cx).file;
        for back in [false, true] {
            for (at, place) in PLACES.iter().enumerate() {
                let steps = if back { PLACES.len() - 1 - at } else { at + 1 };
                let way = if back { "Shift-Tab" } else { "Tab" };
                self.find_an_e(true, cx);
                self.steps(steps, back, cx);
                if place.key != "x" {
                    // On a button a letter does nothing.
                    self.key("x", cx);
                    let now = self.now(cx);
                    let kept = now.file == file && now.find == "e";
                    self.expect(cx, &format!("{way}, a letter on {}", place.name), kept);
                }
                self.key(place.key, cx);
                let does = |app: &Axio| (place.does)(app);
                let does = self.handle.read_with(cx, |app, _| does(app)).unwrap();
                // What was typed in a field is only there.
                let does = does && (place.key != "x" || self.now(cx).file == file);
                self.expect(cx, &format!("{way} reaches {}", place.name), does);
                self.undo(&file, cx).await;

                self.find_an_e(true, cx);
                self.steps(steps, back, cx);
                self.key("escape", cx);
                let shut = |app: &Axio| app.find.surface.is_none();
                let shut = self.handle.read_with(cx, |app, _| shut(app)).unwrap();
                let shut = shut && self.now(cx).keyboard == "file";
                self.expect(cx, &format!("Escape on {} closes both", place.name), shut);
            }
        }
        for (button, steps) in [("Match case", 1), ("Next", 4)] {
            self.find_an_e(true, cx);
            self.steps(1, false, cx);
            self.key("x", cx);
            self.steps(steps, false, cx);
            self.key(FIND, cx);
            let here = |app: &Axio| app.find.surface == Some(find::Surface::Document);
            let both = |app: &Axio| here(app) && replacement(app) == "x";
            let both = self.handle.read_with(cx, |app, _| both(app)).unwrap();
            let both = both && self.now(cx).keyboard == "find";
            self.expect(cx, &format!("The Find key on {button} keeps Replace"), both);
        }
        self.focus(cx, |app, _, _| app.find.options = find::Options::default());
    }

    /// A button of Find keeps the chat on screen as the field does, also with
    /// a list in front of it.
    pub(super) async fn keeps_the_chat(&mut self, cx: &mut AsyncApp) {
        for (from, list) in [
            ("message box", false),
            ("message box", true),
            ("conversation", false),
            ("conversation", true),
        ] {
            let before = self.beside(cx);
            if from == "conversation" {
                self.focus(cx, |app, w, cx| {
                    w.focus(&app.transcript.view.focus_handle(cx), cx)
                });
            }
            self.key(FIND, cx);
            self.key("t", cx);
            self.steps(1, false, cx);
            if list {
                // One that comes by itself leaves Find open.
                self.focus(cx, |app, w, cx| {
                    let list = Picker::with(Commands, Rows::default());
                    app.show_choice(list, "", (1, "Search commands"), w, cx);
                });
                assert_eq!(self.now(cx).keyboard, "list");
                self.wide(NARROW, cx).await;
                self.draw(cx);
                self.key("escape", cx);
            } else {
                self.key(SIDEBAR, cx);
            }
            self.key("i", cx);
            let now = self.now(cx);
            let kept = now.chat && now.find == "t" && now.file == before.file;
            let how = if list { "behind a list" } else { "in front" };
            let what = format!("A button of Find {how}, opened from: {from}");
            self.expect(cx, &what, kept);
            self.key("escape", cx);
            let back = self.now(cx).keyboard == from;
            self.expect(cx, &format!("{what}, leads back"), back);
            self.wide(self.size.width.into(), cx).await;
            self.draw(cx);
        }
    }

    pub(super) async fn goes_on_from_a_name(&mut self, cx: &mut AsyncApp) {
        let title = |app: &Axio| app.project().chat().label();
        let open = |app: &Axio| app.input.is_some();
        for (at, steps, key, saves) in [
            ("Cancel", 1, "enter", false),
            ("Cancel", 1, "escape", false),
            ("Save", 2, "escape", false),
            ("Save", 2, "enter", true),
        ] {
            let before = self.beside(cx);
            let old = self.handle.read_with(cx, |app, _| title(app)).unwrap();
            act(self.handle, cx, Command::Chats(chats::Command::Rename));
            self.focus(cx, |app, _, cx| {
                app.field.set("Tidal chart", (5, "Chat name"), 11, "", cx);
            });
            self.steps(steps, false, cx);
            let typed = |app: &Axio| open(app) && app.field.text() == "Tidal chart";
            let kept = self.handle.read_with(cx, |app, _| typed(app)).unwrap();
            self.expect(cx, &format!("Tab to {at} keeps the name"), kept);
            self.key(key, cx);
            let (shut, now) = self
                .handle
                .read_with(cx, |app, _| (!open(app), title(app)))
                .unwrap();
            let right = shut && now == if saves { "Tidal chart" } else { &old };
            self.expect(cx, &format!("{key} on {at}"), right);
            assert_eq!(self.now(cx).file, before.file);
        }
    }

    /// The bars without Replace end with Done.
    pub(super) async fn goes_round_in_find(&mut self, cx: &mut AsyncApp) {
        type Put = fn(&mut Axio, &mut Window, &mut Context<Axio>);
        let file: Put = |app, w, cx| app.focus_surface(w, cx);
        let review: Put = |app, w, cx| {
            if !app.project().review {
                app.act(Command::Files(files::Command::Review), w, cx);
            }
            assert!(app.project().review);
            app.focus_surface(w, cx);
        };
        let conversation: Put = |app, w, cx| w.focus(&app.transcript.view.focus_handle(cx), cx);
        let bars = [
            ("a file", 7, file),
            ("a review", 6, review),
            ("the conversation", 4, conversation),
        ];
        for (name, places, put) in bars {
            let before = self.beside(cx);
            let open = |app: &Axio| app.find.surface.is_some();
            for (steps, back) in [(places, false), (places, true)] {
                self.focus(cx, put);
                self.key(FIND, cx);
                self.focus(cx, |app, _, cx| {
                    app.find.field.set("e", (6, "Find"), 1, "", cx)
                });
                self.steps(steps, back, cx);
                self.key("x", cx);
                let round = self.now(cx).find == "ex" && self.now(cx).keyboard == "find";
                self.expect(cx, &format!("Round in Find of {name}, back: {back}"), round);
            }
            self.focus(cx, put);
            self.key(FIND, cx);
            let surface = |app: &Axio| app.find.surface;
            let first = self.handle.read_with(cx, |app, _| surface(app)).unwrap();
            self.steps(1, false, cx);
            self.key(FIND, cx);
            let same = self.handle.read_with(cx, |app, _| surface(app)).unwrap() == first;
            let same = same && self.now(cx).keyboard == "find";
            self.expect(cx, &format!("The Find key on a button, in {name}"), same);
            for key in ["escape", "enter"] {
                self.focus(cx, put);
                self.key(FIND, cx);
                self.steps(1, true, cx);
                let kept = self.handle.read_with(cx, |app, _| open(app)).unwrap();
                self.expect(cx, &format!("Shift-Tab keeps Find of {name}"), kept);
                self.key(key, cx);
                let shut = !self.handle.read_with(cx, |app, _| open(app)).unwrap();
                let shut = shut && self.now(cx).keyboard != "elsewhere";
                self.expect(cx, &format!("{key} on Done in Find of {name}"), shut);
            }
            assert_eq!(self.now(cx).draft, before.draft);
            if self
                .handle
                .read_with(cx, |app, _| app.project().review)
                .unwrap()
            {
                act(self.handle, cx, Command::Files(files::Command::Review));
            }
        }
    }
}
