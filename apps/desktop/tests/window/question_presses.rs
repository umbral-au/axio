//! Which press answers a question: one that began once the question could be
//! answered, if it stayed so since. The same for an agent's action, for its
//! question with choices and for a question of Axio's own. Two trials, since
//! each question waits until it can be answered.
use super::navigation::clicks::draw;
use super::navigation::rights::{down, up};
use super::stand_in::{Turn, act, mouse, ready, room, until};
use super::{drawn, front::FRONT, list_key};
use crate::keys::hint;
use crate::question::READ;
use crate::{Axio, Command, prompt, terminal, theme::TextSize, turns};
use gpui::{
    AnyWindowHandle, AsyncApp, Bounds, Context, ElementId, KeyDownEvent, KeyUpEvent, Keystroke,
    MouseButton, MouseMoveEvent, Pixels, PlatformInput, Point, Size, Window, WindowHandle, point,
    px,
};
use serde_json::json;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug)]
enum Kind {
    Action,
    Question,
}

const KINDS: [Kind; 2] = [Kind::Action, Kind::Question];

/// How a key and the mouse can be down at once, with neither of them over when
/// the other one comes. With a time, the key is first, and down for so long.
const AT_ONCE: [(&str, Option<Duration>); 3] = [
    (
        "a held key, and the mouse before it came up",
        Some(Duration::from_millis(450)),
    ),
    (
        "a key, and the mouse before it came up",
        Some(Duration::ZERO),
    ),
    ("the mouse, and a key before it came up", None),
];

struct Presses {
    handle: WindowHandle<Axio>,
    turn: Turn,
    // The number of the question on screen.
    asked: u64,
    said: u64,
    // All that went wrong, so that one run tells everything.
    wrong: Vec<String>,
}

/// The buttons move, or words arrive and they stay. Each text view lays the
/// chat out itself, so this one runs with both.
pub async fn moves(handle: WindowHandle<Axio>, target: Size<Pixels>, cx: &mut AsyncApp) {
    let mut presses = Presses::new(handle, target, cx).await;
    for kind in KINDS {
        presses.moves(kind, cx).await;
        presses.stays(kind, cx).await;
        presses.words(kind, cx).await;
    }
    presses.turn.leave(handle, cx);
    let wrong = presses.wrong;
    #[cfg(feature = "window-trial")]
    let wrong = dialog::moves(handle, wrong, cx);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    eprintln!("Questions that move passed.");
}

/// A press that is too early, or older than the time in which it could count.
pub async fn presses(handle: WindowHandle<Axio>, target: Size<Pixels>, cx: &mut AsyncApp) {
    let mut presses = Presses::new(handle, target, cx).await;
    presses.held(cx).await;
    presses.lost(cx).await;
    presses.before_stop(cx).await;
    presses.at_once(cx).await;
    presses.early(cx).await;
    presses.then_return(cx).await;
    presses.undrawn(cx).await;
    presses.repeats(cx).await;
    presses.allows(cx).await;
    presses.chooses(cx).await;
    presses.turn.leave(handle, cx);
    let wrong = presses.wrong;
    #[cfg(feature = "window-trial")]
    let wrong = dialog::presses(handle, wrong, cx);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    eprintln!("Presses on questions passed.");
}

fn send(handle: WindowHandle<Axio>, cx: &mut AsyncApp, event: PlatformInput) {
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| w.dispatch_event(event, cx))
        .unwrap();
}

fn tap(handle: WindowHandle<Axio>, cx: &mut AsyncApp, key: &'static str) {
    comes_up(handle, cx, key, false);
}

// A key goes down, marked as a repeat or not, and comes up. X11 marks none.
fn comes_up(handle: WindowHandle<Axio>, cx: &mut AsyncApp, key: &'static str, is_held: bool) {
    let keystroke = Keystroke::parse(key).unwrap();
    let down = KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held,
        prefer_character_input: false,
    };
    send(handle, cx, PlatformInput::KeyDown(down));
    send(handle, cx, PlatformInput::KeyUp(KeyUpEvent { keystroke }));
    draw(handle, cx);
}

