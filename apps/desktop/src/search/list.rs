//! The list of matches, and going from one to the next.
use super::*;

impl Axio {
    pub fn toggle_find_filter(&mut self, case: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.decision_pending(window) {
            return;
        }
        let options = if let Some(picker) = &mut self.picker {
            if !picker.project_search {
                return;
            }
            // Invalidate this scan even though the query text hasn't changed.
            picker.query = None;
            &mut picker.search_options
        } else if self.find.surface == Some(find::Surface::Document) {
            &mut self.find.options
        } else {
            return;
        };
        if case {
            options.match_case = !options.match_case;
        } else {
            options.whole_word = !options.whole_word;
        }
        if self.picker.is_some() {
            self.update_picker(0, window, cx);
        } else {
            self.update_find(4);
        }
        cx.notify();
    }

    pub fn search_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.field.text();
        let picker = self.picker.as_mut().unwrap();
        if picker.query.as_ref() == Some(&query) {
            return;
        }
        picker.outdated = false;
        picker.replace_error = None;
        picker.pending_open = None;
        picker.entries.clear();
        picker.matches.clear();
        picker.selected = 0;
        picker.total = 0;
        picker.partial = false;
        picker.scroll.scroll_to_item(0);
        picker.loading = None;
        picker.query = Some(query.clone());
        if !valid_query(&query) {
            return;
        }
        let options = picker.search_options;
        let lease = Arc::new(());
        let owner = Arc::downgrade(&lease);
        picker.loading = Some(lease);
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
                if let Some(results) = &app.projects[app.index].results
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
        let Some(picker) = &self.picker else {
            return false;
        };
        if hit.at.root != self.project().root {
            return false;
        }
        let Some(results) = Results::picked(picker, self.field.text(), hit) else {
            return false;
        };
        self.project_mut().results = Some(results);
        true
    }

    pub fn open_result(&mut self, step: i32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(results) = &self.project().results else {
            self.open_picker(crate::Command::ProjectSearch(Command::Open), window, cx);
            return;
        };
        let i = (results.selected as i32 + step).rem_euclid(results.lines.len() as i32) as usize;
        let at = results.lines[i].clone();
        if self
            .project_mut()
            .select_checked(&at.path, Some(&at.stamp))
            .is_err()
        {
            self.open_picker(crate::Command::ProjectSearch(Command::Open), window, cx);
            if let Some(picker) = &mut self.picker {
                picker.outdated = true;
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
        let results = self.projects[self.index].results.as_mut().unwrap();
        results.selected = i;
        // A project result must land on the exact substring the scan found.
        self.find.options = results.options;
        self.find.surface = Some(find::Surface::Document);
        self.find.field.set(&results.query, 6, 0, "", cx);
        self.update_find(1);
    }
}
