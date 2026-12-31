//! Whether a click was aimed at the button that got it. Something else can have been there a moment
//! before, and whoever aimed at that still clicks once the button has come.
use crate::project::Added;
use crate::rules::{self, On};
use crate::{Axio, Command, question, turns};
use gpui::{
    App, Bounds, ClickEvent, Context, Div, Entity, InteractiveElement, MouseButton, MouseDownEvent,
    ParentElement, Pixels, Point, Stateful, Styled, Window, canvas, px,
};
use std::cell::OnceCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// About as long as a click takes from the decision to the finger.
const AIMED: Duration = Duration::from_millis(300);

/// What a click changes, the chat on screen, and the open file if it is about that.
type Means = (On, Added, Option<String>);

/// A button as it was drawn. GPUI forgets this with the first frame without the button.
#[derive(Default)]
struct Shown {
    means: Option<Means>,
    /// Where it was, and since when. The last one is where it is.
    places: Vec<(Bounds<Pixels>, Instant)>,
    /// Whether the left button went down last on a place that was in it for long enough.
    aimed: bool,
}

impl Shown {
    fn drawn(&mut self, means: Means, area: Bounds<Pixels>, at: Instant) {
        if self.means.as_ref() != Some(&means) {
            *self = Self::default();
            self.means = Some(means);
        }
        if self.places.last().is_none_or(|(last, _)| *last != area) {
            // One that was there for long enough hides all before it.
            let long = |(_, since): &(_, Instant)| at - *since >= AIMED;
            let old = self.places.iter().rposition(long).unwrap_or(0);
            self.places.drain(..old);
            self.places.push((area, at));
        }
    }

    fn long_at(&self, on: Point<Pixels>, at: Instant) -> bool {
        let places = self.places.iter().rev();
        let under = places.take_while(|(area, _)| area.contains(&on));
        under.last().is_some_and(|(_, since)| at - *since >= AIMED)
    }
}

fn now() -> Instant {
    let now = Instant::now();
    #[cfg(feature = "navigation-trial")]
    let now = crate::runner::clock(now);
    now
}

/// Whether the click that shows the window does nothing else. To say no or stop, one click is enough.
pub fn only_shows(cmd: &Command) -> bool {
    let no = matches!(cmd, Command::Turns(turns::Command::DecideAction(.., false)));
    let acts = cmd.rules(&rules::Open::default()).acts.is_some();
    crate::prompt::send_key::sends(cmd) || acts && !no && !cmd.stops()
}

/// What a click is about. Nothing if it is about a file and none is open: Save then only asks where to.
fn means(on: On, chat: Added, file: Option<String>) -> Option<Means> {
    let file = file.filter(|_| on == On::File);
    (on != On::File || file.is_some()).then_some((on, chat, file))
}

/// What one frame knows about its button. Nothing if a click may come at any time.
#[derive(Clone, Default)]
pub struct Aim(Rc<OnceCell<Entity<Shown>>>);

impl Aim {
    /// Goes on a button that does `on` at once, and covers all of it, also the border.
    pub fn follow(&self, button: Stateful<Div>, on: On, cx: &Context<Axio>) -> Stateful<Div> {
        let (aim, press, app) = (self.clone(), self.clone(), cx.entity());
        let note = move |area, window: &mut Window, cx: &mut App| {
            let project = app.read(cx).project();
            if let Some(means) = means(on, project.chat().added, project.active.clone()) {
                let shown = window.use_keyed_state("shown", cx, |_, _| Shown::default());
                shown.update(cx, |shown, _| shown.drawn(means, area, now()));
                let _ = aim.0.set(shown);
            }
        };
        question::for_readers(button)
            .child(canvas(note, |_, _, _, _| {}).absolute().inset(px(-2.)))
            .capture_any_mouse_down(cx.listener(move |app, event, window, cx| {
                // On the button, the next key could still do what this press can't.
                match press.early(event, cx) {
                    Some(true) => app.focus_conversation(window, cx),
                    Some(false) if event.button != MouseButton::Left => {}
                    _ => return,
                }
                window.prevent_default();
            }))
    }

    /// Notes a press of the left button. Says of any press whether it came too early, if that matters.
    fn early(&self, event: &MouseDownEvent, cx: &mut App) -> Option<bool> {
        let shown = self.0.get()?;
        let aimed = shown.read(cx).long_at(event.position, now()) || question::by_reader(cx);
        if event.button == MouseButton::Left {
            shown.update(cx, |shown, _| shown.aimed = aimed);
        }
        Some(!aimed)
    }

    /// Whether the click counts. The right button can come up while the left one is down.
    pub fn counts(&self, event: &ClickEvent, cx: &App) -> bool {
        let mouse = matches!(event, ClickEvent::Mouse(_));
        let shown = self.0.get().filter(|_| mouse);
        shown.is_none_or(|shown| event.standard_click() && shown.read(cx).aimed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{chats, files, find, project::Dock, prompt, terminal};
    use gpui::{point, size};

    fn area(top: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(300.), px(top)), size(px(80.), px(32.)))
    }