// After a key, GPUI takes no click until the pointer moves.
fn drag(handle: WindowHandle<Axio>, cx: &mut AsyncApp, position: Point<Pixels>) {
    let moved = MouseMoveEvent {
        position,
        pressed_button: Some(MouseButton::Left),
        ..Default::default()
    };
    send(handle, cx, PlatformInput::MouseMove(moved));
    draw(handle, cx);
}

// Both on the button at `place`, which has the keyboard.
fn key_and_mouse(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    place: Point<Pixels>,
    key_first: Option<Duration>,
) {
    if let Some(time) = key_first {
        down(handle, cx, "space", false);
        std::thread::sleep(time);
    }
    mouse(handle, cx, place, true, 1);
    if key_first.is_none() {
        down(handle, cx, "space", false);
    }
    up(handle, cx, "space");
    drag(handle, cx, place);
    mouse(handle, cx, place, false, 1);
    draw(handle, cx);
}

async fn wait(cx: &AsyncApp, time: Duration) {
    cx.background_executor().timer(time).await;
}

// Counts from before the question was drawn. A timer could come late on a slow
// computer, and then the press would be in time.
fn too_early(asked: Instant) {
    let time = Duration::from_millis(500).saturating_sub(asked.elapsed());
    std::thread::sleep(time);
}

impl Presses {
    async fn new(handle: WindowHandle<Axio>, target: Size<Pixels>, cx: &mut AsyncApp) -> Self {
        let turn = Turn::new(handle, "review", cx);
        room(handle, target, cx).await;
        Self {
            handle,
            turn,
            asked: 0,
            said: 0,
            wrong: Vec::new(),
        }
    }

    fn expect(&mut self, what: &str, found: bool, wanted: bool) {
        if found != wanted {
            let did = if found { "counted" } else { "did nothing" };
            self.wrong.push(format!("{what}: the press {did}"));
        }
    }

    fn answered(&self) -> bool {
        self.turn.answer(self.asked).is_some()
    }

    /// The agent asks the next one, whose answer waits for one press.
    async fn ask(&mut self, kind: Kind, cx: &mut AsyncApp) -> ElementId {
        self.asked += 1;
        let (handle, n) = (self.handle, self.asked);
        let folder = |app: &Axio, _: &gpui::App| app.project().root.canonicalize().unwrap();
        let folder = handle.read_with(cx, folder).unwrap();
        self.turn.says(match kind {
            Kind::Action => json!({"type":"desktop.review","request":n,"tool":"agent","kind":"run",
                "title":"Run a command","action":"make low","outside":false,"repeat":true,
                "folder":folder,"note":true,"why":"To see the tide."}),
            Kind::Question => json!({"type":"desktop.question","request":n,"questions":[
                {"text":"Which table?","options":[{"label":"The long one"},{"label":"The short one"}]}]}),
        });
        until(handle, cx, "the question", |app| {
            app.project()
                .chat()
                .agent
                .asks()
                .is_some_and(|it| it.1 == n)
        })
        .await;
        let run = handle
            .update(cx, |app, _, _| {
                let run = app.project().chat().agent.asks().unwrap().0;
                if let Kind::Question = kind {
                    app.choose_option(run, n, 0, 0);
                }
                run
            })
            .unwrap();
        draw(handle, cx);
        let id = match kind {
            Kind::Action => format!("approve-{run}-{n}"),
            Kind::Question => format!("send-answers-{run}-{n}-0"),
        };
        ElementId::Name(id.into())
    }

    // Draws once and says where that put it.
    fn bounds(&self, cx: &mut AsyncApp, id: &ElementId) -> Bounds<Pixels> {
        let place = drawn(self.handle, cx, id);
        place.unwrap_or_else(|| panic!("{id:?} is not drawn"))
    }

    fn place(&self, cx: &mut AsyncApp, id: &ElementId) -> Point<Pixels> {
        self.bounds(cx, id).center()
    }

    // Down and up at the same moment, as from a screen reader, on what was
    // drawn last.
    fn click_at(&self, cx: &mut AsyncApp, place: Point<Pixels>) {
        for down in [true, false] {
            mouse(self.handle, cx, place, down, 1);
        }
    }

    fn click(&self, cx: &mut AsyncApp, id: &ElementId) {
        let place = self.place(cx, id);
        self.click_at(cx, place);
        draw(self.handle, cx);
    }

