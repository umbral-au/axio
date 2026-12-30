//! What asks a model, what its tools do and what a chat keeps.
//!
//! The I/O thread, the transport and the [process door](process) are
//! `axio-io`. Its public names are passed on here, except its helpers for
//! private files.

pub mod background;
pub mod credentials;
pub mod environment;
pub mod files;
pub mod instructions;
pub mod models;
pub mod outputs;
pub mod pictures;
pub mod provider;
pub mod reasoning;
pub mod runs;
pub mod session;
pub mod settings;
pub mod shell;
pub mod tasks;
pub mod usage;

pub use axio_io::{
    Bytes, Cancel, Config, Deadlines, Error, Kind, Lingering, Phase, Request, Response, Runtime,
    folders, places, process,
};
use axio_io::{digest, storage};
