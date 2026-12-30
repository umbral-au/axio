//! Prepares a new worktree the way the user chose for the project: copies
//! some files that Git ignores from the main folder and runs one command.
//! `prepare` only reads, for the review before the worktree is made. A copy
//! never follows a link and never replaces a file. The command is the user's
//! own and runs through their shell, in a group that ends as a whole.
use super::{Listing, list, repository, same};
use crate::changes::{LISTING, TIME, git};
use crate::drafts::setup::{Setup, named};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs::{self, File, Metadata};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::{self, ErrorKind, Read, Write};
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::Child;
use std::sync::{Mutex, MutexGuard, PoisonError};
#[cfg(unix)]
use std::time::Duration;
use std::time::Instant;

#[cfg(unix)]
mod group;
#[cfg(test)]
mod tests;

/// How much is copied into one worktree.
const BYTES: u64 = 64 * 1024 * 1024;
#[cfg(unix)]
pub const LIMIT: Duration = Duration::from_secs(15 * 60);
/// How many ignored files are offered. Others can be typed.
const OFFERED: usize = 500;
/// How much of the command's output is kept.
#[cfg(any(unix, test))]
const OUTPUT: usize = 256 * 1024;
const WIDTH: usize = 200;

pub const CANCELLED: &str = "You cancelled it.";
const UNREAD: &str = "Git could not say which files it ignores.";
const LARGE: &str =
    "The files to copy into new worktrees are larger than 64 MB together. Choose fewer of them.";
const LINKED: &str = "It is a link, or behind one.";
const MISSING: &str = "It is not in the main folder now.";
const OTHER: &str = "It is not an ordinary file.";
const TRACKED: &str = "Git does not ignore it.";
const BLOCKED: &str = "A link or a file is in the way.";
const CHANGED: &str = "It changed after you agreed to this set-up.";

/// A file to copy, as it was when the user saw its name and size.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Chosen {
    name: String,
    bytes: u64,
    hash: [u8; 32],
}

impl Chosen {
    fn new(name: String, content: &[u8]) -> Self {
        Self {
            name,
            bytes: content.len() as u64,
            hash: Sha256::digest(content).into(),
        }
    }

    /// Reads the file of this name in a folder, if it is still the same.
    fn read(&self, folder: &Path) -> Result<(Vec<u8>, Metadata), &'static str> {
        let (content, meta) = content(folder, &self.name, self.bytes)?;
        match Self::new(self.name.clone(), &content) == *self {
            true => Ok((content, meta)),
            false => Err(CHANGED),
        }
    }
}

/// What a new worktree gets, for the user to review.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Plan {
    /// The main folder of the project.
    pub from: PathBuf,
    pub files: Vec<Chosen>,
    /// Chosen files that are not copied, and why.
    pub left_out: Vec<(String, &'static str)>,
    pub command: String,
}

impl Plan {
    /// Whether there is nothing to do in the new folder.
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.command.is_empty()
    }

    /// Every file and the command, or nothing if none was chosen.
    pub fn review(&self) -> Option<String> {
        let mut parts = Vec::new();
        if !self.files.is_empty() {
            let mut text = match self.files.len() {
                1 => "Copies 1 ignored file from the main folder:".to_owned(),
                n => format!("Copies {n} ignored files from the main folder:"),
            };
            for Chosen { name, bytes, .. } in &self.files {
                text.push_str(&format!("\n{name} ({})", super::remove::size(*bytes)));
            }
            parts.push(text);
        }
        if !self.left_out.is_empty() {
            let mut text = String::from("Not copied:");
            for (name, why) in &self.left_out {
                text.push_str(&format!("\n{name}. {why}"));
            }
            parts.push(text);
        }
        if !self.command.is_empty() {
            let first = if self.files.is_empty() {
                "Runs"
            } else {
                "Then runs"
            };
            parts.push(format!(
                "{first} this in the new folder, for up to 15 minutes:\n{}",
                self.command
            ));
        }
        (!parts.is_empty()).then(|| parts.join("\n\n"))
    }

    /// What Axio copied to this place, unless something else is there.
    pub(super) fn arrived(&self, to: &Path, name: &str) -> Option<Vec<u8>> {
        let file = self.files.iter().find(|file| file.name == name)?;
        file.read(to).ok().map(|(content, _)| content)
    }
}