    // The press comes right after the first draw that has the change. One more
    // draw would hide a time that starts again too late.
    fn right_after(
        &mut self,
        what: &str,
        id: &ElementId,
        before: Bounds<Pixels>,
        cx: &mut AsyncApp,
    ) -> bool {
        let after = self.bounds(cx, id);
        self.click_at(cx, after.center());
        let moved = after != before;
        eprintln!("{what} moved the buttons: {moved}");
        let answered = self.answered();
        self.expect(&format!("{what} right after"), answered, !moved);
        draw(self.handle, cx);
        moved
    }

    // The window goes behind another one and comes back, and is drawn only then.
    fn away(&self, cx: &mut AsyncApp) {
        for front in [false, true] {
            FRONT.set(front);
            self.handle
                .update(cx, |app, w, cx| {
                    app.switched_window(w, cx);
                    // The trial's own window is never the active one.
                    if front {
                        app.back_from_another_app(w, cx);
                    }
                })
                .unwrap();
        }
        draw(self.handle, cx);
    }

    /// The next proper press answers, whatever the one before it did.
    async fn finish(&mut self, what: &str, id: &ElementId, cx: &mut AsyncApp) {
        if !self.answered() {
            ready(self.handle, cx).await;
            self.click(cx, id);
            let answered = self.answered();
            self.expect(&format!("{what}, then a proper press"), answered, true);
        }
        let n = self.asked;
        if self.answered() {
            until(self.handle, cx, "the end of the question", |app| {
                app.project().chat().agent.asks().is_none_or(|it| it.1 != n)
            })
            .await;
        }
    }

    // Something else appears, and the buttons are drawn in another place.
    async fn moves(&mut self, kind: Kind, cx: &mut AsyncApp) {
        type Change = fn(&mut Axio, &mut Window, &mut Context<Axio>);
        let toggle: Change =
            |app, w, cx| app.act(Command::Terminal(terminal::Command::Toggle), w, cx);
        let changes: [(&str, Change, Change); 4] = [
            ("the terminal", toggle, toggle),
            (
                "larger text",
                |app, _, cx| {
                    app.set_text_size(TextSize::read(120).unwrap());
                    cx.notify();
                },
                |app, _, cx| {
                    app.set_text_size(TextSize::read(100).unwrap());
                    cx.notify();
                },
            ),
            (
                "the sidebar",
                |app, w, cx| app.act(Command::Sidebar, w, cx),
                |app, w, cx| app.act(Command::Sidebar, w, cx),
            ),
            (
                "a row for the draft",
                |app, _, cx| {
                    app.editor.set("later", (3, "Agent prompt"), 5, "", cx);
                    app.capture();
                    cx.notify();
                },
                |app, _, cx| {
                    app.editor.set("", (3, "Agent prompt"), 0, "", cx);
                    app.capture();
                    cx.notify();
                },
            ),
        ];
        // Both kinds stand in the same place, so two are enough for the second.
        let changes = match kind {
            Kind::Action => &changes[..],
            Kind::Question => &changes[..2],
        };
        for (name, change, back) in changes {
            let what = format!("{kind:?}, {name}");
            let id = self.ask(kind, cx).await;
            ready(self.handle, cx).await;
            let before = self.bounds(cx, &id);
            self.handle.update(cx, *change).unwrap();
            self.right_after(&what, &id, before, cx);
            self.finish(&what, &id, cx).await;
            self.handle.update(cx, *back).unwrap();
            draw(self.handle, cx);
        }
        self.without_terminal(cx);
    }

    fn without_terminal(&self, cx: &mut AsyncApp) {
        self.handle
            .update(cx, |app, _, _| {
                app.work_mut().panel = false;
                app.work_mut().terminals = Default::default();
                app.layout.terminal_height = None;
            })
            .unwrap();
    }

