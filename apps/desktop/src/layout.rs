//! How the window is divided. It belongs to no area.

use gpui::{Pixels, Task, px};

/// How the window shares its room. Without a size somebody dragged, each has
/// its usual one.
pub struct Sizes {
    /// Half of the space until somebody drags the edge.
    pub dock_width: Option<Pixels>,
    pub sidebar: bool,
    pub sidebar_width: Pixels,
    pub terminal_height: Option<Pixels>,
    /// Whether the chat and a pane had room beside each other at the last look.
    pub fits: bool,
    /// Reads a pane again soon after it came back.
    pub refresh: Option<Task<()>>,
}

impl Default for Sizes {
    fn default() -> Self {
        Self {
            dock_width: None,
            sidebar: true,
            sidebar_width: px(242.),
            terminal_height: None,
            fits: false,
            refresh: None,
        }
    }
}
