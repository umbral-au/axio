//! Shows another chat, and gives the one on screen a name.
use super::*;

/// What a name has to be.
const RULE: &str = "Use a single line of 1–80 characters.";

impl Axio {
    pub fn switch_to_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.archived = false;
        self.close_field();
        self.manage = false;
        let home = group::home(&self.projects, self.index);
        self.projects[home].collapsed = false;
        self.list_chats(home, cx);
        if self.compact(window) {
            self.project_mut().dock = None;
        }
        self.display_chat(window, cx);
        let this = cx.weak_entity();
        window.on_next_frame(move |window, cx| {
            let _ = this.update(cx, |app, cx| {
                if app.editor.focused(window, cx) {
                    app.focus_editor(window, cx);
                }
            });
        });
    }

    /// After a chat left the list, shows the first one of its heading.
    pub fn show_next_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let home = group::home(&self.projects, self.index);
        let rows = group::rows(&self.projects, home, "", false, (0, 0));
        if let Some(&(i, n)) = rows.first()
            && (i, n) != (self.index, self.project().selected)
        {
            self.index = i;
            self.project_mut().choose_chat(n);
            self.display(window, cx);
        }
    }

    /// Closes the text field in the sidebar, and what was wrong with a name goes
    /// with it.
    pub fn close_field(&mut self) {
        self.input = None;
        // Another error stays, since nobody may have read it yet.
        self.notice.problem.take_if(|problem| problem == RULE);
    }

    pub fn apply_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.field.text();
        let title = text.trim();
        if self.input != Some(Field::Rename) {
            return;
        }
        if (title.is_empty() && self.project().chat().custom_title.is_empty())
            || title.chars().count() > 80
            || title
                .chars()
                .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
        {
            self.fail(RULE);
            return;
        }
        if self.project().chat().label() != title {
            let chat = self.project_mut().chat_mut();
            chat.custom_title = title.into();
            self.remember_current(self.project().selected);
        }
        self.cancel_field(window, cx);
    }
}
