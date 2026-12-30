//! The file in the editor: what was typed, reading it again and saving a copy.
use crate::*;

impl Axio {
    pub(crate) fn capture_file(&mut self) {
        let text = self.document.text();
        self.project_mut().edit(text);
        if let Some(base) = self.document.take_base() {
            let p = self.project_mut();
            let buffer = p
                .open
                .buffers
                .get_mut(p.open.active.as_ref().unwrap())
                .unwrap();
            buffer.original = base;
            buffer.recovered_base = None;
            buffer.keep_history = true;
            p.check_disk();
        }
    }

    pub(crate) fn sync_saved_file(&self) {
        let p = self.project();
        if p.editing()
            && !p.review
            && p.current()
                .is_some_and(|b| !b.dirty() && b.conflict.is_none())
        {
            self.document.mark_saved();
        }
    }

    pub(crate) fn file_key(&self) -> String {
        let name = self.project().active.as_deref().unwrap_or_default();
        format!("file {} {name}", self.index)
    }

    pub(crate) fn line_target(&self) -> Option<project::lines::Target> {
        let p = self.project();
        if !p.editing() || p.review || self.work().expanded {
            return None;
        }
        Some(project::lines::Target {
            project: self.index,
            path: p.active.clone()?,
            revision: self.document.revision(),
            selection: self.document.location()?,
        })
    }

    pub(crate) fn reload_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.project_mut().reload() {
            Ok(()) => {
                self.project_mut().review = false;
                self.document.forget(&self.file_key());
                self.display(window, cx);
                self.tell("Reloaded from disk");
            }
            Err(e) => self.fail(format!("Could not reload. Edits kept. {e}")),
        }
        cx.notify();
    }

    pub(crate) fn confirm_reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(buf) = self.project().current() else {
            return;
        };
        if !buf.dirty() {
            self.reload_file(window, cx);
            return;
        }
        if self.decision_pending(window) {
            return;
        }
        let index = self.index;
        let active = self.project().active.clone();
        let draft = buf.text.clone();
        let answer = decision::ask_or(
            "Keep edits",
            "Discard edits and reload this file?",
            "This replaces only the current file’s unsaved edits with the version on disk.",
            vec![("Discard and reload", ())],
            window,
            cx,
        );
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let discard = answer.await.is_some();
            let _ = this.update_in(cx, move |app, window, cx| {
                app.confirming = false;
                if !discard {
                    return;
                }
                app.capture();
                if app.index == index
                    && app.project().active == active
                    && app.project().current().is_some_and(|b| b.text == draft)
                {
                    app.reload_file(window, cx)
                }
            });
        })
        .detach();
    }

    pub(crate) fn copy_to(&mut self, cmd: Command, window: &mut Window, cx: &mut Context<Self>) {
        let p = self.project();
        let chat = p.selected;
        let note = matches!(cmd, Command::Prompt(prompt::Command::SaveDraft)) || !p.editing();
        let clear = note && matches!(cmd, Command::Files(files::Command::Save));
        let text = if note {
            p.chat().note.clone()
        } else {
            p.current().unwrap().text.clone()
        };
        if text.is_empty() && note {
            self.fail("Write a draft first.");
            return;
        }
        let root = if self.index != 0 {
            p.root.clone()
        } else {
            std::env::home_dir().unwrap_or_default()
        };
        if !ask::allowed() {
            return;
        }
        let path = cx.prompt_for_new_path(&root, Some(if !note { "copy.txt" } else { "Notes.md" }));
        let target = self.index;

        cx.spawn_in(window, async move |this, cx| {
            let result = path.await;
            let _ = this.update_in(cx, move |app, window, cx| {
                app.capture();
                if target != 0 && app.projects[target].root != root {
                    return;
                }
                match result {
                    Ok(Ok(Some(path))) => match project::save_copy(&path, &text) {
                        Ok(()) => {
                            if clear && app.projects[target].work.chats[chat].note == text {
                                app.projects[target].work.chats[chat].clear_draft();
                                if target == app.index && app.project().selected == chat {
                                    app.display_chat(window, cx);
                                }
                            }
                            if target != 0 {
                                let _ = app.projects[target].browse(Path::new(""));
                            }
                            app.tell(if note {
                                "Draft saved to a new file."
                            } else {
                                "Copy saved. Original buffer kept."
                            });
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                            app.fail("That name already exists. Choose a new name.")
                        }
                        Err(e) => app.fail(e.to_string()),
                    },
                    Ok(Ok(None)) => {}
                    _ => app.fail("Could not open the save panel."),
                }
                cx.notify()
            });
        })
        .detach();
    }
}
