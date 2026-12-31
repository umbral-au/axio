use super::interaction::draw;
use super::{AsyncApp, Axio, Command, WindowHandle, list_key};
use crate::settings::Form;
use crate::{activity, chats, prompt, settings, tables::labels::label, voice, worktrees};

pub(super) fn check_links(app: &Axio) {
    let entries = &app.picker.as_ref().unwrap().entries;
    let sections = app.setting_sections();
    let mut seen = std::collections::HashSet::new();
    let mut actions = std::collections::HashSet::new();
    for entry in entries {
        let command = match &entry.command {
            Command::Settings(settings::Command::Visit(name)) => {
                &sections
                    .iter()
                    .flat_map(|section| &section.rows)
                    .find(|row| &row.label == name)
                    .expect("a visit has a matching setting")
                    .command
            }
            cmd => cmd,
        };
        let target = match command {
            Command::Settings(settings::Command::ApiKey(provider)) => provider.id.to_owned(),
            Command::Terminal(crate::terminal::Command::Select(id)) => id.to_string(),
            Command::Terminal(crate::terminal::Command::Split(_, id)) => format!("{id:?}"),
            _ => String::new(),
        };
        assert!(
            actions.insert((label(command), target)),
            "duplicate command {}",
            entry.label
        );
    }
    for section in &sections {
        for row in &section.rows {
            assert!(seen.insert(row.id()), "duplicate setting {}", row.label);
            let links = entries.iter().filter(|e| {
                match row.command {
                    Command::Sidebar | Command::Wider | Command::Narrower |
                    Command::ResetLayout | Command::DefaultText | Command::LargerText | Command::SmallerText |
                    // These have an entry of their own in Commands.
                    Command::Files(crate::files::Command::ToggleWrap) => {
                        label(&e.command) == label(&row.command)
                            || matches!(&e.command, Command::Settings(settings::Command::Visit(name)) if name == &row.label)
                    }
                    Command::Shortcuts |
                    Command::Worktrees(worktrees::Command::SetUp) |
                    Command::Chats(chats::Command::ChatOrganization) |
                    Command::Prompt(
                        prompt::Command::DraftRecovery | prompt::Command::FollowUpRecovery
                    ) =>
                        label(&e.command) == label(&row.command),
                    _ => matches!(
                        &e.command, Command::Settings(settings::Command::Visit(name)) if name == &row.label
                    ),
                }
            });
            let offered = match row.command {
                Command::DefaultText => app.text_size.percent() != 100,
                Command::ResetLayout => row.value != "Default",
                Command::Chats(chats::Command::ChatOrganization) => {
                    !app.project().history.loading && row.value != "None saved"
                }
                Command::LargerText | Command::SmallerText => row.enabled,
                _ => true,
            };
            assert_eq!(
                links.count(),
                usize::from(offered),
                "Commands link for {}",
                row.label
            );
            let found = sections
                .iter()
                .flat_map(|s| s.results("", &row.label))
                .filter(|r| r.label == row.label);
            assert_eq!(found.count(), 1, "search for {}", row.label);
            assert!(!row.value.is_empty() && !row.note.is_empty());
            for part in [row.title(), &row.value, row.note] {
                assert!(row.spoken().contains(part));
            }
            // A row looks like what its press does, and its name says it too.
            assert_eq!(
                row.on.is_some(),
                row.form() == Form::Switch,
                "{}",
                row.label
            );
            let leads = row.label.ends_with('…') || row.label.starts_with("Resume ");
            assert_eq!(leads, row.form() == Form::Door, "{}", row.label);
        }
    }
}

pub(super) fn rows(app: &Axio) -> Vec<String> {
    let mut out = Vec::new();
    for section in app.setting_sections() {
        out.push(format!("[{}]", section.title));
        for row in section.rows {
            let value = match row.command {
                Command::Voice(voice::Command::Model)
                | Command::Activity(activity::Command::Notify(_))
                | Command::Worktrees(worktrees::Command::SetUp) => "…",
                _ => &row.value,
            };
            let form = match row.form() {
                Form::Switch => ", switch",
                Form::Value => "",
                Form::Door => ", opens",
            };
            out.push(format!(
                "{} ({value}) = {}{form}",
                row.label,
                label(&row.command)
            ));
        }
    }
    out
}

pub(super) fn describe(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> String {
    draw(handle, cx);
    let mut out = handle
        .update(cx, |app, w, cx| {
            let state = app.settings_page().unwrap();
            let search = state.search.focused(w, cx);
            let field = state.search.raw.borrow();
            let title = app.page.as_ref().unwrap().page.title();
            let count = app
                .setting_sections()
                .iter()
                .map(|s| s.results(state.section, "").len())
                .sum::<usize>();
            assert!(field.field());
            format!(
                "page: {title} / {}\nkeyboard: {}\nfield: {}, one line\ncount: {count}\n",
                state.section,
                if search { "Search" } else { "Results" },
                field.name
            )
        })
        .unwrap();
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Settings(settings::Command::Open), w, cx)
        })
        .unwrap();
    // The Mac's own text view draws the word itself.
    let word = |cx: &mut AsyncApp| crate::runner::drawn(handle, cx, &"Search settings".into());
    if cfg!(not(axio_appkit)) {
        let (word, field) = (
            word(cx),
            crate::runner::drawn(handle, cx, &"settings-search".into()),
        );
        let starts = field.unwrap().left() + gpui::px(crate::editor::TEXT_LEFT);
        assert_eq!(word.expect("an empty search says nothing").left(), starts);
    }
    for _ in 0..2 {
        list_key(handle, cx, "q");
    }
    assert!(word(cx).is_none(), "the word stands beside what was typed");
    handle
        .read_with(cx, |app, _| {
            let state = app.settings_page().unwrap();
            let query = state.search.text();
            assert_eq!(query, "qq");
            let count = app
                .setting_sections()
                .iter()
                .map(|s| s.results(state.section, &query).len())
                .sum::<usize>();
            out += &format!("qq: {count}\n");
        })
        .unwrap();
    let empty = "No settings found. Try a shorter search or clear the field.";
    assert!(crate::runner::drawn(handle, cx, &empty.into()).is_some());
    list_key(handle, cx, "enter");
    handle
        .update(cx, |app, w, cx| {
            assert!(app.settings_page().unwrap().search.focused(w, cx));
        })
        .unwrap();
    out
}

