//! Shows a project with its chat and file, and takes back what was typed in both.
use crate::*;

impl Axio {
    pub(crate) fn capture(&mut self) {
        self.capture_prompt();
        self.capture_layout();
        self.project_mut().record_visit();
        if self.project().editing() && !self.project().review {
            let selection = self.document.location();
            self.capture_file();
            self.project_mut().remember_selection(selection);
        }
    }

    pub(crate) fn display(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.chat_browser.keep_place();
        self.display_chat(window, cx);
        self.show_file(cx);
        self.focus_surface(window, cx);
        // Native editors may attach on the following frame.
        let at = window.focused(cx);
        let this = cx.weak_entity();
        window.on_next_frame(move |window, cx| {
            let _ = this.update(cx, |app, cx| app.focus_text_again(at, window, cx));
        });
        window.set_window_edited(self.projects.iter().any(Project::dirty));
        cx.notify();
    }

    /// Gives the text that has the keyboard the native one too, unless somebody
    /// moved it since. It never chooses another place: a file can be back beside
    /// the chat by now, and the next letter still belongs to the message box.
    pub(crate) fn focus_text_again(
        &self,
        at: Option<gpui::FocusHandle>,
        window: &Window,
        cx: &App,
    ) {
        for text in [&self.editor, &self.document] {
            if text.focused(window, cx) && at == Some(text.view.focus_handle(cx)) {
                text.focus_text();
            }
        }
    }

    /// Loads the file or its review, and leaves the keyboard where it is.
    pub(crate) fn show_file(&self, cx: &mut Context<Self>) {
        let p = self.project();
        if p.editing() {
            let buf = p.current().unwrap();
            if let Some(i) = p
                .tabs
                .iter()
                .position(|path| Some(path) == p.active.as_ref())
            {
                self.tabs_scroll.scroll_to_item(i);
            }
            if p.review {
                self.document
                    .review(project::diff(buf.baseline(), &buf.text), cx);
            } else {
                let cursor = p
                    .positions
                    .get(p.active.as_ref().unwrap())
                    .copied()
                    .unwrap_or(0);
                self.document
                    .set(&buf.text, (1, "File editor"), cursor, &self.file_key(), cx);
                // Save All may have written this file while another tab was active.
                self.sync_saved_file();
                self.document.wrap(!self.unwrapped);
            }
        }
    }
}
