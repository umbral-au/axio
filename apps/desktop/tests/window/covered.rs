//! A list lies over a page. The page stays where it was, dimmed, and nothing
//! gets to it until the list closes. Then it goes on as before.
use super::interaction::{click, draw};
use super::{AsyncApp, Axio, Command, WindowHandle, list_key};
use crate::keys::hint;
use crate::picker::Beside;
use crate::runner::stand_in::{Turn, act, until};
use crate::runner::{buttons, drawn, drawn_below, drawn_each, press};
use crate::theme::TextSize;
use crate::{activity, chats, files, settings, worktrees};
use gpui::{
    AnyWindowHandle, Bounds, ElementId, FocusHandle, Focusable, Pixels, PlatformInput, Point,
    ScrollDelta, ScrollEvent, point, px, size,
};

const BOX: &str = "list-box";
const SECTION: &str = "Notifications settings";

struct Page {
    handle: WindowHandle<Axio>,
    /// Parts of it, the first one beside a list.
    parts: [ElementId; 3],
    wrong: Vec<String>,
}

/// What a list leaves alone.
#[derive(Debug, PartialEq)]
struct Kept {
    parts: [Option<Bounds<Pixels>>; 3],
    scroll: Point<Pixels>,
    row: Option<usize>,
    section: Option<&'static str>,
    query: Option<String>,
}

impl Page {
    fn expect(&mut self, what: &str, right: bool) {
        eprintln!("{what}: {right}");
        if !right {
            self.wrong.push(what.into());
        }
    }

    fn scroll(&self, cx: &AsyncApp) -> Point<Pixels> {
        let read = |app: &Axio, _: &gpui::App| app.page.as_ref().unwrap().list.scroll.offset();
        self.handle.read_with(cx, read).unwrap()
    }

    fn kept(&self, cx: &mut AsyncApp) -> Kept {
        let parts = drawn_each(self.handle, cx, self.parts.clone());
        let scroll = self.scroll(cx);
        self.handle
            .update(cx, |app, w, cx| {
                let settings = app.settings_page();
                Kept {
                    parts,
                    scroll,
                    row: app.page.as_ref().unwrap().list.focused_index(w, cx),
                    section: settings.map(|it| it.section),
                    query: settings.map(|it| it.search.text()),
                }
            })
            .unwrap()
    }

    fn list(&self, cx: &AsyncApp) -> bool {
        let read = |app: &Axio, _: &gpui::App| app.picker.is_some();
        self.handle.read_with(cx, read).unwrap()
    }

    fn wheel(&self, cx: &mut AsyncApp, position: Point<Pixels>) {
        let event = ScrollEvent {
            position,
            delta: ScrollDelta::Pixels(point(px(0.), px(24.))),
            ..Default::default()
        };
        AnyWindowHandle::from(self.handle)
            .update(cx, |_, w, cx| {
                w.dispatch_event(PlatformInput::Scroll(event), cx)
            })
            .unwrap();
        draw(self.handle, cx);
    }

    /// Opens Commands over the page and closes them again in both ways.
    fn commands(&mut self, name: &str, cx: &mut AsyncApp) {
        let before = self.kept(cx);
        eprintln!("{name}: {before:?}");
        assert!(before.row.is_some(), "{name}: no row has the keyboard");
        for by_key in [true, false] {
            act(self.handle, cx, Command::Commands);
            let below = drawn_below(self.handle, cx, self.parts.clone());
            let here = below == before.parts && self.scroll(cx) == before.scroll;
            self.expect(&format!("{name} stays where it was below a list"), here);

            let own = ["page-close", "page-search", "settings-search"].map(ElementId::from);
            let own = drawn_each(self.handle, cx, own);
            let gone = own.iter().all(Option::is_none);
            self.expect(&format!("{name} has no button or field of its own"), gone);
            let parts = drawn_each(self.handle, cx, self.parts.clone());
            let gone = parts.iter().all(Option::is_none);
            self.expect(&format!("{name} has nothing above the list"), gone);

            if let Some(first) = below[0].filter(|_| !by_key) {
                let list = drawn(self.handle, cx, &BOX.into()).unwrap();
                let beside = point(first.left() + px(2.), first.center().y);
                assert!(list.left() > beside.x, "{beside:?} in {list:?}");
                click(self.handle, cx, beside, 1);
                self.wheel(cx, beside);
                self.wheel(cx, below[1].unwrap().center());
                let same = self.list(cx)
                    && self.scroll(cx) == before.scroll
                    && drawn_below(self.handle, cx, self.parts.clone()) == before.parts;
                self.expect(&format!("{name} gets no click and no wheel"), same);
            }
            if by_key {
                list_key(self.handle, cx, "escape");
            } else {
                press(self.handle, cx, "dismiss-picker");
            }
            assert!(!self.list(cx), "{name}: the list is still open");
            let after = self.kept(cx);
            eprintln!("{after:?}");
            let what = format!("{name} is as before, by key: {by_key}");
            self.expect(&what, after == before);
        }
    }

