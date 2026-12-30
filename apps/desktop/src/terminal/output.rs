//! What a person takes out of the terminal: a place to open, or lines for the draft.
use super::*;

#[derive(Clone, PartialEq)]
pub struct OutputTarget {
    project: usize,
    chat: usize,
    terminal: Option<u64>,
    snapshot: Option<gpui::FocusHandle>,
}

#[cfg(test)]
impl OutputTarget {
    pub fn sample() -> Self {
        Self {
            project: 1,
            chat: 0,
            terminal: None,
            snapshot: None,
        }
    }
}

impl Axio {
    pub fn output_target(&self, cx: &App) -> OutputTarget {
        OutputTarget {
            project: self.index,
            chat: self.project().selected,
            terminal: self.work().terminals.current(),
            snapshot: self
                .find
                .output
                .as_ref()
                .map(|view| view.view.focus_handle(cx)),
        }
    }

    fn finish_output_selection(&mut self) {
        self.close_find();
        // Revealing the editor or composer may resize the grid. Don't
        // report a successfully used selection as lost.
        self.work_mut().shell_mut().unwrap().selected.clear();
    }

    pub(super) fn open_output(
        &mut self,
        location: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = if let Some(token) = location {
            Ok(token)
        } else if let Some(reader) = &self.find.output {
            reader
                .selection()
                .and_then(|range| reader.text().get(range).map(str::to_owned))
                .ok_or("Select a file location in the terminal snapshot first.")
        } else {
            let t = self.work_mut().shell_mut().unwrap();
            t.selected
                .excerpt(t.parser.screen_mut())
                .map(|(_, text)| text)
        };
        match text.and_then(|s| self.project_mut().open_diagnostic(&s)) {
            Err(message) => self.tell(message),
            Ok(at) => {
                self.finish_output_selection();
                self.display(window, cx);
                if self.document.restore_location(at) {
                    let path = self.project().active.as_deref().unwrap();
                    let note = if self.project().current().unwrap().dirty() {
                        " · unsaved edits may have moved this line"
                    } else {
                        ""
                    };
                    self.tell(format!(
                        "Opened {path}:{}:{}{note}",
                        self.document.line(),
                        self.document.column()
                    ));
                } else {
                    self.tell("This editor position is unavailable.");
                }
            }
        }
    }

    pub(super) fn add_output(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let draft = self.project().chat().note.len();
        let block = if let Some(reader) = &self.find.output {
            reader
                .selection()
                .ok_or("Select text in the terminal snapshot first.")
                .and_then(|range| terminal::snapshot_draft(&reader.text(), range, draft))
        } else {
            let Some(t) = self.work_mut().shell_mut() else {
                return;
            };
            t.selected.draft(t.parser.screen_mut(), draft)
        };
        if self.append_to_draft(block, "Terminal selection added", window, cx) {
            self.finish_output_selection();
        }
    }
}
