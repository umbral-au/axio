//! Short movements when something opens or closes.
use super::*;
use gpui::{AnimationExt, SpringAnimation, SpringConfig, SpringPlayback};

// Settles in about 120 ms without going past its end.
const QUICK: SpringConfig = SpringConfig::new(3844., 124., 1.);
// Closer than this to the end is there. It is one pixel of a sidebar.
const NEAR: f32 = 0.005;

/// Moves something in or out. `draw` gets 0 while it is away, 1 when it is there, and what is between
/// on the way, also when it turns round halfway.
///
/// Only the drawing may depend on that number. Give the layout its final size at once, so that a click
/// counts where things will be and no text or terminal wraps again at each step. Draw it under the same
/// `name` in every frame, also while it is away, or it starts at its end. Nothing that has to be read
/// before a yes moves, so pass `still` while a question is on screen.
///
/// ```ignore
/// glide("notice", self.open, self.awaits_answer(window), panel, |panel, at| panel.opacity(at))
/// ```
///
/// It is at its end at once where the system asks for less movement, and in window trials.
pub(crate) fn glide<E: IntoElement + 'static>(
    name: &'static str,
    there: bool,
    still: bool,
    element: E,
    draw: impl FnOnce(E, f32) -> E + 'static,
) -> impl IntoElement {
    let playback = if still {
        SpringPlayback::Completed
    } else {
        SpringPlayback::Running
    };
    let spring = SpringAnimation::new(QUICK)
        .to(if there { 1. } else { 0. })
        .with_epsilon(NEAR)
        .playback(playback);
    element.with_spring(name, spring, |element, at: f32| {
        draw(element, at.clamp(0., 1.))
    })
}

/// Follows the setting of the system for less movement. It can change while Axio is behind another app.
pub(crate) fn follow_system(window: &mut Window, cx: &mut Context<Axio>) {
    if crate::ask::trial(std::env::args_os()) {
        cx.set_reduce_motion(true);
        return;
    }
    cx.set_reduce_motion(less_movement());
    cx.observe_window_activation(window, |_, window, cx| {
        if window.is_window_active() {
            cx.set_reduce_motion(less_movement());
        }
    })
    .detach();
}

#[cfg(axio_appkit)]
fn less_movement() -> bool {
    unsafe extern "C" {
        fn axio_less_movement() -> bool;
    }
    // SAFETY: it takes nothing, and GPUI calls this on the main thread.
    unsafe { axio_less_movement() }
}

#[cfg(windows)]
fn less_movement() -> bool {
    use std::ffi::c_void;
    // "Animation effects" in the settings of Windows.
    const SPI_GETCLIENTAREAANIMATION: u32 = 0x1042;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SystemParametersInfoW(action: u32, number: u32, value: *mut c_void, notify: u32) -> i32;
    }
    let mut moves = 0i32;
    // SAFETY: for this action Windows writes one BOOL to `value`.
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&raw mut moves).cast::<c_void>(),
            0,
        )
    };
    read == 0 || moves == 0
}

// Linux has no one place for this, and what Axio links does not read the settings of the desktops. So
// nothing moves there.
#[cfg(not(any(axio_appkit, windows)))]
fn less_movement() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::SpringState;

    #[test]
    fn a_movement_takes_about_120_milliseconds_and_never_goes_too_far() {
        let away = SpringState {
            position: 0.,
            velocity: 0.,
        };
        let taken = QUICK.settle_time(away, 1., NEAR).as_millis();
        assert!((100..=140).contains(&taken), "{taken} ms");
        let places: Vec<_> = (0..=14)
            .map(|step| QUICK.step(away, 1., step as f32 / 100.).position)
            .collect();
        assert!(places.is_sorted(), "{places:?}");
        assert!(places.iter().all(|at| *at <= 1.), "{places:?}");
    }
}
