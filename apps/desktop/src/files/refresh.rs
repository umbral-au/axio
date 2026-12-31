use crate::*;

impl Axio {
    /// Reads what is on screen again when nobody asked for it. A listing that is
    /// still being read stays, because only that knows which folder it unfolds.
    pub fn look_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let p = self.project();
        if p.dock != Some(Dock::Files) || p.file_scan.is_none() {
            self.refresh_visible(window, cx);
        }
    }

    pub fn refresh_visible(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // It would only read the same again.
        self.layout.refresh = None;
        let index = self.index;
        let p = self.project_mut();
        if p.dock == Some(Dock::Changes) {
            return self.refresh_changes(window, cx);
        }
        if !p.editing() {
            self.refresh_files(false, window, cx);
            return;
        }
        let root = p.root.clone();
        let name = p.active.clone().unwrap();
        let read = cx.background_executor().spawn(async move {
            let data = project::regular(&root, &name).and_then(|path| project::read_text(&path));
            (name, data)
        });
        // A later check, save, reload or removal cancels delivery of this read.
        p.editor_scan = Some(cx.spawn_in(window, async move |this, cx| {
            let (name, data) = read.await;
            let _ = this.update_in(cx, move |app, _, cx| {
                let p = &mut app.projects[index];
                p.editor_scan = None;
                if index != app.index || !p.editing() || p.active.as_ref() != Some(&name) {
                    return;
                }
                app.apply_disk_read(&name, data, cx);
            });
        }));
    }

    fn apply_disk_read(
        &mut self,
        name: &str,
        data: std::io::Result<String>,
        cx: &mut Context<Self>,
    ) {
        // A native keystroke can precede its change notification.
        if !self.project().review {
            self.capture_file();
        }
        let p = &mut self.projects[self.index];
        let b = p.open.buffers.get_mut(name).unwrap();
        let changed = b.observe_disk(data);
        p.changes.stale |= changed;
        if p.review {
            if !changed {
                return;
            }
            self.document
                .review(project::diff(b.baseline(), &b.text), cx);
        } else if !b.keep_edits()
            && let Some(location) = self.document.location()
            && let Some(project::Conflict::Changed(next)) = &b.conflict
        {
            let relocate = |at| project::position::relocate(&b.text, next, at);
            let cursor = relocate(self.document.cursor());
            let viewport = self.document.viewport().map(|mut view| {
                view.at = relocate(view.at);
                view
            });
            let selection = self.document.selection().and_then(|range| {
                project::Selection::surviving(
                    &b.text,
                    next,
                    range,
                    location.anchor > location.caret,
                )
            });
            b.text.clone_from(next);
            b.original.clone_from(next);
            b.conflict = None;
            p.changes.stale = true;
            let key = self.file_key();
            let text = &self.project().current().unwrap().text;
            self.document
                .set(text, (1, "File editor"), cursor, &key, cx);
            if let Some(at) = selection {
                self.document.restore_location(at);
            }
            if let Some(view) = viewport {
                self.document.restore_viewport(view);
            }
            let at = self.document.location();
            self.project_mut().remember_selection(at);
            self.capture_layout();
            self.tell(format!("Reloaded {name} after a change on disk."));
        } else if !changed {
            return;
        }
        if self.find.surface == Some(find::Surface::Document) {
            self.update_find(2);
        }
        cx.notify();
    }

    // Replacing the task cancels delivery of the previous listing. A folder
    // toggle or project removal also drops the task, so a late disk read
    // cannot reopen a collapsed branch or replace another project's list.
    pub fn refresh_files(&mut self, reveal: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.layout.refresh = None;
        if self.index == 0 || self.project().dock != Some(Dock::Files) {
            return;
        }
        let index = self.index;
        let p = self.project_mut();
        let mut scan = p.files.scan(&p.root);
        if reveal && let Some(dir) = p.active.as_deref().and_then(|f| Path::new(f).parent()) {
            scan.reveal(dir);
        }
        let read = cx.background_executor().spawn(async move { scan.read() });
        p.file_scan = Some(cx.spawn_in(window, async move |this, cx| {
            let listing = read.await;
            let _ = this.update_in(cx, move |app, _, cx| {
                let p = &mut app.projects[index];
                p.file_scan = None;
                match listing {
                    Ok(tree) => p.files = tree,
                    Err(_) if index == app.index && p.dock == Some(Dock::Files) => {
                        app.fail("Could not refresh Files. Check the project folder.");
                    }
                    Err(_) => {}
                }
                cx.notify();
            });
        }));
    }
}