    /// The search has a text field of its own, and so has a list. However the
    /// list closes, the keyboard goes back to the search of a page that has not
    /// moved. The command is one that leaves Settings open.
    fn search(&mut self, name: &str, cx: &mut AsyncApp) {
        let handle = self.handle;
        for way in ["Escape", "the cross", "a command"] {
            handle
                .update(cx, |app, w, cx| {
                    app.focus_settings_search(w, cx);
                    let scroll = &app.page.as_ref().unwrap().list.scroll;
                    scroll.set_offset(point(px(0.), px(-30.)));
                })
                .unwrap();
            draw(handle, cx);
            let state = |cx: &mut AsyncApp| {
                draw(handle, cx);
                handle
                    .update(cx, |app, w, cx| {
                        let search = &app.settings_page().unwrap().search;
                        (search.focused(w, cx), search.text(), app.layout.sidebar)
                    })
                    .unwrap()
            };
            let (before, scroll) = (state(cx), self.scroll(cx));
            assert!(before.0 && scroll.y == px(-30.), "{before:?}, {scroll:?}");
            act(handle, cx, Command::Commands);
            assert!(self.list(cx) && !state(cx).0);
            match way {
                "Escape" => list_key(handle, cx, "escape"),
                "the cross" => press(handle, cx, "dismiss-picker"),
                _ => {
                    let query = "Hide sidebar";
                    handle
                        .update(cx, |app, w, cx| {
                            app.field
                                .set(query, (8, "Search commands"), query.len(), "", cx);
                            app.update_picker(0, w, cx);
                        })
                        .unwrap();
                    list_key(handle, cx, "enter");
                }
            }
            let mut after = state(cx);
            // Another width can leave the page less to scroll.
            let mut here = self.scroll(cx) == scroll;
            if way == "a command" {
                assert_ne!(after.2, before.2, "it did nothing");
                act(handle, cx, Command::Sidebar);
                (after.2, here) = (before.2, true);
            }
            let same = !self.list(cx) && after == before && here;
            self.expect(&format!("{name}: the search is as before {way}"), same);
        }
        list_key(self.handle, cx, "down");
    }

    fn focused(&self, cx: &mut AsyncApp) -> Option<FocusHandle> {
        AnyWindowHandle::from(self.handle)
            .update(cx, |_, w, cx| w.focused(cx))
            .unwrap()
    }

    /// The only button of a section that is empty without a project is a row for
    /// the keyboard like any other.
    fn without_a_project(&mut self, cx: &mut AsyncApp) {
        let handle = self.handle;
        let read = |app: &Axio, _: &gpui::App| (app.index, app.project().selected);
        let (index, chat) = handle.read_with(cx, read).unwrap();
        act(handle, cx, Command::Chats(chats::Command::Project(0)));
        act(handle, cx, Command::Settings(settings::Command::Open));
        let chat_settings = settings::Command::Section("Chat");
        act(handle, cx, Command::Settings(chat_settings));
        for way in ["the section", "tab", "down"] {
            handle
                .update(cx, |app, w, cx| match way {
                    "tab" => w.focus(&app.settings_page().unwrap().sections.focus, cx),
                    "down" => app.focus_settings_search(w, cx),
                    _ => (),
                })
                .unwrap();
            draw(handle, cx);
            if way != "the section" {
                list_key(handle, cx, way);
            }
            // The page can send the keyboard elsewhere when it is drawn next.
            draw(handle, cx);
            draw(handle, cx);
            let on = handle
                .update(cx, |app, w, cx| {
                    let list = &app.page.as_ref().unwrap().list;
                    let here = list.focused_index(w, cx).is_some();
                    here && list.button() == Some("open-from-settings".into())
                })
                .unwrap();
            self.expect(&format!("Open project has the keyboard by {way}"), on);
        }
        act(handle, cx, Command::Close);
        act(
            handle,
            cx,
            Command::Chats(chats::Command::Show(index, chat)),
        );
    }

