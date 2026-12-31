//! How the window is divided. It belongs to no area.

use crate::{Axio, Command, drafts, project::Dock, terminal, theme, ui};
use gpui::{Pixels, Size, Task, Window, px};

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

impl Sizes {
    /// The width of the sidebar one step on, or the same at its limit.
    pub fn next_sidebar(&self, wider: bool, viewport: Pixels) -> Pixels {
        let step = px(if wider { 24. } else { -24. });
        let now = ui::sidebar_width(self.sidebar_width, viewport);
        ui::sidebar_width(now + step, viewport)
    }

    /// The height of the terminal one step on, or the same at its limit.
    pub fn next_terminal(&self, taller: bool, viewport: Pixels) -> Pixels {
        let step = px(if taller { 54. } else { -54. });
        ui::clamp_height(viewport, self.terminal(viewport) + step)
    }

    fn terminal(&self, viewport: Pixels) -> Pixels {
        self.terminal_height
            .unwrap_or_else(|| ui::terminal_height(viewport, false))
    }

    /// Whether the command still changes a size.
    pub fn can(&self, cmd: &Command, viewport: Size<Pixels>) -> bool {
        use terminal::Command as Shell;
        let (width, height) = (viewport.width, viewport.height);
        match cmd {
            Command::Wider | Command::Narrower => {
                let next = self.next_sidebar(matches!(cmd, Command::Wider), width);
                !self.sidebar || next != ui::sidebar_width(self.sidebar_width, width)
            }
            Command::Terminal(Shell::Taller | Shell::Shorter) => {
                let taller = matches!(cmd, Command::Terminal(Shell::Taller));
                self.next_terminal(taller, height) != self.terminal(height)
            }
            _ => true,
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
                let wider = matches!(cmd, Command::Wider);
                let viewport = window.viewport_size().width;
                self.layout.sidebar_width = self.layout.next_sidebar(wider, viewport);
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

#[test]
fn a_step_that_would_change_nothing_is_not_offered() {
    use terminal::Command as Shell;
    let mut sizes = Sizes::default();
    let window = gpui::size(px(1024.), px(720.));
    let can = |sizes: &Sizes| {
        let shell = Command::Terminal;
        [
            Command::Narrower,
            Command::Wider,
            shell(Shell::Shorter),
            shell(Shell::Taller),
        ]
        .map(|cmd| sizes.can(&cmd, window))
    };
    assert_eq!(can(&sizes), [true; 4]);
    for _ in 0..20 {
        sizes.sidebar_width = sizes.next_sidebar(false, window.width);
        sizes.terminal_height = Some(sizes.next_terminal(false, window.height));
    }
    assert_eq!(can(&sizes), [false, true, false, true]);
    for _ in 0..20 {
        sizes.sidebar_width = sizes.next_sidebar(true, window.width);
        sizes.terminal_height = Some(sizes.next_terminal(true, window.height));
    }
    assert_eq!(can(&sizes), [true, false, true, false]);
    // Each of the two also brings a hidden sidebar back.
    sizes.sidebar = false;
    assert_eq!(can(&sizes)[..2], [true; 2]);
}
