// Recovery is explicit and edits the destination in memory only.
use super::*;

struct Destination {
    project: usize,
    chat: usize,
    file: Option<String>,
    revision: u64,
}

pub(super) struct Resolution {
    file: String,
    buffer: project::Buffer,
    owner: usize,
    revision: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum FileAction {
    Keep,
    Save,
    Discard,
    Recreate,
    Review,
}

impl FileAction {
    fn button(self) -> PromptButton {
        match self {
            Self::Keep => PromptButton::cancel("Keep open"),
            Self::Review => PromptButton::new("Review changes"),
            Self::Save => PromptButton::new("Save and close"),
            Self::Discard => PromptButton::new("Discard and close"),
            Self::Recreate => PromptButton::new("Recreate file"),
        }
    }
}

// On macOS Return uses the first button, Space the last non-cancel button.
fn actions(conflict: Option<&project::Conflict>) -> [FileAction; 3] {
    use FileAction::*;
    let primary = match conflict {
        None => Save,
        Some(project::Conflict::Changed(_)) => Review,
        Some(project::Conflict::Unavailable) => Recreate,
    };
    [Keep, Discard, primary]
}

#[test]
fn discard_is_neither_the_default_nor_the_initial_space_action() {
    for conflict in [
        None,
        Some(project::Conflict::Changed("disk".into())),
        Some(project::Conflict::Unavailable),
    ] {
        let choices = actions(conflict.as_ref());
        assert_eq!(choices[0], FileAction::Keep);
        assert!(choices.contains(&FileAction::Discard));
        assert_ne!(choices.last(), Some(&FileAction::Discard));
    }
}

fn resolution_target(project: &Project, confirming: bool) -> Option<(String, project::Buffer)> {
    let buffer = project.current()?;
    if confirming || (!buffer.dirty() && buffer.conflict != Some(project::Conflict::Unavailable)) {
        return None;
    }
    Some((project.active.clone()?, buffer.clone()))
}

#[test]
fn edited_tabs_offer_a_close_decision_even_when_the_disk_has_changed() {
    let root = project::fixture();
    let mut p = Project::open(&root).unwrap();
    p.select("README.md").unwrap();
    p.edit("unsaved 🪸".into());
    assert!(p.close_file().is_err());
    assert!(
        resolution_target(&p, false).is_some(),
        "missing close decision"
    );
    assert!(resolution_target(&p, true).is_none());
    std::fs::write(root.join("README.md"), "external edits").unwrap();
    assert!(p.close_file().is_err());
    assert!(resolution_target(&p, false).is_some());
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
    pub(super) fn file_resolution(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Resolution> {
        let (file, buffer) = resolution_target(self.project(), self.decision_pending(window))?;
        // Closing Find may have detached the focused field. Give the
        // native prompt a live responder to return to on cancellation.
        self.focus_surface(window, cx);
        Some(Resolution {
            file,
            buffer,
            owner: self.index,
            revision: self.document.revision(),
        })
    }

    pub fn resolve_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.file_resolution(window, cx) else {
            return;
        };
        let file = &target.file;
        let buttons = actions(target.buffer.conflict.as_ref()).map(FileAction::button);
        let (title, detail) = match target.buffer.conflict {
            Some(project::Conflict::Unavailable) => (
                format!("Resolve unavailable file “{file}”?"),
                "Recreate writes the editor text only if the path is still empty. Discard closes this tab and loses its edits. Keep it open to save a copy elsewhere.",
            ),
            Some(project::Conflict::Changed(_)) => (
                format!("Discard edits to “{file}”?"),
                "The file changed on disk. Discard closes this tab and keeps the disk version. Keep it open to review or save a copy.",
            ),
            None => (
                format!("Save changes to “{file}”?"),
                "Discard closes this tab and loses its unsaved edits.",
            ),
        };
        let answer = window.prompt(PromptLevel::Warning, &title, Some(detail), &buttons, cx);
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let choice = answer.await.ok();
            let _ = this.update_in(cx, move |app, window, cx| {
                app.confirming = false;
                app.finish_file_resolution(target, choice, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn finish_file_resolution(
        &mut self,
        target: Resolution,
        choice: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(action) = choice
            .and_then(|i| actions(target.buffer.conflict.as_ref()).get(i).copied())
            .filter(|a| *a != FileAction::Keep)
        else {
            return;
        };
        self.capture();
        if self.index != target.owner
            || self.document.revision() != target.revision
            || !self.project().editing()
            || self.project().active.as_ref() != Some(&target.file)
            || self.project().current() != Some(&target.buffer)
        {
            self.fail("The editor changed. Resolution cancelled.");
            return;
        }
        if action == FileAction::Review {
            self.project_mut().check_disk();
            self.project_mut().review = true;
            self.display(window, cx);
            return;
        }
        let key = self.file_key();
        let recreate = action == FileAction::Recreate;
        let save = action == FileAction::Save;
        let result = if recreate {
            self.project_mut().recreate_file()
        } else if target.buffer.conflict == Some(project::Conflict::Unavailable) {
            self.project_mut().discard_unavailable()
        } else {
            self.project_mut()
                .close_edited(&target.file, &target.buffer, save)
        };
        match result {
            Err(error) => {
                self.project_mut().check_disk();
                self.fail(format!("Buffer kept. {error}"));
            }
            Ok(()) => {
                if !recreate {
                    self.document.forget(&key);
                }
                self.project_mut().review = false;
                self.display(window, cx);
                if !self.project().editing() {
                    self.file_browser.clear_hover();
                }
                self.refresh_visible(window, cx);
                window.set_window_edited(self.projects.iter().any(Project::dirty));
                self.tell(if recreate {
                    "File recreated"
                } else if save {
                    "Saved and closed"
                } else {
                    "Buffer discarded"
                });
            }
        }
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
        if !crate::ask::allowed() {
            return;
        }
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