/// The folder that the choices belong to and files come from. Every worktree
/// of a project has the same one.
pub fn main_folder(root: &Path) -> Result<PathBuf, &'static str> {
    main_of(&list(root)?, root)
}

/// The same for a list that was just made in one of its worktrees.
pub fn main_of(found: &Listing, root: &Path) -> Result<PathBuf, &'static str> {
    let main = found.main.as_ref().filter(|main| {
        let mut rows = found.rows.iter();
        rows.any(|row| same(&row.path, main))
    });
    // A bare repository has no files of its own.
    main.map_or_else(
        || Ok(repository(root, Instant::now() + TIME)?.top),
        |main| {
            main.canonicalize()
                .map_err(|_| "The main folder is not available.")
        },
    )
}

/// The ignored files to choose from, and whether there are more. Folders that
/// Git ignores as a whole are left out, since a build makes most of them.
pub fn offered(main: &Path) -> Result<(Vec<String>, bool), &'static str> {
    let args = [
        "ls-files",
        "-z",
        "--others",
        "--ignored",
        "--exclude-standard",
        "--directory",
    ];
    let run = git(main, &args, None, LISTING, Instant::now() + TIME)?;
    if !run.ok {
        return Err(UNREAD);
    }
    let names = run.out.split(|b| *b == 0);
    let mut names: Vec<_> = names
        .filter_map(|name| std::str::from_utf8(name).ok())
        .filter(|name| named(name))
        .map(str::to_owned)
        .collect();
    let more = run.capped || names.len() > OFFERED;
    names.truncate(OFFERED);
    Ok((names, more))
}

/// Which of the names Git ignores in this folder.
fn ignored(folder: &Path, names: &[String]) -> Result<BTreeSet<String>, &'static str> {
    if names.is_empty() {
        return Ok(BTreeSet::new());
    }
    // Git would read a leading colon as an instruction.
    let mut input = Vec::new();
    for name in names {
        input.extend_from_slice(b"./");
        input.extend_from_slice(name.as_bytes());
        input.push(0);
    }
    let args = ["check-ignore", "-z", "--stdin"];
    let run = git(folder, &args, Some(input), LISTING, Instant::now() + TIME)?;
    // It ends with 1 if none is ignored.
    if !matches!(run.code, Some(0 | 1)) || run.capped {
        return Err(UNREAD);
    }
    let text = std::str::from_utf8(&run.out).map_err(|_| UNREAD)?;
    let names = text.split_terminator('\0');
    Ok(names
        .filter_map(|name| name.strip_prefix("./"))
        .map(str::to_owned)
        .collect())
}

/// Opens a file of the project without following a link anywhere below it.
fn source(from: &Path, name: &str) -> Result<(File, Metadata), &'static str> {
    if !named(name) {
        return Err(OTHER);
    }
    let missing = |e: io::Error| match e.kind() {
        ErrorKind::NotFound | ErrorKind::NotADirectory => MISSING,
        _ => "It can't be read.",
    };
    let mut path = from.to_owned();
    let mut parts = name.split('/').peekable();
    while let Some(part) = parts.next() {
        path.push(part);
        let meta = path.symlink_metadata().map_err(missing)?;
        if !crate::disk::plain(&meta) {
            return Err(LINKED);
        }
        if parts.peek().is_none() && !meta.is_file() {
            return Err(OTHER);
        }
    }
    let file = crate::disk::read(&path).map_err(|e| match e.kind() {
        ErrorKind::Other => LINKED,
        _ => missing(e),
    })?;
    let meta = file.metadata().map_err(missing)?;
    meta.is_file().then_some((file, meta)).ok_or(OTHER)
}

/// Reads a file, and one byte more than `most` if it is larger.
fn content(folder: &Path, name: &str, most: u64) -> Result<(Vec<u8>, Metadata), &'static str> {
    let (file, meta) = source(folder, name)?;
    let mut content = Vec::new();
    let read = file.take(most + 1).read_to_end(&mut content);
    read.map_err(|_| "It can't be read.")?;
    Ok((content, meta))
}

