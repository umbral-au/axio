use super::*;
use crate::project::{Selection, lines::Edit, position};

impl Batch {
    pub(super) fn summary(&self) -> String {
        let n = self.changes.len();
        let edits = if self.count == 1 { "edit" } else { "edits" };
        let files = if n == 1 { "file" } else { "files" };
        format!("{} {edits} in {n} {files}", self.count)
    }

    fn reversed(&self) -> Self {
        Self {
            root: self.root.clone(),
            count: self.count,
            changes: self
                .changes
                .iter()
                .map(|c| Change {
                    target: c.target.clone(),
                    name: c.name.clone(),
                    base: c.base.clone(),
                    before: c.after.clone(),
                    after: c.before.clone(),
                })
                .collect(),
        }
    }

    pub fn contains(&self, name: &str) -> bool {
        self.changes.iter().any(|c| c.name == name)
    }
}

impl Axio {
    // Replay one edit through the file's own history. Never capture the
    // shared view into the active tab while a different file is loaded.
    fn edit_project_file(&self, change: &Change, cx: &mut Context<Self>) -> Option<usize> {
        let key = format!("file {} {}", self.index, change.name);
        let cursor = self
            .project()
            .positions
            .get(&change.name)
            .copied()
            .unwrap_or(0);
        let (old, new) = (&change.before, &change.after);
        self.document.set(old, (1, "File editor"), cursor, &key, cx);
        let revision = self.document.revision();
        let at = position::relocate(old, new, self.document.cursor());
        let at = if cfg!(axio_appkit) {
            at
        } else {
            position::utf8(new, at)
        };
        let edit = Edit {
            range: 0..if cfg!(axio_appkit) {
                old.encode_utf16().count()
            } else {
                old.len()
            },
            value: new.clone(),
            after: Selection {
                anchor: at,
                caret: at,
            },
        };
        (self.document.edit_lines(revision, edit) && self.document.text() == *new)
            .then(|| self.document.cursor())
    }

    pub(super) fn apply_project_batch(
        &mut self,
        batch: &Batch,
        undo: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let p = self.project();
        if p.editing() && !p.review && self.document.location().is_none() {
            self.dismiss_picker(window, cx);
            self.fail("Finish typing or use a single selection before replacing text.");
            return;
        }
        if let Err(reason) = batch.check(p) {
            self.dismiss_picker(window, cx);
            self.fail(if undo && reason == STALE {
                "The files changed. Use Undo in each file instead."
            } else {
                reason
            });
            return;
        }
        let partial = self.picker.as_ref().is_some_and(|p| {
            p.partial
                || p.preview
                    .as_ref()
                    .is_some_and(|panel| panel.warning(false).is_some())
        });
        self.finish_picker();
        let mut positions = Vec::new();
        for change in &batch.changes {
            let Some(cursor) = self.edit_project_file(change, cx) else {
                // The project is still untouched. Return each history to its
                // old text before showing the original tab.
                let reverse = batch.reversed();
                for c in reverse.changes.iter().take(positions.len()).rev() {
                    self.edit_project_file(c, cx);
                }
                self.display(window, cx);
                self.fail("An editor refused the edit. No files changed.");
                return;
            };
            positions.push(cursor);
        }
        let p = self.project_mut();
        let focus = p
            .active
            .as_ref()
            .filter(|name| batch.contains(name))
            .cloned()
            .unwrap_or_else(|| batch.changes[0].name.clone());
        for (change, at) in batch.changes.iter().zip(positions) {
            let name = &change.name;
            if p.buffers.get(name).is_none_or(|b| b.text != change.before) {
                p.install_text(name, change.before.clone());
            }
            p.activate_file(name);
            p.positions.insert(name.clone(), at);
            p.edit(change.after.clone());
        }
        p.activate_file(&focus);
        p.dock = Some(Dock::Editor);
        p.review = false;
        p.work.expanded = false;
        p.search.undo_replace = (!undo).then(|| Arc::new(batch.reversed()));
        self.display(window, cx);
        self.capture();
        if !matches!(self.project().flush_recovery(false), Ok(0)) {
            self.fail("Edits applied. Some recovery copies could not be saved.");
        } else if undo {
            self.tell("Project replacement undone. Disk unchanged.");
        } else {
            self.tell(format!(
                "{}. Unsaved · {}Undo project replacement in Commands.",
                batch.summary(),
                if partial {
                    "More matches may remain. "
                } else {
                    ""
                }
            ));
        }
    }
}
