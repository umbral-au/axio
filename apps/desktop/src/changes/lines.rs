//! Jump to a line added in the comparison that was open when the list appeared.
use crate::*;
use picker::{Entry, List, ROW_LIMIT, Rows, list::Fill};
use std::borrow::Cow;

pub(crate) struct Lines;

impl List for Lines {
    fn title(&self, _: &Axio) -> Cow<'static, str> {
        "Jump to changed line".into()
    }

    fn returns(&self) -> Option<&'static str> {
        Some("↵  Go")
    }

    fn field(&self) -> (i32, &'static str) {
        (16, "Search changed lines")
    }

    fn nothing(&self, _: &Rows, _: &Axio) -> &'static str {
        "Try a shorter search or clear the field."
    }

    fn fill(&self) -> Option<Fill> {
        Some(|app, _, _| {
            let Some((_, rows)) = app.picker.as_mut().and_then(|p| p.shown_mut::<Self>()) else {
                return;
            };
            let query = app.field.text().trim().to_lowercase();
            if rows.query.as_ref() == Some(&query) {
                return;
            }
            // Only the first fill reads the snapshot. A refresh cannot replace a choice.
            if rows.query.is_none()
                && let Some(Ok(snapshot)) = &app.projects[app.index].changes.snapshot
            {
                collect(rows, app.index, snapshot);
            }
            let mut matches: Vec<_> = (0..rows.entries.len())
                .filter(|&i| rows.entries[i].searchable.contains(&query))
                .collect();
            let total = matches.len();
            matches.truncate(ROW_LIMIT);
            rows.show(query, matches, total);
        })
    }
}

fn collect(rows: &mut Rows, owner: usize, snapshot: &changes::Snapshot) {
    rows.partial = snapshot.truncated;
    'files: for file in &snapshot.files {
        rows.partial |= file.pages.held();
        for row in file.readable() {
            let (Some(content), Some(line)) = (row.text.strip_prefix('+'), row.new) else {
                continue;
            };
            if rows.entries.len() == 1000 {
                rows.partial = true;
                break 'files;
            }
            if let Some(at) = file.location(line) {
                let preview = content.trim().chars().take(160).collect::<String>();
                rows.entries.push(Entry::new(
                    format!("{}:{line}  {preview}", file.path),
                    "",
                    Command::Changes(changes::Command::Open(owner, at)),
                ));
            }
        }
    }
}

impl Project {
    pub(crate) fn has_changed_lines(&self) -> bool {
        !self.changes.comparing
            && self.changes.snapshot.as_ref().is_some_and(|s| {
                s.as_ref()
                    .is_ok_and(|s| s.files.iter().any(|f| f.added > 0))
            })
    }
}

impl Axio {
    pub(super) fn open_changed_lines(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.project().has_changed_lines() {
            self.tell("Open Changes and select a comparison with added lines first.");
            // Commands stays open. A page that closed took the keyboard from it.
            if self.picker.is_some() {
                self.type_in_field(window, cx);
            }
            return;
        }
        let Some(back) = self.leave_list(window, cx) else {
            return;
        };
        self.show_list(Lines, "", back, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jumping_to_a_line_leaves_out_lines_hidden_for_credentials() {
        for (held, listed) in [(false, 900), (true, changes::PREVIEW_LINES - 1)] {
            let mut rows = Rows::default();
            collect(&mut rows, 1, &changes::long_snapshot(held));
            assert_eq!(rows.entries.len(), listed);
            assert_eq!(rows.partial, held);
        }
    }
}
