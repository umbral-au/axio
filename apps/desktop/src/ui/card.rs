//! Where the keyboard goes once the card it was in goes away.
use super::*;

/// The controls of an approval or a question. Every card uses the same ones.
pub(crate) struct Card {
    pub(crate) choices: gpui::FocusHandle,
    /// The row of buttons, which has no Tab stop of its own.
    pub(crate) buttons: gpui::FocusHandle,
    last: Last,
}

/// What the last draw showed.
#[derive(Default)]
struct Last {
    /// The turn and the request.
    asked: Option<(u64, u64)>,
    /// Whether a click brought the keyboard to the buttons.
    clicked: bool,
}

impl Last {
    /// Whether the keyboard was among the buttons of a request that is gone.
    /// Whoever clicked one goes on writing instead.
    fn left(&mut self, now: Option<(u64, u64)>, among: bool, typed: bool) -> bool {
        self.clicked &= among && !typed;
        let last = std::mem::replace(&mut self.asked, now);
        among && !self.clicked && last.is_some() && last != now
    }
}

impl Card {
    pub(crate) fn new(cx: &App) -> Self {
        Self {
            choices: cx.focus_handle().tab_stop(true),
            buttons: cx.focus_handle(),
            last: Last::default(),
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
                app.card.last.clicked = window.default_prevented();
                // No button took it, so it belongs to the text around them.
                if !window.default_prevented() {
                    window.prevent_default();
                    app.focus_editor(window, cx);
                }
            }),
        )
    }

    /// The buttons go with their request. The next Return must not send a
    /// draft or answer the request that came instead.
    pub(super) fn leave_buttons(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.project().chat().agent.asks();
        let among = self.card.buttons.contains_focused(window, cx);
        let typed = window.last_input_was_keyboard();
        if self.card.last.left(now, among, typed) {
            self.focus_conversation(window, cx);
        }
    }

    /// Takes the keyboard where Return does nothing by itself.
    pub(super) fn focus_conversation(&self, window: &mut Window, cx: &mut Context<Self>) {
        let chat = !self.covered()
            && !self.work().expanded
            && (self.project().dock.is_none() || !self.compact(window));
        if chat {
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

    #[test]
    fn the_keyboard_leaves_the_buttons_of_a_request_that_is_gone() {
        let (one, two) = (Some((1, 4)), Some((1, 5)));
        let after = |clicked, now, among, typed| {
            let mut last = Last {
                asked: one,
                clicked,
            };
            let left = last.left(now, among, typed);
            assert_eq!(last.asked, now);
            left
        };
        for now in [None, two, Some((2, 4))] {
            assert!(after(false, now, true, true), "{now:?}");
            // The mouse can move after the key.
            assert!(after(false, now, true, false), "{now:?}");
            assert!(!after(false, now, false, true), "it was elsewhere");
            assert!(!after(true, now, true, false), "a click took it there");
            assert!(after(true, now, true, true), "a key came after the click");
        }
        assert!(!after(false, one, true, true), "the request is still there");
        // The controls of a chat without a request keep the keyboard.
        assert!(!Last::default().left(one, true, true));
        // A click counts only as long as the keyboard stays where it went.
        let mut last = Last {
            asked: one,
            clicked: true,
        };
        assert!(!last.left(one, false, false));
        assert!(last.left(None, true, false));
    }
}
