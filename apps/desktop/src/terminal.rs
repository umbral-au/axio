//! The terminal of a project. `session` holds a shell's process and its screen.
//! Its private parts start and end programs, so nothing else is written there.
mod click;
mod commands;
mod list;
mod output;
mod panel;
mod panes;
mod session;
mod tabs;
mod view;
use super::*;
pub(crate) use click::{Frame, TerminalPress};
pub use commands::Here;
pub use list::TOGGLE;
pub use output::OutputTarget;
#[cfg(all(unix, any(test, feature = "window-trial")))]
pub use panel::doctor;
use panes::split_width;
pub use session::*;
pub use tabs::Terminals;
pub(crate) use tabs::terminal_label;
use view::terminal_line;
pub(crate) use view::{grid_size, terminal_cell};
use work::Work;

#[derive(Clone)]
pub enum Command {
    Toggle,
    Taller,
    Shorter,
    Reset,
    Expand,
    New(usize, Option<u64>),
    Select(u64),
    Split(u64, Option<u64>),
    Single(u64, u64),
    Rename(u64),
    SetName(u64, String),
    Close(u64),
    Interrupt(u64),
    Restart(u64),
    AddOutput(crate::work::OutputTarget),
    OpenOutput(crate::work::OutputTarget),
    OpenOutputAt(crate::work::OutputTarget, String),
    Doctor,
    #[cfg(unix)]
    ToggleStartup,
}
