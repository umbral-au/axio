use super::*;
use gpui::MouseButton::{Left, Right};

const READ: u64 = question::READ.as_millis() as u64;

fn clock() -> impl Fn(u64) -> Instant {
    let start = Instant::now();
    move |ms| start + Duration::from_millis(ms)
}

#[test]
fn a_click_stops_only_what_its_button_has_offered_for_a_while() {
    let at = clock();
    let mut state = Stopping::default();
    let press = |state: &mut Stopping, ms| {
        let turn = state.offer.map(|(turn, ..)| turn);
        state.mouse_down(turn, 1, at(ms));
        state.pressed.take()
    };
    assert_eq!(press(&mut state, 0), None, "nothing was offered");
    // Send became Stop.
    state.show(Some(7), true, Place::Prompt, at(1000));
    assert_eq!(press(&mut state, 1000), None);
    assert_eq!(press(&mut state, 1000 + READ - 1), None);
    state.show(Some(7), true, Place::Prompt, at(1500));
    assert_eq!(press(&mut state, 1000 + READ), Some(7));
    // The next turn, or the same button elsewhere, starts the time again.
    for (n, place) in [
        Place::Prompt,
        Place::Voice,
        Place::Review,
        Place::Voice,
        Place::Head,
    ]
    .into_iter()
    .enumerate()
    {
        let from = 5000 * (n as u64 + 1);
        state.show(Some(8), true, place, at(from));
        assert_eq!(press(&mut state, from + READ - 1), None, "{place:?}");
        assert_eq!(press(&mut state, from + READ), Some(8), "{place:?}");
    }
    // So does a list, a question or another window over it.
    state.show(Some(8), false, Place::Head, at(30_000));
    assert_eq!(press(&mut state, 30_050), None);
    state.show(Some(8), true, Place::Head, at(30_100));
    assert_eq!(press(&mut state, 30_200), None);
    assert_eq!(press(&mut state, 30_100 + READ), Some(8));
    // One that is still down when the button goes is not for the next.
    state.mouse_down(Some(8), 1, at(40_000));
    assert_eq!(state.pressed, Some(8));
    state.show(None, true, Place::Prompt, at(40_100));
    state.show(Some(8), true, Place::Head, at(40_200));
    assert_eq!(state.pressed, None);
}

#[test]
fn fast_clicks_stop_the_turn_if_the_first_was_already_for_stop() {
    const SEND: Option<u64> = None;
    let at = clock();
    // Clicks that the system counts as one run, each with its button.
    let run = |state: &mut Stopping, clicks: &[(u64, Option<u64>)]| {
        clicks
            .iter()
            .enumerate()
            .map(|(n, &(ms, on))| {
                state.any_mouse_down(Left, n + 1);
                state.mouse_down(on, n + 1, at(ms));
                state.pressed.take()
            })
            .collect::<Vec<_>>()
    };
    let offered = |turn, since| {
        let mut state = Stopping::default();
        state.show(Some(turn), true, Place::Prompt, at(since));
        state
    };
    let stop = Some(7);
    let times = [100, 300, 500, 800];
    let on_stop = times.map(|ms| (ms, stop));
    let stopped = [None, None, None, Some(7)];
    assert_eq!(run(&mut offered(7, 0), &on_stop), stopped);
    // The first one was for Send, whose place Stop took.
    let mut on_send = on_stop;
    on_send[0].1 = SEND;
    assert_eq!(run(&mut offered(7, 0), &on_send), [None; 4]);
    // It was for something else, which only the window hears of. An early
    // click on Stop before that is no part of the run.
    let mut state = offered(7, 0);
    assert_eq!(run(&mut state, &on_stop[..1]), [None]);
    state.any_mouse_down(Left, 1);
    for (n, ms) in [(2, 800), (3, 900)] {
        state.any_mouse_down(Left, n);
        state.mouse_down(stop, n, at(ms));
        assert_eq!(state.pressed, None, "click {n}");
    }
    // The queue moved on in between, or a button came up elsewhere.
    for (turn, place) in [(8, Place::Prompt), (7, Place::Review), (7, Place::Voice)] {
        let mut state = offered(7, 0);
        assert_eq!(run(&mut state, &on_stop[..2]), [None; 2]);
        state.show(Some(turn), true, place, at(400));
        for (n, ms) in [(3, 1200), (4, 1400)] {
            state.any_mouse_down(Left, n);
            state.mouse_down(Some(turn), n, at(ms));
            assert_eq!(state.pressed, None, "click {n}, {turn} {place:?}");
        }
    }
    // Text that the system draws itself tells nobody of its clicks.
    let mut state = offered(7, 0);
    assert_eq!(run(&mut state, &on_stop[..1]), [None]);
    state.mouse_down(stop, 2, at(6000));
    assert_eq!(state.pressed, None);
}