/// Finds out what the choices mean now. It changes nothing.
pub fn prepare(main: &Path, setup: &Setup) -> Result<Plan, &'static str> {
    let mut plan = Plan {
        from: main.to_owned(),
        files: Vec::new(),
        left_out: Vec::new(),
        command: setup.command.clone(),
    };
    let mut found = Vec::new();
    for name in &setup.files {
        match source(main, name) {
            Ok(_) => found.push(name.clone()),
            Err(why) => plan.left_out.push((name.clone(), why)),
        }
    }
    let ignored = ignored(main, &found)?;
    let mut left = BYTES;
    for name in found {
        if !ignored.contains(&name) {
            plan.left_out.push((name, TRACKED));
            continue;
        }
        match content(main, &name, left) {
            Ok((content, _)) => {
                left = left.checked_sub(content.len() as u64).ok_or(LARGE)?;
                plan.files.push(Chosen::new(name, &content));
            }
            Err(why) => plan.left_out.push((name, why)),
        }
    }
    Ok(plan)
}

/// Copies the files of a reviewed plan, as they were in the review. One that
/// is already there stays as it is, and is a problem unless it is the same.
pub fn copy(plan: &Plan, to: &Path, run: &Run) -> Result<(), String> {
    let names: Vec<_> = plan.files.iter().map(|file| file.name.clone()).collect();
    let failed = |name: &str, why: &str| format!("Could not copy {name}. {why}");
    for name in &names {
        way(to, name).map_err(|why| failed(name, why))?;
    }
    let (here, there) = (ignored(&plan.from, &names)?, ignored(to, &names)?);
    for file in &plan.files {
        if run.cancelled() {
            return Err(CANCELLED.into());
        }
        // Otherwise a private file could end up in a commit.
        let done = match here.contains(&file.name) && there.contains(&file.name) {
            true => place(&plan.from, to, file),
            false => Err(TRACKED),
        };
        done.map_err(|why| failed(&file.name, why))?;
    }
    Ok(())
}

fn place(from: &Path, to: &Path, file: &Chosen) -> Result<(), &'static str> {
    let (content, meta) = file.read(from)?;
    folders(from, to, &file.name)?;
    #[cfg(unix)]
    let mode = fs::Permissions::from_mode(meta.mode() & 0o777);
    #[cfg(windows)]
    let mode = meta.permissions();
    let written = arrive(&to.join(&file.name), |made| {
        made.write_all(&content)?;
        made.set_permissions(mode)
    });
    match written {
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {
            let same = file.read(to).is_ok();
            same.then_some(())
                .ok_or("Another file with this name is already there.")
        }
        written => written.map_err(|_| "The new folder could not be written."),
    }
}

/// Writes a file under a name of its own first. So nobody finds half of it,
/// and an error takes away nothing that another program put there meanwhile.
fn arrive(path: &Path, fill: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
    let random = RandomState::new().build_hasher().finish();
    let mut name = OsString::from(format!(".axio-copy-{random:016x}"));
    // A rule such as *.local ignores this one too.
    if let Some(kind) = path.extension() {
        name.push(".");
        name.push(kind);
    }
    let part = path.with_file_name(name);
    let mut made = crate::disk::create(&part)?;
    let written = fill(&mut made);
    drop(made);
    let placed = written.and_then(|()| crate::disk::move_new(&part, path));
    if placed.is_err() {
        let _ = fs::remove_file(part);
    }
    placed
}

/// Whether the folders around a file are real, as far as they exist. The
/// checkout can hold a link that leads out of it.
fn way(to: &Path, name: &str) -> Result<(), &'static str> {
    let mut path = to.to_owned();
    let mut parts: Vec<_> = name.split('/').collect();
    parts.pop();
    for part in parts {
        path.push(part);
        match path.symlink_metadata() {
            Ok(meta) if meta.is_dir() && crate::disk::plain(&meta) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            _ => return Err(BLOCKED),
        }
    }
    Ok(())
}