pub(super) fn search(handle: WindowHandle<Axio>, cx: &mut AsyncApp, query: &str) {
    list_key(handle, cx, crate::keys::hint("cmd-f", "ctrl-f"));
    handle
        .update(cx, |app, w, cx| {
            let state = app.settings_page().unwrap();
            assert!(state.search.focused(w, cx));
            state
                .search
                .set(query, (15, "Search settings"), query.len(), "", cx);
        })
        .unwrap();
    draw(handle, cx);
    list_key(handle, cx, "down");
    draw(handle, cx);
    handle
        .update(cx, |app, w, cx| {
            assert!(
                app.page
                    .as_ref()
                    .unwrap()
                    .list
                    .focused_index(w, cx)
                    .is_some()
            );
            value(app, query);
        })
        .unwrap();
}

pub(super) fn value(app: &Axio, query: &str) -> String {
    assert!(app.settings_open());
    let state = app.settings_page().unwrap();
    assert_eq!(state.search.text(), query);
    let sections = app.setting_sections();
    let rows: Vec<_> = sections
        .iter()
        .flat_map(|s| s.results(state.section, query))
        .collect();
    assert_eq!(rows.len(), 1, "{query}");
    rows[0].value.clone()
}

pub(super) fn round_trip(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let saved = handle
        .update(cx, |app, _, _| {
            let parts = (0..70)
                .map(|i| crate::saved::Part::Reply(format!("Tide {i}")))
                .collect();
            let saved = app.project_mut().chat_mut().transcript.replace(parts);
            app.sync_transcript();
            app.transcript.start();
            saved
        })
        .unwrap();
    draw(handle, cx);
    let before = handle
        .update(cx, |app, w, cx| {
            assert!(app.editor.focused(w, cx));
            let mut text = app.transcript.raw.borrow_mut();
            assert!(text.text.contains("Tide 69"));
            text.scroll = 5;
            (
                app.index,
                app.project().selected,
                app.editor.cursor(),
                text.scroll,
                text.range(),
            )
        })
        .unwrap();
    list_key(handle, cx, crate::keys::hint("cmd-,", "ctrl-,"));
    draw(handle, cx);
    handle
        .update(cx, |app, w, cx| {
            assert!(app.settings_open() && app.settings_page().unwrap().search.focused(w, cx));
            assert!(!app.shows_chat(w));
        })
        .unwrap();
    search(handle, cx, "Wrap editor");
    list_key(handle, cx, "escape");
    draw(handle, cx);
    handle
        .update(cx, |app, w, cx| {
            assert!(app.editor.focused(w, cx) && !app.covered());
            let text = app.transcript.raw.borrow();
            assert_eq!(
                (
                    app.index,
                    app.project().selected,
                    app.editor.cursor(),
                    text.scroll,
                    text.range()
                ),
                before
            );
            drop(text);
            app.project_mut().chat_mut().transcript = saved;
            app.sync_transcript();
        })
        .unwrap();
}

// Commands over a changed Settings page must keep the focused file,
// even when a different file is open.
pub(super) fn selected_file(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    use crate::keys::hint;
    handle
        .update(cx, |app, _, cx| {
            app.file_browser.focus_row("file-note-0.txt");
            cx.notify();
        })
        .unwrap();
    draw(handle, cx);
    let old_size = handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.focused_row(w, cx), Some(("note-0.txt".into(), false)));
            assert_ne!(app.project().active.as_deref(), Some("note-0.txt"));
            app.text_size
        })
        .unwrap();
    list_key(handle, cx, hint("cmd-,", "ctrl-,"));
    list_key(handle, cx, hint("cmd-=", "ctrl-="));
    list_key(handle, cx, hint("cmd-shift-p", "ctrl-shift-p"));
    handle
        .update(cx, |app, w, cx| {
            assert_ne!(old_size, app.text_size);
            assert_eq!(app.focused_row(w, cx), Some(("note-0.txt".into(), false)));
            let query = "Rename or move file";
            app.field
                .set(query, (8, "Search commands"), query.len(), "", cx);
            app.update_picker(0, w, cx);
            assert!(matches!(
                app.picker.as_ref().unwrap().choice(),
                Some(Command::Files(crate::files::Command::Move))
            ));
        })
        .unwrap();
    list_key(handle, cx, "enter");
    handle
        .read_with(cx, |app, _| assert_eq!(app.field.text(), "note-0.txt"))
        .unwrap();
    list_key(handle, cx, "escape");
    list_key(handle, cx, hint("cmd--", "ctrl--"));
    handle
        .read_with(cx, |app, _| assert_eq!(app.text_size, old_size))
        .unwrap();
}