    /// Waits until the open list has read its rows and has a number.
    async fn numbered(&self, name: &str, cx: &mut AsyncApp) {
        let read = |app: &Axio| app.picker.as_ref().unwrap().loading.is_none();
        until(self.handle, cx, name, read).await;
        let number = |app: &Axio, _: &_| {
            let beside = app.picker_count(app.picker.as_ref().unwrap());
            matches!(beside, Beside::Number(_))
        };
        let number = self.handle.read_with(cx, number).unwrap();
        assert!(number, "{name} has no number");
    }

    /// The cross of a list is the only one on screen, so the rest of its head
    /// makes room for it. The number goes as a whole, before the name is cut.
    async fn narrow(&mut self, cx: &mut AsyncApp) {
        let window = AnyWindowHandle::from(self.handle);
        let before = window.update(cx, |_, w, _| w.viewport_size()).unwrap();
        let small = size(px(730.), px(470.));
        let lists = || {
            [
                ("Commands", Command::Commands),
                ("Quick open", Command::Files(files::Command::QuickOpen)),
            ]
        };
        let head = ["list-name", "list-count"].map(ElementId::from);
        let mut whole = Vec::new();
        for percent in [100, 150] {
            text_size(self.handle, cx, percent);
            for (name, cmd) in lists() {
                act(self.handle, cx, cmd);
                self.numbered(name, cx).await;
                let [title, count] = drawn_each(self.handle, cx, head.clone());
                let beside = title.zip(count).is_some_and(|(a, b)| b.top() < a.bottom());
                let what = format!("{name} has its number beside it at {percent} %");
                self.expect(&what, beside);
                whole.push(title.map(|it| it.size.width));
                list_key(self.handle, cx, "escape");
            }
        }
        let mut whole = whole.into_iter();
        crate::runner::prepare_viewport(window, small, cx).await;
        for percent in [100, 150] {
            text_size(self.handle, cx, percent);
            for (name, cmd) in lists() {
                act(self.handle, cx, cmd);
                self.numbered(name, cx).await;
                let [title, count] = drawn_each(self.handle, cx, head.clone());
                eprintln!("{name} at {percent} %: {title:?} and {count:?}");
                let uncut = title.map(|it| it.size.width) == whole.next().unwrap();
                let gone = title.zip(count).is_some_and(|(a, b)| b.top() >= a.bottom());
                let what = format!("{name} is cut only without its number at {percent} %");
                self.expect(&what, uncut || gone);
                if name == "Commands" {
                    self.expect(&format!("{name} is whole at {percent} %"), uncut);
                }
                let [cross] = buttons(self.handle, cx, ["dismiss-picker".into()]);
                let cross = cross.unwrap();
                let list = drawn(self.handle, cx, &BOX.into()).unwrap();
                let other = drawn(self.handle, cx, &"mode".into());
                eprintln!("{name} at {percent} %: {cross:?} and {other:?} in {list:?}");
                let what = format!("{name} shows its cross at {percent} %");
                self.expect(&what, list.contains(&cross.bottom_right()));
                list_key(self.handle, cx, "escape");
            }
        }
        // What a list says while it has no rows yet stays readable, and so does
        // its name. Before that the keys in the head go.
        text_size(self.handle, cx, 150);
        let reading = || {
            [
                ("Quick open", Command::Files(files::Command::QuickOpen)),
                (
                    "Switch Git worktree",
                    Command::Worktrees(worktrees::Command::Switch),
                ),
            ]
        };
        for width in [780., 730.] {
            crate::runner::prepare_viewport(window, size(px(width), px(470.)), cx).await;
            for (name, cmd) in reading() {
                self.handle
                    .update(cx, |app, w, cx| {
                        app.act(cmd, w, cx);
                        // Another look than its own, which no answer ends.
                        let list = app.picker.as_mut().unwrap();
                        list.loading = Some(Default::default());
                        list.matches.clear();
                        let beside = app.picker_count(app.picker.as_ref().unwrap());
                        assert!(matches!(beside, Beside::Words(_)), "{name} says nothing");
                    })
                    .unwrap();
                let [title, words] = drawn_each(self.handle, cx, head.clone());
                let [cross] = buttons(self.handle, cx, ["dismiss-picker".into()]);
                let cross = cross.unwrap();
                eprintln!("{name} reads at {width}: {title:?}, {words:?} and {cross:?}");
                let shown = title.zip(words).is_some_and(|(a, b)| {
                    let beside = b.top() < a.bottom() && b.left() >= a.right();
                    // The least width at this size of text, but for its rounding.
                    beside && b.size.width > px(89.) && b.right() <= cross.left()
                });
                let what = format!("{name} says at {width} that it still reads");
                self.expect(&what, shown);
                let named = title.is_some_and(|it| it.size.width > px(100.));
                self.expect(&format!("{name} has a name at {width}"), named);
                list_key(self.handle, cx, "escape");
            }
        }
        self.keys_go_first(cx).await;
        text_size(self.handle, cx, 100);
        crate::runner::prepare_viewport(window, before, cx).await;
    }

