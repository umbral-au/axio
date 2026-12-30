use super::*;
use picker::{List, list::Fill};
use std::borrow::Cow;

#[derive(Clone)]
pub enum Action {
    Start(Arc<Location>),
    Toggle(Arc<()>, usize),
    All(Arc<()>),
    Back(Arc<()>),
    Review(Arc<()>),
    Apply(Arc<()>),
    Undo(Arc<Batch>),
}

/// The lines that would change, as a list in the place of what was found.
pub struct Panel {
    preview: Preview,
    /// The list to go back to.
    found: Found,
    revision: u64,
    token: Arc<()>,
    pub rows: Vec<Line>,
    pub error: Option<&'static str>,
    ready: Option<Batch>,
}

pub struct Line {
    pub path: String,
    pub before: String,
    pub after: String,
    pub included: bool,
    file: usize,
}

impl Panel {
    pub fn query(&self) -> &str {
        &self.preview.query
    }
    pub fn summary(&self) -> String {
        if let Some(batch) = &self.ready {
            return format!("Apply {}?", batch.summary());
        }
        let selected = self.preview.files.iter().filter(|f| f.included).count();
        let total = self.preview.files.len();
        format!(
            "{selected} of {total} {}",
            if total == 1 { "file" } else { "files" }
        )
    }
    pub fn confirming(&self) -> bool {
        self.ready.is_some()
    }
    pub fn back(&self) -> Command {
        Command::ProjectSearch(search::Command::Edit(Action::Back(self.token.clone())))
    }
    pub fn review(&self) -> Command {
        Command::ProjectSearch(search::Command::Edit(Action::Review(self.token.clone())))
    }
    pub fn apply(&self) -> Option<Command> {
        self.ready.as_ref().map(|_| {
            Command::ProjectSearch(search::Command::Edit(Action::Apply(self.token.clone())))
        })
    }
    pub fn warning(&self, partial: bool) -> Option<String> {
        if let Some(first) = self.preview.skipped.first() {
            return Some(format!(
                "Partial results · {} unavailable, including {first}",
                self.preview.skipped.len()
            ));
        }
        if partial {
            return Some("Partial results · Only listed lines will change.".into());
        }
        (self.preview.files.len() > MAX_FILES)
            .then(|| "Select up to 32 files. Only included files will change.".into())
    }
    pub fn toggle_all(&self) -> (&'static str, Command) {
        (
            if self.preview.files.iter().any(|f| f.included) {
                "Clear all"
            } else if self.preview.files.len() > MAX_FILES {
                "First 32"
            } else {
                "Select all"
            },
            Command::ProjectSearch(search::Command::Edit(Action::All(self.token.clone()))),
        )
    }
}

impl List for Panel {
    fn title(&self, _: &Axio) -> Cow<'static, str> {
        format!("Replace “{}”", self.query()).into()
    }

    fn field(&self) -> (i32, &'static str) {
        (11, "Replace with")
    }

    fn keys(&self) -> &'static str {
        "Picker ProjectReplace"
    }

    fn nothing(&self, _: &Rows, _: &Axio) -> &'static str {
        ""
    }

    fn fill(&self) -> Option<Fill> {
        Some(|app, _, _| {
            if let Some(picker) = &mut app.picker {
                picker.update_preview(&app.field.text(), app.field.revision());
            }
        })
    }

    /// Return applies what was reviewed, and before that turns a file on or off.
    fn choice(&self, rows: &Rows) -> Option<Command> {
        self.apply().or_else(|| rows.command())
    }
}

// Keep the first match visible on long lines. Never feed a shortened
// preview back to the editor.
fn snippet(text: &str, start: usize) -> String {
    let from = text[..start]
        .char_indices()
        .rev()
        .nth(18)
        .map_or(0, |(i, _)| i);
    let mut s = String::new();
    if from > 0 {
        s.push('…');
    }
    s.extend(
        text[from..]
            .chars()
            .take(110)
            .map(|c| if c.is_control() { ' ' } else { c }),
    );
    if text[from..].chars().nth(110).is_some() {
        s.push('…');
    }
    s
}