// The buttons of the sections are not in the frame while a list is over them.
pub(super) fn from_a_section(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    list_key(handle, cx, crate::keys::hint("cmd-,", "ctrl-,"));
    handle
        .update(cx, |app, w, cx| {
            let sections = &app.settings_page().unwrap().sections;
            w.focus(&sections.focus, cx);
        })
        .unwrap();
    draw(handle, cx);
    list_key(handle, cx, "down");
    let here = |cx: &mut AsyncApp| {
        let state = |app: &mut Axio, w: &mut gpui::Window, cx: &mut gpui::Context<Axio>| {
            let state = app.settings_page().unwrap();
            (state.section, state.sections.focused_index(w, cx))
        };
        handle.update(cx, state).unwrap()
    };
    let before = here(cx);
    assert!(before.1.is_some_and(|at| at > 0), "{before:?}");
    list_key(handle, cx, crate::keys::hint("cmd-shift-p", "ctrl-shift-p"));
    list_key(handle, cx, "escape");
    assert_eq!(here(cx), before, "Commands lost the section's button");
    list_key(handle, cx, "enter");
    assert_ne!(here(cx).0, before.0, "Return chose no section");
    list_key(handle, cx, "escape");
}

pub(super) fn from_commands(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    list_key(handle, cx, crate::keys::hint("cmd-shift-p", "ctrl-shift-p"));
    let before = handle
        .update(cx, |app, w, cx| {
            let query = "Signal background reviews and replies";
            app.field
                .set(query, (8, "Search commands"), query.len(), "", cx);
            app.update_picker(0, w, cx);
            app.quiet
        })
        .unwrap();
    let enter = gpui::Keystroke::parse("enter").unwrap();
    crate::runner::as_a_person("enter");
    gpui::AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| {
            w.dispatch_keystroke(enter, cx);
        })
        .unwrap();
    draw(handle, cx);
    // The key repeats on the new row with no is_held flag on X11.
    list_key(handle, cx, "enter");
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.settings_page().unwrap().section, "Notifications");
            assert_eq!(app.quiet, before, "the same Return changed notifications");
            let list = &app.page.as_ref().unwrap().list;
            assert!(list.focused_index(w, cx).is_some());
            assert_eq!(
                list.button(),
                Some("setting-Signal background reviews and replies".into())
            );
        })
        .unwrap();
    list_key(handle, cx, "escape");
    let before = handle
        .update(cx, |app, w, cx| {
            app.act(Command::Files(crate::files::Command::Focus), w, cx);
            app.unwrapped
        })
        .unwrap();
    for (query, unwrapped) in [
        ("Toggle line wrapping", !before),
        ("Wrap editor lines", before),
    ] {
        list_key(handle, cx, crate::keys::hint("cmd-shift-p", "ctrl-shift-p"));
        handle
            .update(cx, |app, w, cx| {
                app.field
                    .set(query, (8, "Search commands"), query.len(), "", cx);
                app.update_picker(0, w, cx);
            })
            .unwrap();
        list_key(handle, cx, "enter");
        handle
            .update(cx, |app, w, cx| {
                assert!(!app.covered(), "it led to its setting");
                assert_eq!(app.unwrapped, unwrapped);
                assert!(app.document.focused(w, cx));
            })
            .unwrap();
    }
    list_key(handle, cx, crate::keys::hint("cmd-l", "ctrl-l"));
    handle
        .update(cx, |app, w, cx| assert!(app.editor.focused(w, cx)))
        .unwrap();
}

