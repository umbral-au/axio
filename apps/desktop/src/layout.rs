//! How the window is divided. It belongs to no area.

use gpui::Pixels;

/// How the window shares its room. Without a size somebody dragged, each has
/// its usual one.
pub struct Sizes {
    /// Half of the space until somebody drags the edge.
    pub dock_width: Option<Pixels>,
    pub sidebar: bool,
    pub sidebar_width: Pixels,
    pub terminal_height: Option<Pixels>,
}
