//! Dispatch only to hidden, disposable application windows.
mod dictation;
pub mod front;
mod navigation;
mod question_presses;
pub mod stand_in;
use crate::Axio;
use gpui::{AnyWindowHandle, AsyncApp, Keystroke, Pixels, PlatformInput, Size, WindowHandle, px};
#[cfg(feature = "window-trial")]
pub use navigation::clicks::{answers, buttons, drawn_below, drawn_each, press};
pub use navigation::clicks::{below, drawn, watch, watch_each, whole};
pub use navigation::output::{grid_controls, snapshot_controls, terminal_panes, terminal_tabs};
#[cfg(feature = "window-trial")]
pub use navigation::paths::drawn_controls;
pub use navigation::paths::prompt_controls;
pub use navigation::precision::measure_find;
pub use navigation::project_replace::controls as replace_controls;
#[cfg(feature = "window-trial")]
pub use navigation::rights::{down, timed, up};
use std::cell::Cell;
use std::time::{Duration, Instant};

pub async fn run(handle: WindowHandle<Axio>, target: Size<Pixels>, cx: &mut AsyncApp) -> bool {
    let app = cx.clone();
    let passed = script(handle, target, cx).await;
    finish(
        passed,
        || {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        },
        || app.update(|cx| cx.quit()),
    )
}

// A failed script can leave drafts and edits behind. Quitting would ask about
// them, and a question can bring the window on the screen. So close it first.
fn finish(passed: bool, close: impl FnOnce(), quit: impl FnOnce()) -> bool {
    if !passed {
        close();
    }
    quit();
    passed
}

#[test]
fn a_failed_script_closes_its_window_before_the_app_quits() {
    for passed in [false, true] {
        let steps = std::cell::RefCell::new(vec![]);
        let result = finish(
            passed,
            || steps.borrow_mut().push("close"),
            || steps.borrow_mut().push("quit"),
        );
        assert_eq!(result, passed);
        // After a pass the quit itself is part of what some scripts check.
        let expected: &[_] = if passed {
            &["quit"]
        } else {
            &["close", "quit"]
        };
        assert_eq!(*steps.borrow(), expected);
    }
}

async fn script(handle: WindowHandle<Axio>, target: Size<Pixels>, cx: &mut AsyncApp) -> bool {
    if std::env::args_os()
        .nth(3)
        .is_some_and(|option| option == "--test-navigation")
    {
        return checked(async {
            navigation::step("Window viewport");
            prepare_viewport(handle.into(), target, cx).await;
            navigation::run(handle, target, cx).await;
            eprintln!("Window script completed.");
        })
        .await;
    }
    if std::env::args_os()
        .nth(3)
        .is_some_and(|option| option == "--test-dictation")
    {
        return checked(async {
            prepare_viewport(handle.into(), target, cx).await;
            dictation::run(handle, cx).await;
            eprintln!("Window script completed.");
        })
        .await;
    }
    if std::env::args_os()
        .nth(3)
        .is_some_and(|option| option == "--test-question-moves")
    {
        return checked(async {
            question_presses::moves(handle, target, cx).await;
            eprintln!("Window script completed.");
        })
        .await;
    }
    if std::env::args_os()
        .nth(3)
        .is_some_and(|option| option == "--test-question-presses")
    {
        return checked(async {
            question_presses::presses(handle, target, cx).await;
            eprintln!("Window script completed.");
        })
        .await;
    }
    if std::env::args_os()
        .nth(3)
        .is_some_and(|option| option == "--test-question-keys")
    {
        return checked(async {
            question_presses::keyboard::run(handle, target, cx).await;
            eprintln!("Window script completed.");
        })
        .await;
    }
    #[cfg(feature = "window-trial")]
    return crate::window_trial::run(handle, target, cx).await;
    #[cfg(not(feature = "window-trial"))]
    {
        false
    }
}

// An assertion after a timer resumes on the native event loop. Catch it
// inside the poll so we can quit normally without reporting completion.
pub(super) async fn checked(script: impl Future<Output = ()>) -> bool {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    let mut script = std::pin::pin!(script);
    std::future::poll_fn(
        |cx| match catch_unwind(AssertUnwindSafe(|| script.as_mut().poll(cx))) {
            Ok(state) => state.map(|()| true),
            Err(_) => std::task::Poll::Ready(false),
        },
    )
    .await
}