#[test]
fn each_row_that_can_hold_stop_is_a_place_of_its_own() {
    let place = |voice, questions, review| Place::of(true, voice, questions, review);
    assert_eq!(place(false, false, false), Place::Prompt);
    assert_eq!(place(true, false, false), Place::Voice);
    // These come up over either of them.
    for voice in [false, true] {
        assert_eq!(place(voice, false, true), Place::Review);
        assert_eq!(place(voice, true, false), Place::Questions);
        assert_eq!(Place::of(false, voice, true, true), Place::Head);
    }
}

#[test]
fn a_click_gets_to_stop_unless_something_is_over_it() {
    for place in [Place::Prompt, Place::Voice, Place::Review, Place::Questions] {
        assert!(place.in_reach(false, false), "{place:?}");
        assert!(!place.in_reach(true, false), "{place:?} under a list");
    }
    assert!(
        Place::Head.in_reach(true, true),
        "no list covers the header"
    );
    // The voice controls show no Stop as long as somebody talks.
    assert!(!Place::Voice.in_reach(false, true));
    assert!(Place::Review.in_reach(false, true));
}

#[test]
fn a_click_on_stop_that_comes_too_late_does_not_send() {
    let at = clock();
    let mut state = Stopping::default();
    let sends = |state: &mut Stopping, ms| {
        state.mouse_down(None, 1, at(ms));
        state.sends.take().unwrap()
    };
    assert!(sends(&mut state, 0));
    state.show(Some(7), true, Place::Prompt, at(0));
    state.show(None, true, Place::Prompt, at(2000));
    state.show(None, true, Place::Prompt, at(2500));
    assert!(!sends(&mut state, 2000 + READ - 1));
    assert!(sends(&mut state, 2000 + READ));

    // The turn ends behind another window or an open list.
    state.show(Some(8), true, Place::Prompt, at(10_000));
    state.show(Some(8), false, Place::Prompt, at(12_000));
    assert!(sends(&mut state, 14_000), "Send was not even there");
    state.show(None, false, Place::Prompt, at(15_000));
    state.left_behind();
    assert!(!sends(&mut state, 15_000 + READ - 1), "it was for Stop");
    assert!(sends(&mut state, 15_000 + READ));

    // What one press said is not for the next one, on another button.
    state.show(Some(9), true, Place::Prompt, at(20_000));
    state.show(None, true, Place::Prompt, at(22_000));
    state.mouse_down(None, 1, at(22_010));
    state.any_mouse_down(Left, 1);
    assert_eq!(state.sends, None);

    // Another button of the mouse goes down before the left one comes up.
    state.show(Some(10), true, Place::Prompt, at(30_000));
    for (n, turn) in [(1, Some(10)), (2, None)] {
        state.show(turn, true, Place::Prompt, at(30_000 + n as u64));
        state.any_mouse_down(Left, n);
        state.mouse_down(turn, n, at(30_100 + n as u64));
    }
    state.any_mouse_down(Right, 1);
    assert_eq!(state.sends, Some(false), "it was for Stop");
    assert!(state.goes_on(2), "it was one of the clicks on Stop");
}

