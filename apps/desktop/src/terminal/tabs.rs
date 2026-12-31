//! A tab owns the PTY, its input and the refresh timer for submitted commands.
//! Slot numbers are for display. Commands target the lifetime of one shell.
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

struct Tab {
    id: u64,
    shell: Terminal,
    label: String,
    submitted: Option<Instant>,
    /// Axio filled the prompt and no Return has gone through yet.
    command_waiting: bool,
}

#[derive(Default)]
pub struct Terminals {
    slots: [Option<Box<Tab>>; 4],
    active: usize,
    pair: Option<[u64; 2]>,
    /// The key that went down last, and in which tab. It repeats there until
    /// other text reaches the shell or something else takes the keyboard.
    pub(super) last_key: Option<(u64, String)>,
}

#[derive(Default)]
pub(crate) struct Update {
    pub active: bool,
    pub redraw: bool,
    pub partner_changed: bool,
    pub refresh: bool,
}

pub(super) fn terminal_label(text: &str) -> Option<&str> {
    use unicode_segmentation::UnicodeSegmentation;
    let name = text.trim();
    (text.len() <= 256
        && !text.chars().any(crate::agent::review_text::hidden)
        && name.graphemes(true).count() <= 24)
        .then_some(name)
}

impl Terminals {
    fn slot(&self, id: u64) -> Option<usize> {
        self.slots
            .iter()
            .position(|t| t.as_ref().is_some_and(|t| t.id == id))
    }

    pub fn label(&self, id: u64) -> Option<&str> {
        let name = &self.slots[self.slot(id)?].as_ref()?.label;
        (!name.is_empty()).then_some(name)
    }

    /// What the shell in this tab is called.
    pub fn shell_name(&self, id: u64) -> &str {
        self.slot(id)
            .and_then(|slot| self.slots[slot].as_ref())
            .map_or(crate::terminal::SHELL, |t| t.shell.name())
    }

    pub fn rename(&mut self, id: u64, text: &str) -> bool {
        let Some(t) = &mut self.slots[self.active] else {
            return false;
        };
        let Some(name) = terminal_label(text) else {
            return false;
        };
        if t.id != id {
            return false;
        }
        t.label = name.to_owned();
        true
    }

    pub fn pair(&self) -> Option<[u64; 2]> {
        self.pair
    }

    pub fn partner(&self) -> Option<u64> {
        let id = self.current()?;
        self.pair?.into_iter().find(|other| *other != id)
    }

    pub fn partner_shell(&self) -> Option<&Terminal> {
        Some(&self.slots[self.slot(self.partner()?)?].as_ref()?.shell)
    }

    pub fn partner_mut(&mut self) -> Option<&mut Terminal> {
        let slot = self.slot(self.partner()?)?;
        Some(&mut self.slots[slot].as_mut()?.shell)
    }

    fn select(&mut self, id: u64) -> bool {
        let Some(slot) = self.slot(id) else {
            return false;
        };
        self.active = slot;
        self.pair = self.pair.filter(|pair| pair.contains(&id));
        true
    }

    fn split(&mut self, id: u64, other: u64) -> bool {
        if self.current() != Some(id) || id == other || self.pair.is_some() || !self.select(other) {
            return false;
        }
        self.pair = Some([id, other]);
        true
    }

