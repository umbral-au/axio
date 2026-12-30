//! What the commands of this part do.
use super::Command;
use crate::*;

impl Axio {
    pub fn run_terminal(&mut self, cmd: Command, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            Command::Rename(_) => self.open_picker(crate::Command::Terminal(cmd), window, cx),
            Command::Toggle => self.toggle_terminal(window, cx),
            Command::Taller | Command::Shorter if self.work().panel => {
                let height = window.viewport_size().height;
                let current = self
                    .terminal_height
                    .unwrap_or_else(|| ui::terminal_height(height, false));
                self.work_mut().expanded = false;
                let step = if matches!(cmd, Command::Taller) {
                    px(54.)
                } else {
                    px(-54.)
                };
                self.terminal_height = Some(ui::clamp_height(height, current + step));
            }
            Command::Reset => self.terminal_height = None,
            Command::Taller | Command::Shorter => self.tell(keys::hint(
                "Open the terminal with ⌘J.",
                "Open the terminal with Ctrl+J.",
            )),
            Command::Expand => {
                self.work_mut().expanded = !self.work().expanded;
                window.focus(&self.terminal_focus, cx);
            }
            Command::Interrupt(_) => self.send_keys(&[3], window, cx),
            Command::New(..) | Command::Restart(_) => {
                if self.launch_shell(matches!(cmd, Command::Restart(_))) {
                    self.show_terminal(window, cx);
                }
            }
            Command::Select(id) => self.select_terminal(id, window, cx),
            Command::Split(id, other) => self.split_terminal(id, other, window, cx),
            Command::Single(..) => self.single_terminal(window, cx),
            Command::SetName(id, text) => {
                self.work_mut().terminals.rename(id, &text);
                self.show_terminal(window, cx);
            }
            Command::Close(id) => self.close_terminal(id, window, cx),
            Command::AddOutput(_) => self.add_output(window, cx),
            Command::OpenOutput(_) => self.open_output(None, window, cx),
            Command::OpenOutputAt(_, location) => self.open_output(Some(location), window, cx),
            Command::Doctor => self.check_setup(window, cx),
            #[cfg(unix)]
            Command::ToggleStartup => {
                self.bare_shell = !self.bare_shell;
                self.tell(if self.bare_shell {
                    "New terminals will skip your shell startup files."
                } else {
                    "New terminals will load your shell startup files."
                });
            }
        }
    }
}
