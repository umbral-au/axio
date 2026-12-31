//! Stopping the turn on screen with a click, which does it at once. Nothing
//! starts a stopped turn again, so a click that was meant for Send must not do
//! it, and clicks that go on from one on Stop press nothing else. A key and the
//! menu ask before, see `confirm_stop`.
use super::Command;
use crate::{Axio, question, ui};
use gpui::{App, ClickEvent, Context, FocusHandle, Global, MouseButton, MouseDownEvent, Window};
use std::time::{Duration, Instant};

/// How long after a click on Stop the next one can belong to it. The system
/// counts how many come fast, at a speed that people can set.
const RUN: Duration = Duration::from_secs(5);

/// Where a button offers to stop the turn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Place {
    #[default]
    Prompt,
    /// The voice controls, which take the place of the box to write in.
    Voice,
    Review,
    Questions,
    Head,
}

impl Place {
    fn of(composer: bool, voice: bool, questions: bool, review: bool) -> Self {
        if !composer {
            Self::Head
        } else if questions {
            Self::Questions
        } else if review {
            Self::Review
        } else if voice {
            Self::Voice
        } else {
            Self::Prompt
        }
    }

    /// Whether a click gets to the button while a `list` is open, or while
    /// somebody is `talking` with Axio.
    fn in_reach(self, list: bool, talking: bool) -> bool {
        match self {
            // No list covers the header.
            Self::Head => true,
            Self::Voice => !list && !talking,
            Self::Prompt | Self::Review | Self::Questions => !list,
        }
    }
}

#[derive(Debug, PartialEq)]
enum Click {
    Stops,
    /// The button was not there long enough.
    Early,
    Nothing,
}

#[derive(Default)]
struct Stopping {
    /// Where the button is, if there is one.
    place: Place,
    focus: Option<FocusHandle>,
    /// The turn that a button offers to stop, and since when it does so there.
    offer: Option<(u64, Place, Instant)>,
    /// The turn on screen, until it is over. It can be stopping already.
    drawn: Option<u64>,
    /// When the last such turn was over, and Send could take the place of Stop.
    left: Option<Instant>,
    /// The turn and the place whose button got the first of the clicks that the
    /// system counts together, and when the last of them came.
    run: Option<((u64, Place), Instant)>,
    /// Whether any of those clicks was on a button that stops a turn.
    series: bool,
    /// The turn that the mouse went down on, if its button had been there long
    /// enough.
    pressed: Option<u64>,
    /// Whether the mouse may have gone down on Send for its own sake.
    sends: Option<bool>,
}

impl Global for Stopping {}

impl Stopping {
    /// `turn` is at work on screen, and `clear` says whether a click can get to
    /// its button.
    fn show(&mut self, turn: Option<u64>, clear: bool, place: Place, at: Instant) {
        self.place = place;
        if self.drawn.is_some() && turn.is_none() {
            self.left = Some(at);
        }
        self.drawn = turn;
        let now = turn.filter(|_| clear).map(|turn| (turn, place));
        if self.offer.map(|(turn, place, _)| (turn, place)) == now {
            return;
        }
        self.pressed = None;
        self.offer = now.map(|(turn, place)| (turn, place, at));
    }

    /// The mouse went down somewhere, as the `count`th time in a row. The left one
    /// can still be down when another button does.
    fn any_mouse_down(&mut self, button: MouseButton, count: usize) {
        if button != MouseButton::Left {
            return;
        }
        self.sends = None;
        if count <= 1 {
            self.run = None;
            self.series = false;
        }
    }

    /// It was on the Stop of `turn`, or on Send. The click that brings the window
    /// back counts for Stop too, or the turn would go on without a word there.
    fn mouse_down(&mut self, turn: Option<u64>, count: usize, at: Instant) {
        let ripe = |since: Instant| at - since >= question::READ;
        let here = turn.map(|turn| (turn, self.place));
        let began = |(it, last)| Some(it) == here && at - last <= RUN;
        let meant = count <= 1 || self.run.is_some_and(began);
        // Send can take the place of Stop while somebody clicks on.
        if here.is_some() {
            self.run = here.filter(|_| meant).map(|here| (here, at));
            self.series = true;
        }
        self.pressed = self
            .offer
            .filter(|(of, place, since)| {
                ripe(*since) && self.run.is_some_and(|(it, _)| it == (*of, *place))
            })
            .map(|(turn, ..)| turn);
        self.sends = Some(self.left.is_none_or(ripe));
    }

    /// Whether a click, the `count`th in a row, goes on from one on Stop, also
    /// from one that did nothing.
    fn goes_on(&self, count: usize) -> bool {
        count > 1 && self.series
    }

    /// The window went behind another one. Send still knows of an earlier click.
    fn left_behind(&mut self) {
        (self.run, self.pressed) = (None, None);
    }