impl Picker {
    pub fn start_replace(&self) -> Option<Command> {
        self.shown::<Found>()?;
        if self.loading.is_some() {
            return None;
        }
        let Command::ProjectSearch(crate::search::Command::Hit(hit)) =
            &self.entries.first()?.command
        else {
            return None;
        };
        Some(Command::ProjectSearch(search::Command::Edit(
            Action::Start(hit.at.clone()),
        )))
    }

    pub fn update_preview(&mut self, value: &str, revision: u64) {
        let Some((panel, rows)) = self.shown_mut::<Panel>() else {
            return;
        };
        if panel.revision == revision && !panel.rows.is_empty() {
            return;
        }
        panel.ready = None;
        panel.revision = revision;
        panel.token = Arc::new(());
        panel.error = None;
        panel.rows.clear();
        rows.entries.clear();
        let valid = value.len() <= 1024 && !value.contains(newline) && !value.contains('\0');
        if !valid {
            panel.error = Some("Use one line of replacement text up to 1 KiB.");
        }
        for (file, f) in panel.preview.files.iter().enumerate() {
            for row in &f.rows {
                let text = &f.text[row.line.clone()];
                let start = row.matches[0].start;
                let before = snippet(text, start);
                let mut changed = String::new();
                let mut at = 0;
                if valid {
                    for hit in &row.matches {
                        changed.push_str(&text[at..hit.start]);
                        changed.push_str(value);
                        at = hit.end;
                        if changed.len() > start + 440 {
                            break;
                        }
                    }
                    changed.push_str(&text[at..]);
                }
                let after = if valid {
                    snippet(&changed, start)
                } else {
                    String::new()
                };
                let path = format!("{}:{} · {} matched", f.name, row.number, row.matches.len());
                let state = if f.included { "Included" } else { "Excluded" };
                rows.entries.push(Entry::new(
                    format!("{state} {path}. From {before} to {after}"),
                    "",
                    Command::ProjectSearch(search::Command::Edit(Action::Toggle(
                        panel.token.clone(),
                        panel.rows.len(),
                    ))),
                ));
                panel.rows.push(Line {
                    path,
                    before,
                    after,
                    included: f.included,
                    file,
                });
            }
        }
        rows.total = rows.entries.len();
        rows.matches = (0..rows.total).collect();
    }
}

impl Axio {
    /// The row in Commands while the last replacement can be taken back.
    pub(crate) fn undo_replace_row(&self) -> Option<Entry> {
        let batch = self.project().search.undo_replace.as_ref()?;
        Some(Entry::new(
            "Undo project replacement".into(),
            "Unsaved edits",
            Command::ProjectSearch(search::Command::Edit(Action::Undo(batch.clone()))),
        ))
    }

