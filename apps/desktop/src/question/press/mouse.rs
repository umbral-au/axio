//! The press of the mouse behind a click, and what may answer a question.
use super::Press;
use gpui::{App, ClickEvent, ElementId, MouseButton, MouseDownEvent, MouseUpEvent, Window};
use std::time::Instant;

/// The mouse button that went down last.
#[derive(Default)]
pub(super) struct Mouse {
    // When it went down, if that press can be an answer.
    at: Option<Instant>,
    // The answer it went down on.
    on: Option<ElementId>,
    // Whether the left one is down still.
    down: bool,
}

impl Mouse {
    // The second press of two was meant for what was there before, and the one
    // that brings the window to the front was meant for the window. Another
    // button ends an answer too, but the left one can be down still.
    pub(super) fn down(&mut self, event: &MouseDownEvent, to_front: bool, at: Instant) {
        let left = event.button == MouseButton::Left;
        self.at = (left && event.click_count == 1 && !to_front).then_some(at);
        if left {
            (self.on, self.down) = (None, true);
        }
    }

    pub(super) fn up(&mut self, event: &MouseUpEvent) {
        self.down &= event.button != MouseButton::Left;
    }

    // A key went down or came up. Nobody can tell which of two presses at once
    // was meant, so that of the mouse is no answer any more. Says whether it is
    // down on one, and then the key is none either.
    pub(super) fn meets_key(&mut self) -> bool {
        self.at = None;
        self.down && self.on.is_some()
    }
}

impl Press {
    // The mouse went down, wherever that was. The click can leave the keyboard on
    // an answer, so a key that is down gives none any more.
    pub(super) fn meets_mouse(&mut self) {
        if let Some(began) = &mut self.began {
            began.answers = false;
        }
    }

    // The press that is down now went down on this control, and a key that is
    // down too is no answer any more. A click that is over before the key comes
    // up is one: that key can belong to something else.
    fn down_on(&mut self, control: &ElementId) -> Option<Instant> {
        if let Some(began) = &mut self.began {
            began.answers = false;
        }
        self.mouse.on = Some(control.clone());
        self.mouse.at
    }

