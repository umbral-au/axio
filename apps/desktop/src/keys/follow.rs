//! What has to see a key before the shortcut that it runs.
use crate::question;
use gpui::{App, Global};

/// Whether the key that goes down now can be the shortcut of a list. A second
/// Return or Space can follow the first by accident.
#[derive(Default)]
struct Opens(bool);

impl Global for Opens {}

/// Goes before the first key. A menu, the mouse and an answer that arrives later
/// come without one.
pub fn follow(cx: &mut App) {
    question::follow_keys(cx);
    cx.intercept_keystrokes(|event, _, cx| {
        let key = &*event.keystroke.key;
        cx.default_global::<Opens>().0 = !matches!(key, "enter" | "space");
        // Runs once this key is dealt with, whatever became of it.
        cx.defer(|cx| cx.default_global::<Opens>().0 = false);
    })
    .detach();
}

/// Whether what opens right now does so with a key of its own.
pub fn opens(cx: &App) -> bool {
    cx.try_global::<Opens>().is_some_and(|key| key.0)
}
