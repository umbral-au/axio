//! Where the keyboard goes once the card it was in goes away.
use super::*;

/// The controls of an approval or a question. Every card uses the same ones.
pub(crate) struct Card {
    pub(crate) choices: gpui::FocusHandle,
    /// The row of buttons, which has no Tab stop of its own.
    pub(crate) buttons: gpui::FocusHandle,
    last: Last<gpui::FocusHandle>,
    /// The request that somebody answered last with a whole click.
    clicked: Option<Request>,
}

/// The turn and the request that it asked with.
type Request = (u64, u64);

/// What the last draw showed.
struct Last<Control> {
    asked: Option<Request>,
    /// The control of the card that has the keyboard, or gets it back once
    /// what is in front closes, and the request that it was for.
    on: Option<(Control, Request)>,
}

impl<Control: PartialEq> Last<Control> {
    /// The request that is gone while the keyboard is on a control for it,
    /// also if another one took its place. `on` is that control, and
    /// `returns` tells to which one the keyboard may still come back.
    fn left(
        &mut self,
        now: Option<Request>,
        on: Option<Control>,
        returns: impl Fn(&Control) -> bool,
    ) -> Option<Request> {
        let shown = std::mem::replace(&mut self.asked, now);
        let Some(on) = on else {
            self.on.take_if(|(control, _)| !returns(control));
            return None;
        };
        let before = self.on.take_if(|(control, _)| *control == on);
        let asked = before.map(|(_, asked)| asked).or(shown).or(now);
        self.on = now.filter(|now| asked == Some(*now)).map(|now| (on, now));
        asked.filter(|_| self.on.is_none())
    }

    /// The keyboard may be on this control since the last draw, and about to
    /// leave it for something in front.
    fn note(&mut self, control: Control) {
        if self.on.as_ref().is_none_or(|(on, _)| *on != control) {
            self.on = self.asked.map(|asked| (control, asked));
        }
    }

    /// The request that this control of the card was for. It is gone now.
    fn lost(&mut self, control: Option<Control>) -> Option<Request> {
        let lost = self.on.take_if(|(on, _)| control.as_ref() == Some(on));
        lost.map(|(_, asked)| asked)
    }
}

impl Card {
    pub(crate) fn new(cx: &App) -> Self {
        Self {
            choices: cx.focus_handle().tab_stop(true),
            buttons: cx.focus_handle(),
            last: Last {
                asked: None,
                on: None,
            },
            clicked: None,
        }
    }
}

