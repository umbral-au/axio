//! Going back to how Axio was at first.
use super::*;

/// What goes back and what stays, for the question.
fn goes_back_and_stays() -> String {
    let mut back = vec![
        "text size",
        "the sidebar",
        "pane sizes",
        "line wrapping",
        "background signals",
    ];
    if cfg!(unix) {
        back.push("terminal startup files");
    }
    back.push("what Return does");
    if cfg!(feature = "voice-local") {
        back.push("spoken replies");
    }
    format!(
        "This resets {} and the key, style and spelling for dictation, here and in new windows. Axio also forgets the last model you chose and when to notify you.\n\nChats, drafts, keys, sign-ins, dictation words, names and pins stay.",
        back.join(", ")
    )
}

impl Axio {
    pub(super) fn reset_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let answer = decision::ask(
            "Reset settings?",
            &goes_back_and_stays(),
            vec![("Reset", ())],
            window,
            cx,
        );
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let reset = answer.await.is_some();
            let _ = this.update_in(cx, move |app, window, cx| {
                app.confirming = false;
                if reset {
                    app.reset_now(window);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn reset_now(&mut self, window: &mut Window) {
        let mut done = self.remember_choice(&Default::default());
        self.forget_notifications();
        done &= drafts::notifications::save(None, true).is_ok();
        if !done {
            self.fail(
                "Axio couldn’t forget the last model or when to notify you. Check the data folder.",
            );
        }
        if self.reset_preferences() && done {
            self.tell("Your settings are back to their defaults.");
        }
        self.space.reset();
        self.look_outside();
        if self.project().editing() && !self.project().review {
            self.document.wrap(!self.unwrapped);
        }
        self.capture_layout();
        window.refresh();
    }
}