    /// The keys in the head of a list and the number beside its name both go in
    /// a small window. At no width between do the keys stay without the number.
    async fn keys_go_first(&mut self, cx: &mut AsyncApp) {
        let window = AnyWindowHandle::from(self.handle);
        let head = ["list-name", "list-count"].map(ElementId::from);
        let mut bare = None;
        for step in 0..=12 {
            let width = 730. + 20. * step as f32;
            crate::runner::prepare_viewport(window, size(px(width), px(470.)), cx).await;
            act(self.handle, cx, Command::Files(files::Command::QuickOpen));
            self.numbered("Quick open", cx).await;
            self.handle
                .update(cx, |app, _, _| {
                    let file = |n| {
                        let path = format!("made-up/{n}.txt");
                        crate::picker::Entry::new(path, "", Command::Commands)
                    };
                    let list = app.picker.as_mut().unwrap();
                    list.entries = (0..80).map(file).collect();
                    list.matches = (0..80).collect();
                    list.total = 10_000;
                })
                .unwrap();
            let [title, count] = drawn_each(self.handle, cx, head.clone());
            let [mode] = buttons(self.handle, cx, ["mode".into()]);
            let mode = mode.unwrap().size.width;
            // The smallest window has no room for the keys.
            let keyed = mode > *bare.get_or_insert(mode) + px(10.);
            let beside = title.zip(count).is_some_and(|(a, b)| b.top() < a.bottom());
            eprintln!("Quick open at {width}: keys {keyed}, number {beside}");
            self.expect(&format!("the keys go first at {width}"), beside || !keyed);
            if step == 12 {
                self.expect("a number has room in a wide window", beside);
            }
            list_key(self.handle, cx, "escape");
        }
    }

    /// Tab from a button of a list closes it, and then goes on from the start
    /// or the end of the window, never to what the list covered.
    fn tab(&mut self, name: &str, cx: &mut AsyncApp) {
        let window = AnyWindowHandle::from(self.handle);
        let away = |cx: &mut AsyncApp, first: bool| {
            window
                .update(cx, |_, w, cx| {
                    if first {
                        w.blur(cx);
                    }
                    w.focus_next(cx);
                    w.focused(cx)
                })
                .unwrap()
        };
        let before = self.focused(cx);
        // The last button of the window goes away with the list. Then the page
        // gives the keyboard to its search, if it has one.
        let own = self
            .handle
            .read_with(cx, |app, cx| {
                let settings = app.settings_page()?;
                Some(settings.search.view.focus_handle(cx))
            })
            .unwrap()
            .or(before.clone());
        let first = away(cx, true);
        AnyWindowHandle::from(self.handle)
            .update(cx, |_, w, cx| w.focus(before.as_ref().unwrap(), cx))
            .unwrap();
        draw(self.handle, cx);
        for (key, wanted) in [("tab", first), ("shift-tab", own)] {
            act(self.handle, cx, Command::Commands);
            draw(self.handle, cx);
            away(cx, false);
            draw(self.handle, cx);
            list_key(self.handle, cx, key);
            draw(self.handle, cx);
            assert!(!self.list(cx), "{key} left the list open");
            let now = self.focused(cx);
            let what = format!("{name}: {key} from a button of a list");
            self.expect(&what, now.is_some() && now == wanted);
        }
    }
}