    fn remove_current(&mut self) {
        let partner = self.partner().and_then(|id| self.slot(id));
        self.pair = None;
        self.slots[self.active] = None;
        self.active = partner
            .or_else(|| {
                (self.active + 1..self.slots.len())
                    .chain((0..self.active).rev())
                    .find(|&i| self.slots[i].is_some())
            })
            .unwrap_or(0);
    }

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
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        // Restart keeps the tab's position and name, but retires all old commands.
        let mut label = String::new();
        if let Some(old) = &mut self.slots[slot] {
            label = std::mem::take(&mut old.label);
            if let Some(pair) = &mut self.pair {
                for side in pair {
                    if *side == old.id {
                        *side = id;
                    }
                }
            }
        } else {
            self.pair = None;
        }
        self.slots[slot] = Some(Box::new(Tab {
            id,
            label,
            shell,
            submitted: None,
            command_waiting: false,
        }));
        self.active = slot;
    }

    #[cfg(any(all(test, unix), feature = "navigation-trial"))]
    pub fn fixture(&mut self, shell: Terminal) {
        assert!(self.current().is_none());
        self.install(0, shell);
    }

    /// Leave a command at the prompt for the person to read, edit and run.
    pub fn put_command(&mut self, command: &[u8]) -> std::io::Result<()> {
        let tab = self.slots[self.active]
            .as_mut()
            .ok_or_else(|| std::io::Error::other("No terminal is open."))?;
        tab.shell.send(command)?;
        tab.command_waiting = true;
        self.last_key = None;
        tab.shell.pump();
        Ok(())
    }

    pub(super) fn command_waiting(&self) -> bool {
        self.slots[self.active]
            .as_ref()
            .is_some_and(|tab| tab.command_waiting)
    }

    pub(super) fn sent(&mut self, input: &[u8], refresh: bool) {
        if let Some(t) = &mut self.slots[self.active] {
            if input == b"\r" {
                t.command_waiting = false;
            }
            if refresh {
                t.submitted = Some(Instant::now());
            }
        }
    }

    // Keep reading hidden shells as well, so a full pipe cannot stall a job.
    pub(crate) fn pump(&mut self) -> Update {
        let mut update = Update::default();
        for (i, slot) in self.slots.iter_mut().enumerate() {
            let Some(t) = slot else { continue };
            let running = t.shell.running();
            let changed = t.shell.pump();
            let exited = running && !t.shell.running();
            update.redraw |= (i == self.active && changed) || exited;
            update.partner_changed |=
                changed && i != self.active && self.pair.is_some_and(|pair| pair.contains(&t.id));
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

    pub fn terminal_action_current(&self, cmd: &terminal::Command, window: &Window) -> bool {
        let tabs = &self.work().terminals;
        let valid = match cmd {
            terminal::Command::New(project, id) => {
                self.index != 0 && self.index == *project && *id == tabs.current() && !tabs.full()
            }
            terminal::Command::Select(id) => tabs.list().any(|(_, tab, _)| tab == *id),
            terminal::Command::Split(id, other) => {
                tabs.current() == Some(*id)
                    && tabs.pair.is_none()
                    && other.map_or_else(
                        || !tabs.full(),
                        |other| other != *id && tabs.slot(other).is_some(),
                    )
            }
            terminal::Command::Single(id, other) => {
                tabs.current() == Some(*id) && tabs.partner() == Some(*other)
            }
            terminal::Command::SetName(id, text) => {
                tabs.current() == Some(*id)
                    && self.names_terminal(*id)
                    && self.field.text() == *text
                    && terminal_label(text).is_some()
            }
            terminal::Command::Rename(id) | terminal::Command::Close(id) => {
                tabs.current() == Some(*id)
            }
            terminal::Command::Restart(id) => {
                tabs.current() == Some(*id) && self.work().shell().is_some_and(|s| !s.running())
            }
            terminal::Command::Interrupt(id) => {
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
        let (rows, cols) = self.work().shell().map_or((12, 80), |s| {
            let (rows, cols) = s.parser.screen().size();
            (rows.get(), cols.get())
        });
        #[cfg(feature = "navigation-trial")]
        let Some(home) = std::env::var_os("AXIO_DIR").map(PathBuf::from) else {
            self.fail("A window trial needs a disposable data folder.");
            return false;
        };
        #[cfg(not(feature = "navigation-trial"))]
        let home = std::env::home_dir().unwrap_or_else(|| root.clone());
        #[cfg(windows)]
        let shell = Terminal::launch(root, &home, rows, cols);
        #[cfg(unix)]
        let shell = if self.bare_shell {
            Terminal::launch(root, &home, rows, cols)
        } else {
            Terminal::launch_login(root, &crate::shell::Shell::current(), rows, cols)
        };
        match shell {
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

    pub(super) fn select_terminal(&mut self, id: u64, w: &mut Window, cx: &mut Context<Self>) {
        self.end_composition();
        self.work_mut().terminals.select(id);
        self.show_terminal(w, cx);
    }

    pub(super) fn split_terminal(
        &mut self,
        id: u64,
        other: Option<u64>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.fits_terminal_pair(w, cx) {
            self.tell("Widen the window or hide the sidebar to split the terminal.");
            return;
        }
        if let Some(other) = other {
            self.end_composition();
            if !self.work_mut().terminals.split(id, other) {
                return;
            }
        } else if self.launch_shell(false) {
            let tabs = &mut self.work_mut().terminals;
            tabs.pair = Some([id, tabs.current().unwrap()]);
        } else {
            return;
        }
        self.show_terminal(w, cx);
    }

    pub(super) fn single_terminal(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.work_mut().terminals.pair = None;
        self.show_terminal(w, cx);
    }

    pub(super) fn close_terminal(&mut self, id: u64, w: &mut Window, cx: &mut Context<Self>) {
        if self.work().shell().is_some_and(Terminal::running) {
            let number = self.work().terminals.active + 1;
            let answer = decision::ask(
                &format!("Close terminal {number}?"),
                "This stops the shell and its running jobs. Hide the panel instead to leave them running.",
                vec![("Close terminal", ())],
                w,
                cx,
            );
            self.confirming = true;
            cx.spawn_in(w, async move |this, cx| {
                let close = answer.await.is_some();
                let _ = this.update_in(cx, |app, w, cx| {
                    app.confirming = false;
                    if close && app.terminal_action_current(&terminal::Command::Close(id), w) {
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
        tabs.remove_current();
        if tabs.current().is_some() {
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
    other_shell_output(false);
}

#[test]
#[cfg(unix)]
fn a_command_left_at_the_prompt_belongs_to_just_that_shell() {
    let dir = crate::project::fixture();
    let mut tabs = Terminals::default();
    let shell = || Terminal::launch(&dir, &dir, 12, 80).unwrap();
    tabs.install(0, shell());
    let first = tabs.current().unwrap();
    tabs.put_command(b"echo reef").unwrap();
    tabs.install(1, shell());
    assert!(!tabs.command_waiting());
    tabs.sent(b"\r", false);
    assert!(tabs.select(first));
    assert!(tabs.command_waiting());
    tabs.install(0, shell());
    assert!(!tabs.command_waiting());
}

#[test]
#[cfg(unix)]
fn split_output_does_not_invalidate_the_selected_shell() {
    other_shell_output(true);
}

#[cfg(all(test, unix))]
fn other_shell_output(paired: bool) {
    let dir = crate::project::fixture();
    let mut tabs = Terminals::default();
    tabs.install(0, Terminal::launch(&dir, &dir, 12, 80).unwrap());
    let left = tabs.current().unwrap();
    tabs.install(1, Terminal::launch(&dir, &dir, 12, 80).unwrap());
    if paired {
        let right = tabs.current().unwrap();
        assert!(tabs.split(right, left));
        assert!(tabs.select(right));
    }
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
            assert_eq!(change.partner_changed, paired);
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

#[test]
fn terminal_label_is_short_visible_text_or_reset() {
    assert_eq!(terminal_label("  開発  "), Some("開発"));
    assert_eq!(terminal_label("  "), Some(""));
    assert!(terminal_label(&"é".repeat(24)).is_some());
    for s in [
        "hidden\u{202e}",
        "a\tb",
        "lines\n",
        "abc\0",
        &"é".repeat(25),
    ] {
        assert_eq!(terminal_label(s), None);
    }
}

#[cfg(unix)]
#[test]
fn split_terminals_keep_identity_order_and_names_across_changes() {
    let dir = crate::project::fixture();
    let launch = || Terminal::launch(&dir, &dir, 12, 80).unwrap();
    let mut tabs = Terminals::default();
    tabs.install(0, launch());
    let left = tabs.current().unwrap();
    tabs.install(1, launch());
    let hidden = tabs.current().unwrap();
    tabs.install(2, launch());
    let right = tabs.current().unwrap();
    assert!(!tabs.split(right, right));
    assert!(!tabs.split(left, hidden));
    assert!(tabs.split(right, left));
    assert_eq!(tabs.pair(), Some([right, left]));
    assert!(tabs.select(right));
    assert!(tabs.rename(right, " Server "));
    assert!(!tabs.rename(left, "wrong shell"));
    assert_eq!(tabs.pair(), Some([right, left]));
    assert_eq!(tabs.partner(), Some(left));
    let mut menu = crate::picker::Picker::commands(true);
    menu.entries.extend(tabs.command_rows(1));
    let choices = menu.entries.iter().filter(
        |e| matches!(e.command, crate::Command::Terminal(Command::Select(id)) if id == left),
    );
    assert_eq!(choices.count(), 1, "one command for the other pane");
    for name in ["Switch to terminal 1", "Focus other terminal pane"] {
        menu.search(name);
        assert!(
            matches!(menu.choice(), Some(crate::Command::Terminal(Command::Select(id))) if id == left)
        );
    }
    tabs.install(2, launch());
    let next = tabs.current().unwrap();
    assert_eq!(tabs.pair(), Some([next, left]));
    assert!(!tabs.select(right));
    assert!(!tabs.rename(right, "stale"));
    assert_eq!(tabs.label(next), Some("Server"));
    assert!(tabs.rename(next, ""));
    assert_eq!(tabs.label(next), None);
    tabs.remove_current();
    assert_eq!(tabs.current(), Some(left));
    assert_eq!(tabs.pair(), None);
    assert!(tabs.split(left, hidden));
    tabs.install(2, launch());
    assert!(tabs.pair().is_none());
    let fresh = tabs.current().unwrap();
    assert!(tabs.split(fresh, hidden));
    assert!(tabs.select(left));
    assert!(tabs.pair().is_none());
    assert_eq!(tabs.list().count(), 3);
}