    // The user does nothing. The agent writes a plan, which a tall terminal
    // makes room for, so the buttons move.
    async fn words(&mut self, kind: Kind, cx: &mut AsyncApp) {
        let what = format!("{kind:?}, a plan");
        self.handle
            .update(cx, |app, w, cx| {
                app.act(Command::Terminal(terminal::Command::Toggle), w, cx);
                app.layout.terminal_height = Some(px(2000.));
            })
            .unwrap();
        let id = self.ask(kind, cx).await;
        ready(self.handle, cx).await;
        let before = self.bounds(cx, &id);
        let steps = json!([{"text":"Look at the tide","state":"active"}]);
        self.turn.says(json!({"type":"agent.plan","steps":steps}));
        // A thread reads the record. Sleeping here keeps a draw from coming
        // before the press.
        let end = Instant::now() + Duration::from_secs(8);
        self.handle
            .update(cx, |app, _, cx| {
                while app.plan().is_none() {
                    assert!(Instant::now() < end, "no plan");
                    std::thread::sleep(Duration::from_millis(5));
                    app.project_mut().chat_mut().agent.pump();
                }
                cx.notify();
            })
            .unwrap();
        if !self.right_after(&what, &id, before, cx) {
            self.wrong.push(format!("{what}: it moved nothing"));
        }
        self.finish(&what, &id, cx).await;
        self.turn.says(json!({"type":"agent.plan","steps":[]}));
        until(self.handle, cx, "the end of the plan", |app| {
            app.plan().is_none()
        })
        .await;
        self.without_terminal(cx);
        draw(self.handle, cx);
    }

    // Words arrive above and the clock runs on to its next second. The buttons
    // stay, so the first press counts.
    async fn stays(&mut self, kind: Kind, cx: &mut AsyncApp) {
        let id = self.ask(kind, cx).await;
        ready(self.handle, cx).await;
        let end = Instant::now() + Duration::from_millis(1200);
        while Instant::now() < end {
            self.said += 1;
            self.turn.says(json!({"type":"item.completed","id":self.said,
                "item":{"type":"message","text":"The tide is low, and it stays so for a while.\n\nThen it turns."}}));
            wait(cx, Duration::from_millis(60)).await;
            draw(self.handle, cx);
            let asked = |app: &Axio, _: &gpui::App| app.asked.as_ref().is_some_and(|it| it.ready);
            let ready = self.handle.read_with(cx, asked).unwrap();
            if !ready {
                self.wrong.push(format!(
                    "{kind:?}: the time began again beside a running clock"
                ));
                break;
            }
        }
        self.click(cx, &id);
        let answered = self.answered();
        self.expect(&format!("{kind:?} beside a running clock"), answered, true);
        self.finish("beside a running clock", &id, cx).await;
    }

    // The mouse goes down on the button, stays down while the window is behind
    // another one, and comes up once the question can be answered again.
    async fn held(&mut self, cx: &mut AsyncApp) {
        let what = "Held while the window was away";
        let id = self.ask(Kind::Action, cx).await;
        ready(self.handle, cx).await;
        let place = self.place(cx, &id);
        mouse(self.handle, cx, place, true, 1);
        self.away(cx);
        ready(self.handle, cx).await;
        mouse(self.handle, cx, place, false, 1);
        draw(self.handle, cx);
        let answered = self.answered();
        self.expect(what, answered, false);
        self.finish(what, &id, cx).await;
    }

    // A press on the button is over, but its release got lost with another
    // window, or came while the button had moved and did not count yet. A later
    // press beside the button that ends on it answers nothing either.
    async fn lost(&mut self, cx: &mut AsyncApp) {
        let size = |percent| {
            move |app: &mut Axio, _: &mut Window, cx: &mut Context<Axio>| {
                app.set_text_size(TextSize::read(percent).unwrap());
                cx.notify();
            }
        };
        for moves in [false, true] {
            let why = if moves {
                "beside it"
            } else {
                "in another window"
            };
            let what = format!("An old press let go {why}");
            let id = self.ask(Kind::Action, cx).await;
            ready(self.handle, cx).await;
            let place = self.place(cx, &id);
            mouse(self.handle, cx, place, true, 1);
            if moves {
                self.handle.update(cx, size(120)).unwrap();
                draw(self.handle, cx);
                mouse(self.handle, cx, point(px(4.), px(4.)), false, 1);
            } else {
                self.away(cx);
            }
            ready(self.handle, cx).await;
            let place = self.place(cx, &id);
            // What is measured is the label. Right beside it is the button.
            mouse(self.handle, cx, point(px(4.), px(4.)), true, 1);
            mouse(self.handle, cx, place, false, 1);
            draw(self.handle, cx);
            let answered = self.answered();
            self.expect(&what, answered, false);
            self.finish(&what, &id, cx).await;
            self.handle.update(cx, size(100)).unwrap();
            draw(self.handle, cx);
        }
    }

