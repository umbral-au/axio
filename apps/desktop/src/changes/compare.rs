use crate::*;

impl Axio {
    pub fn compare(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.index == 0 || self.project().changes.comparing {
            return;
        }
        let p = self.project_mut();
        p.changes.comparing = true;
        p.changes.patch = None;
        p.changes.stale = false;
        self.inspect(self.index, window, cx);
    }

    /// Compares again behind the list on screen if something changed since.
    /// Events ask for this, never a timer.
    pub fn refresh_changes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let checking = self.git_check.is_some();
        let p = self.project_mut();
        if p.dock != Some(Dock::Changes)
            || p.changes.snapshot.is_none()
            || !p.changes.stale
            || p.changes.inspecting
            || p.changes.git_writing
            || checking
        {
            return;
        }
        p.changes.stale = false;
        self.inspect(self.index, window, cx);
    }

    // Only one worker reads Git for a project. What is asked for while it
    // runs starts when it ends.
    fn inspect(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let p = &mut self.projects[index];
        if std::mem::replace(&mut p.changes.inspecting, true) {
            return;
        }
        let root = p.root.clone();
        let scope = p.changes.scope;
        let reference = p.changes.reference.clone();
        let replaces = p.changes.comparing;
        self.refresh_branch(index, cx);
        let task = cx.background_executor().spawn(async move {
            match reference.as_deref() {
                Some(changes::Reference::Branch(b)) => changes::inspect_since(&root, b),
                Some(changes::Reference::Commit(c)) => changes::history::inspect(&root, c),
                None => changes::inspect_scope(&root, scope),
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, move |app, window, cx| {
                let p = &mut app.projects[index];
                p.changes.inspecting = false;
                cx.notify();
                if p.changes.comparing && !replaces {
                    // Another list was chosen meanwhile.
                    return app.inspect(index, window, cx);
                }
                let again = p.changes.stale;
                if replaces {
                    p.finish_comparison(result);
                    if p.changes.patch.is_none() {
                        p.changes.scroll.set_offset(gpui::Point::default());
                    }
                } else {
                    p.refresh_comparison(result);
                    // The next frame draws the list, the one after it can move it.
                    cx.on_next_frame(window, move |_, window, cx| {
                        cx.on_next_frame(window, move |app, _, cx| {
                            app.projects[index].settle_row();
                            cx.notify();
                        });
                    });
                }
                if again && index == app.index {
                    app.refresh_changes(window, cx);
                }
            });
        })
        .detach();
    }
}
