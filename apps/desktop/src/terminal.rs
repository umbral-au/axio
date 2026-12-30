#[cfg(unix)]
use crate::shell::Shell;
use gpui::Keystroke;
#[cfg(unix)]
use std::{
    fs::File,
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Child, Command as Process, Stdio},
    time::{Duration, Instant},
};

mod commands;
pub use commands::Here;
pub mod composition;
#[cfg(any(windows, test))]
mod conpty;
mod input;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::Terminal;

use input::Reader;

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

pub const SHELL: &str = if cfg!(windows) {
    "cmd.exe"
} else if cfg!(target_os = "macos") {
    "zsh"
} else {
    "bash"
};
pub type Position = (u16, u16);

// A width change can erase a soft wrap or cut off the tail of a line
// number. Keep the old boundaries only for rows that could have been
// affected. No output text is retained.
fn resize_grid(parser: &mut Parser, rows: u16, cols: u16) {
    let (screen, history) = parser.screen_and_callbacks_mut();
    let (old_rows, old_cols) = screen.size();
    if old_cols.get() != cols || screen.cursor_position().1 >= old_cols.get() {
        let until =
            history.evicted + screen.scrollback_len() + usize::from(old_rows.get().max(rows));
        history.edges.retain(|_, last| *last > history.evicted);
        for edge in [old_cols.get(), cols] {
            history.edges.insert(edge, until);
        }
    }
    parser.set_size(rows.try_into().unwrap(), cols.try_into().unwrap());
}

/// Geometry and line breaks of the painted grid. GPUI can deliver a
/// pointer event after new output has arrived but before the next paint.
pub struct Grid {
    width: u16,
    view: usize,
    wraps: Vec<bool>,
    alternate: bool,
}

impl Grid {
    pub fn new(screen: &vt100::Screen) -> Self {
        let (rows, cols) = screen.size();
        Self {
            width: cols.get(),
            view: screen.scrollback(),
            wraps: (0..rows.get()).map(|y| screen.row_wrapped(y)).collect(),
            alternate: screen.alternate_screen(),
        }
    }

    pub fn diagnostic(
        &self,
        parser: &mut Parser,
        row: u16,
        byte: usize,
        painted: impl Fn(u16) -> String,
    ) -> Option<String> {
        let (screen, history) = parser.screen_and_callbacks_mut();
        let (rows, cols) = screen.size();
        if row >= rows.get()
            || self.width != cols.get()
            || self.wraps.len() != usize::from(rows.get())
            || screen.scrollback() != self.view
            || self.alternate
            || screen.alternate_screen()
        {
            return None;
        }
        let mut first = row;
        while first > 0 && self.wraps[usize::from(first - 1)] {
            first -= 1;
        }
        if !self.complete_start(screen, first, history) {
            return None;
        }
        let mut line = String::new();
        let mut index = None;
        for (y, text) in (0..rows.get())
            .zip(screen.rows(0, self.width))
            .skip(first.into())
        {
            let wrapped = self.wraps[usize::from(y)];
            if wrapped != screen.row_wrapped(y)
                || screen.cell(y, self.width).is_some()
                || line.len() + text.len() > 4096
                || painted(y).trim_end_matches(' ') != text.trim_end_matches(' ')
            {
                return None;
            }
            if row == y && byte < text.len() {
                index = Some(line.len() + byte);
            }
            line.push_str(&text);
            if !wrapped {
                let token = crate::project::diagnostic_at(&line, index?)?;
                // Narrowing can drop digits and erase the wrap flag. The
                // last cell is ambiguous unless a delimiter survived.
                if (line.ends_with(token)
                    || line.strip_suffix(':').is_some_and(|s| s.ends_with(token)))
                    && self.may_be_cut(screen, y, history, false)
                {
                    return None;
                }
                return Some(token.to_owned());
            }
        }
        None
    }