impl Axio {
    /// Notices when the keyboard is among the buttons of a card.
    pub(super) fn card_buttons(&self, buttons: Div, cx: &mut Context<Self>) -> Div {
        if self.project().chat().agent.asks().is_none() {
            return buttons;
        }
        buttons.track_focus(&self.card.buttons).on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(|app, _, window, cx| {
                // No button took it, so it belongs to the text around them.
                if !window.default_prevented() {
                    window.prevent_default();
                    app.focus_editor(window, cx);
                }
            }),
        )
    }

    /// The controls go with their request. The next Return must not send a
    /// draft, change a file or answer the request that came instead.
    pub(super) fn follow_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.project().chat().agent.asks();
        let focused = window.focused(cx);
        // What is in front gives the keyboard back when it closes.
        let front = [
            self.picker.as_ref().and_then(|picker| picker.restore()),
            self.page.as_ref().and_then(|page| page.restore()),
            focused.as_ref(),
        ];
        let asks = window.has_active_prompt();
        let returns = |control: &gpui::FocusHandle| asks || front.contains(&Some(control));
        let on = self.on_card(window, cx);
        if let Some(request) = self.card.last.left(now, on, returns) {
            self.leave_card(request, window, cx);
        }
    }

    // The control of the card that has the keyboard.
    fn on_card(&self, window: &Window, cx: &App) -> Option<gpui::FocusHandle> {
        let inside = self.card.buttons.contains_focused(window, cx)
            || self.card.choices.contains_focused(window, cx)
            || self.answer.focused(window, cx);
        window.focused(cx).filter(|_| inside)
    }

    /// Whether this is a control of the card, also with something in front of it.
    pub(crate) fn of_card(&self, at: &gpui::FocusHandle, window: &Window, cx: &App) -> bool {
        let noted = self.card.last.on.as_ref().map(|(control, _)| control);
        noted == Some(at) || self.on_card(window, cx).as_ref() == Some(at)
    }

    /// Keeps the control that has the keyboard, and the request that it was
    /// drawn for. A whole click can come between two draws.
    pub(super) fn note_card(&mut self, window: &Window, cx: &App) {
        if let Some(control) = self.on_card(window, cx) {
            self.card.last.note(control);
        }
    }

    /// The keyboard was on something that is no longer there. Says whether
    /// that was a control of the card, and then takes it to a safe place.
    pub(crate) fn lost_card(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let lost = self.card.last.lost(window.focused(cx));
        if let Some(request) = lost {
            self.leave_card(request, window, cx);
        }
        lost.is_some()
    }

    /// Goes right after an answer that the agent gets. A click that answered
    /// nothing, such as one on Cancel, must not count as one.
    pub(crate) fn answered(&mut self, request: Request, cx: &App) {
        self.card.clicked = question::clicked(cx).then_some(request);
    }

    /// Whoever answers this request with a click goes on writing the message,
    /// if it is on screen. After anything else the next key must do nothing. An
    /// open file or the terminal is never the next place.
    pub(crate) fn leave_card(&self, request: Request, window: &mut Window, cx: &mut Context<Self>) {
        if self.page.is_some() {
            self.focus_surface(window, cx);
        } else if self.card.clicked == Some(request) && self.has_chat(window) {
            self.focus_editor(window, cx);
            // The key that comes next can be looked at before a frame tells
            // that the keyboard is there.
            self.send_key.came();
        } else {
            self.focus_conversation(window, cx);
        }
    }

    /// Takes the keyboard where Return does nothing by itself.
    pub(crate) fn focus_conversation(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_chat(window) {
            self.transcript.leave_link();
            window.focus(&self.transcript.view.focus_handle(cx), cx);
        } else {
            window.focus(&self.focus, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: Option<Request> = Some((1, 4));
    // The next request, none, and one of another turn.
    const OTHERS: [Option<Request>; 3] = [Some((1, 5)), None, Some((2, 4))];

    fn at(control: Option<char>) -> Last<char> {
        Last {
            asked: ONE,
            on: control.zip(ONE),
        }
    }

    #[test]
    fn the_keyboard_leaves_the_buttons_of_a_request_that_is_gone() {
        for now in OTHERS {
            for before in [None, Some('a'), Some('b')] {
                let mut last = at(before);
                let left = last.left(now, Some('a'), |_| false);
                assert_eq!(left, ONE, "{before:?} {now:?}");
                assert_eq!((last.asked, last.on), (now, None));
            }
            let left = at(Some('a')).left(now, None, |_| false);
            assert_eq!(left, None, "it was elsewhere");
        }
        let mut last = at(None);
        let left = last.left(ONE, Some('a'), |_| false);
        assert_eq!(left, None, "it is still there");
        assert_eq!(last.on, Some('a').zip(ONE));
        // The controls of a chat without a request keep the keyboard, also
        // when one comes.
        let mut last = Last {
            asked: None,
            on: None,
        };
        assert_eq!(last.left(None, Some('a'), |_| false), None);
        assert_eq!(last.left(ONE, Some('a'), |_| false), None);
        assert_eq!(last.on, Some('a').zip(ONE));
    }

    #[test]
    fn a_button_that_gets_the_keyboard_back_is_still_that_of_its_request() {
        for now in OTHERS {
            let mut last = at(Some('a'));
            // A list is in front while the request goes, for a few draws.
            for _ in 0..3 {
                assert_eq!(last.left(now, None, |control| *control == 'a'), None);
            }
            let mut gone = at(Some('a'));
            assert_eq!(gone.left(now, None, |control| *control == 'a'), None);
            assert_eq!(last.left(now, Some('a'), |_| false), ONE, "{now:?}");
            assert_eq!((gone.lost(Some('b')), gone.lost(Some('a'))), (None, ONE));
            assert_eq!(gone.lost(Some('a')), None, "only once");
        }
    }

    #[test]
    fn a_button_that_was_clicked_between_two_draws_is_known() {
        for now in OTHERS {
            let mut last = at(None);
            last.note('a');
            assert_eq!(last.left(now, None, |control| *control == 'a'), None);
            assert_eq!(last.left(now, Some('a'), |_| false), ONE, "{now:?}");
        }
        // The request came after the draw that the click was made on.
        let mut last = Last {
            asked: None,
            on: None,
        };
        last.note('a');
        assert_eq!(last.on, None);
        // One that had the keyboard before belongs to the request of then.
        let mut last = at(Some('a'));
        last.asked = OTHERS[0];
        last.note('a');
        assert_eq!(last.on, Some('a').zip(ONE));
    }

    #[test]
    fn a_button_chosen_later_belongs_to_the_request_it_is_for_then() {
        let mut last = at(Some('a'));
        let next = Some((1, 5));
        assert_eq!(last.left(next, None, |_| false), None);
        assert_eq!(last.left(next, Some('a'), |_| false), None);
        assert_eq!(last.on, Some('a').zip(next));
        assert_eq!(last.lost(None), None);
    }
}
