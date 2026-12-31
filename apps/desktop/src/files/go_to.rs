use super::quick::line_column;
use crate::*;
use picker::{Entry, List, Picker, Rows, list::Fill};
use std::borrow::Cow;

pub(crate) struct GoTo {
    owner: usize,
    path: String,
}

impl List for GoTo {
    fn title(&self, _: &Axio) -> Cow<'static, str> {
        "Go to line and column".into()
    }

    fn value_field(&self) -> bool {
        true
    }

    fn field(&self) -> (i32, &'static str) {
        (17, "Line and optional column")
    }

    fn count(&self, _: &Rows, _: &Axio) -> Option<Cow<'static, str>> {
        Some("".into())
    }

    fn nothing(&self, _: &Rows, app: &Axio) -> &'static str {
        if line_column(&app.field.text()).is_some() {
            "That line or column is outside this file."
        } else {
            "Enter a line or a line and column, such as 42 or 42:8."
        }
    }

    fn returns(&self) -> Option<&'static str> {
        Some("↵  Go")
    }

    fn fill(&self) -> Option<Fill> {
        Some(|app, _, _| {
            let query = app.field.text();
            let Some((target, rows)) = app.picker.as_mut().and_then(|p| p.shown_mut::<Self>())
            else {
                return;
            };
            // Keep a rejected position empty until the text changes.
            if rows.query.as_ref() == Some(&query) {
                return;
            }
            let position = line_column(&query);
            rows.query = Some(query);
            rows.selected = 0;
            rows.entries.clear();
            rows.matches.clear();
            if let Some((line, column)) = position {
                rows.entries.push(Entry::new(
                    format!("Line {line}, column {column}"),
                    "",
                    Command::Files(files::Command::JumpTo(
                        target.owner,
                        target.path.clone(),
                        line,
                        column,
                    )),
                ));
                rows.matches.push(0);
            }
            rows.total = rows.matches.len();
        })
    }
}

impl Picker {
    pub(super) fn reject_position(&mut self) {
        self.matches.clear();
        self.entries.clear();
        self.total = 0;
    }
}

impl Axio {
    pub(super) fn leave_for_jump(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<picker::Back> {
        let mut back = self.leave_list(window, cx)?;
        if !self.project().editing() || self.project().review || self.work().expanded {
            self.tell("Open a file in the editor to go to a line.");
            if let Some(handle) = back.restore {
                window.focus(&handle, cx);
            }
            return None;
        }
        back.restore = Some(self.document.view.focus_handle(cx));
        Some(back)
    }

    pub(super) fn open_go_to(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(back) = self.leave_for_jump(window, cx) else {
            return;
        };
        let target = GoTo {
            owner: self.index,
            path: self.project().active.clone().unwrap(),
        };
        let initial = format!("{}:{}", self.document.line(), self.document.column());
        self.show_list(target, &initial, back, window, cx);
    }
}