#[test]
fn a_late_assertion_fails_the_trial_without_unwinding_into_the_event_loop() {
    use std::task::{Context, Poll, Waker};
    let mut cx = Context::from_waker(Waker::noop());
    let mut script = std::pin::pin!(checked(std::future::poll_fn({
        let mut started = false;
        move |_| {
            assert!(!started, "script failed after resuming");
            started = true;
            Poll::Pending
        }
    })));
    assert!(script.as_mut().poll(&mut cx).is_pending());
    assert_eq!(script.as_mut().poll(&mut cx), Poll::Ready(false));
    assert_eq!(
        std::pin::pin!(checked(async {})).poll(&mut cx),
        Poll::Ready(true)
    );
}

thread_local! {
    static CAME_UP: [Cell<Option<Instant>>; 2] = const { [Cell::new(None), Cell::new(None)] };
    static DOWN: Cell<bool> = const { Cell::new(false) };
    static REPEATED: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Waits before Space or Return until 0.1 s after the last of the two came up,
/// and before Tab after the last Tab. Nobody presses faster, so the app takes
/// such a press for a repeat, also with another key in between.
///
/// On Linux, Return after one that was held waits for 0.7 s. It could be the
/// second Enter key of the keyboard.
pub fn as_a_person(key: &str) {
    let Some(kind) = decides(key) else { return };
    let wait = |ms, since: Option<Instant>| {
        since.map_or(Duration::ZERO, |at| {
            Duration::from_millis(ms).saturating_sub(at.elapsed())
        })
    };
    let short = wait(100, CAME_UP.with(|it| it[kind].get()));
    let held = REPEATED.get().filter(|_| returns(key) && !DOWN.get());
    std::thread::sleep(short.max(wait(700, held)));
}

pub fn went_down(key: &str) {
    if returns(key) && DOWN.replace(true) && cfg!(target_os = "linux") {
        REPEATED.set(Some(Instant::now()));
    }
}

pub fn came_up(key: &str) {
    if let Some(kind) = decides(key) {
        CAME_UP.with(|it| it[kind].set(Some(Instant::now())));
    }
    if returns(key) {
        DOWN.set(false);
    }
}

// Modifiers can stand before the key.
fn decides(key: &str) -> Option<usize> {
    if key.ends_with("tab") {
        Some(1)
    } else {
        (key.ends_with("space") || returns(key)).then_some(0)
    }
}

fn returns(key: &str) -> bool {
    key.ends_with("enter")
}

thread_local! {
    static LOOKED: Cell<Duration> = const { Cell::new(Duration::ZERO) };
    static HELD: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// The time that says how long a button has been there for a click.
pub fn clock(now: Instant) -> Instant {
    HELD.get().unwrap_or(now) + LOOKED.get()
}

/// From now on only `look` moves that time. So it doesn't matter how long the
/// computer takes to draw.
#[cfg(feature = "window-trial")]
pub fn hold_clock() {
    HELD.set(Some(Instant::now()));
}

/// As if somebody had looked at what is drawn now for as long as a click on it
/// needs. What is drawn after this starts anew.
pub fn look() {
    LOOKED.set(LOOKED.get() + Duration::from_millis(300));
}

pub(super) fn list_key(handle: WindowHandle<Axio>, cx: &mut AsyncApp, name: &'static str) {
    as_a_person(name);
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| {
            let keystroke = Keystroke::parse(name).unwrap();
            w.dispatch_keystroke(keystroke.clone(), cx);
            w.dispatch_event(PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke }), cx);
            came_up(name);
            w.draw(cx).clear(cx);
        })
        .unwrap();
}

/// As if the open list had been on screen for as long as Return waits for that.
/// The trial of lists waits itself.
pub fn read_list(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .read_with(cx, |app, _| app.picker.as_ref().unwrap().read())
        .unwrap();
}

// A hidden Windows window defers its initial placement until shown. Size
// the client area explicitly before testing wrapping and keyboard movement.
pub(super) async fn prepare_viewport(
    window: AnyWindowHandle,
    target: Size<Pixels>,
    cx: &mut AsyncApp,
) {
    let fits = |actual: Size<Pixels>| {
        (actual.width - target.width).abs() <= px(1.)
            && (actual.height - target.height).abs() <= px(1.)
    };
    let initial = window.update(cx, |_, w, _| w.viewport_size()).unwrap();
    if !fits(initial) {
        window.update(cx, |_, w, _| w.resize(target)).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(15))
                .await;
            let actual = window.update(cx, |_, w, _| w.viewport_size()).unwrap();
            if fits(actual) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "Requested {target:?}, got {actual:?} from {initial:?}"
            );
        }
    }
    window
        .update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            eprintln!(
                "Window viewport {:?}, initially {initial:?}, active {}",
                w.viewport_size(),
                w.is_window_active()
            );
        })
        .unwrap();
}
