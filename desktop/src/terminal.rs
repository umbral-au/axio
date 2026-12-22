use gpui::Keystroke;
#[cfg(unix)]
use std::{
    fs::File,
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::process::CommandExt,
    },
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

pub mod composition;
#[cfg(any(windows, test))]
mod conpty;
mod input;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::Terminal;

use input::Reader;

pub const SHELL: &str = if cfg!(windows) {
    "cmd.exe"
} else if cfg!(target_os = "macos") {
    "zsh"
} else {
    "bash"
};
pub type Position = (u16, u16);

#[derive(Clone, Copy, PartialEq)]
pub struct Selection {
    first: Position,
    last: Position,
}

impl Selection {
    pub fn between(screen: &vt100::Screen, a: Position, b: Position) -> Self {
        let mut first = a.min(b);
        let mut last = a.max(b);
        if screen
            .cell(first.0, first.1)
            .is_some_and(vt100::Cell::is_wide_continuation)
        {
            first.1 = first.1.saturating_sub(1);
        }
        if screen
            .cell(last.0, last.1)
            .is_some_and(vt100::Cell::is_wide)
        {
            last.1 = (last.1 + 1).min(screen.size().1.get() - 1);
        }
        Self { first, last }
    }

    pub fn word(screen: &vt100::Screen, at: Position) -> Self {
        let (rows, cols) = screen.size();
        let width = usize::from(cols.get());
        let position = |i: usize| ((i / width) as u16, (i % width) as u16);
        let is_word = |i| {
            let (y, x) = position(i);
            screen.cell(y, x).is_some_and(|cell| {
                cell.is_wide_continuation()
                    || cell
                        .contents()
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_alphanumeric() || c == '_')
            })
        };
        let connected =
            |i: usize| !i.is_multiple_of(width) || screen.row_wrapped(position(i - 1).0);
        let mut start = usize::from(at.0) * width + usize::from(at.1);
        if !is_word(start) {
            return Self::between(screen, at, at);
        }
        let mut end = start;
        while start > 0 && connected(start) && is_word(start - 1) {
            start -= 1;
        }
        while end + 1 < usize::from(rows.get()) * width && connected(end + 1) && is_word(end + 1) {
            end += 1;
        }
        Self::between(screen, position(start), position(end))
    }
    pub fn contains(self, cell: Position) -> bool {
        self.first <= cell && cell <= self.last
    }
    pub fn text(self, screen: &vt100::Screen) -> String {
        screen.contents_between(self.first.0, self.first.1, self.last.0, self.last.1 + 1)
    }
}

#[cfg(unix)]
pub struct Terminal {
    pub mark: crate::terminal::composition::Mark,
    pub anchor: Option<Position>,
    pub selection: Option<Selection>,
    pub parser: vt100::Parser<input::Keyboard>,
    master: File,
    child: Child,
    pub exit: Option<i32>,
    pending: Vec<u8>,
}

#[cfg(unix)]
fn dimensions(rows: u16, cols: u16) -> libc::winsize {
    libc::winsize {
        ws_row: rows.max(1),
        ws_col: cols.max(1),
        ws_xpixel: 0,
        ws_ypixel: 0,
    }
}

