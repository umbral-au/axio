// Recovery is explicit and edits the destination in memory only.
use super::*;

struct Destination {
    project: usize,
    chat: usize,
    file: Option<String>,
    revision: u64,
}

fn resolution_target(project: &Project, confirming: bool) -> Option<(String, String)> {
    let buffer = project.current()?;
    if confirming || buffer.conflict != Some(project::Conflict::Unavailable) {
        return None;
    }
    Some((project.active.clone()?, buffer.text.clone()))
}

#[test]
fn unavailable_files_wait_for_the_current_confirmation_to_finish() {
    let root = project::fixture();
    let mut p = Project::open(&root).unwrap();
    p.select("README.md").unwrap();
    assert!(resolution_target(&p, false).is_none());
    std::fs::remove_file(root.join("README.md")).unwrap();
    p.check_disk();
    assert!(resolution_target(&p, false).is_some());
    assert!(resolution_target(&p, true).is_none());
}

impl Axio {
    pub fn resolve_unavailable(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((file, draft)) = resolution_target(
            self.project(),
            self.confirming || window.has_active_prompt(),
        ) else {
            return;
        };
        let index = self.index;
        let revision = self.document.revision();
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!("Resolve unavailable file “{file}”?"),
            Some("Recreate writes the editor text only if the path is still empty. Discard closes this tab and loses its edits. Choose Keep to save a copy elsewhere."),
            &[
                PromptButton::cancel("Keep"),
                PromptButton::new("Recreate file"),
                PromptButton::new("Discard and close"),
            ], cx,
        );
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let choice = answer.await;
            let _ = this.update_in(cx, move |app, window, cx| {
                app.confirming = false;
                let Ok(choice @ (1 | 2)) = choice else {
                    return;
                };
                app.capture();
                if app.index != index
                    || app.document.revision() != revision
                    || app.project().active.as_ref() != Some(&file)
                    || app.project().current().is_none_or(|b| b.text != draft)
                {
                    app.fail("The editor changed. Resolution cancelled.");
                    cx.notify();
                    return;
                }
                let key = app.file_key();
                let result = if choice == 1 {
                    app.project_mut().recreate_file()
                } else {
                    app.project_mut().discard_unavailable()
                };
                match result {
                    Err(error) => {
                        app.project_mut().check_disk();
                        app.fail(format!("Buffer kept. {error}"));
                    }
                    Ok(()) => {
                        if choice == 2 {
                            app.document.forget(&key);
                        }
                        app.project_mut().review = false;
                        app.display(window, cx);
                        app.tell(if choice == 1 {
                            "File recreated"
                        } else {
                            "Buffer discarded"
                        });
                    }
                }
                cx.notify()
            });
        })
        .detach();
    }

    fn destination(&self, file: bool) -> Result<Destination, &'static str> {
        let p = self.project();
        if file && (!p.editing() || p.review || p.current().is_none_or(project::Buffer::dirty)) {
            return Err("Open an unmodified file in the editor to recover a copy.");
        }
        if !file && !p.chat().note.is_empty() {
            return Err("Recover into an empty draft. Start a new chat to keep this one.");
        }
        Ok(Destination {
            project: self.index,
            chat: p.selected,
            file: if file { p.active.clone() } else { None },
            revision: if file {
                self.document.revision()
            } else {
                self.editor.revision()
            },
        })
    }

    pub fn recover_copy(&mut self, file: bool, window: &mut Window, cx: &mut Context<Self>) {
        let target = match self.destination(file) {
            Ok(target) => target,
            Err(e) => {
                self.fail(e);
                return;
            }
        };
        let selection = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(
                if file {
                    "Recover edits"
                } else {
                    "Recover draft"
                }
                .into(),
            ),
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = match selection.await {
                Ok(Ok(Some(paths))) if paths.len() == 1 => {
                    cx.background_executor()
                        .spawn(async move { project::read_copy(&paths[0]) })
                        .await
                }
                Ok(Ok(_)) => return,
                _ => Err(std::io::Error::other("Could not open the draft picker.")),
            };
            let _ = this.update_in(cx, move |app, window, cx| {
                match result {
                    Err(e) => app.fail(e.to_string()),
                    Ok(text) => app.apply_copy(target, &text, window, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn apply_copy(
        &mut self,
        target: Destination,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.capture();
        let file = target.file.is_some();
        let view = if file { &self.document } else { &self.editor };
        if self.confirming
            || self.input.is_some()
            || self.picker.is_some()
            || !self.destination(file).is_ok_and(|now| {
                now.project == target.project && now.chat == target.chat && now.file == target.file
            })
            || !view.recover(target.revision, text)
        {
            self.fail("The destination changed. Nothing was replaced.");
            return;
        }
        self.capture();
        self.work_mut().expanded = false;
        if file {
            self.focus_surface(window, cx);
            self.tell(keys::hint(
                "Recovered edits. Review before saving. ⌘Z to undo.",
                "Recovered edits. Review before saving. Ctrl+Z to undo.",
            ));
        } else {
            if self.compact(window) {
                self.project_mut().dock = None;
            }
            self.focus_editor(window, cx);
            self.tell(keys::hint(
                "Draft recovered. ⌘Z to undo.",
                "Draft recovered. Ctrl+Z to undo.",
            ));
        }
        window.set_window_edited(self.projects.iter().any(Project::dirty));
    }
}