    pub fn request_replace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.update_picker(0, window, cx);
        let Some(picker) = self
            .picker
            .as_mut()
            .filter(|p| p.shown::<Found>().is_some())
        else {
            return;
        };
        if let Some(cmd) = picker.start_replace() {
            self.act(cmd, window, cx);
        } else if picker.loading.is_some() && picker.entries.is_empty() {
            picker.pending_open = Some((self.field.revision(), crate::picker::Pending::Replace));
            cx.notify();
        }
    }

    /// The preview of a replacement, if it is open.
    pub(crate) fn replacing(&self) -> Option<&Panel> {
        let (panel, _) = self.picker.as_ref()?.shown::<Panel>()?;
        Some(panel)
    }

    /// Whether `cmd` only took back the question before the edits.
    pub fn leave_review(
        &mut self,
        cmd: &Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let asked = matches!(cmd, Command::CancelField)
            && self.replacing().is_some_and(|panel| panel.confirming());
        if asked {
            self.cancel_project_review(window, cx);
        }
        asked
    }

    fn cancel_project_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((panel, _)) = self.picker.as_mut().and_then(|p| p.shown_mut::<Panel>()) {
            panel.rows.clear();
            self.update_picker(0, window, cx);
            window.focus(&self.field.view.focus_handle(cx), cx);
            self.field.focus_text();
            cx.notify();
        }
    }

    fn refuse_replace(&mut self, reason: Option<&'static str>) {
        if let Some((found, _)) = self.picker.as_mut().and_then(|p| p.shown_mut::<Found>()) {
            found.problem = reason;
        }
    }

    fn start_project_replace(
        &mut self,
        first: &Arc<Location>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let query = self.field.text();
        let Some((found, rows)) = self
            .picker
            .as_ref()
            .and_then(|p| p.shown::<Found>())
            .filter(|(_, rows)| rows.answer(&query))
        else {
            return;
        };
        let Some(Entry {
            command: Command::ProjectSearch(crate::search::Command::Hit(hit)),
            ..
        }) = rows.entries.first()
        else {
            return;
        };
        if !Arc::ptr_eq(first, &hit.at) {
            return;
        }
        let request = Request::new(
            self.project(),
            &query,
            found.options,
            rows.entries.iter().filter_map(|e| {
                if let Command::ProjectSearch(crate::search::Command::Hit(hit)) = &e.command {
                    Some(&hit.at)
                } else {
                    None
                }
            }),
        );
        let request = match request {
            Ok(request) => request,
            Err(reason) => {
                self.refuse_replace(Some(reason));
                return;
            }
        };
        let lease = Arc::new(());
        let owner = Arc::downgrade(&lease);
        self.refuse_replace(None);
        let picker = self.picker.as_mut().unwrap();
        picker.loading = Some(lease);
        picker.pending_open = None;
        picker.entries.clear();
        picker.matches.clear();
        picker.total = 0;
        let revision = self.field.revision();
        cx.spawn_in(window, async move |this, cx| {
            let worker = owner.clone();
            let result = cx
                .background_executor()
                .spawn(async move { request.read(|| worker.strong_count() == 0) })
                .await;
            let _ = this.update_in(cx, |app, window, cx| {
                if owner.strong_count() == 0 {
                    return;
                }
                let current = app.field.revision() == revision && !app.decision_pending(window);
                let Some(p) = app.picker.as_mut() else {
                    return;
                };
                p.loading = None;
                p.pending_open = None;
                if !current {
                    p.query = None;
                    app.update_picker(0, window, cx);
                    cx.notify();
                    return;
                }
                match result {
                    Ok(preview) if preview.root == app.projects[app.index].root => {
                        p.selected = 0;
                        p.scroll.scroll_to_item(0);
                        let found = p
                            .shown_mut::<Found>()
                            .map(|(found, _)| std::mem::take(found));
                        // The search has not closed, so its results stay.
                        p.replace_list(Panel {
                            preview,
                            found: found.unwrap_or_default(),
                            token: Arc::new(()),
                            revision: 0,
                            rows: vec![],
                            error: None,
                            ready: None,
                        });
                        app.field.set("", (11, "Replace with"), 0, "", cx);
                        app.update_picker(0, window, cx);
                        window.focus(&app.field.view.focus_handle(cx), cx);
                        app.field.focus_text();
                    }
                    Err(reason) => {
                        p.query = None;
                        app.update_picker(0, window, cx);
                        app.refuse_replace(Some(reason));
                    }
                    _ => app.dismiss_picker(window, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn project_edit(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if self.index == 0 || self.decision_pending(window) {
            return;
        }
        if let Action::Start(first) = action {
            self.start_project_replace(&first, window, cx);
            return;
        }
        if let Action::Undo(batch) = action {
            if self
                .project()
                .search
                .undo_replace
                .as_ref()
                .is_none_or(|last| !Arc::ptr_eq(last, &batch))
            {
                return;
            }
            self.dismiss_picker(window, cx);
            self.capture();
            self.apply_project_batch(&batch, true, window, cx);
            return;
        }
        let token = match &action {
            Action::Toggle(t, _)
            | Action::All(t)
            | Action::Back(t)
            | Action::Review(t)
            | Action::Apply(t) => t,
            _ => return,
        };
        let Some(picker) = self.picker.as_mut() else {
            return;
        };
        let Some((panel, rows)) = picker.shown_mut::<Panel>() else {
            return;
        };
        if !Arc::ptr_eq(token, &panel.token)
            || panel.preview.root != self.projects[self.index].root
            || panel.revision != self.field.revision()
        {
            return;
        }
        match action {
            Action::Back(_) => {
                let query = panel.preview.query.clone();
                let found = std::mem::take(&mut panel.found);
                picker.replace_list(found);
                picker.query = None;
                self.field.set(
                    &query,
                    (12, "Find text in project"),
                    query.encode_utf16().count(),
                    "",
                    cx,
                );
                self.field.select_all();
            }
            Action::Toggle(_, row) => {
                let Some(line) = panel.rows.get(row) else {
                    return;
                };
                let f = &mut panel.preview.files[line.file];
                f.included = !f.included;
                rows.selected = row;
                panel.rows.clear();
            }
            Action::All(_) => {
                let select = !panel.preview.files.iter().any(|f| f.included);
                for (i, f) in panel.preview.files.iter_mut().enumerate() {
                    f.included = select && i < MAX_FILES;
                }
                panel.rows.clear();
            }
            Action::Review(_) => {
                if panel.ready.is_some() {
                    return;
                }
                match panel.preview.batch(&self.field.text()) {
                    Ok(batch) => {
                        panel.error = None;
                        panel.ready = Some(batch);
                        panel.token = Arc::new(());
                        #[cfg(axio_appkit)]
                        transcript::announce(&panel.summary());
                    }
                    Err(reason) => panel.error = Some(reason),
                }
            }
            Action::Apply(_) => {
                let Some(batch) = panel.ready.take() else {
                    return;
                };
                self.capture();
                self.apply_project_batch(&batch, false, window, cx);
                return;
            }
            _ => return,
        }
        self.update_picker(0, window, cx);
        window.focus(&self.field.view.focus_handle(cx), cx);
        self.field.focus_text();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::fixture;

    #[test]
    fn return_applies_only_what_was_reviewed_with_the_same_words() {
        let dir = fixture();
        std::fs::write(dir.join("a.txt"), "reef\n").unwrap();
        let p = Project::open(&dir).unwrap();
        let options = find::Options::default();
        let hits = Scan::new(&p).run("reef", options, || false).0;
        let request = Request::new(&p, "reef", options, hits.iter().map(|h| &h.at)).unwrap();
        let panel = Panel {
            preview: request.read(|| false).unwrap(),
            found: Found::default(),
            revision: 0,
            token: Arc::new(()),
            rows: vec![],
            error: None,
            ready: None,
        };
        let mut picker = Picker::with(panel, Rows::default());
        let runs = |picker: &Picker| match picker.choice() {
            Some(Command::ProjectSearch(search::Command::Edit(action))) => action,
            _ => panic!("Return runs something else"),
        };
        picker.update_preview("tide", 1);
        assert!(matches!(runs(&picker), Action::Toggle(_, 0)));
        let (panel, _) = picker.shown_mut::<Panel>().unwrap();
        panel.ready = panel.preview.batch("tide").ok();
        let reviewed = panel.token.clone();
        picker.update_preview("tide", 1);
        let Action::Apply(token) = runs(&picker) else {
            panic!("Return doesn't apply what was reviewed");
        };
        assert!(Arc::ptr_eq(&token, &reviewed));
        // Other words ask for another review.
        picker.update_preview("tides", 2);
        assert!(matches!(runs(&picker), Action::Toggle(_, 0)));
        let (panel, _) = picker.shown::<Panel>().unwrap();
        assert!(!Arc::ptr_eq(&panel.token, &reviewed));
    }
}