    fn may_be_cut(
        &self,
        screen: &vt100::Screen,
        row: u16,
        history: &input::Callbacks,
        wide: bool,
    ) -> bool {
        let absolute =
            history.evicted + screen.scrollback_len() - screen.scrollback() + usize::from(row);
        let boundary = |edge| {
            edge == self.width
                || history
                    .edges
                    .get(&edge)
                    .is_some_and(|until| absolute < *until)
        };
        (0..self.width)
            .rev()
            .find(|&x| occupied(screen, row, x))
            .is_some_and(|last| boundary(last + 1) || (wide && boundary(last + 2)))
    }

    fn complete_start(
        &self,
        screen: &mut vt100::Screen,
        first: u16,
        history: &input::Callbacks,
    ) -> bool {
        // Check the preceding row, even when it is just above the viewport.
        // A full row can lose its wrap flag on resize. A wide character
        // can wrap with one unused cell left on the previous row.
        let wide = screen.cell(first, 0).is_some_and(vt100::Cell::is_wide);
        let previous = if first == 0 {
            if self.view == screen.scrollback_len() {
                return history.evicted == 0 && self.view < screen.scrollback_capacity();
            }
            screen.set_scrollback(self.view + 1);
            0
        } else {
            first - 1
        };
        let complete = !screen.row_wrapped(previous)
            && screen.cell(previous, self.width).is_none()
            && !self.may_be_cut(screen, previous, history, wide);
        if first == 0 {
            screen.set_scrollback(self.view);
        }
        complete
    }
}

fn occupied(screen: &vt100::Screen, row: u16, col: u16) -> bool {
    screen
        .cell(row, col)
        .is_some_and(|c| c.has_contents() || c.is_wide_continuation())
}

/// Cells of the terminal. Rows count from the top of the live screen, so
/// history is negative and scrolling the view changes nothing here.
#[derive(Clone, Copy, PartialEq)]
pub struct Selection {
    first: (isize, u16),
    last: (isize, u16),
}

fn live(screen: &vt100::Screen, at: Position) -> (isize, u16) {
    (at.0 as isize - screen.scrollback() as isize, at.1)
}

impl Selection {
    /// The cells from `a` to `b`, given as positions in the current view.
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
        Self {
            first: live(screen, first),
            last: live(screen, last),
        }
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
    /// Whether this covers a position in the current view.
    pub fn contains(self, screen: &vt100::Screen, cell: Position) -> bool {
        let cell = live(screen, cell);
        self.first <= cell && cell <= self.last
    }
    fn moved_up(self, lines: usize) -> Self {
        let up = |at: (isize, u16)| (at.0 - lines as isize, at.1);
        Self {
            first: up(self.first),
            last: up(self.last),
        }
    }
    /// The text wherever it is, with soft-wrapped rows joined, or nothing if
    /// any of it is gone.
    fn read(self, screen: &mut vt100::Screen) -> Option<String> {
        let view = screen.scrollback();
        let mut text = String::new();
        let complete =
            (self.first.0..=self.last.0).all(|row| self.read_row(row, screen, &mut text).is_some());
        screen.set_scrollback(view);
        complete.then_some(text)
    }
    fn read_row(self, row: isize, screen: &mut vt100::Screen, text: &mut String) -> Option<()> {
        // Only rows in view can be read.
        screen.set_scrollback(row.min(0).unsigned_abs());
        let y = u16::try_from(row + screen.scrollback() as isize).ok()?;
        let from = if row == self.first.0 { self.first.1 } else { 0 };
        let to = if row == self.last.0 {
            self.last.1
        } else {
            screen.size().1.get() - 1
        };
        let mut blanks = 0;
        for x in from..=to {
            let cell = screen.cell(y, x)?;
            if cell.has_contents() {
                text.extend(std::iter::repeat_n(' ', blanks));
                text.push_str(cell.contents());
                blanks = 0;
            } else if !cell.is_wide_continuation() {
                blanks += 1;
            }
        }
        if row != self.last.0 && !screen.row_wrapped(y) {
            text.push('\n');
        }
        Some(())
    }
}

const SELECT: &str = "Select text in the terminal first.";
const CHANGED: &str = "Terminal text changed. Select it again.";

