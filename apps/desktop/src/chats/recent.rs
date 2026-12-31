//! The list of the projects that Axio remembers.
use crate::*;
use picker::{Entry, List, Look, Rows};
use std::borrow::Cow;

struct Recent;

impl List for Recent {
    fn title(&self, _: &Axio) -> Cow<'static, str> {
        "Recent projects".into()
    }

    fn field(&self) -> (i32, &'static str) {
        (37, "Search recent projects")
    }

    fn nothing(&self, rows: &Rows, _: &Axio) -> &'static str {
        if rows.entries.is_empty() {
            "No recent projects yet."
        } else {
            "Try a shorter search or clear the field."
        }
    }

    fn look<'a>(&self, entry: &'a Entry) -> Look<'a> {
        let (folder, title) = match &entry.command {
            Command::Chats(chats::Command::Resume(at)) => (
                at.path.parent().and_then(|p| p.to_str()).unwrap_or(""),
                at.path
                    .file_name()
                    .and_then(|p| p.to_str())
                    .unwrap_or(&entry.label),
            ),
            _ => ("", entry.label.as_str()),
        };
        Look {
            folder,
            title,
            hint: entry.hint.as_str().into(),
        }
    }
}

impl Axio {
    pub(super) fn open_recent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(back) = self.leave_list(window, cx) else {
            return;
        };
        let mut rows = Rows::default();
        if self.recent.len() > 1 {
            rows.entries.push(Entry::new(
                "Resume all remembered projects".into(),
                "Restore copies",
                Command::Chats(chats::Command::ResumeAll(self.recent.clone())),
            ));
        }
        for entry in &self.recent {
            let label = entry.path.display().to_string();
            rows.entries.push(Entry::new(
                label,
                if entry.chat.is_some() {
                    "With chat"
                } else {
                    "Project"
                },
                Command::Chats(chats::Command::Resume(entry.clone())),
            ));
        }
        self.show_rows(Recent, rows, "", back, window, cx);
    }
}

#[test]
fn recent_projects_names_its_own_field() {
    assert_eq!(Recent.field(), (37, "Search recent projects"));
}
