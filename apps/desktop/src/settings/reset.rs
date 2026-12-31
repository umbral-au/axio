//! Going back to how Axio was at first.
use super::*;
use crate::saved::delete::list;
use crate::voice::dictation_key::ALONE;
use drafts::notifications::Unsaved;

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
        back.extend(["spoken replies", "speaking to interrupt them"]);
    }
    let key = if ALONE { "key, " } else { "" };
    format!(
        "This resets {} and the {key}style and spelling for dictation, here and in new windows. Axio also forgets the last model you chose and when to notify you.\n\nChats, drafts, keys, sign-ins, dictation words, names and pins stay.",
        back.join(", ")
    )
}

/// Everything that the next start will not have as this window has it now.
fn stays_for_the_next_start(
    settings: Result<(), Unsaved>,
    model: bool,
    notifications: Result<(), Unsaved>,
) -> Option<String> {
    let model = if model { Ok(()) } else { Err(Unsaved::Failed) };
    let (mut failed, mut newer) = (Vec::new(), Vec::new());
    for (name, result) in [
        ("your settings", settings),
        ("the last model", model),
        ("when to notify you", notifications),
    ] {
        match result {
            Ok(()) => {}
            Err(Unsaved::Newer) => newer.push(name.to_owned()),
            Err(Unsaved::Failed) => failed.push(name.to_owned()),
        }
    }
    let mut said = Vec::new();
    if !failed.is_empty() {
        said.push(format!(
            "Axio couldn’t reset {} for its next start. Check the data folder, then reset again.",
            list(&failed)
        ));
    }
    if !newer.is_empty() {
        said.push(format!(
            "A newer version of Axio saved {}, and Axio leaves that as it is.",
            list(&newer)
        ));
    }
    if said.is_empty() {
        return None;
    }
    said.push("This window went back to the defaults.".into());
    Some(said.join(" "))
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
        let model = self.forget_choice();
        self.forget_notifications();
        let notifications = drafts::notifications::save(None, true);
        let settings = self.reset_preferences();
        let failed = self.choices.reset_failed.take();
        match stays_for_the_next_start(settings, model, notifications) {
            Some(said) => {
                self.choices.reset_failed = Some(said.clone());
                self.fail(said);
            }
            None => {
                if failed.is_some() && self.notice.problem == failed {
                    self.notice.problem = None;
                }
                self.tell("Your settings are back to their defaults.");
            }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reset_says_in_one_message_whatever_stays_for_the_next_start() {
        use Unsaved::{Failed, Newer};
        let said = |settings, model, notifications| {
            stays_for_the_next_start(settings, model, notifications).unwrap_or_default()
        };
        assert_eq!(said(Ok(()), true, Ok(())), "");
        assert_eq!(
            said(Err(Failed), false, Err(Failed)),
            "Axio couldn’t reset your settings, the last model and when to notify you for its next start. Check the data folder, then reset again. This window went back to the defaults."
        );
        assert_eq!(
            said(Err(Newer), false, Ok(())),
            "Axio couldn’t reset the last model for its next start. Check the data folder, then reset again. A newer version of Axio saved your settings, and Axio leaves that as it is. This window went back to the defaults."
        );
        assert_eq!(
            said(Err(Newer), true, Err(Newer)),
            "A newer version of Axio saved your settings and when to notify you, and Axio leaves that as it is. This window went back to the defaults."
        );
    }

    #[test]
    fn the_question_names_only_what_this_build_resets() {
        let question = goes_back_and_stays();
        for name in ["spoken replies", "speaking to interrupt them"] {
            assert_eq!(
                question.contains(name),
                cfg!(feature = "voice-local"),
                "{name}"
            );
        }
        assert_eq!(question.contains("startup files"), cfg!(unix));
        assert_eq!(question.contains("the key, style"), ALONE);
    }
}
