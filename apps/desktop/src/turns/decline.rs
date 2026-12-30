//! A note declining one request in a running turn.
use super::*;
use crate::Command;
use crate::picker::{List, Rows, list::Fill};
use crate::theme::{FOCUS_RING, PRIMARY, STATUS_WARNING_FG, SURFACE_INPUT};
use crate::ui::{button, button_in, column, muted, only_to_front, row};
use gpui::{Div, FontWeight, div};
use std::borrow::Cow;

pub(crate) struct Decline {
    pub(crate) run: u64,
    pub(crate) request: u64,
}

impl List for Decline {
    fn title(&self, _: &Axio) -> Cow<'static, str> {
        "Decline with note".into()
    }

    fn field(&self) -> (i32, &'static str) {
        (25, "Note for the agent")
    }

    fn writes(&self) -> bool {
        true
    }

    fn nothing(&self, _: &Rows, _: &Axio) -> &'static str {
        ""
    }

    fn fill(&self) -> Option<Fill> {
        // A note never becomes a search query, even while the user types it.
        Some(|_, _, _| {})
    }

    fn choice(&self, _: &Rows) -> Option<Command> {
        Some(Command::Turns(turns::Command::SendDecline(
            self.run,
            self.request,
        )))
    }
}

// Who reads a note, said below its field.
fn reads(agent: Option<&str>) -> String {
    let who = agent.unwrap_or("Your provider");
    format!("{who} receives this note. It stays in the session history.")
}

impl Axio {
    pub(crate) fn decline_panel(&self, note: &Decline, cx: &mut Context<Self>) -> Div {
        let (run, request) = (note.run, note.request);
        let input = self.field.text();
        let error = self.decline_error(run, request, input.trim());
        let action = self
            .decline_target(run, request)
            .unwrap_or("Request closed");
        column().flex_1().items_center().p(px(18.)).child(
            column()
                .w_full()
                .max_w(px(600.))
                .gap(px(10.))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(note.title(self).into_owned()),
                )
                .child(muted(action.to_owned()).truncate())
                .child(
                    row()
                        .h(px(42.))
                        .px(px(10.))
                        .rounded(px(9.))
                        .border_2()
                        .border_color(FOCUS_RING)
                        .bg(SURFACE_INPUT)
                        .child(
                            div()
                                .key_context(note.keys())
                                .flex_1()
                                .min_w_0()
                                .h(px(32.))
                                .child(self.field.view.clone()),
                        ),
                )
                .child(
                    muted(error.map_or_else(|| reads(self.note_reader()), str::to_owned))
                        .when(error.is_some() && !input.is_empty(), |s| {
                            s.text_color(STATUS_WARNING_FG)
                        }),
                )
                .child(
                    row()
                        .gap(px(6.))
                        .child(div().flex_1())
                        .child(button(
                            "cancel-note",
                            "Cancel",
                            None,
                            Command::CancelField,
                            cx,
                        ))
                        .when(error.is_none(), |s| {
                            let send = button_in(
                                PRIMARY,
                                "confirm-note",
                                "Review note…",
                                None,
                                Command::Turns(turns::Command::SendDecline(run, request)),
                                cx,
                            );
                            s.child(send.capture_any_mouse_down(only_to_front))
                        }),
                ),
        )
    }

    // The other agent that gets the note, unless it is a turn of Axio's own.
    fn note_reader(&self) -> Option<&str> {
        let (_, review) = self.project().chat().agent.pending_review()?;
        review.other.as_ref().map(|asks| &*asks.name)
    }

    fn decline_request(&self) -> Option<(u64, u64)> {
        let (note, _) = self.picker.as_ref()?.shown::<Decline>()?;
        Some((note.run, note.request))
    }

    pub fn decline_target(&self, run: u64, request: u64) -> Option<&str> {
        let (id, review) = self.project().chat().agent.pending_review()?;
        let waits = id == run && review.request == request && review.takes_note();
        waits.then_some(if review.shell() || review.other.is_some() {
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
        if self.decision_pending(window) || self.decline_request() != Some(target) {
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
        let to = self.note_reader().unwrap_or("the provider");
        let action: String = match action.char_indices().nth(4096) {
            Some((end, _)) => format!("{}…", &action[..end]),
            None => action.into(),
        };
        let detail = format!(
            "Send this note to {to}\n{note}\n\nThe note stays in the session's tool history. It grants no permission.\n\nDecline this action\n{action}"
        );
        let title = "Decline and send your note?";
        let decision = decision::ask(title, &detail, vec![("Decline and send", ())], window, cx);
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let send = decision.await.is_some();
            let _ = this.update_in(cx, move |app, window, cx| {
                app.confirming = false;
                if send {
                    if app.decline_request() == Some(target)
                        && app.field.revision() == revision
                        && app.field.text() == input
                        && app.project_mut().chat_mut().agent.decline_with_note(
                            run,
                            request,
                            input.trim(),
                        )
                    {
                        app.answered(target, cx);
                        app.dismiss_picker(window, cx);
                        app.leave_card(target, window, cx);
                        app.follow_reply();
                    } else if !app.say_unheard() {
                        app.fail("The note or action changed. No note was sent.");
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[test]
fn a_note_names_the_agent_that_gets_it() {
    let harbour = "Harbour receives this note. It stays in the session history.";
    assert_eq!(reads(Some("Harbour")), harbour);
    let own = "Your provider receives this note. It stays in the session history.";
    assert_eq!(reads(None), own);
}