#[cfg(unix)]
impl Terminal {
    pub fn launch(root: &Path, home: &Path, rows: u16, cols: u16) -> io::Result<Self> {
        let mut master = -1;
        let mut slave = -1;
        let size = dimensions(rows, cols);
        #[cfg(target_os = "macos")]
        let mut size = size;
        // openpty supplies two owned descriptors and installs the initial size.
        if unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                #[cfg(target_os = "macos")]
                &mut size,
                #[cfg(target_os = "linux")]
                &size,
            )
        } < 0
        {
            return Err(io::Error::last_os_error());
        }
        let (master, slave) = unsafe { (File::from_raw_fd(master), File::from_raw_fd(slave)) };
        for fd in [&master, &slave] {
            if unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) } < 0 {
                return Err(io::Error::last_os_error());
            }
        }
        if unsafe { libc::fcntl(master.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) } < 0 {
            return Err(io::Error::last_os_error());
        }
        #[cfg(target_os = "macos")]
        let mut cmd = Command::new("/bin/zsh");
        #[cfg(target_os = "macos")]
        cmd.args(["-f", "-i"]);
        #[cfg(target_os = "linux")]
        let mut cmd = Command::new("/bin/bash");
        #[cfg(target_os = "linux")]
        cmd.args(["--noprofile", "--norc", "-i"]);
        let helper = crate::work::executable()
            .ok()
            .filter(|p| p.is_file())
            .and_then(|p| p.parent().map(Path::to_owned));
        let path = std::env::join_paths(helper.into_iter().chain([
            home.join(".cargo/bin"),
            "/opt/homebrew/bin".into(),
            "/usr/local/bin".into(),
            "/usr/bin".into(),
            "/bin".into(),
            "/usr/sbin".into(),
            "/sbin".into(),
        ]))
        .map_err(io::Error::other)?;
        cmd.current_dir(root)
            .env_clear()
            .env("PATH", path)
            .env("HOME", home)
            .env(
                "LANG",
                if cfg!(target_os = "linux") {
                    "C.UTF-8"
                } else {
                    "en_US.UTF-8"
                },
            )
            .env("PS1", "\\W ❯ ")
            .env("TERM", "xterm-256color")
            .env("PROMPT", "%F{75}%1~%f ❯ ")
            .env("HISTFILE", "/dev/null")
            .stdin(Stdio::from(slave.try_clone()?))
            .stdout(Stdio::from(slave.try_clone()?))
            .stderr(Stdio::from(slave));
        // Only async-signal-safe operations between fork and exec. std has
        // already made the slave stdin, stdout and stderr at this point.
        unsafe {
            cmd.pre_exec(|| {
                if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY as _, 0) < 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        crate::work::default_interrupt(&mut cmd);
        let child = cmd.spawn()?;
        Ok(Self {
            child,
            master,
            exit: None,
            mark: Default::default(),
            anchor: None,
            selection: None,
            pending: Vec::new(),
            parser: vt100::Parser::new_with_callbacks(
                size.ws_row.try_into().unwrap(),
                size.ws_col.try_into().unwrap(),
                2000,
                input::Keyboard::default(),
            ),
        })
    }
    pub fn running(&self) -> bool {
        self.exit.is_none()
    }
    /// Whether the shell is waiting at its prompt rather than running a command.
    pub fn idle(&self) -> bool {
        // The shell leads its own process group, which holds the terminal
        // only while no job runs.
        self.running()
            && unsafe { libc::tcgetpgrp(self.master.as_raw_fd()) } == self.child.id() as i32
    }
    fn reader(&self) -> Reader {
        if self.idle() {
            Reader::Shell
        } else if self.parser.callbacks().disambiguates() {
            Reader::Kitty
        } else {
            Reader::Program
        }
    }
    /// The foreground process group, if it still belongs to this shell. An
    /// empty group's number can be reused by an unrelated process.
    fn foreground(&self) -> Option<i32> {
        let group = unsafe { libc::tcgetpgrp(self.master.as_raw_fd()) };
        // The shell leads its session. A group can outlive its own leader,
        // and its number is not reused while it has members.
        let session = (group > 1).then(|| unsafe { libc::getsid(group) })?;
        (session == self.child.id() as i32 || session < 0).then_some(group)
    }
    pub fn clear_selection(&mut self) {
        self.selection = None;
        self.anchor = None;
    }
    pub fn resize(&mut self, rows: u16, cols: u16) {
        let size = dimensions(rows, cols);
        let (r, c) = self.parser.screen().size();
        if !self.running() || (r.get(), c.get()) == (size.ws_row, size.ws_col) {
            return;
        }
        if unsafe { libc::ioctl(self.master.as_raw_fd(), libc::TIOCSWINSZ, &size) } == 0 {
            self.clear_selection();
            self.parser.set_size(
                size.ws_row.try_into().unwrap(),
                size.ws_col.try_into().unwrap(),
            );
        }
    }
    pub fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        if !self.running() {
            return Err(io::Error::other("Shell has exited"));
        }
        self.clear_selection();
        if self.idle() {
            // A program that crashed cannot turn its keyboard mode off.
            *self.parser.callbacks_mut() = input::Keyboard::default();
        }
        if bytes == [3] {
            // Ctrl+C must bypass a paste even when the foreground job is
            // blocked and the pseudoterminal is applying backpressure.
            self.pending.clear();
            self.parser.screen_mut().set_scrollback(0);
            match self.master.write(bytes) {
                Ok(1) => return Ok(()),
                Err(e) if e.kind() != io::ErrorKind::WouldBlock => return Err(e),
                _ => {}
            }
            if let Some(fg) = self.foreground()
                && unsafe { libc::kill(-fg, libc::SIGINT) } == 0
            {
                return Ok(());
            }
        }
        if bytes.len() + self.pending.len() > 65536 {
            return Err(io::Error::other("Input exceeds 64 KiB"));
        }
        self.parser.screen_mut().set_scrollback(0);
        self.pending.extend_from_slice(bytes);
        self.flush_input()
    }
    fn flush_input(&mut self) -> io::Result<()> {
        if !self.pending.is_empty() {
            match self.master.write(&self.pending) {
                Ok(n) => {
                    self.pending.drain(..n);
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                Err(e) => {
                    self.pending.clear();
                    return Err(e);
                }
            }
        }
        Ok(())
    }
    pub fn pump(&mut self) -> bool {
        if !self.running() {
            return false;
        }
        let _ = self.flush_input();
        let mut bytes = [0; 8192];
        let mut changed = false;
        // Give keyboard and repaint work a turn even with continuous output.
        for _ in 0..8 {
            match self.master.read(&mut bytes) {
                Ok(0) => break,
                Ok(n) => {
                    self.clear_selection();
                    self.parser.process(&bytes[..n]);
                    let reply = std::mem::take(&mut self.parser.callbacks_mut().reply);
                    // The prompt would show an answer that its program left
                    // unread. Leave room for typing if the program is stuck.
                    if !reply.is_empty() && self.pending.len() < 4096 && !self.idle() {
                        self.pending.extend(reply);
                    }
                    changed = true;
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        let _ = self.flush_input();
        if !changed && let Ok(Some(status)) = self.child.try_wait() {
            self.exit = Some(status.code().unwrap_or(-1));
            changed = true;
        }
        changed
    }
}
#[cfg(unix)]
impl Terminal {
    /// Signals the shell and waits up to `limit` for it to end.
    fn end(&mut self, signal: i32, limit: Duration) -> bool {
        let deadline = Instant::now() + limit;
        if matches!(self.child.try_wait(), Ok(None)) {
            // A child that has not been reaped still owns this PID.
            unsafe { libc::kill(self.child.id() as i32, signal) };
        }
        let mut bytes = [0; 8192];
        loop {
            // macOS holds an exiting shell until its last output is read.
            // The cap keeps a job that never stops writing from holding us.
            for _ in 0..64 {
                if !matches!(self.master.read(&mut bytes), Ok(1..)) {
                    break;
                }
            }
            if !matches!(self.child.try_wait(), Ok(None)) {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(8));
        }
    }
}
/// Reaps a child of this process without holding up the caller.
#[cfg(unix)]
fn reap_later(pid: i32) {
    let _ = std::thread::Builder::new()
        .name("terminal-reaper".into())
        .spawn(move || {
            while unsafe { libc::waitpid(pid, std::ptr::null_mut(), 0) } < 0
                && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted
            {}
        });
}
#[cfg(unix)]
impl Drop for Terminal {
    fn drop(&mut self) {
        if self.exit.is_some() {
            return;
        }
        let shell = self.child.id() as i32;
        // End the foreground job and the shell even when they are in separate groups.
        if let Some(fg) = self.foreground()
            && fg != shell
        {
            unsafe { libc::kill(-fg, libc::SIGHUP) };
        }
        // zsh forwards hangup to its job table on a normal shutdown.
        if !self.end(libc::SIGHUP, Duration::from_millis(450))
            && !self.end(libc::SIGKILL, Duration::from_millis(250))
        {
            // Output paused with Ctrl+S cannot be read. Closing the terminal
            // discards it, which happens once this returns.
            reap_later(shell);
        }
    }
}

impl Terminal {
    pub fn key_bytes(&self, k: &Keystroke) -> Option<Vec<u8>> {
        input::key_bytes(k, self.parser.screen(), self.reader())
    }
}

/// The bytes that paste `text`, or what to tell the user when it is refused.
pub fn paste_bytes(
    text: &str,
    composing: bool,
    screen: &vt100::Screen,
) -> Result<Vec<u8>, &'static str> {
    if composing {
        // Input methods keep composing through a paste, so the text they
        // commit later would land after it, out of order.
        return Err("Finish composing or press Escape, then paste again.");
    }
    if text.len() > 65520 {
        return Err("The clipboard text is too long. Paste less than 64 KiB at a time.");
    }
    // GPUI does this for the Windows and Wayland clipboards only.
    let text = text.replace("\r\n", "\n");
    if text
        .chars()
        .any(|c| c.is_control() && c != '\n' && c != '\t')
    {
        return Err(
            "The clipboard text has control characters, such as escape codes or lone carriage returns. Remove them, then paste again.",
        );
    }
    if screen.bracketed_paste() {
        Ok(format!("\x1b[200~{text}\x1b[201~").into_bytes())
    } else if text.contains(['\n', '\t']) {
        Err(
            "This program accepts only one line per paste. Copy one line without tabs or its line break.",
        )
    } else {
        Ok(text.into_bytes())
    }
}
// Read each retained row once, even when the user is partway up the grid.
// Moving the live screen's viewport would disrupt scrolling as new data arrives.
pub fn output(screen: &vt100::Screen) -> String {
    let mut copy = screen.clone();
    let (rows, cols) = copy.size();
    let mut offset = copy.scrollback_len();
    let mut result = String::new();
    loop {
        copy.set_scrollback(offset);
        let count = if offset == 0 {
            usize::from(rows.get())
        } else {
            offset.min(rows.get().into())
        };
        for (y, row) in copy.rows(0, cols.get()).take(count).enumerate() {
            result.push_str(&row);
            if !copy.row_wrapped(y as u16) {
                result.push('\n');
            }
        }
        if offset == 0 {
            break;
        }
        offset -= count;
    }
    result.truncate(result.trim_end_matches('\n').len());
    result
}

pub fn scroll_key(k: &Keystroke, screen: &mut vt100::Screen) -> bool {
    let m = k.modifiers;
    if m.alt || m.control {
        return false;
    }
    let page = usize::from(screen.size().0.get().saturating_sub(1).max(1));
    screen.set_scrollback(match (m.platform, m.shift, k.key.as_str()) {
        (true, false, "up") => screen.scrollback_len(),
        (true, false, "down") => 0,
        (false, true, "pageup") => screen.scrollback() + page,
        (false, true, "pagedown") => screen.scrollback().saturating_sub(page),
        _ => return false,
    });
    true
}

#[cfg(test)]
mod tests;