/// Makes the folders around a file, as closed to others as the first ones.
fn folders(from: &Path, to: &Path, name: &str) -> Result<(), &'static str> {
    let (mut from, mut there) = (from.to_owned(), to.to_owned());
    let mut parts: Vec<_> = name.split('/').collect();
    parts.pop();
    for part in parts {
        from.push(part);
        there.push(part);
        #[cfg_attr(windows, expect(unused_mut))]
        let mut make = fs::DirBuilder::new();
        #[cfg(unix)]
        make.mode(from.symlink_metadata().map_err(|_| MISSING)?.mode() & 0o777 | 0o700);
        match make.create(&there) {
            Err(e) if e.kind() != ErrorKind::AlreadyExists => {
                return Err("The new folder could not be written.");
            }
            _ => {}
        }
        way(to, name)?;
    }
    Ok(())
}

/// One set-up under way. The window reads it and can cancel it.
#[derive(Default)]
pub struct Run {
    cancelled: Mutex<bool>,
    said: Mutex<Said>,
}

#[derive(Default)]
struct Said {
    text: Vec<u8>,
    /// The rest of a line that was too long to keep.
    #[cfg(any(unix, test))]
    skips: bool,
    ended: bool,
}

// Commands don't run on Windows yet, so nothing is said there.
#[cfg(any(unix, test))]
impl Said {
    fn add(&mut self, mut bytes: &[u8]) {
        if self.skips {
            let Some(end) = bytes.iter().position(|b| *b == b'\n') else {
                return;
            };
            self.skips = false;
            bytes = &bytes[end + 1..];
        }
        self.text.extend_from_slice(bytes);
        if self.text.len() <= OUTPUT {
            return;
        }
        // Only whole lines go, so that a value never loses its name.
        let from = self.text.len() - OUTPUT / 2;
        match self.text[from..].iter().position(|b| *b == b'\n') {
            Some(end) => drop(self.text.drain(..=from + end)),
            None => {
                self.text.clear();
                self.skips = true;
            }
        }
    }
}

impl Run {
    /// Ends the command with all it started, or stops the copy.
    pub fn cancel(&self) {
        *self.decision() = true;
    }

    pub fn cancelled(&self) -> bool {
        *self.decision()
    }

    fn decision(&self) -> MutexGuard<'_, bool> {
        self.cancelled
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts the command, or nothing if the user has cancelled. A cancel
    /// waits until it is started and then ends it.
    #[cfg(unix)]
    fn start(&self, cmd: &mut std::process::Command) -> Option<io::Result<Child>> {
        let cancelled = self.decision();
        (!*cancelled).then(|| crate::shell::start_group(cmd))
    }

    fn said(&self) -> MutexGuard<'_, Said> {
        self.said.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The last lines that the command wrote, without likely secrets. A line
    /// under way is left out, since what it holds can't be judged yet.
    pub fn last_lines(&self, most: usize) -> String {
        let said = self.said();
        let end = match said.text.iter().rposition(|b| *b == b'\n') {
            _ if said.ended => said.text.len(),
            Some(end) => end + 1,
            None => 0,
        };
        let text = String::from_utf8_lossy(&said.text[..end]).into_owned();
        drop(said);
        // A progress bar writes over its own line.
        let lines = text.split('\n').map(|line| {
            let line = line.trim_end_matches('\r');
            line.rsplit('\r').next().unwrap_or(line)
        });
        let text = lines.collect::<Vec<_>>().join("\n");
        let clean = crate::agent::redact::output(&text, std::env::home_dir().as_deref());
        let shown: Vec<_> = clean.lines().filter(|l| !l.trim().is_empty()).collect();
        let from = shown.len().saturating_sub(most);
        let cut = |line: &&str| match line.char_indices().nth(WIDTH) {
            Some((end, _)) => format!("{}…", &line[..end]),
            None => (*line).to_owned(),
        };
        shown[from..].iter().map(cut).collect::<Vec<_>>().join("\n")
    }

    /// Runs the command of a reviewed plan in the new folder and waits.
    #[cfg(unix)]
    pub fn command(&self, plan: &Plan, folder: &File) -> Result<(), String> {
        let shell = crate::shell::Shell::current();
        group::run(&shell, &plan.command, folder, self, LIMIT)
    }

    #[cfg(windows)]
    pub fn command(&self, _plan: &Plan, _folder: &File) -> Result<(), String> {
        Err("Axio can’t run a set-up command on Windows yet. Run it in a terminal.".into())
    }
}