    #[test]
    fn a_press_counts_only_where_the_button_has_been_for_a_moment() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let means = |on: On, chat| (on, chat, None);
        let chat = Added::default();
        let mut shown = Shown::default();
        let aimed = |shown: &mut Shown, y: f32, ms| {
            shown.aimed = shown.long_at(point(px(320.), px(y)), at(ms));
            shown.aimed
        };
        shown.drawn(means(On::Chat, chat), area(100.), at(0));
        assert!(!aimed(&mut shown, 110., 299));
        assert!(aimed(&mut shown, 110., 300));

        // It slides up in small steps. What stays under it keeps its time.
        for step in 1..=20_u8 {
            let top = 100. - f32::from(step);
            shown.drawn(
                means(On::Chat, chat),
                area(top),
                at(300 + u64::from(step) * 16),
            );
        }
        assert!(aimed(&mut shown, 105., 621));
        assert!(!aimed(&mut shown, 85., 621), "it has only just come there");
        assert!(!aimed(&mut shown, 125., 621), "it has left");
        assert!(aimed(&mut shown, 85., 1000));
        // Only what a later press can still need is kept.
        shown.drawn(means(On::Chat, chat), area(100.), at(1000));
        assert_eq!(shown.places.len(), 2);

        // It means something else, also while the mouse is down.
        assert!(aimed(&mut shown, 105., 1400));
        let mut from = 1400;
        for next in [
            means(On::This("reef".into()), chat),
            means(On::This("bay".into()), chat),
            means(On::This("bay".into()), Added::default()),
            (On::File, chat, Some("one.txt".into())),
            (On::File, chat, Some("two.txt".into())),
        ] {
            shown.drawn(next.clone(), area(100.), at(from));
            assert!(!shown.aimed && !aimed(&mut shown, 105., from + 299));
            shown.drawn(next, area(100.), at(from + 299));
            from += 300;
            assert!(aimed(&mut shown, 105., from), "the same started again");
        }
    }

    #[test]
    fn save_needs_no_moment_where_it_only_asks_where_to() {
        let chat = Added::default();
        let file = Some("one.txt".to_string());
        assert!(means(On::File, chat, None).is_none());
        let save = means(On::File, chat, file.clone()).unwrap();
        assert!(save == (On::File, chat, file.clone()));
        // Another file in the editor says nothing about the chat.
        for on in [On::Chat, On::This("reef".into())] {
            for file in [None, file.clone()] {
                assert!(means(on.clone(), chat, file).unwrap() == (on.clone(), chat, None));
            }
        }
    }

    #[test]
    fn what_acts_at_once_says_so() {
        use Command::{Chats, Files, Find, Prompt, Terminal, Turns};
        // `button_in` asks with nothing open, and `note` with what is open then.
        let open = rules::Open {
            settings: true,
            row: true,
            over: true,
            project: 1,
            dock: Some(Dock::Files),
            terminal: true,
            reader: true,
            editing: true,
            review: true,
        };
        let marked = |cmd: Command| {
            let mark = cmd.rules(&rules::Open::default()).acts;
            assert!(mark == cmd.rules(&open).acts, "it depends on what is open");
            mark.is_some()
        };
        for cmd in [
            Turns(turns::Command::Ask),
            Turns(turns::Command::DecideAction(1, 1, false)),
            Prompt(prompt::Command::SendQueued),
            Prompt(prompt::Command::RemovePicture("reef".into())),
            Files(files::Command::Save),
            Files(files::Command::SaveAll),
            Find(find::Command::ReplaceOne),
            Find(find::Command::ReplaceAll),
            Chats(chats::Command::Archive),
            Terminal(terminal::Command::Interrupt(1)),
            Terminal(terminal::Command::Restart(1)),
        ] {
            assert!(marked(cmd));
        }
        for cmd in [
            Turns(turns::Command::Stop),
            Turns(turns::Command::StopNow),
            // An answer that allows something has its own, longer time.
            Turns(turns::Command::DecideAction(1, 1, true)),
            Chats(chats::Command::New),
            Chats(chats::Command::Pin),
            Files(files::Command::Open("one.txt".into())),
            Command::CancelField,
        ] {
            assert!(!marked(cmd));
        }
    }

    #[test]
    fn the_click_that_shows_the_window_does_no_more_except_to_say_no() {
        use Command::{Chats, Files, Find, Prompt, Terminal, Turns};
        for cmd in [
            Turns(turns::Command::Ask),
            Prompt(prompt::Command::SendQueued),
            Prompt(prompt::Command::QueueFollowUp),
            Prompt(prompt::Command::RemovePicture("reef".into())),
            Files(files::Command::Save),
            Files(files::Command::SaveAll),
            Find(find::Command::ReplaceOne),
            Find(find::Command::ReplaceAll),
            Chats(chats::Command::Archive),
            Terminal(terminal::Command::Restart(1)),
        ] {
            assert!(only_shows(&cmd));
        }
        for cmd in [
            Turns(turns::Command::DecideAction(1, 1, false)),
            Turns(turns::Command::Stop),
            Terminal(terminal::Command::Interrupt(1)),
            Chats(chats::Command::New),
        ] {
            assert!(!only_shows(&cmd));
        }
    }
}
