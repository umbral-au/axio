//! What the terminal adds to the lists: the field for a tab's name, and its rows
//! in Commands.
use super::*;
use picker::{Entry, List, Rows, list::Fill};
use std::borrow::Cow;

pub fn toggle(visible: bool) -> areas::Row {
    (
        if visible {
            "Hide terminal"
        } else {
            "Show terminal"
        },
        keys::hint("⌘J", "Ctrl+J"),
        crate::Command::Terminal(Command::Toggle),
    )
}

/// The field for the name of this tab.
struct Name(u64);

impl List for Name {
    fn title(&self, _: &Axio) -> Cow<'static, str> {
        "Rename terminal".into()
    }

    fn value_field(&self) -> bool {
        true
    }

    fn returns(&self) -> Option<&'static str> {
        Some("↵  Rename")
    }

    fn field(&self) -> (i32, &'static str) {
        (29, "Terminal name")
    }

    fn count(&self, _: &Rows, _: &Axio) -> Option<Cow<'static, str>> {
        Some("Up to 24 characters · Clear to reset".into())
    }

    fn nothing(&self, _: &Rows, _: &Axio) -> &'static str {
        "Use up to 24 visible characters on one line."
    }

    fn fill(&self) -> Option<Fill> {
        Some(|app, _, _| {
            let typed = app.field.text();
            if let Some((list, rows)) = app.picker.as_mut().and_then(|p| p.shown_mut::<Self>()) {
                list.offer(rows, &typed);
            }
        })
    }

    fn leads_on(&self) -> bool {
        false
    }
}

impl Name {
    fn offer(&self, rows: &mut Rows, query: &str) {
        rows.entries.clear();
        if let Some(name) = terminal_label(query) {
            let title = if name.is_empty() {
                "Restore terminal number"
            } else {
                "Rename terminal"
            };
            rows.entries.push(Entry::new(
                title.to_owned(),
                "This tab only",
                crate::Command::Terminal(Command::SetName(self.0, query.to_owned())),
            ));
        }
        rows.selected = 0;
        rows.total = rows.entries.len();
        rows.matches = (0..rows.total).collect();
    }
}

impl Axio {
    pub(super) fn name_terminal(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(back) = self.leave_list(window, cx) else {
            return;
        };
        let name = self
            .work()
            .terminals
            .label(id)
            .unwrap_or_default()
            .to_owned();
        self.show_list(Name(id), &name, back, window, cx);
    }

    /// Whether the field for the name of this tab is open.
    pub(crate) fn names_terminal(&self, id: u64) -> bool {
        let list = self.picker.as_ref().and_then(|p| p.shown::<Name>());
        list.is_some_and(|(list, _)| list.0 == id)
    }

    /// The rows in Commands that depend on the tabs.
    pub(crate) fn terminal_rows(&self) -> Vec<Entry> {
        let mut rows = Vec::new();
        let tabs = &self.work().terminals;
        if self.index != 0 && !tabs.full() {
            rows.push(Entry::new(
                "New terminal".into(),
                "",
                crate::Command::Terminal(Command::New(self.index, tabs.current())),
            ));
        }
        if let Some(current) = tabs.current() {
            rows.push(Entry::new(
                "Rename terminal…".into(),
                "",
                crate::Command::Terminal(Command::Rename(current)),
            ));
            if let Some(partner) = tabs.partner() {
                rows.push(Entry::new(
                    "Unsplit terminal".into(),
                    "Keep both tabs",
                    crate::Command::Terminal(Command::Single(current, partner)),
                ));
                rows.push(Entry::new(
                    "Focus other terminal pane".into(),
                    "",
                    crate::Command::Terminal(Command::Select(partner)),
                ));
            } else if !tabs.full() {
                rows.push(Entry::new(
                    "Split terminal".into(),
                    "Start another shell",
                    crate::Command::Terminal(Command::Split(current, None)),
                ));
            }
        }
        for (n, id, running) in tabs.list() {
            let name = tabs
                .label(id)
                .map_or_else(|| n.to_string(), |label| format!("{n} · {label}"));
            if let Some(current) = tabs.current()
                && current != id
                && tabs.pair().is_none()
            {
                rows.push(Entry::new(
                    format!("Show terminal {name} beside current"),
                    "Split view",
                    crate::Command::Terminal(Command::Split(current, Some(id))),
                ));
            }
            let hint = if running {
                tabs.shell_name(id)
            } else {
                "Exited"
            };
            rows.push(Entry::new(
                format!("Switch to terminal {name}"),
                hint,
                crate::Command::Terminal(Command::Select(id)),
            ));
            if tabs.current() == Some(id) {
                rows.push(Entry::new(
                    format!("Close terminal {name}…"),
                    hint,
                    crate::Command::Terminal(Command::Close(id)),
                ));
            }
        }
        rows
    }
}
