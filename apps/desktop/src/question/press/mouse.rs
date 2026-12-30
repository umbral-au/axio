//! The press of the mouse behind a click, and what may answer a question.
use super::Press;
use gpui::{App, ClickEvent, ElementId, MouseButton, MouseDownEvent};
use std::time::Instant;

/// The mouse button that went down last.
#[derive(Default)]
pub(super) struct Mouse {
    // When it went down, if that press can be an answer.
    at: Option<Instant>,
    // The control it went down on.
    on: Option<ElementId>,
}

impl Mouse {
    // The second press of two was meant for what was there before, and the one
    // that brings the window to the front was meant for the window.
    pub(super) fn down(&mut self, event: &MouseDownEvent, to_front: bool, at: Instant) {
        let single = event.button == MouseButton::Left && event.click_count == 1;
        *self = Self {
            at: (single && !to_front).then_some(at),
            on: None,
        };
    }

    // The press that is down now went down on this control.
    fn down_on(&mut self, control: &ElementId) -> Option<Instant> {
        self.on = Some(control.clone());
        self.at
    }
}

impl Press {
    // When the press behind a click on this control began, if that can be an
    // answer. It is one only once.
    fn start(&mut self, event: &ClickEvent, control: &ElementId) -> Option<Instant> {
        match event {
            ClickEvent::Keyboard(_) => self.tap.take(),
            // A release that got lost leaves an old press on the control, and
            // the click comes when a newer one ends there. Letting go of any
            // button ends in a click if the left one is down.
            ClickEvent::Mouse(_) => {
                let Mouse { at, on } = std::mem::take(&mut self.mouse);
                let single = event.standard_click() && event.click_count() == 1;
                let here = on.is_some_and(|on| on == *control);
                at.filter(|_| single && here && !event.first_focus())
            }
            // Nothing says when a finger came down. GPUI sends this only on
            // iOS and the web.
            ClickEvent::Touch(_) => None,
        }
    }
}

/// When the press behind a click on `control` began, if it can be an answer: a
/// tap of Space or Return that nothing held, or a single click that went down
/// there and that nothing came into. Asking uses the press up.
pub fn began(event: &ClickEvent, control: &ElementId, cx: &mut App) -> Option<Instant> {
    cx.default_global::<Press>().start(event, control)
}

/// The mouse went down on `control`. Says when, if that can be an answer.
pub fn mouse_went_down(control: &ElementId, cx: &mut App) -> Option<Instant> {
    cx.default_global::<Press>().mouse.down_on(control)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::question::counts;
    use gpui::{KeyboardClickEvent, MouseClickEvent, MouseUpEvent, TouchClickEvent};
    use std::time::Duration;

    #[test]
    fn a_press_answers_only_what_could_be_answered_when_it_began() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        assert!(!counts(at(699), start) && counts(at(700), start));
        // What starts the time again ends a press that is down.
        assert!(!counts(at(800), at(810)) && !counts(at(800), at(100_000)));

        let down = |click_count| MouseDownEvent {
            click_count,
            ..Default::default()
        };
        let click = |click_count, button| {
            let up = MouseUpEvent {
                click_count,
                button,
                ..Default::default()
            };
            ClickEvent::Mouse(MouseClickEvent {
                down: down(click_count),
                up,
            })
        };
        let left = MouseButton::Left;
        let single = click(1, left);
        let (run, discard) = (ElementId::from("run"), ElementId::from("discard"));
        let mut press = Press::default();
        assert_eq!(press.start(&single, &run), None, "no press at all");
        press.mouse.down(&down(1), false, at(5));
        assert_eq!(press.mouse.down_on(&run), Some(at(5)));
        let began = press.start(&single, &run);
        assert_eq!(began, Some(at(5)), "when it came up");
        let again = press.start(&single, &run);
        assert_eq!(again, None, "one press answered twice");
        let mut ends = |event: MouseDownEvent, to_front, click: &ClickEvent| {
            press.mouse.down(&event, to_front, at(1000));
            press.mouse.down_on(&run);
            press.start(click, &run)
        };
        assert_eq!(ends(down(1), false, &single), Some(at(1000)));
        let other = click(1, MouseButton::Right);
        assert_eq!(ends(down(1), false, &other), None, "another button came up");
        // The second press of a double click, one of another button and one that
        // only brings the window to the front, which the click can say too.
        assert_eq!(ends(down(2), false, &click(2, left)), None);
        assert_eq!(ends(down(2), false, &single), None);
        let mut event = down(1);
        event.button = MouseButton::Right;
        assert_eq!(ends(event, false, &single), None);
        assert_eq!(ends(down(1), true, &single), None);
        let mut first = MouseClickEvent::default();
        (first.down.first_mouse, first.up.click_count) = (true, 1);
        assert_eq!(ends(down(1), false, &ClickEvent::Mouse(first)), None);

        // The release of the first press got lost. The next one began beside
        // the button or on another one, and ends on the first.
        for elsewhere in [None, Some(&discard)] {
            press.mouse.down(&down(1), false, at(1100));
            press.mouse.down_on(&run);
            press.mouse.down(&down(1), false, at(2000));
            if let Some(other) = elsewhere {
                press.mouse.down_on(other);
            }
            let began = press.start(&single, &run);
            assert_eq!(began, None, "it began elsewhere: {elsewhere:?}");
        }

        // A key counts from when it went down too.
        let key = ClickEvent::Keyboard(KeyboardClickEvent::default());
        assert_eq!(press.start(&key, &run), None);
        press.down("enter", at(2000));
        press.up("enter", at(2090));
        assert_eq!(press.start(&key, &run), Some(at(2000)));

        // Nothing says when a finger came down. It can be before the question
        // was there long enough.
        let touch = ClickEvent::Touch(TouchClickEvent::default());
        assert_eq!(Press::default().start(&touch, &run), None);
    }
}
