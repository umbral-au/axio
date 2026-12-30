//! How Desktop and Git open, move and name files: without following a link or
//! taking the place of another file. It also knows which names and texts may
//! hold a credential.
//!
//! What never goes in: finding or starting a program, Git, where Axio keeps
//! its own data, the engine's own rules for files, a question to a person, and
//! anything about a window or a terminal.

pub mod digest;
pub mod disk;
pub mod identity;
pub mod names;
pub mod secrets;
pub mod text;
