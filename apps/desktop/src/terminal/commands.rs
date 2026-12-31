//! What the commands of this part do.
use super::Command;
use crate::*;
use rules::{On, OnList, OnPage, Rules};

impl areas::Act for Command {
    fn rules(&self, open: &rules::Open) -> Rules {
        let (list, page) = match self {
            #[cfg(unix)]
            Command::ToggleStartup if open.settings => (OnList::Refreshes, OnPage::Stays),
            Command::Rename(_) => (OnList::Stays, OnPage::Closes),
            Command::Toggle if open.terminal => {
                (OnList::Closes, OnPage::Focuses(keys::Region::Terminal))
            }
            _ => (OnList::Closes, OnPage::Closes),
        };
        Rules {
            list,
            page,
            keeps_find: matches!(self, Command::AddOutput(_) | Command::OpenOutput(_))
                && open.reader,
            records_place: matches!(self, Command::OpenOutput(_) | Command::OpenOutputAt(..)),
            once: matches!(
                self,
                Command::New(..) | Command::Close(_) | Command::Restart(_) | Command::Interrupt(_)
            ),
            acts: match self {
                Command::Restart(id) | Command::Interrupt(id) => Some(On::This(id.to_string())),
                _ => None,
            },
            ..Rules::default()
        }
    }

    fn icon(&self) -> ui::Icon {
        match self {
            Command::Toggle | Command::Taller | Command::Shorter => ui::Icon::Terminal,
            _ => ui::Icon::Search,
        }
    }

    fn ready(&self, app: &mut Axio, window: &mut Window, cx: &mut Context<Axio>) -> Option<Held> {
        if !app.terminal_action_current(self, window) {
            return None;
        }
        if let Command::AddOutput(target)
        | Command::OpenOutput(target)
        | Command::OpenOutputAt(target, _) = self
        {
            if *target != app.output_target(cx)
                || app.index == 0
                || !app.work().panel
                || app.covered()
                || app.input.is_some()
                || app.decision_pending(window)
                || app
                    .work()
                    .shell()
                    .is_none_or(|shell| !shell.mark.borrow().text.is_empty())
            {
                return None;
            }
            if app.voice.active.is_some() {
                return None;
            }
            #[cfg(feature = "voice-local")]
            if app.recording || app.voice.hands_free.is_some() {
                return None;
            }
            if app.find.waits_for_output() {
                app.tell("Find a match or clear the search before using the terminal selection.");
                cx.notify();
                return None;
            }
        }
        Some(Held::default())
    }
}

pub struct Here;

impl areas::Area for Here {}

impl Axio {
    pub fn run_terminal(&mut self, cmd: Command, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            Command::Rename(id) => self.name_terminal(id, window, cx),
            Command::Toggle => self.toggle_terminal(window, cx),
            Command::Taller | Command::Shorter if self.work().panel => {
                let height = window.viewport_size().height;
                let current = self
                    .layout
                    .terminal_height
                    .unwrap_or_else(|| ui::terminal_height(height, false));
                self.work_mut().expanded = false;
                let step = if matches!(cmd, Command::Taller) {
                    px(54.)
                } else {
                    px(-54.)
                };
                self.layout.terminal_height = Some(ui::clamp_height(height, current + step));
                self.keep(&["terminal"]);
            }
            Command::Reset => {
                self.layout.terminal_height = None;
                self.keep(&["terminal"]);
            }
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
                self.keep(&["bare_shell"]);
            }
        }
    }
}