// The second of two quick presses was meant for what the first one left: the
// search, or whatever was there before a list opened in the same place.
pub(super) async fn second_presses(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let pause = async |cx: &mut AsyncApp, time| cx.background_executor().timer(time).await;
    let short = std::time::Duration::from_millis(125);
    let quiet = |cx: &mut AsyncApp| handle.read_with(cx, |app, _| app.quiet).unwrap();
    let mut slips = Vec::new();
    for from in ["the search", "Commands"] {
        let commands = from == "Commands";
        let open = if commands {
            crate::keys::hint("cmd-shift-p", "ctrl-shift-p")
        } else {
            crate::keys::hint("cmd-,", "ctrl-,")
        };
        list_key(handle, cx, open);
        handle
            .update(cx, |app, w, cx| {
                let query = "Signal background reviews and replies";
                if commands {
                    app.field
                        .set(query, (8, "Search commands"), query.len(), "", cx);
                    app.update_picker(0, w, cx);
                } else {
                    let search = &app.settings_page().unwrap().search;
                    search.set(query, (15, "Search settings"), query.len(), "", cx);
                }
            })
            .unwrap();
        draw(handle, cx);
        let before = quiet(cx);
        list_key(handle, cx, "enter");
        draw(handle, cx);
        pause(cx, short).await;
        list_key(handle, cx, "enter");
        if quiet(cx) != before {
            slips.push(format!("Return twice in {from} changed the setting"));
        } else {
            pause(cx, crate::question::READ).await;
            list_key(handle, cx, "enter");
            assert_ne!(quiet(cx), before, "a later Return did nothing");
        }
        pause(cx, short).await;
        list_key(handle, cx, "enter");
        assert_eq!(quiet(cx), before);
        list_key(handle, cx, "escape");
    }
    let wraps = |cx: &mut AsyncApp| !handle.read_with(cx, |app, _| app.unwrapped).unwrap();
    // A list or a question over a setting gives the keyboard back to it.
    list_key(handle, cx, crate::keys::hint("cmd-,", "ctrl-,"));
    for over in ["Commands", "a question"] {
        search(handle, cx, "Wrap editor");
        let before = wraps(cx);
        if over == "Commands" {
            list_key(handle, cx, crate::keys::hint("cmd-shift-p", "ctrl-shift-p"));
        }
        let asked = handle
            .update(cx, |app, w, cx| {
                let query = "Actual size";
                if over == "Commands" {
                    app.field
                        .set(query, (8, "Search commands"), query.len(), "", cx);
                    app.update_picker(0, w, cx);
                    assert!(matches!(
                        app.picker.as_ref().unwrap().choice(),
                        Some(Command::DefaultText)
                    ));
                    return None;
                }
                let answers = vec![("Go", ())];
                Some(crate::decision::ask("High tide?", "", answers, w, cx))
            })
            .unwrap();
        draw(handle, cx);
        list_key(handle, cx, "enter");
        drop(asked);
        draw(handle, cx);
        handle
            .update(cx, |app, w, cx| {
                assert!(app.settings_open() && !app.decision_pending(w));
                let list = &app.page.as_ref().unwrap().list;
                assert!(list.focused_index(w, cx).is_some());
            })
            .unwrap();
        pause(cx, short).await;
        list_key(handle, cx, "enter");
        if wraps(cx) != before {
            slips.push(format!("Return twice in {over} changed the setting below"));
        } else {
            pause(cx, crate::question::READ).await;
            list_key(handle, cx, "enter");
            assert_ne!(wraps(cx), before, "a later Return did nothing");
        }
        pause(cx, short).await;
        list_key(handle, cx, "enter");
        assert_eq!(wraps(cx), before);
    }
    list_key(handle, cx, "escape");
    list_key(handle, cx, crate::keys::hint("cmd-shift-p", "ctrl-shift-p"));
    let (id, shown) = handle
        .update(cx, |app, w, cx| {
            let query = "Toggle sidebar";
            app.field
                .set(query, (8, "Search commands"), query.len(), "", cx);
            app.update_picker(0, w, cx);
            let picker = app.picker.as_ref().unwrap();
            let id = gpui::ElementId::from(("pick", picker.matches[picker.selected]));
            (id, app.layout.sidebar)
        })
        .unwrap();
    super::other_agents::press_again(handle, cx, id.clone());
    let sidebar = |cx: &mut AsyncApp| handle.read_with(cx, |app, _| app.layout.sidebar).unwrap();
    if sidebar(cx) != shown {
        slips.push("The second click of a double click chose from the list under it".into());
    } else {
        crate::runner::press(handle, cx, id);
        assert_ne!(sidebar(cx), shown, "a click of its own did nothing");
    }
    handle
        .update(cx, |app, _, cx| {
            app.layout.sidebar = shown;
            cx.notify();
        })
        .unwrap();
    draw(handle, cx);
    assert!(slips.is_empty(), "{slips:#?}");
}

