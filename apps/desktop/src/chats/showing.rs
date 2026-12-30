//! Puts a chat's draft and its questions into the prompt.
use super::*;

impl Axio {
    pub(crate) fn fill_chat(&self, cx: &mut Context<Self>) {
        self.note_draft();
        let chat = self.project().chat();
        self.editor.set(
            &chat.note,
            if self.index == 0 {
                (0, "Draft")
            } else {
                (3, "Agent prompt")
            },
            chat.cursor,
            &format!("chat {} {}", self.index, self.project().selected),
            cx,
        );
        self.editor.set_prompts(&chat.recall());
    }

    pub(crate) fn display_chat(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.fill_chat(cx);
        self.focus_editor(window, cx);
    }
}