pub fn snapshot_draft(
    output: &str,
    range: std::ops::Range<usize>,
    draft: usize,
) -> Result<String, &'static str> {
    let text = output
        .get(range.clone())
        .filter(|s| !s.is_empty())
        .ok_or(SELECT)?;
    let start = output[..range.start].rfind('\n').map_or(0, |i| i + 1);
    let end = if text.ends_with('\n') {
        range.end
    } else {
        output[range.end..]
            .find('\n')
            .map_or(output.len(), |i| i + range.end)
    };
    draft_block(text, &output[start..end], draft)
}

fn draft_block(text: &str, lines: &str, draft: usize) -> Result<String, &'static str> {
    if text.trim().is_empty() {
        return Err(SELECT);
    }
    if !crate::agent::review_text::visible(lines, true) || crate::drafts::sensitive("prompt", lines)
    {
        return Err(
            "A selected line may contain credentials or hidden characters. Check the output before sharing it.",
        );
    }
    crate::work::context_block("Terminal output", text, "", "text", draft)
}

pub const SELECTION_LOST: &str = "The selected text changed or is no longer in the terminal, so nothing was copied. Select it again, or click in the terminal and copy to take the whole screen.";

/// The text selected in a terminal. It follows its text as output scrolls,
/// and is lost rather than left on text that replaced it.
#[derive(Default)]
pub struct Selected {
    /// Where a drag started, until the button is released.
    anchor: Option<Selection>,
    range: Option<Selection>,
    /// Its text, read when output first arrives after it last changed.
    text: Option<String>,
    lost: bool,
}

type Parser = vt100::Parser<input::Callbacks>;

struct History {
    rows: usize,
    alternate: bool,
}