// A key that went down somewhere else changes no setting, however late it comes
// up, and moves nobody out of the search.
pub(super) async fn held_from_elsewhere(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    use crate::runner::{down, up};
    let act = |cx: &mut AsyncApp, command| {
        handle
            .update(cx, |app, w, cx| {
                app.act(command, w, cx);
                cx.notify();
            })
            .unwrap();
        draw(handle, cx);
    };
    let pause = async |cx: &mut AsyncApp, ms| {
        let time = std::time::Duration::from_millis(ms);
        cx.background_executor().timer(time).await;
    };
    let on_the_row = |cx: &mut AsyncApp| {
        handle
            .update(cx, |app, w, cx| {
                assert!(app.settings_open() && !app.decision_pending(w));
                let list = &app.page.as_ref().unwrap().list;
                assert!(list.focused_index(w, cx).is_some());
            })
            .unwrap();
    };
    let x11 = cx.update(|cx| cx.compositor_name()) == "X11";
    for from in ["Commands", "a question", "Activity"] {
        let label = if from == "Commands" {
            "Signal background reviews and replies"
        } else {
            "Wrap editor lines"
        };
        let visit = || Command::Settings(settings::Command::Visit(label.into()));
        let enabled = |cx: &mut AsyncApp| {
            handle
                .read_with(cx, |app, _| {
                    if from == "Commands" {
                        !app.quiet
                    } else {
                        !app.unwrapped
                    }
                })
                .unwrap()
        };
        for key in ["enter", "space"] {
            for marked in [true, false] {
                // Only X11 doesn't mark the repeats.
                if !marked && !x11 {
                    continue;
                }
                let before = enabled(cx);
                let mut asked = None;
                match from {
                    "Commands" => {
                        act(cx, Command::Commands);
                        handle
                            .update(cx, |app, w, cx| {
                                app.field
                                    .set(label, (8, "Search commands"), label.len(), "", cx);
                                app.update_picker(0, w, cx);
                            })
                            .unwrap();
                    }
                    "Activity" => act(cx, Command::Activity(activity::Command::List)),
                    _ => {
                        act(cx, visit());
                        let ask =
                            |_: &mut Axio, w: &mut gpui::Window, cx: &mut gpui::Context<Axio>| {
                                let answers = vec![("Go", ())];
                                crate::decision::ask("High tide?", "", answers, w, cx)
                            };
                        asked = Some(handle.update(cx, ask).unwrap());
                    }
                }
                draw(handle, cx);
                down(handle, cx, key, false);
                draw(handle, cx);
                match from {
                    "a question" => list_key(handle, cx, "escape"),
                    // Return has chosen the row itself.
                    "Commands" if key == "enter" => (),
                    _ => act(cx, visit()),
                }
                drop(asked);
                draw(handle, cx);
                on_the_row(cx);
                // So only when it went down tells.
                pause(cx, 750).await;
                for _ in 0..3 {
                    down(handle, cx, key, marked);
                    draw(handle, cx);
                }
                up(handle, cx, key);
                draw(handle, cx);
                let what = format!("{key} from {from}, marked {marked}");
                assert_eq!(enabled(cx), before, "a held {what} changed it");
                on_the_row(cx);
                for wanted in [!before, before] {
                    pause(cx, 150).await;
                    list_key(handle, cx, key);
                    draw(handle, cx);
                    assert_eq!(enabled(cx), wanted, "the next was lost after {what}");
                }
                list_key(handle, cx, "escape");
            }
        }
    }
    // The Return that opened the page stays in the search.
    for marked in [true, false] {
        if !marked && !x11 {
            continue;
        }
        act(cx, Command::Commands);
        handle
            .update(cx, |app, w, cx| {
                let query = "Settings…";
                app.field
                    .set(query, (8, "Search commands"), query.len(), "", cx);
                app.update_picker(0, w, cx);
            })
            .unwrap();
        draw(handle, cx);
        down(handle, cx, "enter", false);
        draw(handle, cx);
        let searches = |cx: &mut AsyncApp| {
            handle
                .update(cx, |app, w, cx| {
                    assert!(app.settings_open());
                    app.settings_page().unwrap().search.focused(w, cx)
                })
                .unwrap()
        };
        assert!(searches(cx));
        for _ in 0..3 {
            down(handle, cx, "enter", marked);
            draw(handle, cx);
            assert!(searches(cx), "a held Return left it, marked {marked}");
        }
        up(handle, cx, "enter");
        list_key(handle, cx, "enter");
        draw(handle, cx);
        assert!(!searches(cx), "the next Return was lost");
        list_key(handle, cx, "escape");
    }
}

// The click that brings the window to the front was meant for the window. Not
// every system marks it, and a press can come in before the window is told.
pub(super) async fn from_another_app(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    use super::interaction::{FRONT, hold};
    use gpui::{MouseDownEvent, MouseUpEvent, PlatformInput};
    let id = "setting-Wrap editor lines";
    let query = "Wrap editor";
    list_key(handle, cx, crate::keys::hint("cmd-,", "ctrl-,"));
    search(handle, cx, query);
    let shown = |cx: &mut AsyncApp| handle.read_with(cx, |app, _| value(app, query)).unwrap();
    let send = |cx: &mut AsyncApp, event| {
        gpui::AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
    };
    let before = shown(cx);
    let mut slips = Vec::new();
    for marked in [true, false] {
        let position = crate::runner::drawn(handle, cx, &id.into())
            .unwrap()
            .center();
        FRONT.set(marked);
        let down = MouseDownEvent {
            position,
            click_count: 1,
            first_mouse: marked,
            ..Default::default()
        };
        send(cx, PlatformInput::MouseDown(down));
        FRONT.set(true);
        draw(handle, cx);
        let up = MouseUpEvent {
            position,
            click_count: 1,
            ..Default::default()
        };
        send(cx, PlatformInput::MouseUp(up));
        draw(handle, cx);
        if shown(cx) != before {
            slips.push(format!("The click to the front counted, marked {marked}"));
            crate::runner::press(handle, cx, id);
        }
    }
    // Nor was a key that was down there already. X11 marks no repeats.
    let pause = async |cx: &mut AsyncApp, time| cx.background_executor().timer(time).await;
    let short = std::time::Duration::from_millis(125);
    for (key, after) in [("enter", short), ("space", crate::question::READ)] {
        pause(cx, crate::question::READ).await;
        handle
            .update(cx, |app, w, cx| app.switched_window(w, cx))
            .unwrap();
        pause(cx, after).await;
        hold(handle, cx, key, 0);
        draw(handle, cx);
        if shown(cx) != before {
            slips.push(format!("{key} from another window counted after {after:?}"));
        } else {
            pause(cx, crate::question::READ).await;
            hold(handle, cx, key, 0);
            draw(handle, cx);
            assert_ne!(shown(cx), before, "{key} did nothing later either");
        }
        pause(cx, short).await;
        hold(handle, cx, key, 0);
        draw(handle, cx);
        assert_eq!(shown(cx), before);
        search(handle, cx, query);
    }
    assert!(slips.is_empty(), "{slips:#?}");
    crate::runner::press(handle, cx, id);
    assert_ne!(shown(cx), before, "the next click did nothing");
    crate::runner::press(handle, cx, id);
    assert_eq!(shown(cx), before);
    list_key(handle, cx, "escape");
}

