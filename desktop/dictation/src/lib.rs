//! Dictation for any app: what is said into the microphone becomes text that
//! is ready to insert at a cursor. Speech is recognised on this device.
//!
//! This crate knows nothing about the app that uses it and opens no window.
//! It keeps recordings and words in memory only. The one file it writes is
//! the [speech model](model), and it uses no network: the app supplies the
//! bytes.
//!
//! ```no_run
//! use dictation::{Recogniser, State, engine, microphone, model};
//!
//! let path = model::ENGLISH.path("models".as_ref());
//! let mut recogniser = Recogniser::new(move || engine::open(&model::ENGLISH, &path));
//! let held = recogniser.listen(microphone::open, Vec::new());
//! // The user speaks and lets go of the key.
//! held.release();
//! while !matches!(held.state(), State::Done(_)) {}
//! ```
pub mod engine;
mod listen;
pub mod microphone;
pub mod model;
mod sound;
pub mod text;

pub use listen::{Dictation, Ended, Feed, Hear, Heard, Opened, Recogniser, State};

/// Why nothing was heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Let go before the microphone was on.
    TooShort,
    NoMicrophone,
    /// The system does not let this app use the microphone.
    Denied,
    /// Another app has the microphone to itself.
    Busy,
    /// The microphone is on, but sends no sound at all.
    Silent,
    /// Sound, but no words in it.
    NoWords,
    /// The speech model is missing or damaged.
    Model,
    /// The engine needs a newer processor.
    Processor,
    Engine,
}