    // The shortcut of Stop comes while the button is down, and Escape takes it
    // back. Once the request can be answered again, letting go of the button
    // answers nothing. If that happened over the question of Stop, a later press
    // beside the button that ends on it answers nothing either.
    async fn before_stop(&mut self, cx: &mut AsyncApp) {
        for held in [true, false] {
            let what = if held {
                "Held while Stop asked and was taken back"
            } else {
                "An old press from before the shortcut of Stop"
            };
            let id = self.ask(Kind::Action, cx).await;
            ready(self.handle, cx).await;
            let place = self.place(cx, &id);
            mouse(self.handle, cx, place, true, 1);
            list_key(self.handle, cx, hint("cmd-.", "ctrl-."));
            let asks = |app: &Axio, _: &gpui::App| app.confirming;
            let asks = self.handle.read_with(cx, asks).unwrap();
            assert!(asks, "Stop asked nothing");
            if !held {
                mouse(self.handle, cx, place, false, 1);
            }
            list_key(self.handle, cx, "escape");
            self.closes(cx).await;
            ready(self.handle, cx).await;
            let place = self.place(cx, &id);
            if held {
                drag(self.handle, cx, place);
            } else {
                mouse(self.handle, cx, point(px(4.), px(4.)), true, 1);
            }
            mouse(self.handle, cx, place, false, 1);
            draw(self.handle, cx);
            let answered = self.answered();
            self.expect(what, answered, false);
            self.finish(what, &id, cx).await;
        }
    }

    // The time is over, but nothing has drawn the button again since. Sleeping
    // here keeps everything else from doing so.
    async fn undrawn(&mut self, cx: &mut AsyncApp) {
        let what = "Pressed before it was drawn again";
        let id = self.ask(Kind::Action, cx).await;
        self.click_undrawn(cx, &id);
        let answered = self.answered();
        self.expect(what, answered, true);
        self.finish(what, &id, cx).await;
    }

    fn click_undrawn(&self, cx: &mut AsyncApp, id: &ElementId) {
        let place = self.place(cx, id);
        std::thread::sleep(READ);
        let asked = |app: &Axio, _: &gpui::App| app.asked.as_ref().is_some_and(|it| it.ready);
        assert!(!self.handle.read_with(cx, asked).unwrap(), "drawn already");
        self.click_at(cx, place);
        draw(self.handle, cx);
    }

    // It goes down at 500 ms and comes up at 800. Nothing is left of it, the
    // keyboard stays where it was too.
    async fn early(&mut self, cx: &mut AsyncApp) {
        let what = "Pressed at 500 ms";
        self.handle
            .update(cx, |app, w, cx| app.focus_editor(w, cx))
            .unwrap();
        let asked = Instant::now();
        let id = self.ask(Kind::Action, cx).await;
        let place = self.place(cx, &id);
        too_early(asked);
        mouse(self.handle, cx, place, true, 1);
        ready(self.handle, cx).await;
        mouse(self.handle, cx, place, false, 1);
        draw(self.handle, cx);
        let answered = self.answered();
        self.expect(what, answered, false);
        let kept = self
            .handle
            .update(cx, |app, w, cx| app.editor.focused(w, cx))
            .unwrap();
        if !kept {
            self.wrong.push(format!("{what}: it took the keyboard"));
        }
        self.finish(what, &id, cx).await;
    }

    // Nobody can tell which of two presses at once was meant.
    async fn at_once(&mut self, cx: &mut AsyncApp) {
        for (what, key_first) in AT_ONCE {
            let id = self.ask(Kind::Action, cx).await;
            ready(self.handle, cx).await;
            // Down on the button and up beside it only moves the keyboard.
            let place = self.place(cx, &id);
            mouse(self.handle, cx, place, true, 1);
            mouse(self.handle, cx, point(px(4.), px(4.)), false, 1);
            draw(self.handle, cx);
            key_and_mouse(self.handle, cx, place, key_first);
            let answered = self.answered();
            self.expect(what, answered, false);
            self.finish(what, &id, cx).await;
        }
    }