pub(super) fn double_click(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let id = "setting-Wrap editor lines";
    let query = "Wrap editor";
    search(handle, cx, query);
    crate::runner::press(handle, cx, id);
    super::other_agents::press_again(handle, cx, id.into());
    handle
        .read_with(cx, |app, _| assert_eq!(value(app, query), "Off"))
        .unwrap();
    crate::runner::press(handle, cx, id);
    handle
        .read_with(cx, |app, _| assert_eq!(value(app, query), "On"))
        .unwrap();

    // Repeated width adjustments are intentional and don't switch rows.
    let initial = handle
        .update(cx, |app, _, _| {
            let before = (app.layout.sidebar, app.layout.sidebar_width);
            app.layout.sidebar_width = gpui::px(198.);
            before
        })
        .unwrap();
    search(handle, cx, "Widen sidebar");
    let id = "setting-Widen sidebar";
    crate::runner::press(handle, cx, id);
    super::other_agents::press_again(handle, cx, id.into());
    handle
        .update(cx, |app, w, _| {
            let twice = crate::ui::sidebar_width(gpui::px(246.), w.viewport_size().width);
            assert_eq!(app.layout.sidebar_width, twice);
            (app.layout.sidebar, app.layout.sidebar_width) = initial;
        })
        .unwrap();
}

/// One row for a value, with a button for each step and one for the way back.
pub(super) async fn values(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    use super::interaction::click;
    use crate::runner::{drawn, press};
    let [less, more, back, wrap] = [
        "setting-Smaller text",
        "setting-Larger text",
        "setting-Actual size (100%)",
        "setting-Wrap editor lines",
    ];
    let size = |cx: &AsyncApp| {
        handle
            .read_with(cx, |app, _| app.text_size.percent())
            .unwrap()
    };
    let wraps = |cx: &AsyncApp| !handle.read_with(cx, |app, _| app.unwrapped).unwrap();
    let on = |cx: &mut AsyncApp| {
        handle
            .update(cx, |app, w, cx| {
                let list = &app.page.as_ref().unwrap().list;
                list.focused_index(w, cx)?;
                Some(list.button()?.to_string())
            })
            .unwrap()
    };
    let pause = async |cx: &mut AsyncApp| {
        let read = crate::question::READ;
        cx.background_executor().timer(read).await;
    };
    let (before, text) = (wraps(cx), size(cx));
    super::covered::text_size(handle, cx, 100);
    super::pictures::act(handle, cx, Command::Settings(settings::Command::Open));
    let look = settings::Command::Section("Look");
    super::pictures::act(handle, cx, Command::Settings(look));
    draw(handle, cx);
    assert_eq!(size(cx), 100);
    let there = |cx: &mut AsyncApp, id: &'static str| drawn(handle, cx, &id.into());
    assert!(there(cx, back).is_none(), "a way back to where it is");

    // Several quick clicks, all in the same place, go on to the limit. None gets
    // to a row beside it, not even once the text has grown.
    let place = there(cx, more).unwrap().center();
    for count in 1..=7 {
        click(handle, cx, place, count);
    }
    assert_eq!((size(cx), wraps(cx)), (150, before), "quick clicks on plus");
    assert_eq!(on(cx).as_deref(), Some(more), "the limit took the keyboard");
    pause(cx).await;

    // The way back comes and goes without moving the two others.
    press(handle, cx, back);
    assert_eq!(size(cx), 100);
    assert_eq!(on(cx).as_deref(), Some(less), "after the way back");
    pause(cx).await;
    let sides = |cx: &mut AsyncApp| [less, more].map(|id| there(cx, id).unwrap());
    let at = sides(cx);
    handle
        .update(cx, |app, _, _| {
            app.set_text_size(crate::theme::TextSize::read(110).unwrap())
        })
        .unwrap();
    let way = there(cx, back).unwrap();
    assert!(way.right() < sides(cx)[0].left());
    let (old, new) = (ends(at[1], 100).1, ends(sides(cx)[1], 110).1);
    assert!((old - new).abs() < gpui::px(1.), "{old:?} and {new:?}");
    click(handle, cx, way.center(), 1);
    click(handle, cx, way.center(), 2);
    assert_eq!(
        (size(cx), sides(cx)),
        (100, at),
        "a double click on the way back"
    );
    pause(cx).await;

    // Tab gets to each button, and the arrows go on to the next row.
    list_key(handle, cx, "tab");
    assert_eq!(on(cx).as_deref(), Some(more));
    list_key(handle, cx, "enter");
    assert_eq!(size(cx), 110);
    draw(handle, cx);
    // The way back stands before the two others.
    for id in [less, back] {
        list_key(handle, cx, "shift-tab");
        assert_eq!(on(cx).as_deref(), Some(id));
    }
    pause(cx).await;
    list_key(handle, cx, "enter");
    assert_eq!((size(cx), on(cx).as_deref()), (100, Some(less)));
    list_key(handle, cx, "enter");
    assert_eq!(size(cx), 100, "the second of two quick presses");
    list_key(handle, cx, "down");
    assert_eq!(on(cx).as_deref(), Some(wrap));
    list_key(handle, cx, "up");
    assert_eq!(on(cx).as_deref(), Some(less));

    let mut wrong = quick_clicks(handle, cx).await;
    wrong.extend(left_behind(handle, cx).await);
    wrong.extend(way_back(handle, cx).await);
    wrong.extend(searched(handle, cx).await);
    assert!(wrong.is_empty(), "{wrong:#?}");
    super::covered::text_size(handle, cx, u64::from(text));
    super::pictures::act(handle, cx, Command::Close);
    eprintln!("Values in Settings passed.");
}