    // When the press behind a click on this control began, if that can be an
    // answer. It is one only once.
    fn start(&mut self, event: &ClickEvent, control: &ElementId) -> Option<Instant> {
        match event {
            ClickEvent::Keyboard(_) => self.tap.take(),
            // A release that got lost leaves an old press on the control, and
            // the click comes when a newer one ends there. Letting go of any
            // button ends in a click if the left one is down.
            ClickEvent::Mouse(_) => {
                let at = self.mouse.at.take();
                let single = event.standard_click() && event.click_count() == 1;
                let here = self.mouse.on.as_ref() == Some(control);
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

/// The mouse came up, wherever that was.
pub(super) fn came_up(event: &MouseUpEvent, _: &mut Window, cx: &mut App) {
    cx.default_global::<Press>().mouse.up(event);
}

/// The mouse went down on `control`. Says when, if that can be an answer.
pub fn mouse_went_down(control: &ElementId, cx: &mut App) -> Option<Instant> {
    cx.default_global::<Press>().down_on(control)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::question::counts;
    use gpui::{KeyboardClickEvent, MouseClickEvent, TouchClickEvent};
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
        assert_eq!(press.down_on(&run), Some(at(5)));
        let began = press.start(&single, &run);
        assert_eq!(began, Some(at(5)), "when it came up");
        let again = press.start(&single, &run);
        assert_eq!(again, None, "one press answered twice");
        let mut ends = |event: MouseDownEvent, to_front, click: &ClickEvent| {
            press.mouse.down(&event, to_front, at(1000));
            press.down_on(&run);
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
            press.down_on(&run);
            press.mouse.down(&down(1), false, at(2000));
            if let Some(other) = elsewhere {
                press.down_on(other);
            }
            let began = press.start(&single, &run);
            assert_eq!(began, None, "it began elsewhere: {elsewhere:?}");
        }

        // A key counts from when it went down too.
        press.mouse.up(&MouseUpEvent::default());
        let key = ClickEvent::Keyboard(KeyboardClickEvent::default());
        assert_eq!(press.start(&key, &run), None);
        press.down("enter", at(2000));
        press.up("enter", at(2090));
        assert_eq!(press.start(&key, &run), Some(at(2000)));

        // Both at once. The one that comes into the other ends it.
        let comes_up = |press: &mut Press| {
            press.mouse.up(&MouseUpEvent::default());
            press.start(&single, &run)
        };
        for (n, held) in [450, 90].into_iter().enumerate() {
            let from = 10_000 * (n as u64 + 1);
            press.down("space", at(from));
            press.mouse.down(&down(1), false, at(from + held - 10));
            press.down_on(&run);
            press.up("space", at(from + held));
            assert_eq!(press.start(&key, &run), None, "{held}: the key");
            assert_eq!(comes_up(&mut press), None, "{held}: the mouse");
        }
        press.mouse.down(&down(1), false, at(30_000));
        press.down_on(&run);
        for from in [30_200, 30_600] {
            press.down("space", at(from));
            press.up("space", at(from + 90));
            assert_eq!(press.start(&key, &run), None, "the mouse is still down");
        }
        assert_eq!(comes_up(&mut press), None, "keys came into it");
        // Not where the mouse is down on nothing, or came up beside the button.
        for beside in [true, false] {
            let from = if beside { 40_000 } else { 50_000 };
            press.mouse.down(&down(1), false, at(from));
            if !beside {
                press.down_on(&run);
                press.mouse.up(&MouseUpEvent::default());
            }
            press.down("space", at(from + 200));
            press.up("space", at(from + 290));
            assert_eq!(press.start(&key, &run), Some(at(from + 200)), "{beside}");
        }
        // A whole click while a key is down, which is no answer after it.
        press.down("space", at(60_000));
        press.mouse.down(&down(1), false, at(60_100));
        press.down_on(&run);
        assert_eq!(comes_up(&mut press), Some(at(60_100)));
        press.up("space", at(60_200));
        assert_eq!(press.start(&key, &run), None, "the key after a click");
        // Another button comes in, which ends the answer. The left one is still
        // down on it, also once the other one came up.
        let taps = |press: &mut Press, ms| {
            press.down("space", at(ms));
            press.up("space", at(ms + 90));
            press.start(&key, &run)
        };
        press.mouse.down(&down(1), false, at(70_000));
        press.down_on(&run);
        let mut right = down(1);
        right.button = MouseButton::Right;
        press.mouse.down(&right, false, at(70_100));
        assert_eq!(taps(&mut press, 70_200), None, "both are down");
        press.mouse.up(&MouseUpEvent {
            button: MouseButton::Right,
            ..Default::default()
        });
        assert_eq!(press.start(&other, &run), None, "it came up on the button");
        assert_eq!(taps(&mut press, 70_600), None, "the left one is down");
        assert_eq!(comes_up(&mut press), None, "another button came into it");
        assert_eq!(taps(&mut press, 71_000), Some(at(71_000)), "both are up");

        // Nothing says when a finger came down. It can be before the question
        // was there long enough.
        let touch = ClickEvent::Touch(TouchClickEvent::default());
        assert_eq!(Press::default().start(&touch, &run), None);
    }

    #[test]
    fn a_key_that_was_down_before_the_mouse_answers_nothing() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let run = ElementId::from("run");
        let key = ClickEvent::Keyboard(KeyboardClickEvent::default());
        for name in ["space", "enter"] {
            for button in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
                let mut press = Press::default();
                let click = MouseDownEvent {
                    button,
                    click_count: 1,
                    ..Default::default()
                };
                press.down(name, at(0));
                press.meets_mouse();
                press.mouse.down(&click, false, at(50));
                press.mouse.up(&MouseUpEvent {
                    button,
                    ..Default::default()
                });
                press.up(name, at(90));
                assert_eq!(press.start(&key, &run), None, "{name}, {button:?}");
                // What sends goes by its own rule, and the next press counts.
                assert!(press.pressed, "{name}, {button:?}");
                press.down(name, at(1000));
                press.up(name, at(1090));
                assert_eq!(press.start(&key, &run), Some(at(1000)));
            }
        }
    }
}
