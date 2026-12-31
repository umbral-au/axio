//! What a trial plays for its window, which is hidden. Windows can call it the
//! active one all the same, since a new size brings it to the front there. Both
//! trial programs have this, also the one with the Mac's own text.
use gpui::{App, Context, Window};
use std::cell::{Cell, RefCell};

type Watcher = Box<dyn Fn(&mut Window, &mut App)>;

thread_local! {
    pub static FRONT: Cell<bool> = const { Cell::new(true) };
    /// Whether a key finds a question that somebody has read already.
    pub static LOOKED: Cell<bool> = const { Cell::new(true) };
    /// How often the window really came to the front or went behind another.
    pub static CHANGES: Cell<usize> = const { Cell::new(0) };
    static WATCHER: RefCell<Option<Watcher>> = const { RefCell::new(None) };
}

/// Keeps what the latest question does when its window comes to the front, and
/// gives back what a real change does instead: nothing but count.
pub fn plays<V: 'static>(
    then: fn(&mut V, &mut Window, &mut Context<V>),
    cx: &Context<V>,
) -> fn(&mut V, &mut Window, &mut Context<V>) {
    let view = cx.weak_entity();
    WATCHER.set(Some(Box::new(move |window, cx| {
        let _ = view.update(cx, |view, cx| then(view, window, cx));
    })));
    |_, _, _| CHANGES.set(CHANGES.get() + 1)
}

/// The window comes to the front without a draw while it was behind. Says
/// whether anything watches for that.
pub fn comes_back(window: &mut Window, cx: &mut App) -> bool {
    let Some(watcher) = WATCHER.take() else {
        return false;
    };
    watcher(window, cx);
    WATCHER.set(Some(watcher));
    true
}