impl Selected {
    pub fn range(&self) -> Option<Selection> {
        self.range
    }
    /// Whether the terminal, not the user, ended the selection.
    pub fn lost(&self) -> bool {
        self.lost
    }
    /// The user moved on, so Copy takes the whole screen again.
    pub fn clear(&mut self) {
        *self = Self::default();
    }
    /// Starts a selection at a mouse press, with the word there if `word`.
    pub fn press(&mut self, screen: &vt100::Screen, at: Position, word: bool) {
        let start = if word {
            Selection::word(screen, at)
        } else {
            Selection::between(screen, at, at)
        };
        *self = Self {
            anchor: Some(start),
            range: word.then_some(start),
            ..Self::default()
        };
    }
    /// Extends the selection to the mouse. Returns whether it changed.
    pub fn drag(&mut self, screen: &vt100::Screen, to: Position) -> bool {
        let Some(anchor) = self.anchor else {
            return false;
        };
        let to = Selection::between(screen, to, to);
        let next = Some(Selection {
            first: anchor.first.min(to.first),
            last: anchor.last.max(to.last),
        });
        if self.range == next {
            return false;
        }
        self.range = next;
        self.text = None;
        true
    }
    pub fn release(&mut self) {
        self.anchor = None;
    }
    /// What Copy takes: the selection, or the visible screen if the user
    /// selected nothing. A lost selection is an error to show instead.
    pub fn copy(&self, screen: &mut vt100::Screen) -> Result<String, &'static str> {
        if self.lost {
            return Err(SELECTION_LOST);
        }
        match self.range {
            Some(range) => range.read(screen).ok_or(SELECTION_LOST),
            None => Ok(screen.contents()),
        }
    }
    // Neither opening a location nor adding context should get Copy's
    // whole-screen fallback.
    pub fn excerpt(&self, screen: &mut vt100::Screen) -> Result<(Selection, String), &'static str> {
        if self.lost {
            return Err(CHANGED);
        }
        let range = self.range.ok_or(SELECT)?;
        Ok((range, range.read(screen).ok_or(CHANGED)?))
    }

    pub fn draft(&self, screen: &mut vt100::Screen, draft: usize) -> Result<String, &'static str> {
        let (range, text) = self.excerpt(screen)?;
        // Screen the whole logical line even if only a value was double-clicked.
        let (rows, cols) = screen.size();
        let oldest = -(screen.scrollback_len() as isize);
        let view = screen.scrollback();
        let mut wrapped = |row: isize| {
            screen.set_scrollback(row.min(0).unsigned_abs());
            screen.row_wrapped(row.max(0) as u16)
        };
        let mut first = range.first.0;
        let mut last = range.last.0;
        while first > oldest && wrapped(first - 1) {
            first -= 1;
        }
        while last + 1 < rows.get() as isize && wrapped(last) {
            last += 1;
        }
        screen.set_scrollback(view);
        let lines = Selection {
            first: (first, 0),
            last: (last, cols.get() - 1),
        }
        .read(screen)
        .ok_or(CHANGED)?;
        draft_block(&text, &lines, draft)
    }

    fn lose(&mut self) {
        let lost = self.lost || self.range.is_some() || self.anchor.is_some();
        *self = Self {
            lost,
            ..Self::default()
        };
    }
    fn hold(&mut self, parser: &mut Parser) -> Option<History> {
        self.anchor.or(self.range)?;
        if self.text.is_none() {
            self.text = self.range.and_then(|s| s.read(parser.screen_mut()));
        }
        Some(History {
            rows: parser.screen().scrollback_len() + parser.callbacks().evicted,
            alternate: parser.screen().alternate_screen(),
        })
    }
    fn follow(&mut self, before: Option<History>, parser: &mut Parser) {
        let Some(before) = before else { return };
        let evicted = parser.callbacks().evicted;
        let screen = parser.screen_mut();
        // Rows entering history either remain there or leave through on_scroll.
        // Counting both avoids moving the viewport to measure output.
        let lines = (screen.scrollback_len() + evicted).checked_sub(before.rows);
        if let Some(lines) = lines
            && before.alternate == screen.alternate_screen()
        {
            let Some(range) = self.range else {
                self.anchor = self.anchor.map(|s| s.moved_up(lines));
                return;
            };
            let moved = range.moved_up(lines);
            let matches = |s: Selection, screen: &mut vt100::Screen| {
                self.text.is_some() && s.read(screen) == self.text
            };
            if matches(moved, screen) {
                self.anchor = self.anchor.map(|s| s.moved_up(lines));
                self.range = Some(moved);
                return;
            }
            // A program can leave a footer fixed below a scrolling region.
            // Never reattach text that already fell out of history.
            if lines > 0
                && range.first.0 >= 0
                && moved.first.0 >= -(screen.scrollback_len() as isize)
                && matches(range, screen)
            {
                return;
            }
        }
        self.lose();
    }
}

#[cfg(unix)]
pub struct Terminal {
    pub mark: crate::terminal::composition::Mark,
    pub selected: Selected,
    scroll_remainder: f32,
    pub parser: Parser,
    master: File,
    child: Child,
    pub exit: Option<i32>,
    pending: Vec<u8>,
    name: String,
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

/// Both ends of a new terminal: the one that Axio reads and writes, which
/// never waits, and the one for a program. No other child gets them.
#[cfg(unix)]
fn ends(size: libc::winsize) -> io::Result<(File, File)> {
    let mut master = -1;
    let mut slave = -1;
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
    Ok((master, slave))
}

/// The end of a terminal that a program without a window gets as its
/// controlling terminal. The system hangs up on the program when Axio, which
/// holds the other end, is gone.
#[cfg(unix)]
pub struct Line {
    master: File,
    // The system takes the terminal away once nothing holds this end.
    _slave: File,
    answers: u8,
}

#[cfg(unix)]
impl Line {
    /// How often one program is told that nobody answers. A program can have
    /// the terminal repeat what Axio writes, which must not go on for ever.
    const ANSWERS: u8 = 100;
    const END: &[u8] = b"\x04";

