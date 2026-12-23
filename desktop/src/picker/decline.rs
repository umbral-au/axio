use super::*;

impl Axio {
    pub fn decline_target(&self, run: u64, request: u64) -> Option<&str> {
        let (id, review) = self.project().chat().agent.pending_review()?;
        (id == run && review.request == request).then_some(if review.shell() {
            &review.preview
        } else {
            &review.path
        })
    }

    pub fn decline_error(&self, run: u64, request: u64, note: &str) -> Option<&'static str> {
        if self.decline_target(run, request).is_none() {
            Some("This request is no longer waiting. No note was sent.")
        } else if note.is_empty() {
            Some("Tell the agent what to do instead.")
        } else if !agent::valid_decline_note(note) {
            Some(
                "Use one visible line up to 1,024 bytes. Avoid credentials and long unbroken strings.",
            )
        } else {
            None
        }
    }

    pub fn confirm_decline(
        &mut self,
        run: u64,
        request: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = (run, request);
        if self.decision_pending(window)
            || self.picker.as_ref().and_then(|p| p.decline) != Some(target)
        {
            return;
        }
        let Some(action) = self.decline_target(run, request) else {
            return;
        };
        let revision = self.field.revision();
        let input = self.field.text();
        let note = input.trim();
        if !agent::valid_decline_note(note) {
            return;
        }
        let detail = format!(
            "Send this note to the provider\n{note}\n\nThe note stays in the session's tool history. It grants no permission.\n\nDecline this action\n{action}"
        );
        let decision = window.prompt(
            PromptLevel::Warning,
            "Decline and send your note?",
            Some(&detail),
            &[
                PromptButton::cancel("Cancel"),
                PromptButton::new("Decline and send"),
            ],
            cx,
        );
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let send = matches!(decision.await, Ok(1));
            let _ = this.update_in(cx, move |app, window, cx| {
                app.confirming = false;
                if send {
                    if app.picker.as_ref().and_then(|p| p.decline) == Some(target)
                        && app.field.revision() == revision
                        && app.field.text() == input
                        && app.project_mut().chat_mut().agent.decline_with_note(
                            run,
                            request,
                            input.trim(),
                        )
                    {
                        app.dismiss_picker(window, cx);
                        app.focus_surface(window, cx);
                        app.follow_reply();
                    } else {
                        app.fail("The note or action changed. No note was sent.");
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
