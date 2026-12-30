//! When the next frame is drawn, which message comes first and when the bell
//! rings.

use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use axio_core::Stop;

use super::worker::Update;
use super::{Message, TICK};

#[derive(Default)]
pub(super) struct Bell {
    pub(super) focused: bool,
    pub(super) pending: bool,
}

impl Bell {
    pub(super) fn finished(&mut self, elapsed: Duration) {
        self.pending |= elapsed > Duration::from_secs(10);
    }

    // Consume even a suppressed bell so losing focus later cannot replay it.
    pub(super) fn take(&mut self) -> bool {
        std::mem::take(&mut self.pending) && !self.focused
    }
}

// Handle input before a later worker event can change what the keys mean.
pub(super) fn next_in_frame(
    messages: &Receiver<Message>,
    frame: Option<Instant>,
    reading: bool,
) -> Option<Message> {
    if reading {
        return None;
    }
    match frame {
        Some(at) => messages
            .recv_timeout(at.saturating_duration_since(Instant::now()))
            .ok(),
        None => messages.try_recv().ok(),
    }
}

// The worker can have finished successfully just before the stop request.
pub(super) fn submit_queue(
    outcome: Result<(), Stop>,
    stopping: bool,
    failure: Option<&str>,
) -> bool {
    outcome.is_ok() && !stopping && failure.is_none()
}

pub(super) fn stream_deadline(frame: Option<Instant>, message: &Message) -> Option<Instant> {
    match message {
        Message::Worker(Update::Text(delta)) if !delta.contains('\n') => frame,
        _ => None,
    }
}

pub(super) fn frame_wait(now: Instant, changing: bool, deadline: Option<Instant>) -> Duration {
    let interval = if changing {
        TICK
    } else {
        Duration::from_secs(1)
    };
    deadline.map_or(interval, |at| {
        at.saturating_duration_since(now).min(interval)
    })
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn long_turns_ring_once_and_focus_suppresses_pending_alerts() {
        let mut bell = Bell::default();
        for seconds in [5, 10, 11] {
            bell.finished(Duration::from_secs(seconds));
            assert_eq!(bell.take(), seconds > 10);
            assert!(!bell.take());
        }
        bell.focused = true;
        bell.finished(Duration::from_secs(11));
        assert!(!bell.take());
        bell.focused = false;
        assert!(!bell.take());
    }

    #[test]
    fn stop_input_precedes_a_ready_completion_and_prevents_queue_dispatch() {
        let (sender, receiver) = mpsc::channel();
        let completed = || {
            Message::Worker(Update::Ended {
                outcome: Ok(()),
                failure: None,
                usage: None,
                details: None,
            })
        };
        sender.send(Message::Input(vec![3])).unwrap();
        sender.send(completed()).unwrap();
        assert!(matches!(
            next_in_frame(&receiver, None, false),
            Some(Message::Input(_))
        ));
        assert!(next_in_frame(&receiver, None, true).is_none());
        assert!(matches!(
            receiver.try_recv(),
            Ok(Message::Worker(Update::Ended { .. }))
        ));
        assert!(!submit_queue(Ok(()), true, None));
        assert!(!submit_queue(Ok(()), false, Some("recording failed")));
        assert!(!submit_queue(Err(Stop::Cancelled), false, None));
        assert!(submit_queue(Ok(()), false, None));
        sender.send(completed()).unwrap();
        sender.send(Message::Input(vec![3])).unwrap();
        assert!(matches!(
            next_in_frame(&receiver, None, false),
            Some(Message::Worker(Update::Ended { .. }))
        ));
        assert!(matches!(
            next_in_frame(&receiver, None, false),
            Some(Message::Input(_))
        ));
    }

    #[test]
    fn only_continuing_text_can_wait_for_the_next_frame() {
        let now = Instant::now();
        let frame = now + Duration::from_millis(16);
        let delta = Message::Worker(Update::Text("hello".into()));
        assert_eq!(stream_deadline(None, &delta), None);
        let mut deadline = Some(frame);
        for _ in 0..100 {
            deadline = stream_deadline(deadline, &delta);
            assert_eq!(deadline, Some(frame));
        }
        for event in [
            Message::Input(vec![3]),
            Message::InputClosed,
            Message::Worker(Update::TextEnd),
            Message::Worker(Update::Discarded),
            Message::Worker(Update::Text("complete line\n".into())),
        ] {
            let end = stream_deadline(Some(frame), &event);
            assert_eq!(end, None);
            assert_eq!(stream_deadline(end, &delta), None);
        }
    }

    #[test]
    fn a_static_editor_checks_for_resize_only_once_a_second() {
        let now = Instant::now();
        assert_eq!(frame_wait(now, false, None), Duration::from_secs(1));
        assert_eq!(frame_wait(now, true, None), Duration::from_millis(250));
    }

    #[test]
    fn input_deadlines_preempt_the_resize_check() {
        let now = Instant::now();
        for changing in [true, false] {
            let delay = Duration::from_millis(50);
            assert_eq!(frame_wait(now, changing, Some(now + delay)), delay);
            assert_eq!(frame_wait(now + delay, changing, Some(now)), Duration::ZERO);
        }
        let paste = Duration::from_millis(500);
        assert_eq!(frame_wait(now, false, Some(now + paste)), paste);
    }
}