    /// For a program that already gets a session of its own.
    pub fn hold(cmd: &mut Process) -> io::Result<Self> {
        let (master, slave) = ends(dimensions(24, 80))?;
        let fd = slave.as_raw_fd();
        // SAFETY: all zeros is a valid value of this plain structure, which
        // lives through both calls.
        unsafe {
            let mut how: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(fd, &mut how) < 0 {
                return Err(io::Error::last_os_error());
            }
            how.c_lflag &= !libc::ECHO;
            if libc::tcsetattr(fd, libc::TCSANOW, &how) < 0 {
                return Err(io::Error::last_os_error());
            }
        }
        // SAFETY: only async-signal-safe calls between fork and exec. The
        // program keeps its end open, or it would lose the terminal.
        unsafe {
            cmd.pre_exec(move || {
                if libc::ioctl(fd, libc::TIOCSCTTY as _, 0) < 0
                    || libc::fcntl(fd, libc::F_SETFD, 0) < 0
                    || libc::signal(libc::SIGHUP, libc::SIG_DFL) == libc::SIG_ERR
                {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut line = Self {
            master,
            _slave: slave,
            answers: 0,
        };
        line.end();
        Ok(line)
    }

    /// Takes what the program wrote to the terminal itself, which is mostly a
    /// question, and tells it that no answer comes.
    pub fn said(&mut self, bytes: &mut [u8]) -> usize {
        let read = self.master.read(bytes).unwrap_or(0);
        if read > 0 && self.answers < Self::ANSWERS {
            self.end();
        }
        read
    }

    fn end(&mut self) {
        self.answers += 1;
        let _ = self.master.write(Self::END);
    }
}

// The folder with the bundled `axio`.
#[cfg(unix)]
fn helper() -> Option<PathBuf> {
    let engine = crate::work::executable().ok().filter(|p| p.is_file())?;
    engine.parent().map(Path::to_owned)
}

#[cfg(unix)]
impl Terminal {
    /// A clean shell that skips the user's startup files.
    pub fn launch(root: &Path, home: &Path, rows: u16, cols: u16) -> io::Result<Self> {
        #[cfg(target_os = "macos")]
        let mut cmd = Process::new("/bin/zsh");
        #[cfg(target_os = "macos")]
        cmd.args(["-f", "-i"]);
        #[cfg(target_os = "linux")]
        let mut cmd = Process::new("/bin/bash");
        #[cfg(target_os = "linux")]
        cmd.args(["--noprofile", "--norc", "-i"]);
        let path = std::env::join_paths(helper().into_iter().chain([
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
            .env("HISTFILE", "/dev/null");
        Self::start(cmd, SHELL.into(), rows, cols)
    }
    /// The user's own shell, started as a normal interactive login shell.
    pub fn launch_login(root: &Path, shell: &Shell, rows: u16, cols: u16) -> io::Result<Self> {
        // Startup files add to these folders and may reorder them.
        let system = crate::shell::SYSTEM.iter().map(PathBuf::from);
        let path =
            std::env::join_paths(helper().into_iter().chain(system)).map_err(io::Error::other)?;
        let mut cmd = shell.login(path);
        // As in any other terminal, git can then push with the user's keys.
        cmd.current_dir(root)
            .envs(shell.agent.iter().map(|agent| ("SSH_AUTH_SOCK", agent)));
        Self::start(cmd, shell.name(), rows, cols)
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    fn start(mut cmd: Process, name: String, rows: u16, cols: u16) -> io::Result<Self> {
        let size = dimensions(rows, cols);
        let (master, slave) = ends(size)?;
        cmd.stdin(Stdio::from(slave.try_clone()?))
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
            name,
            exit: None,
            mark: Default::default(),
            selected: Selected::default(),
            scroll_remainder: 0.,
            pending: Vec::new(),
            parser: vt100::Parser::new_with_callbacks(
                size.ws_row.try_into().unwrap(),
                size.ws_col.try_into().unwrap(),
                2000,
                input::Callbacks::default(),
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
    pub fn resize(&mut self, rows: u16, cols: u16) {
        let size = dimensions(rows, cols);
        let (r, c) = self.parser.screen().size();
        if !self.running() || (r.get(), c.get()) == (size.ws_row, size.ws_col) {
            return;
        }
        if unsafe { libc::ioctl(self.master.as_raw_fd(), libc::TIOCSWINSZ, &size) } == 0 {
            self.selected.lose();
            self.scroll_remainder = 0.;
            resize_grid(&mut self.parser, size.ws_row, size.ws_col);
        }
    }
    pub fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        if !self.running() {
            return Err(io::Error::other("Shell has exited"));
        }
        self.selected.clear();
        self.scroll_remainder = 0.;
        if self.idle() {
            // A program that crashed cannot turn its keyboard mode off.
            self.parser.callbacks_mut().reset_keyboard();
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
        let mut view = None;
        // Give keyboard and repaint work a turn even with continuous output.
        for _ in 0..8 {
            match self.master.read(&mut bytes) {
                Ok(0) => break,
                Ok(n) => {
                    if !changed {
                        view = self.selected.hold(&mut self.parser);
                    }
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
        self.selected.follow(view, &mut self.parser);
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
    // Share each grace period across all tabs. A hung shell must not
    // cost one timeout per tab on the window thread.
    pub fn close_together<'a>(shells: impl Iterator<Item = &'a mut Self>) {
        let mut pending: Vec<_> = shells.filter(|t| t.running()).collect();
        for t in &mut pending {
            let shell = t.child.id() as i32;
            if let Some(fg) = t.foreground()
                && fg != shell
            {
                unsafe { libc::kill(-fg, libc::SIGHUP) };
            }
            // Drop may run after the shared shutdown has already reaped
            // this child or handed it to the reaper.
            t.exit = Some(-1);
        }
        for (signal, ms) in [(libc::SIGHUP, 450), (libc::SIGKILL, 250)] {
            let deadline = Instant::now() + Duration::from_millis(ms);
            for t in &mut pending {
                if matches!(t.child.try_wait(), Ok(None)) {
                    // An unreaped child still owns this PID.
                    unsafe { libc::kill(t.child.id() as i32, signal) };
                }
            }
            loop {
                pending.retain_mut(|t| {
                    // macOS may hold a child until its final output is read.
                    // Bound each drain so a noisy job cannot starve the rest.
                    let mut bytes = [0; 8192];
                    for _ in 0..64 {
                        if !matches!(t.master.read(&mut bytes), Ok(1..)) {
                            break;
                        }
                    }
                    matches!(t.child.try_wait(), Ok(None))
                });
                if pending.is_empty() {
                    return;
                }
                if Instant::now() >= deadline {
                    break;
                }
                std::thread::sleep(Duration::from_millis(8));
            }
        }
        // Paused output can keep a child alive until we close its PTY.
        for t in pending {
            reap_later(t.child.id() as i32);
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
        if self.running() {
            Self::close_together(std::iter::once(self));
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

impl Terminal {
    pub fn scroll_key(&mut self, key: &Keystroke) -> bool {
        if !scroll_key(key, self.parser.screen_mut()) {
            return false;
        }
        self.scroll_remainder = 0.;
        true
    }

    // Trackpad deltas can be smaller than one row. Don't carry motion
    // through a reversal or past either end of the scrollback.
    pub fn scroll_pixels(&mut self, dy: f32, height: f32) -> bool {
        if dy == 0. || !dy.is_finite() || height <= 0. {
            return false;
        }
        let screen = self.parser.screen_mut();
        let old = screen.scrollback();
        let limit = screen.scrollback_len();
        if dy * self.scroll_remainder < 0. {
            self.scroll_remainder = 0.;
        }
        let pixels = self.scroll_remainder + dy;
        let rows = (pixels / height) as isize;
        let next = old.saturating_add_signed(rows).min(limit);
        self.scroll_remainder = if (dy > 0. && next == limit) || (dy < 0. && next == 0) {
            0.
        } else {
            pixels % height
        };
        if old == next {
            return false;
        }
        screen.set_scrollback(next);
        true
    }
}

fn scroll_key(k: &Keystroke, screen: &mut vt100::Screen) -> bool {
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
