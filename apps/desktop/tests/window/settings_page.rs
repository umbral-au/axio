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