/// Both ends of minus or plus. Its sign is in the middle, with an edge of 2 px
/// on each side, and the button is at least 32 px wide at 100 %.
fn ends(sign: gpui::Bounds<gpui::Pixels>, percent: u64) -> (gpui::Pixels, gpui::Pixels) {
    let least = gpui::px(0.32 * percent as f32);
    let half = (sign.size.width + gpui::px(4.)).max(least) / 2.;
    (sign.center().x - half, sign.center().x + half)
}

/// Larger text can move a button away from under the pointer. Quick clicks at
/// one place still go on with the button that the first of them was for.
async fn quick_clicks(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> Vec<String> {
    use super::interaction::click;
    use gpui::{px, size};
    let window = gpui::AnyWindowHandle::from(handle);
    let (before, sidebar, wraps) = handle
        .update(cx, |app, w, _| {
            (w.viewport_size(), app.layout.sidebar, app.unwrapped)
        })
        .unwrap();
    let mut wrong = Vec::new();
    for (width, height) in [(730., 470.), (1024., 720.)] {
        crate::runner::prepare_viewport(window, size(px(width), px(height)), cx).await;
        for beside in [true, false] {
            let steps = [("Larger", 85, 150), ("Smaller", 150, 85)];
            for (name, from, to) in steps {
                handle
                    .update(cx, |app, _, _| app.layout.sidebar = beside)
                    .unwrap();
                super::covered::text_size(handle, cx, from);
                let id = gpui::ElementId::from(format!("setting-{name} text"));
                let first = crate::runner::drawn(handle, cx, &id).unwrap();
                assert!(first.bottom() < px(height), "{first:?} is not on screen");
                let read = crate::question::READ;
                cx.background_executor().timer(read).await;
                for count in 1..=7 {
                    click(handle, cx, first.center(), count);
                }
                let last = crate::runner::drawn(handle, cx, &id).unwrap();
                let (now, kept) = handle
                    .read_with(cx, |app, _| {
                        let section = app.settings_page().unwrap().section;
                        let kept = app.unwrapped == wraps && section == "Look";
                        (u64::from(app.text_size.percent()), kept)
                    })
                    .unwrap();
                let what = format!("{name} text at {width}, sidebar {beside}");
                eprintln!("{what}: {now} %, {first:?}, {last:?}");
                if now != to || !kept {
                    wrong.push(format!("{what} stopped at {now} %"));
                }
                // The end of the line, whatever the size.
                let moved = ends(first, from).1 - ends(last, now).1;
                if name == "Larger" && moved.abs() > px(1.) {
                    wrong.push(format!("{what} left the end of its line"));
                }
            }
        }
    }
    handle
        .update(cx, |app, _, _| app.layout.sidebar = sidebar)
        .unwrap();
    super::covered::text_size(handle, cx, 100);
    crate::runner::prepare_viewport(window, before, cx).await;
    wrong
}

/// Quick clicks go on with a step only while the page is still the same. Minus
/// has left the pointer by then, so it can't take the next one itself.
async fn left_behind(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> Vec<String> {
    use super::interaction::click;
    let now = |cx: &AsyncApp| {
        handle
            .read_with(cx, |app, _| (app.text_size.percent(), app.unwrapped))
            .unwrap()
    };
    let mut wrong = Vec::new();
    for (name, from, clicks, way) in [
        ("Larger", 100, 1, "another search"),
        ("Smaller", 150, 3, "another search"),
        ("Smaller", 150, 3, "another section"),
        ("Smaller", 150, 3, "a list"),
    ] {
        let id = gpui::ElementId::from(format!("setting-{name} text"));
        let look = settings::Command::Section("Look");
        super::pictures::act(handle, cx, Command::Settings(look));
        super::covered::text_size(handle, cx, from);
        let place = crate::runner::drawn(handle, cx, &id).unwrap().center();
        let read = crate::question::READ;
        cx.background_executor().timer(read).await;
        for count in 1..=clicks {
            click(handle, cx, place, count);
        }
        let before = now(cx);
        if name == "Smaller" {
            let at = crate::runner::drawn(handle, cx, &id).unwrap();
            let (left, _) = ends(at, u64::from(before.0));
            assert!(left > place.x, "{at:?} is still under {place:?}");
        }
        match way {
            "another search" => {
                handle
                    .update(cx, |app, w, cx| {
                        app.focus_settings_search(w, cx);
                        let search = &app.settings_page().unwrap().search;
                        search.set("wrap", settings::SEARCH, 4, "", cx);
                    })
                    .unwrap();
                draw(handle, cx);
            }
            "another section" => {
                handle
                    .update(cx, |app, w, cx| {
                        w.focus(&app.settings_page().unwrap().sections.focus, cx)
                    })
                    .unwrap();
                draw(handle, cx);
                list_key(handle, cx, "down");
                list_key(handle, cx, "enter");
            }
            _ => {
                super::pictures::act(handle, cx, Command::Commands);
                list_key(handle, cx, "escape");
            }
        }
        draw(handle, cx);
        let section = handle
            .read_with(cx, |app, _| app.settings_page().unwrap().section)
            .unwrap();
        assert_eq!(section != "Look", way == "another section", "{way}");
        click(handle, cx, place, clicks + 1);
        eprintln!("{name}, then {way}: {before:?}, {:?}", now(cx));
        if u64::from(before.0) == from || now(cx) != before {
            wrong.push(format!("{name} went on after {way}"));
        }
    }
    let look = settings::Command::Section("Look");
    super::pictures::act(handle, cx, Command::Settings(look));
    super::covered::text_size(handle, cx, 100);
    wrong
}

/// The first of three quick clicks on the way back takes that button away, and
/// minus comes under the pointer. The two others were not meant for it.
async fn way_back(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> Vec<String> {
    use super::interaction::click;
    use crate::runner::{buttons, drawn};
    use gpui::{point, px};
    let id = |name: &str| gpui::ElementId::from(format!("setting-{name}"));
    let look = settings::Command::Section("Look");
    super::pictures::act(handle, cx, Command::Settings(look));
    let show = |cx: &mut AsyncApp, sidebar| {
        handle
            .update(cx, |app, _, _| {
                std::mem::replace(&mut app.layout.sidebar, sidebar)
            })
            .unwrap()
    };
    let sidebar = show(cx, false);
    super::covered::text_size(handle, cx, 85);
    let more = drawn(handle, cx, &id("Larger text")).unwrap();
    // Near the middle of its height, where minus is going to be.
    let place = point(ends(more, 85).1 - px(134.), more.center().y);
    let [back] = buttons(handle, cx, [id("Actual size (100%)")]);
    assert!(back.unwrap().contains(&place), "{back:?} and {place:?}");
    let read = crate::question::READ;
    cx.background_executor().timer(read).await;
    let state = |cx: &AsyncApp| {
        let read = |app: &Axio, _: &_| {
            let page = app.settings_page().unwrap();
            (page.section, page.search.text(), app.unwrapped)
        };
        handle.read_with(cx, read).unwrap()
    };
    let before = state(cx);
    let mut sizes = Vec::new();
    for count in 1..=3 {
        click(handle, cx, place, count);
        let size = |app: &Axio, _: &_| app.text_size.percent();
        sizes.push(handle.read_with(cx, size).unwrap());
        if count == 1 {
            let less = drawn(handle, cx, &id("Smaller text")).unwrap().center();
            let under = (less.x - place.x).abs() < px(16.) && (less.y - place.y).abs() < px(15.);
            assert!(under, "minus at {less:?} did not come to {place:?}");
        }
    }
    eprintln!("Three clicks on the way back: {sizes:?}");
    let mut wrong = Vec::new();
    if sizes != [100; 3] || state(cx) != before {
        wrong.push(format!("three clicks on the way back: {sizes:?} %"));
    }
    show(cx, sidebar);
    super::covered::text_size(handle, cx, 100);
    wrong
}

/// A search leads to what was searched for and never to a button beside it.
async fn searched(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> Vec<String> {
    let query = "Actual size";
    handle
        .update(cx, |app, w, cx| {
            app.focus_settings_search(w, cx);
            let search = &app.settings_page().unwrap().search;
            search.set(query, settings::SEARCH, query.len(), "", cx);
        })
        .unwrap();
    draw(handle, cx);
    let pause = async |cx: &mut AsyncApp| {
        let read = crate::question::READ;
        cx.background_executor().timer(read).await;
    };
    let now = |cx: &mut AsyncApp| {
        handle
            .update(cx, |app, w, cx| {
                let search = &app.settings_page().unwrap().search;
                (app.text_size.percent(), search.focused(w, cx))
            })
            .unwrap()
    };
    let mut wrong = Vec::new();
    let mut expect = |what: &str, now: (u8, bool), wanted| {
        eprintln!("{what}: {now:?}");
        if now != wanted {
            wrong.push(format!("{what}: {now:?}"));
        }
    };
    let larger = crate::runner::drawn(handle, cx, &"setting-Larger text".into());
    assert!(larger.is_some(), "the row of the value is not there");
    for key in ["down", "enter"] {
        list_key(handle, cx, key);
        draw(handle, cx);
        expect(&format!("{key} with nothing to do"), now(cx), (100, true));
        pause(cx).await;
        list_key(handle, cx, "enter");
        draw(handle, cx);
        expect("Return after it", now(cx), (100, true));
        super::covered::text_size(handle, cx, 100);
        handle
            .update(cx, |app, w, cx| app.focus_settings_search(w, cx))
            .unwrap();
        draw(handle, cx);
    }
    super::covered::text_size(handle, cx, 110);
    list_key(handle, cx, "down");
    draw(handle, cx);
    expect("The way back that is there", now(cx), (110, false));
    pause(cx).await;
    list_key(handle, cx, "enter");
    draw(handle, cx);
    expect("Return on it", now(cx), (100, true));
    pause(cx).await;
    list_key(handle, cx, "enter");
    draw(handle, cx);
    expect("Return once it is gone", now(cx), (100, true));
    wrong
}

// With local voice the shortcut belongs to the composer. The menu can
// still dispatch the same action while a page has the keyboard.
pub(super) fn send_key_or_menu(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let menu = handle
        .update(cx, |_, w, cx| {
            let menu = w.bindings_for_action(&crate::AskAgent).is_empty();
            if menu {
                w.dispatch_action(Box::new(crate::AskAgent), cx);
            }
            menu
        })
        .unwrap();
    if menu {
        draw(handle, cx);
    } else {
        list_key(handle, cx, crate::keys::hint("cmd-enter", "ctrl-enter"));
    }
}