    // The keyboard stays in the message box, whose draft Return sends. So a
    // press on an answer that came too early holds Return back too: while it is
    // down, and for a moment after it came up, wherever that was.
    async fn then_return(&mut self, cx: &mut AsyncApp) {
        for (name, held) in [
            ("approve-", false),
            ("approve-", true),
            ("choice-", false),
            ("no-answer-", false),
        ] {
            self.draft("once the tide is out", cx);
            std::thread::sleep(READ);
            let kind = if name == "approve-" {
                Kind::Action
            } else {
                Kind::Question
            };
            let id = self.ask(kind, cx).await;
            let mut early = id.to_string().replace("send-answers-", name);
            if name == "choice-" {
                early += "-1";
            }
            let place = self.place(cx, &ElementId::Name(early.into()));
            mouse(self.handle, cx, place, true, 1);
            if held {
                self.returns(&format!("{name} is down"), false, cx);
                std::thread::sleep(READ);
                self.returns(&format!("{name} is still down"), false, cx);
            }
            mouse(self.handle, cx, place, false, 1);
            draw(self.handle, cx);
            self.returns(&format!("{name} came up, held: {held}"), false, cx);
            std::thread::sleep(READ);
            self.returns(&format!("{name} is long over"), true, cx);
            self.draft("", cx);
            self.finish(name, &id, cx).await;
        }
    }

    fn draft(&self, text: &str, cx: &mut AsyncApp) {
        self.handle
            .update(cx, |app, w, cx| {
                assert!(app.return_sends(), "Return makes a new line");
                app.focus_editor(w, cx);
                app.editor
                    .set(text, (3, "Agent prompt"), text.len(), "", cx);
                app.capture();
                cx.notify();
            })
            .unwrap();
        draw(self.handle, cx);
    }

    // Return in the message box, which sends into the queue while the agent
    // works. What went there comes back into the box.
    fn returns(&mut self, what: &str, sends: bool, cx: &mut AsyncApp) {
        self.handle
            .update(cx, |app, _, _| app.notice.settle())
            .unwrap();
        down(self.handle, cx, "enter", false);
        up(self.handle, cx, "enter");
        draw(self.handle, cx);
        let (here, went, said) = self
            .handle
            .update(cx, |app, w, cx| {
                (
                    app.editor.focused(w, cx),
                    !app.project().chat().follow_ups.is_empty(),
                    app.notice.text.clone(),
                )
            })
            .unwrap();
        if went {
            let back = Command::Prompt(prompt::Command::NextFollowUp);
            act(self.handle, cx, back);
        }
        let too_soon = said.starts_with("Nothing sent.");
        if !here || went != sends || too_soon == sends {
            self.wrong.push(format!(
                "Return once {what}: in the box {here}, sent {went}, said {said:?}"
            ));
        }
    }

    // The button has the keyboard, and Return or Space went down in another
    // window. On X11 its next repeat looks like a new press, so the first press
    // here answers nothing, marked or not. The other systems do the same.
    async fn repeats(&mut self, cx: &mut AsyncApp) {
        for (key, is_held) in [("enter", false), ("space", true)] {
            let mark = if is_held { ", marked" } else { "" };
            let what = format!("{key} held since another window{mark}");
            let id = self.ask(Kind::Action, cx).await;
            ready(self.handle, cx).await;
            // Down on the button and up beside it only moves the keyboard.
            let place = self.place(cx, &id);
            mouse(self.handle, cx, place, true, 1);
            mouse(self.handle, cx, point(px(4.), px(4.)), false, 1);
            draw(self.handle, cx);
            self.away(cx);
            ready(self.handle, cx).await;
            comes_up(self.handle, cx, key, is_held);
            let answered = self.answered();
            self.expect(&what, answered, false);
            if !answered {
                wait(cx, Duration::from_millis(150)).await;
                tap(self.handle, cx, key);
                let answered = self.answered();
                self.expect(&format!("{what}, then a new one"), answered, true);
            }
            self.finish(&what, &id, cx).await;
        }
    }

