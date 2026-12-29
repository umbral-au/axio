//! Dispatch only to hidden, disposable application windows.
mod navigation;
use crate::Axio;
use gpui::{AnyWindowHandle, AsyncApp, Keystroke, Pixels, PlatformInput, Size, WindowHandle, px};
pub use navigation::clicks::watch;
#[cfg(feature = "window-trial")]
pub use navigation::clicks::{answers, press};
pub use navigation::output::{grid_controls, snapshot_controls, terminal_panes, terminal_tabs};
#[cfg(feature = "window-trial")]
pub use navigation::paths::drawn_controls;
#[cfg(any(not(feature = "voice-demo"), feature = "voice-local"))]
pub use navigation::paths::prompt_controls;
pub use navigation::precision::measure_find;
pub use navigation::project_replace::controls as replace_controls;
#[cfg(feature = "window-trial")]
pub use navigation::rights::shipped;

pub async fn run(handle: WindowHandle<Axio>, target: Size<Pixels>, cx: &mut AsyncApp) -> bool {
    if std::env::args_os()
        .nth(3)
        .is_some_and(|option| option == "--test-navigation")
    {
        let passed = checked(async {
            prepare_viewport(handle.into(), target, cx).await;
            navigation::run(handle, target, cx).await;
            eprintln!("Window script completed.");
        })
        .await;
        if !passed {
            // A failed replacement assertion can leave a dirty fixture.
            // Do not leave AppKit waiting for an invisible quit dialog.
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        }
        return passed;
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

pub(super) fn list_key(handle: WindowHandle<Axio>, cx: &mut AsyncApp, name: &'static str) {
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| {
            let keystroke = Keystroke::parse(name).unwrap();
            w.dispatch_keystroke(keystroke.clone(), cx);
            w.dispatch_event(PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke }), cx);
            w.draw(cx).clear(cx);
        })
        .unwrap();
}

// A hidden Windows window defers its initial placement until shown. Size
// the client area explicitly before testing wrapping and keyboard movement.
pub(super) async fn prepare_viewport(
    window: AnyWindowHandle,
    target: Size<Pixels>,
    cx: &mut AsyncApp,
) {
    use std::time::{Duration, Instant};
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
                "Window viewport {:?}, initially {initial:?}",
                w.viewport_size()
            );
        })
        .unwrap();
}
