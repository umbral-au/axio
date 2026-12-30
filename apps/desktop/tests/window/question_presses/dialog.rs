//! Axio's own question, drawn in the front window as somebody sees it. The other
//! program has the system's for one that deletes nothing and gives no rights.
use super::super::front::{self, LOOKED};
use super::*;
use crate::decision;
use crate::window_trial::interaction::{self, Answer, BUTTONS};

struct Dialog {
    handle: WindowHandle<Axio>,
    wrong: Vec<String>,
}

fn read() {
    std::thread::sleep(READ);
}

pub fn moves(handle: WindowHandle<Axio>, wrong: Vec<String>, cx: &mut AsyncApp) -> Vec<String> {
    LOOKED.set(false);
    let mut it = Dialog { handle, wrong };
    // Larger text moves its buttons under the pointer.
    let mut answer = it.ask(cx);
    let before = it.discard(cx);
    read();
    it.text(cx, 150);
    let after = it.discard(cx);
    assert_ne!(before, after, "larger text moved nothing");
    interaction::click(handle, cx, after, 1);
    if !it.expect("moved right before a click", &mut answer, None) {
        read();
        interaction::click(handle, cx, after, 1);
        it.expect("a click on the new place", &mut answer, Some(Some(1)));
    }
    it.text(cx, 100);

    let mut answer = it.ask(cx);
    read();
    list_key(handle, cx, "tab");
    it.text(cx, 150);
    it.discard(cx);
    tap(handle, cx, "enter");
    if !it.expect("moved right before a key", &mut answer, None) {
        read();
        tap(handle, cx, "enter");
        it.expect("a key after it moved", &mut answer, Some(Some(1)));
    }
    it.text(cx, 100);

    // It is drawn again and again in the same place.
    let mut answer = it.ask(cx);
    let place = it.discard(cx);
    let end = Instant::now() + READ;
    while Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
        it.discard(cx);
    }
    interaction::click(handle, cx, place, 1);
    it.expect("drawn again in its place", &mut answer, Some(Some(1)));
    LOOKED.set(true);
    it.wrong
}

pub fn presses(handle: WindowHandle<Axio>, wrong: Vec<String>, cx: &mut AsyncApp) -> Vec<String> {
    LOOKED.set(false);
    let mut it = Dialog { handle, wrong };
    // The mouse stays down while the window is behind another one, which
    // draws nothing. Only what watches for the front can tell.
    let mut answer = it.ask(cx);
    let place = it.discard(cx);
    read();
    mouse(handle, cx, place, true, 1);
    it.away(cx);
    read();
    draw(handle, cx);
    mouse(handle, cx, place, false, 1);
    draw(handle, cx);
    if !it.expect("held while the window was away", &mut answer, None) {
        interaction::click(handle, cx, place, 1);
        it.expect("a click after that", &mut answer, Some(Some(1)));
    }

    // That press is over, but nobody saw the mouse let go. The next one
    // begins beside the panel and ends on the button.
    let mut answer = it.ask(cx);
    let place = it.discard(cx);
    read();
    mouse(handle, cx, place, true, 1);
    it.away(cx);
    draw(handle, cx);
    read();
    mouse(handle, cx, point(px(4.), px(4.)), true, 1);
    mouse(handle, cx, place, false, 1);
    draw(handle, cx);
    if !it.expect("an old press and a new one beside it", &mut answer, None) {
        interaction::click(handle, cx, place, 1);
        it.expect("a click after those", &mut answer, Some(Some(1)));
    }

    let mut answer = it.ask(cx);
    let mut place = it.discard(cx);
    read();
    // On X11, the first Tab after coming back can be one that is held.
    // Another key shows that it is not.
    list_key(handle, cx, "up");
    list_key(handle, cx, "tab");
    for (what, key_first) in AT_ONCE {
        // Right after another Space, a new one is no answer anyway.
        std::thread::sleep(Duration::from_millis(150));
        let state = AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| decision::latest_state(w, cx))
            .unwrap();
        if !state.ends_with("with the keyboard on \"Discard and close\".") {
            it.wrong.push(format!("{what}: {state}"));
        }
        key_and_mouse(handle, cx, place, key_first);
        if it.expect(what, &mut answer, None) {
            answer = it.ask(cx);
            place = it.discard(cx);
            read();
            list_key(handle, cx, "tab");
        }
    }
    // A whole click counts, also with a key down from before. A screen
    // reader can make it with one.
    down(handle, cx, "space", false);
    interaction::click(handle, cx, place, 1);
    it.expect("a click while a key is down", &mut answer, Some(Some(1)));
    up(handle, cx, "space");
    LOOKED.set(true);
    it.wrong
}

impl Dialog {
    fn ask(&self, cx: &mut AsyncApp) -> Answer {
        let answers = vec![("Discard and close", 1)];
        let answer = interaction::question(self.handle, cx, "Keep open", "Close it?", "", answers);
        // Twice, since the first draw can ask for another one.
        draw(self.handle, cx);
        draw(self.handle, cx);
        answer
    }

    // Draws once, and says where that put the button.
    fn discard(&self, cx: &mut AsyncApp) -> Point<Pixels> {
        AnyWindowHandle::from(self.handle)
            .update(cx, |_, w, _| w.refresh())
            .unwrap();
        draw(self.handle, cx);
        BUTTONS.take()[1].center()
    }

    fn text(&self, cx: &mut AsyncApp, percent: u64) {
        self.handle
            .update(cx, |app, _, _| {
                app.set_text_size(TextSize::read(percent).unwrap());
            })
            .unwrap();
    }

    fn away(&self, cx: &mut AsyncApp) {
        AnyWindowHandle::from(self.handle)
            .update(cx, |_, w, cx| {
                assert!(front::comes_back(w, cx), "nothing watches the window");
            })
            .unwrap();
    }

    fn expect(&mut self, what: &str, answer: &mut Answer, wanted: Option<Option<usize>>) -> bool {
        let found = interaction::answered(answer);
        if found != wanted {
            self.wrong.push(format!(
                "Axio’s own question, {what}: {found:?}, not {wanted:?}"
            ));
        }
        found.is_some()
    }
}
