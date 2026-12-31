//! How the window is divided. It belongs to no area.

use crate::{Axio, Command, drafts, project::Dock, theme, ui};
use gpui::{Pixels, Task, Window, px};

/// How the window shares its room. Without a size somebody dragged, each has
/// its usual one.
pub struct Sizes {
    /// Half of the space until somebody drags the edge.
    pub dock_width: Option<Pixels>,
    pub sidebar: bool,
    /// What somebody last chose for it. Axio also shows it by itself, such as
    /// when a project opens.
    pub sidebar_chosen: bool,
    pub sidebar_width: Pixels,
    pub terminal_height: Option<Pixels>,
    /// The project and its pane that were beside the chat at the last look.
    pub beside: Option<(usize, Dock)>,
    /// The project and its pane in the last frame.
    pub drawn: Option<(usize, Dock)>,
    /// The same, if the keyboard was in that pane when this frame began.
    pub typed_in: Option<(usize, Dock)>,
    /// Reads a pane again soon after it came back.
    pub refresh: Option<Task<()>>,
}

impl Default for Sizes {
    fn default() -> Self {
        Self {
            dock_width: None,
            sidebar: true,
            sidebar_chosen: true,
            sidebar_width: px(242.),
            terminal_height: None,
            beside: None,
            drawn: None,
            typed_in: None,
            refresh: None,
        }
    }
}

impl Axio {
    /// Each of these is a choice, so the next start has it too.
    pub(super) fn resize(&mut self, cmd: &Command, window: &mut Window) {
        match cmd {
            Command::LargerText | Command::SmallerText | Command::DefaultText => {
                let size = if matches!(cmd, Command::DefaultText) {
                    theme::TextSize::default()
                } else {
                    self.text_size.step(matches!(cmd, Command::LargerText))
                };
                self.set_text_size(size);
                self.capture_layout();
                self.keep(&["text_percent"]);
                #[cfg(axio_appkit)]
                crate::transcript::announce(&format!("Text size {} percent", size.percent()));
                window.refresh();
            }
            Command::ResetLayout => {
                self.apply_panes(drafts::Panes::default());
                self.work_mut().expanded = false;
                self.tell("Restored the default layout and text size.");
                self.keep_sizes();
            }
            Command::Sidebar => {
                self.layout.sidebar = !self.layout.sidebar;
                self.layout.sidebar_chosen = self.layout.sidebar;
                self.keep(&["visible"]);
            }
            Command::Narrower | Command::Wider => {
                // One that is there already may be one that nobody chose.
                let hidden = !self.layout.sidebar;
                if hidden {
                    self.layout.sidebar = true;
                    self.layout.sidebar_chosen = true;
                }
                let viewport = window.viewport_size().width;
                let width = ui::sidebar_width(self.layout.sidebar_width, viewport);
                let adjustment = if matches!(cmd, Command::Wider) {
                    px(24.)
                } else {
                    px(-24.)
                };
                self.layout.sidebar_width = ui::sidebar_width(width + adjustment, viewport);
                self.keep(if hidden {
                    &["visible", "sidebar"]
                } else {
                    &["sidebar"]
                });
            }
            _ => {}
        }
    }
}
