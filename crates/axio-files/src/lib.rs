//! Names, opens and reads files safely: which names and texts may hold a
//! credential, and how a file is opened without following a link.
//!
//! What never goes in: finding or starting a program, Git, where Axio keeps
//! its own data, a question to a person, and anything about a window or a
//! terminal.

pub mod digest;
pub mod disk;
pub mod identity;
pub mod names;
pub mod secrets;
pub mod text;