pub(super) fn text_size(handle: WindowHandle<Axio>, cx: &mut AsyncApp, percent: u64) {
    handle
        .update(cx, |app, _, _| {
            app.set_text_size(TextSize::read(percent).unwrap())
        })
        .unwrap();
    draw(handle, cx);
}

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> Vec<String> {
    let section = |name| Command::Settings(settings::Command::Section(name));
    let window = AnyWindowHandle::from(handle);
    let whole = window.update(cx, |_, w, _| w.viewport_size()).unwrap();
    text_size(handle, cx, 150);
    act(handle, cx, Command::Settings(settings::Command::Open));
    act(handle, cx, section("Look"));
    // Low enough for something to scroll. A tall window shows every row.
    for height in [whole.height, px(560.)] {
        crate::runner::prepare_viewport(window, size(whole.width, height), cx).await;
        draw(handle, cx);
        draw(handle, cx);
        handle
            .read_with(cx, |app, _| {
                let scroll = &app.page.as_ref().unwrap().list.scroll;
                let (view, more) = (scroll.bounds().size.height, scroll.max_offset().y);
                eprintln!("Look at {height:?}: {view:?} in sight, {more:?} to scroll");
            })
            .unwrap();
    }
    let row = |name: &str| ElementId::from(format!("setting-{name}"));
    let mut page = Page {
        handle,
        parts: [
            SECTION.into(),
            row("Wrap editor lines"),
            row("Reset window layout"),
        ],
        wrong: Vec::new(),
    };
    for _ in 0..3 {
        list_key(handle, cx, "down");
    }
    // Somebody can scroll on from the row that has the keyboard.
    handle
        .update(cx, |app, _, _| {
            let scroll = &app.page.as_ref().unwrap().list.scroll;
            assert!(scroll.max_offset().y > px(30.), "nothing to scroll");
            scroll.set_offset(point(px(0.), px(-30.)));
        })
        .unwrap();
    page.commands("Settings", cx);
    page.search("Settings", cx);

    list_key(handle, cx, hint("cmd-f", "ctrl-f"));
    handle
        .update(cx, |app, _, cx| {
            let search = &app.settings_page().unwrap().search;
            search.set("sidebar", settings::SEARCH, 7, "", cx);
        })
        .unwrap();
    draw(handle, cx);
    page.parts = [
        SECTION.into(),
        row("Reset window layout"),
        row("Widen sidebar"),
    ];
    list_key(handle, cx, "down");
    page.commands("Settings with a search", cx);
    page.tab("Settings", cx);

    // The same click does something once no list is open.
    let first = drawn(handle, cx, &SECTION.into()).unwrap();
    click(
        handle,
        cx,
        point(first.left() + px(2.), first.center().y),
        1,
    );
    let now = page.kept(cx).section;
    page.expect("A click on the section", now == Some("Notifications"));
    text_size(handle, cx, 100);
    act(handle, cx, Command::Close);
    crate::runner::prepare_viewport(window, whole, cx).await;

    let turn = Turn::new(handle, "review", cx);
    act(handle, cx, Command::Activity(activity::Command::List));
    draw(handle, cx);
    let id = handle
        .read_with(cx, |app, _| {
            format!("activity-{}-{}", app.index, app.project().selected)
        })
        .unwrap();
    page.parts = [id.clone().into(), id.into(), "nothing".into()];
    page.commands("Activity", cx);
    page.tab("Activity", cx);
    act(handle, cx, Command::Close);
    turn.leave(handle, cx);
    page.without_a_project(cx);
    page.narrow(cx).await;
    page.wrong
}