    // The answer to Axio's own question arrives a little later.
    async fn closes(&self, cx: &mut AsyncApp) {
        until(self.handle, cx, "the end of Axio's own question", |app| {
            !app.confirming
        })
        .await;
    }

    // The button beside it asks a second question, which must not open by a
    // press that began too soon either.
    async fn allows(&mut self, cx: &mut AsyncApp) {
        let what = "Allow in chat, pressed at 500 ms";
        let asked = Instant::now();
        let once = self.ask(Kind::Action, cx).await;
        let id = ElementId::Name(
            once.to_string()
                .replace("approve-", "allow-command-")
                .into(),
        );
        let place = self.place(cx, &id);
        too_early(asked);
        mouse(self.handle, cx, place, true, 1);
        ready(self.handle, cx).await;
        mouse(self.handle, cx, place, false, 1);
        draw(self.handle, cx);
        let handle = self.handle;
        let open = |cx: &AsyncApp| handle.read_with(cx, |app, _| app.confirming).unwrap();
        let early = open(cx);
        if early {
            list_key(self.handle, cx, "escape");
            self.closes(cx).await;
        }
        ready(self.handle, cx).await;
        self.click(cx, &id);
        let proper = open(cx);
        if proper {
            list_key(self.handle, cx, "escape");
            self.closes(cx).await;
        }
        self.expect(what, early, false);
        self.expect(&format!("{what}, then a proper press"), proper, true);
        // Its time starts again once Axio's own question is gone.
        self.away(cx);
        self.click_undrawn(cx, &id);
        let soon = open(cx);
        if soon {
            list_key(self.handle, cx, "escape");
            self.closes(cx).await;
        }
        let what = "Allow in chat, pressed before it was drawn again";
        self.expect(what, soon, true);
        self.finish(what, &once, cx).await;
    }

    // Nor does such a press choose something.
    async fn chooses(&mut self, cx: &mut AsyncApp) {
        let asked = Instant::now();
        let send = self.ask(Kind::Question, cx).await;
        let other = send.to_string().replace("send-answers-", "choice-") + "-1";
        let other = ElementId::Name(other.into());
        let chosen = |cx: &AsyncApp| {
            let second = |app: &Axio, _: &gpui::App| {
                let (_, asked) = app.project().chat().agent.questions().unwrap();
                asked.now().options[1].chosen
            };
            self.handle.read_with(cx, second).unwrap()
        };
        let place = self.place(cx, &other);
        too_early(asked);
        mouse(self.handle, cx, place, true, 1);
        ready(self.handle, cx).await;
        mouse(self.handle, cx, place, false, 1);
        draw(self.handle, cx);
        let early = chosen(cx);
        self.click(cx, &other);
        let proper = chosen(cx);
        self.expect("A choice, pressed at 500 ms", early, false);
        self.expect("A choice, then a proper press", proper, true);
        let id = self.turn_id(cx);
        let stop = Command::Turns(turns::Command::AnswerQuestions(id, self.asked, 0, false));
        act(self.handle, cx, stop);
        self.finish("a choice", &send, cx).await;
    }

    fn turn_id(&self, cx: &AsyncApp) -> u64 {
        let asks = |app: &Axio, _: &gpui::App| app.project().chat().agent.asks().unwrap().0;
        self.handle.read_with(cx, asks).unwrap()
    }
}

// Axio's own question, drawn in the front window as somebody sees it. The other
// program has the system's for one that deletes nothing and gives no rights.
#[cfg(feature = "window-trial")]
mod dialog {
    use super::super::front::{self, LOOKED};
    use super::*;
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

    pub fn presses(
        handle: WindowHandle<Axio>,
        wrong: Vec<String>,
        cx: &mut AsyncApp,
    ) -> Vec<String> {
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
            let answer =
                interaction::question(self.handle, cx, "Keep open", "Close it?", "", answers);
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

        fn expect(
            &mut self,
            what: &str,
            answer: &mut Answer,
            wanted: Option<Option<usize>>,
        ) -> bool {
            let found = interaction::answered(answer);
            if found != wanted {
                self.wrong.push(format!(
                    "Axio’s own question, {what}: {found:?}, not {wanted:?}"
                ));
            }
            found.is_some()
        }
    }
}
