//! The click of a screen reader.
use super::Press;
use gpui::{
    AccessibleAction, App, Div, ElementId, InteractiveElement, MouseButton, MouseDownEvent,
    MouseUpEvent, ParentElement, Pixels, PlatformInput, Point, Stateful,
    StatefulInteractiveElement, Styled, Window, canvas,
};
use std::{cell::Cell, rc::Rc};

/// Goes on every button that answers or acts at once. GPUI makes a click out of
/// that of a screen reader. Whoever uses one goes on with the keyboard, so here
/// it counts as a key.
pub fn for_readers(mut button: Stateful<Div>) -> Stateful<Div> {
    let id = button.interactivity().element_id.clone();
    let id = id.expect("a control has an id");
    let place = Rc::new(Cell::new(Point::default()));
    let drawn = place.clone();
    button
        .child(
            canvas(
                move |bounds, _, _| drawn.set(bounds.center()),
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
            reader_click(&id, place.get(), window, cx);
        })
}

/// Whether the press that goes on now is that of a screen reader.
pub fn by_reader(cx: &App) -> bool {
    cx.try_global::<Press>()
        .is_some_and(|press| press.reader.is_some())
}

/// Whether the click that goes on now is that of a screen reader on something else, which `control` only
/// covers. GPUI sends such a click to the middle of what was pressed, whatever is drawn there, and `control`
/// got the keyboard when the mouse went down. So it goes back to where it was.
pub fn reader_missed(control: &ElementId, window: &mut Window, cx: &mut App) -> bool {
    let press = cx.default_global::<Press>();
    let elsewhere = press.reader.as_ref() != Some(control);
    let missed = press.one_go.take_if(|_| elsewhere);
    if let Some(Some(had)) = &missed {
        window.focus(had, cx);
    }
    missed.is_some()
}

/// Sends the two events that GPUI would send, and says on which control they are.
pub fn reader_click(on: &ElementId, position: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let (button, click_count) = (MouseButton::Left, 1);
    let down = MouseDownEvent {
        button,
        position,
        click_count,
        ..Default::default()
    };
    let up = MouseUpEvent {
        button,
        position,
        click_count,
        ..Default::default()
    };
    cx.default_global::<Press>().reader = Some(on.clone());
    window.dispatch_event(PlatformInput::MouseDown(down), cx);
    window.dispatch_event(PlatformInput::MouseUp(up), cx);
    cx.default_global::<Press>().reader = None;
}
