use super::interaction::draw;
use super::{AsyncApp, Axio, Command, WindowHandle, list_key};
use crate::{activity, settings, tables::labels::label, voice, worktrees};

pub(super) fn check_links(app: &Axio) {
    let entries = &app.picker.as_ref().unwrap().entries;
    let sections = app.setting_sections();
    let mut seen = std::collections::HashSet::new();
    for section in &sections {
        for row in &section.rows {
            assert!(seen.insert(row.id()), "duplicate setting {}", row.label);
            let links = entries.iter().filter(|e| {
                e.label == row.label && matches!(
                    &e.command, Command::Settings(settings::Command::Visit(name)) if name == &row.label
                )
            });
            assert_eq!(links.count(), 1, "Commands link for {}", row.label);
            let found = sections
                .iter()
                .flat_map(|s| s.results("", &row.label))
                .filter(|r| r.label == row.label);
            assert_eq!(found.count(), 1, "search for {}", row.label);
            assert!(!row.value.is_empty() && !row.note.is_empty());
            for part in [row.label.as_str(), &row.value, row.note] {
                assert!(row.spoken().contains(part));
            }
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
            out.push(format!("{} ({value}) = {}", row.label, label(&row.command)));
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
    draw(handle, cx);
    for _ in 0..2 {
        list_key(handle, cx, "q");
    }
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
