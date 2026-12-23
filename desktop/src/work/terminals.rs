//! A tab owns the PTY, its input and the refresh timer for submitted commands.
//! Slot numbers are for display. Commands target the lifetime of one shell.
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

struct Tab {
    id: u64,
    shell: Terminal,
    submitted: Option<Instant>,
}

#[derive(Default)]
pub struct Terminals {
    slots: [Option<Box<Tab>>; 4],
    active: usize,
}

#[derive(Default)]
pub(super) struct Update {
    pub active: bool,
    pub redraw: bool,
    pub refresh: bool,
}

impl Terminals {
    pub fn current(&self) -> Option<u64> {
        self.slots[self.active].as_ref().map(|t| t.id)
    }

    pub fn list(&self) -> impl Iterator<Item = (usize, u64, bool)> + '_ {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(n, t)| t.as_ref().map(|t| (n + 1, t.id, t.shell.running())))
    }

    pub fn full(&self) -> bool {
        self.slots.iter().all(Option::is_some)
    }

    pub fn running(&self) -> bool {
        self.slots.iter().flatten().any(|t| t.shell.running())
    }

    fn install(&mut self, slot: usize, shell: Terminal) {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        self.slots[slot] = Some(Box::new(Tab {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            shell,
            submitted: None,
        }));
        self.active = slot;
    }

    #[cfg(feature = "navigation-trial")]
    pub fn fixture(&mut self, shell: Terminal) {
        assert!(self.current().is_none());
        self.install(0, shell);
    }

    pub(super) fn submitted(&mut self) {
        if let Some(t) = &mut self.slots[self.active] {
            t.submitted = Some(Instant::now());
        }
    }

    // Keep reading hidden shells as well, so a full pipe cannot stall a job.
    pub(super) fn pump(&mut self) -> Update {
        let mut update = Update::default();
        for (i, slot) in self.slots.iter_mut().enumerate() {
            let Some(t) = slot else { continue };
            let running = t.shell.running();
            let changed = t.shell.pump();
            let exited = running && !t.shell.running();
            update.redraw |= (i == self.active && changed) || exited;
            update.active |= changed;
            if let Some(since) = t.submitted {
                // Let a foreground job start. Unix can also wait for the
                // shell to regain its process group.
                let ready = since.elapsed() >= Duration::from_millis(300);
                #[cfg(unix)]
                let ready = ready && t.shell.idle();
                if ready || !t.shell.running() {
                    t.submitted = None;
                    update.refresh = true;
                }
            }
        }
        update
    }
}

#[cfg(unix)]
impl Terminals {
    fn shells(&mut self) -> impl Iterator<Item = &mut Terminal> {
        self.slots.iter_mut().flatten().map(|t| &mut t.shell)
    }
}

#[cfg(unix)]
impl Drop for Terminals {
    fn drop(&mut self) {
        Terminal::close_together(self.shells());
    }
}

impl Work {
    pub fn shell(&self) -> Option<&Terminal> {
        self.terminals.slots[self.terminals.active]
            .as_ref()
            .map(|t| &t.shell)
    }
    pub fn shell_mut(&mut self) -> Option<&mut Terminal> {
        self.terminals.slots[self.terminals.active]
            .as_mut()
            .map(|t| &mut t.shell)
    }
}

impl Axio {
    #[cfg(unix)]
    pub fn close_shells(&mut self) {
        Terminal::close_together(
            self.projects
                .iter_mut()
                .flat_map(|p| p.work.terminals.shells()),
        );
    }

    pub fn terminal_action_current(&self, cmd: &Command, window: &Window) -> bool {
        let tabs = &self.work().terminals;
        let valid = match cmd {
            Command::NewTerminal(project, id) => {
                self.index != 0 && self.index == *project && *id == tabs.current() && !tabs.full()
            }
            Command::SelectTerminal(id) => tabs.list().any(|(_, tab, _)| tab == *id),
            Command::CloseTerminal(id) => tabs.current() == Some(*id),
            Command::Restart(id) => {
                tabs.current() == Some(*id) && self.work().shell().is_some_and(|s| !s.running())
            }
            Command::Interrupt(id) => {
                self.work().panel
                    && tabs.current() == Some(*id)
                    && self.work().shell().is_some_and(Terminal::running)
            }
            _ => return true,
        };
        valid
            && !self.decision_pending(window)
            && self
                .work()
                .shell()
                .is_none_or(|s| s.mark.borrow().text.is_empty())
    }

