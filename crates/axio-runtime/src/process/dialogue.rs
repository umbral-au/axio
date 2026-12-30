//! A child that Axio talks with: what it says on standard output reaches
//! the caller whole and apart from its standard error.

use std::sync::Mutex;
use std::task::{Context, Waker};
use std::time::{Duration, Instant};

use super::{Background, Capture, Exit, Handoff, InputError, Limits, Runtime, Spec, StartError};
use crate::Cancel;

/// How much standard output waits for the caller before the pipe is left
/// alone. One more read can go over it.
pub const UNREAD: usize = 256 * 1024;
/// How much of the end of standard error is kept.
pub const ERRORS_KEPT: usize = 64 * 1024;
/// The most input that may wait to be written. One message can carry
/// several pictures.
const QUEUED: usize = 16 * 1024 * 1024;

impl Runtime {
    /// Starts a child through the process door to talk with, and returns
    /// once it runs, or why it could not start. It has no timeout and ends
    /// as a [`Background`] child does.
    pub fn start_dialogue(&self, spec: Spec) -> Result<Dialogue, StartError> {
        // The capture keeps half its bytes from the start of the output.
        let errors = Limits {
            bytes: 2 * ERRORS_KEPT,
            lines: usize::MAX,
        };
        let handoff = Handoff {
            unread: Some(Mutex::default()),
            room: QUEUED,
            ..Handoff::new(Capture::new(errors))
        };
        Ok(Dialogue(self.start_child(spec, handoff)?))
    }
}

/// A running child that Axio talks with, started by
/// [`Runtime::start_dialogue`]. Dropping it stops the child and everything
/// it started.
#[derive(Debug)]
pub struct Dialogue(Background);

/// What there was to read of a child's standard output.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Said {
    /// The next bytes, however the child divided them.
    Bytes(Vec<u8>),
    Nothing,
    /// The child closed its output and all of it has been read. The child
    /// may live on.
    Over,
    /// No more will come, and something may be missing: the output could
    /// not be read, or the child is gone and another process kept it open.
    Lost,
}

impl Dialogue {
    /// The child's process id, which may be another's once it has ended.
    pub(super) fn id(&self) -> Option<i32> {
        let id = self.0.handoff.slot.lock().unwrap().id?;
        i32::try_from(id).ok()
    }

    /// Takes what the child has said since the last call, waiting for it
    /// for at most `limit`.
    pub fn read(&self, limit: Duration) -> Said {
        let handoff = &self.0.handoff;
        let deadline = Instant::now() + limit;
        let mut slot = handoff.slot.lock().unwrap();
        loop {
            if let Some(unread) = &handoff.unread {
                let mut unread = unread.lock().unwrap();
                let bytes = unread.take();
                if !bytes.is_empty() {
                    return Said::Bytes(bytes);
                }
                if unread.ended {
                    return Said::Over;
                }
                if unread.failed || slot.result.is_some() || slot.gone {
                    return Said::Lost;
                }
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Said::Nothing;
            }
            slot = handoff.changed.wait_timeout(slot, left).unwrap().0;
        }
    }

    /// Queues `bytes` for the child's input and, with `end`, closes it
    /// after them. Never waits for the child.
    pub fn write(&self, bytes: &[u8], end: bool) -> Result<(), InputError> {
        self.0.write(bytes, end)
    }

    /// Whether the child no longer took what was written for it. What was
    /// still waiting is dropped then, and nobody knows how much of the rest
    /// it read.
    pub fn input_failed(&self) -> bool {
        let unread = self.0.handoff.unread.as_ref();
        unread.is_some_and(|unread| unread.lock().unwrap().deaf)
    }

    /// The end of what the child wrote to standard error so far. It may
    /// begin inside a line or a character.
    pub fn errors(&self) -> Vec<u8> {
        self.0.recent(ERRORS_KEPT)
    }

    /// How the child ended, or `None` while it runs or is being stopped.
    pub fn exit(&self) -> Option<Result<Exit, String>> {
        self.0.exit()
    }

    /// Whether something the child started was still running when the child
    /// itself had ended, so that Axio had to end it.
    pub fn left_behind(&self) -> bool {
        let unread = self.0.handoff.unread.as_ref();
        unread.is_some_and(|unread| unread.lock().unwrap().left)
    }

    /// Whether the child or what it started was killed, since a request to
    /// stop was not enough.
    pub fn killed(&self) -> bool {
        let unread = self.0.handoff.unread.as_ref();
        unread.is_some_and(|unread| unread.lock().unwrap().killed)
    }

    /// Blocks until the child and everything in its group have ended, for
    /// at most `limit`. Returns whether they have.
    pub fn wait(&self, limit: Duration) -> bool {
        self.0.wait(limit, false, &Cancel::new())
    }

    /// Asks the I/O thread to stop the child and everything it started: a
    /// request to stop, the spec's grace period, then a kill. What it says
    /// from then on is dropped.
    pub fn stop(&self) {
        self.0.stop();
    }
}

/// Standard output that waits to be read, and what became of the input.
#[derive(Default)]
pub(super) struct Unread {
    bytes: Vec<u8>,
    ended: bool,
    /// Reading the output failed, so its end is not known.
    failed: bool,
    /// Writing the input failed.
    pub(super) deaf: bool,
    /// The child is being stopped, so what it still says is dropped. If
    /// it waited, a full pipe could keep the child from ending.
    ignored: bool,
    /// See [`Dialogue::left_behind`].
    pub(super) left: bool,
    /// See [`Dialogue::killed`].
    pub(super) killed: bool,
    /// Wakes the I/O thread once there is room again.
    room: Option<Waker>,
}

impl Unread {
    /// Whether more may be read from the pipe. If not, the task is woken
    /// once some has been taken. Of a child that has `exited`, the pipe
    /// holds a last bit, which is taken at once: it is lost when the child
    /// is cleaned up.
    pub(super) fn has_room(&mut self, exited: bool, cx: &Context<'_>) -> bool {
        let most = if exited { 2 * UNREAD } else { UNREAD };
        let room = self.ignored || self.bytes.len() < most;
        if !room {
            self.room = Some(cx.waker().clone());
        }
        room
    }

    pub(super) fn push(&mut self, bytes: &[u8]) {
        if !self.ignored {
            self.bytes.extend_from_slice(bytes);
        }
    }

    /// No more is read. A pipe that did not end `cleanly` may have held
    /// more.
    pub(super) fn end(&mut self, cleanly: bool) {
        self.ended = cleanly;
        self.failed = !cleanly;
    }

    pub(super) fn ignore(&mut self) {
        self.ignored = true;
    }

    fn take(&mut self) -> Vec<u8> {
        if let Some(room) = self.room.take() {
            room.wake();
        }
        std::mem::take(&mut self.bytes)
    }
}
