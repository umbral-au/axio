//! The list of matches, and going from one to the next.
use super::*;

use picker::{List, Look, Place, Rows, list::Fill};
use std::borrow::Cow;

/// The list of matches.
#[derive(Default)]
pub struct Found {
    pub options: find::Options,
    /// Why replacing could not start.
    pub problem: Option<&'static str>,
    /// The match a person wanted next has changed.
    pub outdated: bool,
}

impl List for Found {
    fn title(&self, _: &Axio) -> Cow<'static, str> {
        "Find in project".into()
    }

    fn field(&self) -> (i32, &'static str) {
        (12, "Find text in project")
    }

    fn keys(&self) -> &'static str {
        "Picker ProjectFind"
    }

    fn count(&self, rows: &Rows, app: &Axio) -> Option<Cow<'static, str>> {
        if rows.loading.is_some() {
            Some("Searching…".into())
        } else {
            app.field.text().is_empty().then_some("".into())
        }
    }

    fn nothing(&self, _: &Rows, app: &Axio) -> &'static str {
        if app.field.text().is_empty() {
            "Search visible files and unsaved edits in this project."
        } else {
            "Try another phrase on one line, up to 1 KiB."
        }
    }

    fn fill(&self) -> Option<Fill> {
        Some(Axio::search_files)
    }

    fn waits(&self, _: &Rows) -> bool {
        true
    }

    fn look<'a>(&self, entry: &'a Entry) -> Look<'a> {
        let (folder, title, hint) = match &entry.command {
            crate::Command::ProjectSearch(Command::Hit(hit)) => (
                hit.at.path.as_str(),
                hit.preview.as_str(),
                format!("Line {}", hit.at.line),
            ),
            _ => ("", entry.label.as_str(), String::new()),
        };
        Look {
            folder,
            title,
            hint: hint.into(),
        }
    }

    fn leads_on(&self) -> bool {
        false
    }

    fn add(&self, place: Place, to: gpui::Div, app: &Axio, cx: &mut Context<Axio>) -> gpui::Div {
        match place {
            Place::Title => Self::replacing(to, app, cx),
            Place::Field => self.switches(to, cx),
            Place::Note => self.warnings(to),
            Place::Foot => Self::quick_open(to, cx),
        }
    }

    fn closed(&self, app: &mut Axio) {
        // Escape or another list can beat the field's edit notification.
        if app.field.text().is_empty() {
            app.project_mut().search.results = None;
        }
    }
}

impl Axio {
    pub(super) fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(back) = self.leave_list(window, cx) else {
            return;
        };
        let last = self.project().search.results.as_ref();
        let text = last.map_or(String::new(), |r| r.query.clone());
        let found = Found {
            options: last.map(|r| r.options).unwrap_or_default(),
            ..Default::default()
        };
        self.show_list(found, &text, back, window, cx);
    }

    pub fn switch_search(&mut self, case: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((found, rows)) = self.picker.as_mut().and_then(|p| p.shown_mut::<Found>()) else {
            return;
        };
        // Invalidate this scan even though the query text hasn't changed.
        rows.query = None;
        found.options.switch(case);
        self.update_picker(0, window, cx);
        cx.notify();
    }

    pub fn search_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.field.text();
        let Some((found, rows)) = self.picker.as_mut().and_then(|p| p.shown_mut::<Found>()) else {
            return;
        };
        if rows.query.as_ref() == Some(&query) {
            return;
        }
        found.outdated = false;
        found.problem = None;
        rows.pending_open = None;
        rows.entries.clear();
        rows.matches.clear();
        rows.selected = 0;
        rows.total = 0;
        rows.partial = false;
        rows.scroll.scroll_to_item(0);
        rows.loading = None;
        rows.query = Some(query.clone());
        if !valid_query(&query) {
            return;
        }
        let options = found.options;
        let lease = Arc::new(());
        let owner = Arc::downgrade(&lease);
        rows.loading = Some(lease);
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(180))
                .await;
            if owner.strong_count() == 0 {
                return;
            }
            let Ok(scan) = this.update(cx, |app, _| Scan::new(app.project())) else {
                return;
            };
            let worker = owner.clone();
            let (hits, partial) = cx
                .background_executor()
                .spawn(async move { scan.run(&query, options, || worker.strong_count() == 0) })
                .await;
            let _ = this.update_in(cx, |app, window, cx| {
                if owner.strong_count() == 0 {
                    return;
                }
                let Some(picker) = &mut app.picker else {
                    return;
                };
                if let Some(results) = &app.projects[app.index].search.results
                    && picker.query.as_ref() == Some(&results.query)
                    && options == results.options
                {
                    picker.selected = results.resume(&hits);
                    picker.scroll.scroll_to_item(picker.selected);
                }
                picker.entries = hits
                    .into_iter()
                    .map(|hit| {
                        Entry::new(
                            format!("{}:{} · {}", hit.at.path, hit.at.line, hit.preview),
                            "",
                            crate::Command::ProjectSearch(Command::Hit(hit)),
                        )
                    })
                    .collect();
                picker.total = picker.entries.len();
                picker.matches = (0..picker.total).collect();
                picker.partial = partial;
                picker.loading = None;
                app.finish_pending_open(window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn remember_hit(&mut self, hit: &Hit) -> bool {
        let Some((found, rows)) = self.picker.as_ref().and_then(|p| p.shown::<Found>()) else {
            return false;
        };
        if hit.at.root != self.project().root {
            return false;
        }
        let Some(results) = Results::picked(found, rows, self.field.text(), hit) else {
            return false;
        };
        self.project_mut().search.results = Some(results);
        true
    }

    pub fn open_result(&mut self, step: i32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(results) = &self.project().search.results else {
            self.open_search(window, cx);
            return;
        };
        let i = (results.selected as i32 + step).rem_euclid(results.lines.len() as i32) as usize;
        let at = results.lines[i].clone();
        if self
            .project_mut()
            .select_checked(&at.path, Some(&at.stamp))
            .is_err()
        {
            self.open_search(window, cx);
            if let Some((found, _)) = self.picker.as_mut().and_then(|p| p.shown_mut::<Found>()) {
                found.outdated = true;
            }
            return;
        }
        self.work_mut().expanded = false;
        self.project_mut().dock = Some(Dock::Editor);
        self.project_mut().review = false;
        self.display(window, cx);
        if !self.document.jump(at.line) {
            self.tell("Could not locate the matching line.");
            return;
        }
        let results = self.projects[self.index].search.results.as_mut().unwrap();
        results.selected = i;
        // A project result must land on the exact substring the scan found.
        self.find.options = results.options;
        self.find.surface = Some(find::Surface::Document);
        self.find.field.set(&results.query, (6, "Find"), 0, "", cx);
        self.update_find(1);
    }
}