    pub fn launch_shell(&mut self, restart: bool) -> bool {
        let tabs = &self.work().terminals;
        let slot = if restart {
            tabs.active
        } else if let Some(slot) = tabs.slots.iter().position(Option::is_none) {
            slot
        } else {
            return false;
        };
        let root = &self.project().root;
        #[cfg(feature = "navigation-trial")]
        let Some(home) = std::env::var_os("AXIO_DIR").map(PathBuf::from) else {
            self.fail("A window trial needs a disposable data folder.");
            return false;
        };
        #[cfg(not(feature = "navigation-trial"))]
        let home = std::env::home_dir().unwrap_or_else(|| root.clone());
        let (rows, cols) = self.work().shell().map_or((12, 80), |s| {
            let (rows, cols) = s.parser.screen().size();
            (rows.get(), cols.get())
        });
        match Terminal::launch(root, &home, rows, cols) {
            Ok(shell) => {
                self.end_composition();
                self.work_mut().terminals.install(slot, shell);
                true
            }
            Err(e) => {
                self.fail(format!("Could not start the shell. {e}"));
                false
            }
        }
    }

    pub fn select_terminal(&mut self, id: u64, w: &mut Window, cx: &mut Context<Self>) {
        let Some(slot) = self
            .work()
            .terminals
            .slots
            .iter()
            .position(|t| t.as_ref().is_some_and(|t| t.id == id))
        else {
            return;
        };
        self.end_composition();
        self.work_mut().terminals.active = slot;
        self.show_terminal(w, cx);
    }

    pub fn close_terminal(&mut self, id: u64, w: &mut Window, cx: &mut Context<Self>) {
        if self.work().shell().is_some_and(Terminal::running) {
            let number = self.work().terminals.active + 1;
            let answer = w.prompt(
                PromptLevel::Warning,
                &format!("Close terminal {number}?"),
                Some("This stops the shell and its running jobs. Hide the panel instead to leave them running."),
                &[PromptButton::cancel("Cancel"), PromptButton::new("Close terminal")],
                cx,
            );
            self.confirming = true;
            cx.spawn_in(w, async move |this, cx| {
                let close = matches!(answer.await, Ok(1));
                let _ = this.update_in(cx, |app, w, cx| {
                    app.confirming = false;
                    if close && app.terminal_action_current(&Command::CloseTerminal(id), w) {
                        app.remove_terminal(w, cx);
                    }
                    cx.notify();
                });
            })
            .detach();
        } else {
            self.remove_terminal(w, cx);
        }
    }

    fn remove_terminal(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.end_composition();
        let tabs = &mut self.work_mut().terminals;
        let active = tabs.active;
        tabs.slots[active] = None;
        if let Some(slot) = (active + 1..tabs.slots.len())
            .chain((0..active).rev())
            .find(|&slot| tabs.slots[slot].is_some())
        {
            tabs.active = slot;
            if self.work().panel {
                self.show_terminal(w, cx);
            }
        } else if self.work().panel {
            self.toggle_terminal(w, cx);
        }
        self.refresh_visible(w, cx);
    }
}

#[test]
#[cfg(unix)]
fn closing_four_unresponsive_shells_shares_one_timeout() {
    let dir = crate::project::fixture();
    let mut tabs = Terminals::default();
    for i in 0..4 {
        let mut shell = Terminal::launch(&dir, &dir, 12, 80).unwrap();
        shell
            .send(format!("trap '' HUP; echo $$ > ready-{i}; exec sleep 10\r").as_bytes())
            .unwrap();
        tabs.install(i, shell);
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    let pids: Vec<i32> = (0..4)
        .map(|i| {
            loop {
                tabs.pump();
                if let Some(pid) = std::fs::read_to_string(dir.join(format!("ready-{i}")))
                    .ok()
                    .and_then(|s| s.trim().parse::<i32>().ok())
                {
                    break pid;
                }
                assert!(Instant::now() < deadline, "the test shell did not start");
                std::thread::sleep(Duration::from_millis(10));
            }
        })
        .collect();
    let start = Instant::now();
    drop(tabs);
    let elapsed = start.elapsed();
    for pid in pids {
        assert!(pid > 0);
        assert_eq!(unsafe { libc::kill(pid, 0) }, -1, "shell survived shutdown");
    }
    assert!(
        elapsed < Duration::from_millis(1100),
        "closing four tabs took {elapsed:?}"
    );
}

#[test]
#[cfg(unix)]
fn output_in_a_hidden_tab_keeps_draining_without_repainting() {
    let dir = crate::project::fixture();
    let mut tabs = Terminals::default();
    tabs.install(0, Terminal::launch(&dir, &dir, 12, 80).unwrap());
    tabs.install(1, Terminal::launch(&dir, &dir, 12, 80).unwrap());
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut sent = false;
    loop {
        let change = tabs.pump();
        if sent
            && tabs.slots[0]
                .as_ref()
                .unwrap()
                .shell
                .parser
                .screen()
                .contents()
                .contains("deep-blue")
        {
            assert!(change.active);
            assert!(!change.redraw);
            break;
        }
        if !sent
            && tabs
                .slots
                .iter()
                .flatten()
                .all(|t| t.shell.parser.screen().contents().contains("❯"))
        {
            tabs.slots[0]
                .as_mut()
                .unwrap()
                .shell
                .send(b"printf 'deep-%s' blue\r")
                .unwrap();
            sent = true;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
}