    /// The mouse came up on the button, which is now for `turn`.
    fn click(&mut self, turn: Option<u64>, count: usize, standard: bool) -> Click {
        let pressed = self.pressed.take();
        // The right button can come up first when both are down.
        if !standard {
            Click::Nothing
        } else if turn.is_none() && count > 1 {
            // The first click has stopped it, and the text says what stays.
            Click::Nothing
        } else if turn.is_none() || turn == pressed {
            Click::Stops
        } else if count == 1 {
            Click::Early
        } else {
            Click::Nothing
        }
    }
}

/// The keyboard on Stop, which a click leaves where it is.
pub fn focus(cx: &mut App) -> FocusHandle {
    if let Some(focus) = &cx.default_global::<Stopping>().focus {
        return focus.clone();
    }
    let focus = cx.focus_handle().tab_stop(true);
    cx.default_global::<Stopping>().focus = Some(focus.clone());
    focus
}

pub fn any_mouse_down(event: &MouseDownEvent, cx: &mut App) {
    cx.default_global::<Stopping>()
        .any_mouse_down(event.button, event.click_count);
}

/// The mouse went down on Stop, or on Send, which can be where that was.
pub fn mouse_down(stop: bool, event: &MouseDownEvent, cx: &mut App) {
    let state = cx.default_global::<Stopping>();
    let turn = state.drawn.filter(|_| stop);
    state.mouse_down(turn, event.click_count, Instant::now());
}

/// How many clicks in a row this is the last of. If the right button goes down
/// before the left one comes up, some systems then count only that one.
fn count(event: &ClickEvent) -> usize {
    match event {
        ClickEvent::Mouse(click) => click.down.click_count,
        _ => event.click_count(),
    }
}

/// Whether a click on another button goes on from one on Stop, whose place that
/// button has taken.
pub fn goes_on(event: &ClickEvent, cx: &App) -> bool {
    cx.try_global::<Stopping>()
        .is_some_and(|state| state.goes_on(count(event)))
}

/// Whether a click on Send was not one for the Stop that was there before.
pub fn may_send(event: &ClickEvent, cx: &mut App) -> bool {
    // The mouse can still be down, so a key leaves its press alone.
    event.is_keyboard() || cx.default_global::<Stopping>().sends.take().unwrap_or(true)
}

impl Axio {
    /// What has to be on screen for a while before it counts has to be so afresh.
    pub fn start_reading_again(&mut self, window: &Window, cx: &mut App) {
        self.asked = None;
        // Windows sends the press before it says that the window is in front.
        if !ui::in_front(window) {
            cx.default_global::<Stopping>().left_behind();
        }
    }

    /// Notes since when a button on screen offers to stop this turn.
    pub fn show_stop(&self, composer: bool, window: &Window, cx: &mut App) {
        let agent = &self.project().chat().agent;
        let place = Place::of(
            composer,
            self.local_composer(),
            agent.questions().is_some(),
            agent.pending_review().is_some(),
        );
        let clear = place.in_reach(self.picker.is_some(), self.talking())
            && self.page.is_none()
            && !window.has_active_prompt();
        let turn = agent.running().then_some(agent.latest_id);
        let state = cx.default_global::<Stopping>();
        state.show(turn, clear, place, Instant::now());
    }

    pub fn click_stop(&mut self, event: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let turn = self.project().chat().agent.target();
        let state = cx.default_global::<Stopping>();
        match state.click(turn, count(event), event.standard_click()) {
            Click::Stops => {
                self.act(crate::Command::Turns(Command::StopNow), window, cx);
                self.leave_stop(window, cx);
            }
            Click::Early => {
                self.tell("Click Stop again to stop this turn.");
                cx.notify();
            }
            Click::Nothing => {}
        }
    }

    /// The keyboard can be on Stop itself, which goes with its turn. A file or the
    /// terminal must not get the next key then.
    fn leave_stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !focus(cx).is_focused(window) {
            return;
        }
        if self.has_chat(window) {
            self.focus_editor(window, cx);
        } else {
            window.focus(&self.focus, cx);
        }
    }

    pub(super) fn stop_now(&mut self, turn: u64, window: &Window) {
        if !self.decision_pending(window) && self.stop_turn(turn) {
            self.tell("Stopping this turn. What it has done stays.");
            self.notice.stopping = Some(turn);
        }
    }

    /// Takes back what a click on Stop said once that turn is over, wherever its
    /// chat is by then.
    pub fn stop_is_over(&mut self) -> bool {
        let runs: Vec<_> = self
            .chats()
            .filter(|chat| chat.agent.running())
            .map(|chat| chat.agent.latest_id)
            .collect();
        self.notice.turn_over(|turn| runs.contains(&turn))
    }
}

#[cfg(test)]
mod tests;