#[test]
fn a_click_that_goes_on_from_stop_presses_no_other_button() {
    let at = clock();
    let mut state = Stopping::default();
    state.show(Some(7), true, Place::Prompt, at(0));
    state.any_mouse_down(Left, 1);
    state.mouse_down(Some(7), 1, at(READ));
    assert_eq!(state.click(Some(7), 1, true), Click::Stops);
    assert!(!state.goes_on(1), "a key on another button was lost");
    // Send comes up there, and somebody clicks on for longer than it waits.
    state.show(None, true, Place::Prompt, at(READ + 10));
    for n in 2..10 {
        state.any_mouse_down(Left, n);
        state.mouse_down(None, n, at(READ + 200 * n as u64));
        assert!(state.goes_on(n), "click {n} would send");
    }
    // One of its own counts, and so does a double click that began there.
    for n in [1, 2] {
        state.any_mouse_down(Left, n);
        assert!(!state.goes_on(n), "click {n} was lost");
        state.mouse_down(None, n, at(9000));
        assert!(!state.goes_on(n), "click {n} was lost");
    }
    // The first click was beside the button, or for the turn before.
    for (turn, first) in [(8, None), (9, Some(7))] {
        state.show(Some(turn), true, Place::Prompt, at(10_000));
        state.any_mouse_down(Left, 1);
        state.mouse_down(first, 1, at(10_100));
        state.any_mouse_down(Left, 2);
        state.mouse_down(Some(turn), 2, at(10_200));
        state.show(None, true, Place::Prompt, at(10_300));
        state.any_mouse_down(Left, 3);
        assert!(state.goes_on(3), "it would send after turn {turn}");
    }
}

#[test]
fn a_click_has_the_count_of_its_own_press() {
    let click = |down, up| {
        ClickEvent::Mouse(gpui::MouseClickEvent {
            down: MouseDownEvent {
                click_count: down,
                ..Default::default()
            },
            up: gpui::MouseUpEvent {
                click_count: up,
                ..Default::default()
            },
        })
    };
    // The right button went down in between, and it was its first click.
    assert_eq!(count(&click(3, 1)), 3);
    assert_eq!(count(&click(1, 1)), 1);
    let key = ClickEvent::default();
    assert!(key.is_keyboard() && count(&key) == 1);
}

#[test]
fn nothing_from_before_another_window_counts_after_it() {
    let at = clock();
    let mut state = Stopping::default();
    state.show(Some(7), true, Place::Prompt, at(0));
    state.any_mouse_down(Left, 1);
    state.mouse_down(Some(7), 1, at(READ));
    state.left_behind();
    assert_ne!(state.click(Some(7), 1, true), Click::Stops, "an old press");
    state.any_mouse_down(Left, 2);
    state.mouse_down(Some(7), 2, at(1000 + READ));
    assert_eq!(state.pressed, None, "an old run of clicks");
    assert!(state.goes_on(3), "the run could send");
}

#[test]
fn the_click_that_brings_the_window_back_stops_the_turn_it_was_for() {
    let at = clock();
    // Send was there until `since`, and `turn` runs when the mouse comes up.
    let first = |since, turn| {
        let mut state = Stopping::default();
        state.show(Some(7), true, Place::Prompt, at(since));
        state.left_behind();
        state.any_mouse_down(Left, 1);
        state.mouse_down(Some(7), 1, at(5000));
        (state.click(turn, 1, true), state)
    };
    assert_eq!(first(5000 - READ, Some(7)).0, Click::Stops);
    let (click, mut state) = first(5001 - READ, Some(7));
    assert_eq!(click, Click::Early, "Send was there");
    // Fast clicks after it count as they do elsewhere.
    state.any_mouse_down(Left, 2);
    state.mouse_down(Some(7), 2, at(5200));
    assert_eq!(state.click(Some(7), 2, true), Click::Stops);
    // The next turn began behind another window, which drew nothing.
    assert_eq!(first(0, Some(8)).0, Click::Early);
}

#[test]
fn a_double_click_on_stop_does_what_one_click_does() {
    let at = clock();
    let mut state = Stopping::default();
    state.show(Some(7), true, Place::Prompt, at(0));
    assert_eq!(state.click(Some(7), 1, true), Click::Early);
    assert_eq!(state.click(Some(7), 2, true), Click::Nothing);
    state.mouse_down(Some(7), 1, at(READ));
    assert_eq!(state.click(Some(7), 1, false), Click::Nothing);
    state.mouse_down(Some(7), 1, at(READ));
    assert_eq!(state.click(Some(7), 1, true), Click::Stops);
    // The turn is stopping by now, and the text says what stays.
    state.mouse_down(None, 2, at(READ + 100));
    assert_eq!(state.click(None, 2, true), Click::Nothing);
    // Somebody who asks again later is told.
    state.mouse_down(None, 1, at(READ + 900));
    assert_eq!(state.click(None, 1, true), Click::Stops);
}
