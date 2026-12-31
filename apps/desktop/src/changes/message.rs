//! The message for a local commit. Its only row asks to review the staged files.
use crate::*;
use gpui::Div;
use picker::{Entry, List, Place, Rows, list::Fill};
use std::borrow::Cow;

#[derive(Default)]
pub(crate) struct CommitMessage {
    pub(crate) error: Option<(u64, String)>,
}

impl List for CommitMessage {
    fn title(&self, _: &Axio) -> Cow<'static, str> {
        "Commit staged changes".into()
    }

    fn returns(&self) -> Option<&'static str> {
        Some("↵  Review staged files")
    }

    fn field(&self) -> (i32, &'static str) {
        (28, "Commit message")
    }

    fn writes(&self) -> bool {
        true
    }

    fn count(&self, _: &Rows, app: &Axio) -> Option<Cow<'static, str>> {
        let status = if app.project().changes.git_writing {
            "Committing…"
        } else if app.git_check.is_some() {
            "Checking staged changes…"
        } else {
            "Local only"
        };
        Some(status.into())
    }

    fn nothing(&self, _: &Rows, _: &Axio) -> &'static str {
        "Enter a one-line commit message. You’ll review the files before committing."
    }

    fn fill(&self) -> Option<Fill> {
        Some(|app, _, _| {
            if let Some((_, rows)) = app.picker.as_mut().and_then(|p| p.shown_mut::<Self>()) {
                fill(rows, &app.field.text());
            }
        })
    }

    fn leads_on(&self) -> bool {
        false
    }

    fn add(&self, place: Place, to: Div, app: &Axio, _: &mut Context<Axio>) -> Div {
        if place == Place::Note
            && let Some((revision, error)) = &self.error
            && *revision == app.field.revision()
        {
            return to.child(ui::muted(error.clone()).text_color(theme::STATUS_WARNING_FG));
        }
        to
    }
}

fn fill(rows: &mut Rows, query: &str) {
    rows.entries.clear();
    rows.matches.clear();
    rows.selected = 0;
    if !query.trim().is_empty() && !query.chars().any(char::is_control) {
        rows.entries.push(Entry::new(
            "Review staged changes…".into(),
            "Confirm first",
            Command::Changes(changes::Command::ReviewCommit(query.to_owned())),
        ));
        rows.matches.push(0);
    }
    rows.total = rows.matches.len();
}

impl Axio {
    pub(super) fn open_commit_message(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(back) = self.leave_list(window, cx) else {
            return;
        };
        if !self.project().can_commit() {
            let reason = self.project().commit_refusal();
            self.tell(
                reason
                    .unwrap_or_else(|| "Open Staged in Changes and review the files first.".into()),
            );
            self.focus_surface(window, cx);
            return;
        }
        self.show_list(CommitMessage::default(), "", back, window, cx);
        // Show a refusal before the first keystroke too.
        if let Some(reason) = self.project().commit_refusal() {
            self.git_error(reason);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_commit_subject_only_opens_review() {
        let list = CommitMessage::default();
        let mut rows = Rows::default();
        fill(&mut rows, "fix: spare the next draft");
        assert_eq!(rows.matches.len(), 1);
        assert!(matches!(
            list.choice(&rows),
            Some(Command::Changes(changes::Command::ReviewCommit(_)))
        ));
        fill(&mut rows, "");
        assert!(list.choice(&rows).is_none());
    }
}
