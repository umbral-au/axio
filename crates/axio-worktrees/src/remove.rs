//! Removes a worktree once the user has seen what goes with it. `prepare` only
//! reads and ends in one of three verdicts: everything is saved elsewhere,
//! some work is only here, or Axio cannot tell. `remove` prepares again and
//! goes on only if nothing changed. The branch always stays.
//!
//! The folder goes to the Trash in one move and is never deleted, so whatever
//! is written into it at the last moment is there too. Only then does Git's
//! record of this one worktree go, and only if a second look can tell that it
//! holds exactly what the user agreed to. `aside` keeps it whole until then.
//! If Axio is stopped in between, the folder is in the Trash and the record is
//! left. Such a worktree is listed as gone, and `prepare` and `remove` then
//! work on the record alone.
//!
//! Git would run a filter to compare a file, so a repository that has filters
//! is left to a terminal. Nothing here runs a hook.
use super::made::Made;
use super::task::identity;
use super::{
    BRANCH, FOREIGN, Place, Worktree, absent, aside, drive, main_of, quoted, record, registered,
    repository, same, within,
};
use axio_git::run::{Run, TIME, git, line};
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap};
use std::fmt::Write;
use std::fs::{self, Metadata};
use std::io::Read;
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

mod system;
#[cfg(test)]
pub(super) mod tests;

/// Why Axio removes nothing on this system.
pub const MISSING: Option<&str> = if cfg!(windows) {
    Some("Axio can’t remove worktrees on Windows yet. Use git worktree remove in a terminal.")
} else {
    None
};

/// Where Axio keeps its own data. A worktree that holds it is never removed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum OwnData {
    At(PathBuf),
    /// Nobody can say, so a removal goes on without this one check.
    Unavailable,
}

/// Finds Axio's own data. It is asked anew at every check, since a link can
/// lead somewhere else by then.
pub type FindData<'a> = &'a dyn Fn() -> OwnData;

/// The disk of a folder and its number there. A move keeps both.
pub type Identity = (u64, u64);

/// Moves a folder to the Trash in one move, if it is still the one that
/// `Identity` stands for, or says what happened to it instead.
pub type Take<'a> = &'a dyn Fn(&Path, Identity) -> Result<(), String>;

struct Limits {
    time: Duration,
    files: usize,
    programs: fn(&Path) -> Result<Vec<String>, ()>,
}
const LIMITS: Limits = Limits {
    time: Duration::from_secs(60),
    files: 500_000,
    programs: system::programs,
};
/// A listing of every file that Git tracks can be long.
const LISTED: usize = 128 * 1024 * 1024;
/// How many names of each kind are shown at first.
const NAMES: usize = 6;
/// How many are kept to be shown if the user asks.
const ALL: usize = 1000;
/// What an install follows, so that it brings the same packages again.
const LOCKS: [&str; 7] = [
    "package-lock.json",
    "npm-shrinkwrap.json",
    "yarn.lock",
    "pnpm-lock.yaml",
    "bun.lock",
    "bun.lockb",
    "deno.lock",
];
/// What tools write into a folder that they can fill again.
const TAG: &[u8] = b"Signature: 8a477f597d28d172789f06886806bc55";
const UNFINISHED: [(&str, &str); 7] = [
    ("rebase-merge", "rebase"),
    ("rebase-apply", "rebase"),
    ("MERGE_HEAD", "merge"),
    ("CHERRY_PICK_HEAD", "cherry-pick"),
    ("REVERT_HEAD", "revert"),
    ("sequencer", "cherry-pick or revert"),
    ("BISECT_LOG", "bisect"),
];

const MAIN: &str =
    "This is the project's main folder. Axio only removes worktrees that were added to it.";
const HOLDS: &str =
    "This folder also holds the repository itself or Axio's own data, so Axio never removes it.";
const REMOTE: &str = "It may be on a network share, where another computer can change it.";
const MOUNT: &str = "Another disk is attached inside the folder.";
const MANY: &str = "It holds more than Axio can check.";
const SLOW: &str = "The check took too long.";
const UNREAD: &str = "Some files or folders in it can't be read.";
const MOVING: &str = "Its files are changing right now.";
const FILTERS: &str =
    "Git needs a filter, such as Git LFS, to compare its files. Axio does not run one.";
const UNBORN: &str =
    "Its branch has no commit yet, and Git can't say what was checked out here before.";
const UNLISTED: &str = "Git could not list what is in it.";
const HISTORY: &str = "Git could not say which commits exist only here.";
const SETTINGS: &str = "Git could not read the settings of this worktree.";

const REVIEW: &str =
    "The worktree changed after you reviewed it, so nothing was removed. Review it again.";
const RECORD: &str = "Git's record of this worktree can't be read.";
const RECORD_STAYS: &str = "Git’s record of the worktree stays, because it changed at the last moment or could not be checked again. Use Switch worktree to look at it.";
const CAME_BACK: &str =
    "There is something at this place again, so Git’s record of the worktree stays.";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    // These keep the folder whatever the user answers.
    Turn,
    Terminal,
    Edit,
    Message,
    Program,
    Lock,
    Busy,
    Worktree,
    Submodule,
    // These go to the Trash with the folder if the user says so twice.
    Changed,
    Deleted,
    New,
    Hidden,
    Ignored,
    Repository,
    // So do these, but they go for good, with Git's record.
    Operation,
    Settings,
    Staged,
    Commits,
    // The main folder has the same, so this only gets a note.
    Copied,
}

impl Kind {
    /// Whether no answer can overrule it.
    pub fn blocks(self) -> bool {
        use Kind::*;
        matches!(
            self,
            Turn | Terminal | Edit | Message | Program | Lock | Busy | Worktree | Submodule
        )
    }

    /// Whether only Git's record of the worktree holds it. That one does not
    /// go to the Trash.
    pub fn recorded(self) -> bool {
        use Kind::*;
        matches!(self, Operation | Settings | Staged | Commits)
    }
}

/// Why a worktree is not simply removed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Reason {
    pub kind: Kind,
    pub count: usize,
    /// Whole and fit to be shown, and no more than anyone would read.
    pub names: Vec<String>,
    bytes: u64,
}

impl Reason {
    pub fn new(kind: Kind, names: impl IntoIterator<Item = String>) -> Self {
        let mut reason = Self {
            kind,
            count: 0,
            names: Vec::new(),
            bytes: 0,
        };
        for name in names {
            reason.add(name.as_bytes(), 0);
        }
        reason
    }

    fn add(&mut self, name: &[u8], bytes: u64) {
        self.count += 1;
        self.bytes += bytes;
        if self.names.len() < ALL {
            self.names.push(written(name));
        }
    }

    /// Whether `line` leaves out names, or a part of one.
    pub fn cut(&self) -> bool {
        self.names.len() > NAMES || self.names.iter().any(|name| short(name) != *name)
    }

    /// What it is, and then each name on a line of its own.
    pub fn all(&self) -> String {
        let mut text = self.what();
        for name in &self.names {
            text.push('\n');
            text.push_str(name);
        }
        if self.count > self.names.len() {
            let _ = write!(text, "\nand {} more", self.count - self.names.len());
        }
        text
    }

    /// One line that says what it is, how many there are and the first names.
    pub fn line(&self) -> String {
        let what = self.what();
        if self.names.is_empty() {
            return what;
        }
        let first = self.names.iter().take(NAMES);
        let first: Vec<_> = first.map(|name| short(name)).collect();
        let names = first.join(", ");
        match self.count - first.len() {
            0 => format!("{what}: {names}"),
            more => format!("{what}: {names} and {more} more"),
        }
    }

    fn what(&self) -> String {
        let n = self.count;
        let of = |one: &str, more: &str| format!("{n} {}", if n == 1 { one } else { more });
        let size = size(self.bytes);
        match self.kind {
            Kind::Turn => of("agent is working in it", "agents are working in it"),
            Kind::Terminal => of("terminal is running in it", "terminals are running in it"),
            Kind::Edit => of("file has unsaved edits", "files have unsaved edits"),
            Kind::Message => of(
                "chat has a message that is not sent",
                "chats have messages that are not sent",
            ),
            Kind::Program => of(
                "other program is running in it",
                "other programs are running in it",
            ),
            Kind::Lock => "It is locked in Git, which keeps it until someone unlocks it".into(),
            Kind::Busy => {
                "Git is changing it right now, or an earlier Git command stopped early".into()
            }
            Kind::Worktree => of(
                "other worktree is inside it",
                "other worktrees are inside it",
            ),
            Kind::Submodule if n == 0 => "Git keeps the history of a submodule in it".into(),
            Kind::Submodule => of(
                "submodule keeps its history in it",
                "submodules keep their history in it",
            ),
            Kind::Operation => of(
                "Git operation is not finished",
                "Git operations are not finished",
            ),
            Kind::Changed => of("changed file", "changed files"),
            Kind::Deleted => of("deleted file", "deleted files"),
            Kind::Staged => of("file with staged changes", "files with staged changes"),
            Kind::New => of(
                "new file that Git does not track",
                "new files that Git does not track",
            ),
            Kind::Hidden => of(
                "changed file that Git was told to pass over",
                "changed files that Git was told to pass over",
            ),
            Kind::Ignored => format!(
                "{} ({size})",
                of(
                    "ignored file that exists only here",
                    "ignored files that exist only here"
                )
            ),
            Kind::Copied => of(
                "ignored file that is the same in the main folder",
                "ignored files that are the same in the main folder",
            ),
            Kind::Repository => format!(
                "{} ({size})",
                of(
                    "separate repository with all its history",
                    "separate repositories with all their history"
                )
            ),
            Kind::Settings => of(
                "Git setting that only this worktree has",
                "Git settings that only this worktree has",
            ),
            Kind::Commits => of(
                "commit that no branch, tag or remote branch holds",
                "commits that no branch, tag or remote branch holds",
            ),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Verdict {
    /// All work in it exists elsewhere.
    Saved,
    /// Some work is only here, or the folder is in use.
    Unsaved(Vec<Reason>),
    /// Axio could not find out, and why.
    Unknown(&'static str),
}

/// What `remove` will do, for the user to confirm.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Plan {
    pub row: Worktree,
    pub verdict: Verdict,
    /// What stays, and what goes although no work is lost.
    pub notes: Vec<String>,
    /// Files are in it that Git did not check out, though no work goes with them.
    filled: bool,
    /// The system says which programs use it.
    watched: bool,
    common: PathBuf,
    /// Where Git keeps its record of this worktree.
    record: PathBuf,
    folder: Identity,
    /// Of all files in the folder, as it was read.
    pub bytes: u64,
    /// Stands for every file and Git's records of them, as they were read.
    seal: String,
    /// The same for all that the record holds, and for the commits that
    /// nothing else would hold without it.
    recorded: String,
}

impl Plan {
    /// The folder that the worktree was added to, or a bare repository.
    pub fn main(&self) -> &Path {
        main_of(&self.common)
    }

    /// Whether `left`, a look at the record alone, found just the work that
    /// the user agreed to lose with it.
    fn covers(&self, left: &Plan) -> bool {
        let reasons = |plan: &Plan| match &plan.verdict {
            Verdict::Saved => Some(Vec::new()),
            Verdict::Unsaved(reasons) => Some(reasons.clone()),
            Verdict::Unknown(_) => None,
        };
        let mut agreed = reasons(self);
        if let Some(agreed) = &mut agreed {
            agreed.retain(|reason| reason.kind.recorded());
        }
        agreed.is_some()
            && agreed == reasons(left)
            && (&self.record, &self.recorded) == (&left.record, &left.recorded)
    }

    /// What the user can run in a terminal where Axio does not decide.
    pub fn command(&self) -> String {
        format!(
            "git -C {} worktree remove {}",
            quoted(self.main()),
            quoted(&self.row.path)
        )
    }

    #[cfg(any(test, feature = "trial"))]
    pub fn sample(verdict: Verdict) -> Self {
        Self {
            row: Worktree {
                path: "/work/tide's fix".into(),
                branch: "fix".into(),
                head: "1".repeat(40),
                locked: false,
                incomplete: false,
                gone: false,
            },
            verdict,
            notes: vec!["The branch fix stays.".into()],
            filled: false,
            watched: true,
            common: "/work/main/.git".into(),
            record: "/work/main/.git/worktrees/fix".into(),
            folder: (0, 0),
            bytes: 0,
            seal: String::new(),
            recorded: String::new(),
        }
    }
}

/// Finds out what removing a listed worktree would lose. It only reads.
pub fn prepare(root: &Path, selected: &Worktree, data: FindData) -> Result<Plan, &'static str> {
    check(root, selected, data, &LIMITS)
}

fn check(
    root: &Path,
    selected: &Worktree,
    data: FindData,
    limits: &Limits,
) -> Result<Plan, &'static str> {
    if selected.gone {
        let common = repository(root, Instant::now() + TIME)?.common;
        return left_over(&common, selected, limits);
    }
    let real = registered(root, selected)?;
    let place = Place::find(&real, Instant::now() + TIME)?.ok_or(FOREIGN)?;
    if place.admin == place.common {
        return Err(MAIN);
    }
    let data = data();
    if place.common.starts_with(&real)
        || matches!(data, OwnData::At(data) if data.starts_with(&real))
    {
        return Err(HOLDS);
    }
    look(&real, &place, selected, limits)
}

/// The same for a worktree whose folder is gone, where only the record is
/// left. The record is enough for Git to read it.
fn left_over(common: &Path, row: &Worktree, limits: &Limits) -> Result<Plan, &'static str> {
    let admin = record(common, row)?;
    let place = Place {
        top: admin.clone(),
        common: common.to_owned(),
        admin: admin.clone(),
    };
    look(&admin, &place, row, limits)
}

fn look(
    folder: &Path,
    place: &Place,
    row: &Worktree,
    limits: &Limits,
) -> Result<Plan, &'static str> {
    let mut look = Look {
        folder,
        place,
        row,
        limits,
        deadline: Instant::now() + limits.time,
        reasons: Vec::new(),
        notes: Vec::new(),
        filled: false,
        watched: true,
        bytes: 0,
        seal: Sha256::new(),
        recorded: Sha256::new(),
    };
    let verdict = match look.everything() {
        Err(why) => Verdict::Unknown(why),
        Ok(()) if look.reasons.is_empty() => Verdict::Saved,
        Ok(()) => Verdict::Unsaved(look.reasons),
    };
    Ok(Plan {
        row: row.clone(),
        verdict,
        notes: look.notes,
        filled: look.filled,
        watched: look.watched,
        common: place.common.clone(),
        record: place.admin.clone(),
        folder: identity(folder).ok_or(UNREAD)?,
        bytes: look.bytes,
        seal: hex(look.seal),
        recorded: hex(look.recorded),
    })
}

/// Moves the worktree of a confirmed plan to the Trash and removes Git's record
/// of it. Work that is only there goes just if `lose` says that the user
/// agreed to exactly that.
pub fn remove(plan: &Plan, lose: bool, data: FindData, take: Take) -> Result<(), String> {
    carry_out(plan, lose, data, take, &mut |_| {})
}

/// Removes a new worktree again if it still holds just what Git checked out,
/// and nothing else can use it. `None` means that it stays.
pub fn undo(made: &Made, data: FindData, take: Take) -> Option<Result<(), String>> {
    let plan = prepare(&made.folder, &made.row, data)
        .ok()
        .filter(untouched)?;
    made.stands().ok()?;
    let done = remove(&plan, false, data, take);
    // After an error the folder is either as it was, or in the Trash.
    (done.is_ok() || made.stands().is_err()).then_some(done)
}

/// Whether nobody has to be asked before the folder goes.
fn untouched(plan: &Plan) -> bool {
    plan.verdict == Verdict::Saved && plan.watched && !plan.filled
}

/// The moments after which something else can change the worktree.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Step {
    Checked,
    Moved,
    Looked,
    Aside,
    #[cfg(test)]
    Noted,
}

fn carry_out(
    plan: &Plan,
    lose: bool,
    data: FindData,
    take: Take,
    at: &mut dyn FnMut(Step),
) -> Result<(), String> {
    match &plan.verdict {
        Verdict::Saved => {}
        Verdict::Unsaved(reasons) if lose && !reasons.iter().any(|r| r.kind.blocks()) => {}
        _ => return Err(REVIEW.into()),
    }
    let row = &plan.row;
    let now = match row.gone {
        true => left_over(&plan.common, row, &LIMITS),
        false => check(&row.path, row, data, &LIMITS),
    };
    if now? != *plan {
        return Err(REVIEW.into());
    }
    at(Step::Checked);
    if !row.gone {
        unused(plan)?;
        take(&row.path, plan.folder)?;
        at(Step::Moved);
        return forget(plan, at).map_err(|why| format!("The folder is in the Trash. {why}"));
    }
    forget(plan, at)
}

/// The check of a large folder takes a while, and a program can start in it
/// meanwhile.
fn unused(plan: &Plan) -> Result<(), String> {
    match (LIMITS.programs)(&plan.row.path) {
        Ok(names) if !names.is_empty() => Err(format!(
            "{}, so nothing was removed. Close it, or let it leave the folder.",
            Reason::new(Kind::Program, names).line()
        )),
        // The user was told that the system does not say.
        Err(()) if plan.watched => Err(REVIEW.into()),
        _ => Ok(()),
    }
}

/// Removes the record. Git still finds it from the Trash and from any program
/// that knows its place, so it can have changed. Git itself is not asked to do
/// this, since it would first look for the folder and delete one that has just
/// come back.
fn forget(plan: &Plan, at: &mut dyn FnMut(Step)) -> Result<(), String> {
    let gone = Worktree {
        gone: true,
        ..plan.row.clone()
    };
    let read = |record: &Path| contents(record, true, Instant::now() + LIMITS.time);
    let before = read(&plan.record);
    let left = left_over(&plan.common, &gone, &LIMITS);
    let stays = || match absent(&plan.row.path) {
        true => RECORD_STAYS.to_owned(),
        false => CAME_BACK.to_owned(),
    };
    let (Ok(before), true) = (before, left.is_ok_and(|left| plan.covers(&left))) else {
        return Err(stays());
    };
    at(Step::Looked);
    let failed = |why| {
        format!(
            "Git’s record of the worktree could not be removed. {why}. Use Switch worktree to try again."
        )
    };
    let aside = aside::take(&plan.common, &plan.record).map_err(failed)?;
    at(Step::Aside);
    let why = if !absent(&plan.row.path) || read(&aside) != Ok(before) {
        stays()
    } else {
        // In case the folder comes back out of the Trash.
        aside::note(&plan.common, &plan.record, &plan.row);
        #[cfg(test)]
        at(Step::Noted);
        match aside::finish(&plan.common, &aside) {
            Ok(()) => return Ok(()),
            Err(why) => failed(why),
        }
    };
    // Should this fail, the next look does it.
    let _ = aside::back(&plan.common, &aside);
    Err(why)
}

/// Stands for every name and byte in a record. Without `index` that file is
/// left out, because Git writes it anew without a change to what is staged.
fn contents(record: &Path, index: bool, deadline: Instant) -> Result<String, &'static str> {
    let (mut found, mut folders) = (Vec::new(), vec![PathBuf::new()]);
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(record.join(&folder)).map_err(|_| RECORD)? {
            let entry = entry.map_err(|_| RECORD)?;
            let name = entry.file_name();
            let starts = |with: &str| name.as_encoded_bytes().starts_with(with.as_bytes());
            // Git's own program that watches the folder leaves these.
            if starts("fsmonitor--daemon")
                || (!index && (name == "index" || starts("sharedindex.")))
            {
                continue;
            }
            let kind = entry.file_type().map_err(|_| RECORD)?;
            let path = folder.join(&name);
            // The history of submodules keeps the record whatever is in it.
            if kind.is_dir() && name != "modules" {
                folders.push(path.clone());
            }
            found.push((path, kind));
        }
    }
    found.sort_by(|(a, _), (b, _)| a.cmp(b));
    let mut seal = Sha256::new();
    for (path, kind) in found {
        if Instant::now() >= deadline {
            return Err(SLOW);
        }
        let from = record.join(&path);
        let held = if kind.is_file() {
            fs::read(from).map_err(|_| RECORD)?
        } else if kind.is_symlink() {
            key(&fs::read_link(from).map_err(|_| RECORD)?)
        } else {
            Vec::new()
        };
        let what = [u8::from(kind.is_file()), u8::from(kind.is_symlink())];
        for part in [&key(&path)[..], &what, &held] {
            seal.update(part.len().to_le_bytes());
            seal.update(part);
        }
    }
    Ok(hex(seal))
}

fn hex(seal: Sha256) -> String {
    let mut text = String::new();
    for byte in seal.finalize() {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

/// How Git holds one path: its flag, mode and object.
struct Tracked {
    flag: u8,
    mode: String,
    oid: String,
}

type Index = HashMap<Vec<u8>, Tracked>;

struct Look<'a> {
    folder: &'a Path,
    place: &'a Place,
    row: &'a Worktree,
    limits: &'a Limits,
    deadline: Instant,
    reasons: Vec<Reason>,
    notes: Vec<String>,
    filled: bool,
    watched: bool,
    bytes: u64,
    seal: Sha256,
    recorded: Sha256,
}

impl Look<'_> {
    fn everything(&mut self) -> Result<(), &'static str> {
        if system::remote(self.folder) {
            return Err(REMOTE);
        }
        if self.row.locked {
            self.reasons.push(Reason::new(Kind::Lock, []));
            return Ok(());
        }
        let admin = &self.place.admin;
        if ["index.lock", "HEAD.lock"]
            .iter()
            .any(|n| !absent(&admin.join(n)))
        {
            self.reasons.push(Reason::new(Kind::Busy, []));
            return Ok(());
        }
        if self.row.gone {
            self.record()?;
            return self.kept();
        }
        let main = self.neighbours()?;
        match (self.limits.programs)(self.folder) {
            Ok(names) if names.is_empty() => {}
            Ok(names) => self.reasons.push(Reason::new(Kind::Program, names)),
            Err(()) => {
                self.watched = false;
                self.notes.push(
                    "This system does not say whether another program is using the folder. Close any that is."
                        .into(),
                );
            }
        }
        // Git runs these to compare a file, so look before it compares.
        if has_filters(self.folder, self.deadline)? {
            return Err(FILTERS);
        }
        self.contents(main.as_deref())?;
        self.record()?;
        self.kept()
    }

    /// Finds what only Git's record of the worktree holds.
    fn record(&mut self) -> Result<(), &'static str> {
        let all = contents(&self.place.admin, false, self.deadline)?;
        self.recorded.update(all);
        self.operations();
        self.settings()?;
        self.staged()?;
        self.commits()?;
        // Git keeps the history of a submodule there, even of one that is no
        // longer checked out.
        let known = self.reasons.iter().any(|r| r.kind == Kind::Submodule);
        if !known && !absent(&self.place.admin.join("modules")) {
            self.reasons.push(Reason::new(Kind::Submodule, []));
        }
        Ok(())
    }

    /// Finds other worktrees inside this one. Returns the main folder.
    fn neighbours(&mut self) -> Result<Option<PathBuf>, &'static str> {
        let out = self.git(&["worktree", "list", "--porcelain", "-z"], UNLISTED)?;
        let mut fields = out.split(|b| *b == 0).peekable();
        let mut main = None;
        let mut inside = Reason::new(Kind::Worktree, []);
        let own = self.row.path.components().count();
        let mut first = true;
        while let Some(field) = fields.next() {
            let Some(path) = field.strip_prefix(b"worktree ") else {
                continue;
            };
            let path = PathBuf::from(native(path));
            let bare = fields.peek().is_some_and(|next| *next == b"bare");
            if first && !bare {
                main = Some(path.clone());
            }
            first = false;
            if within(&path, &self.row.path) && !same(&path, &self.row.path) {
                inside.add(&key(&path.components().skip(own).collect::<PathBuf>()), 0);
            }
        }
        self.reasons.extend(Some(inside).filter(|r| r.count > 0));
        Ok(main)
    }

    fn operations(&mut self) {
        let under_way = |file: &str| !absent(&self.place.admin.join(file));
        let mut names: Vec<_> = UNFINISHED
            .iter()
            .filter(|(file, _)| under_way(file))
            .map(|(_, name)| (*name).to_owned())
            .collect();
        // One that has several steps leaves both of its marks.
        if names.len() > 1 {
            names.retain(|name| name != "cherry-pick or revert");
        }
        if !names.is_empty() {
            self.reasons.push(Reason::new(Kind::Operation, names));
        }
    }

    /// Settings that Git keeps for this worktree alone. A new one starts with
    /// those of the main folder.
    fn settings(&mut self) -> Result<(), &'static str> {
        let (own, shared) = (&self.place.admin, &self.place.common);
        let all = |folder: &Path| {
            let file = folder.join("config.worktree");
            if absent(&file) {
                return Ok(Vec::new());
            }
            let file = file.to_str().ok_or(SETTINGS)?;
            // Git for Windows opens no file by a verbatim path.
            let plain = drive(file);
            let file = plain.as_deref().unwrap_or(file);
            self.git(&["config", "--file", file, "--list", "-z"], SETTINGS)
        };
        let (here, there) = (all(own)?, all(shared)?);
        let there: BTreeSet<_> = there.split(|b| *b == 0).collect();
        let mut names: Vec<_> = here
            .split(|b| *b == 0)
            .filter(|entry| !there.contains(entry))
            // A value can be private.
            .filter_map(|entry| entry.split(|b| *b == b'\n').next())
            .map(|key| String::from_utf8_lossy(key).into_owned())
            .collect();
        names.dedup();
        let paths = |folder: &Path| fs::read(folder.join("info/sparse-checkout")).ok();
        let sparse = paths(own);
        if sparse.is_some() && sparse != paths(shared) {
            names.push("the paths of its sparse checkout".into());
        }
        if !names.is_empty() {
            self.reasons.push(Reason::new(Kind::Settings, names));
        }
        Ok(())
    }

    /// Finds the files that differ between the index and the last commit.
    fn staged(&mut self) -> Result<(), &'static str> {
        let mut reason = Reason::new(Kind::Staged, []);
        let index = self.git(&["ls-files", "-v", "-s", "-z"], UNLISTED)?;
        if self.row.head.is_empty() {
            for record in index.split(|b| *b == 0).filter(|r| !r.is_empty()) {
                // The path follows a tab.
                let tab = record.iter().position(|b| *b == b'\t').ok_or(UNLISTED)?;
                reason.add(&record[tab + 1..], 0);
            }
        } else {
            let args = ["diff-index", "--cached", "--no-renames", "-z", "HEAD", "--"];
            let out = self.git(&args, UNLISTED)?;
            // What changed and the path take turns.
            for path in out.split(|b| *b == 0).skip(1).step_by(2) {
                reason.add(path, 0);
            }
        }
        self.recorded.update(&index);
        self.reasons.extend(Some(reason).filter(|r| r.count > 0));
        Ok(())
    }

    /// Accounts for every file on disk. What Git neither holds nor lists as
    /// new counts as ignored, whatever the reason.
    fn contents(&mut self, main: Option<&Path>) -> Result<(), &'static str> {
        let (tracked, links) = self.tracked()?;
        let listed = self.status()?;
        let (files, groups) = walk(
            self.folder,
            self.limits.files,
            self.deadline,
            &mut self.seal,
        )?;
        self.bytes = files.iter().map(|file| file.bytes).sum();
        let mut hidden = Vec::new();
        let mut ignored = Reason::new(Kind::Ignored, []);
        let mut copied = Reason::new(Kind::Copied, []);
        let mut held = vec![(0_usize, 0_u64); groups.len()];
        for file in &files {
            let key = key(&file.path);
            if let Some(entry) = tracked.get(&key) {
                // Lower case is assume-unchanged and S is skip-worktree.
                if entry.flag != b'H' && !matches!(entry.flag, b'M' | b'C' | b'R' | b'K') {
                    hidden.push((file, entry));
                }
            } else if let Some(group) = file.group.filter(|g| groups[*g].repository) {
                held[group].0 += 1;
                held[group].1 += file.bytes;
            } else if listed.contains(&key) {
                // Already among the new files.
            } else if let Some(group) = file.group {
                held[group].0 += 1;
                held[group].1 += file.bytes;
            } else if let Some(main) = main
                && self.copied(main, file)?
            {
                copied.add(&key, file.bytes);
            } else {
                ignored.add(&key, file.bytes);
            }
        }
        self.hidden(&hidden)?;
        self.reasons.extend(Some(ignored).filter(|r| r.count > 0));
        self.inside(&groups, &held, &links)?;
        let again: Vec<_> = groups
            .iter()
            .zip(&held)
            .filter(|(group, (files, _))| !group.repository && *files > 0)
            .map(|(group, (files, bytes))| {
                let unit = if *files == 1 { "file" } else { "files" };
                let name = written(&key(&group.path));
                let name = short(&name);
                format!("{name} ({files} {unit}, {})", size(*bytes))
            })
            .collect();
        self.filled = !again.is_empty() || copied.count > 0;
        if copied.count > 0 {
            self.notes.push(format!("Goes too: {}.", copied.line()));
        }
        if !again.is_empty() {
            self.notes.push(format!(
                "Folders that a build or an install fills go too: {}. Axio does not look for your own changes in them.",
                again.join(", ")
            ));
        }
        Ok(())
    }

    /// Every path that Git holds, and the folders it keeps for submodules.
    fn tracked(&mut self) -> Result<(Index, BTreeSet<Vec<u8>>), &'static str> {
        let out = self.git(&["ls-files", "-v", "-s", "-z"], UNLISTED)?;
        self.seal.update(&out);
        let (mut tracked, mut links) = (HashMap::new(), BTreeSet::new());
        for record in out.split(|b| *b == 0).filter(|r| !r.is_empty()) {
            // <flag> SP <mode> SP <object> SP <stage> TAB <path>
            let tab = record.iter().position(|b| *b == b'\t').ok_or(UNLISTED)?;
            let head = std::str::from_utf8(&record[..tab]).map_err(|_| UNLISTED)?;
            let mut parts = head.split(' ');
            let (Some(flag), Some(mode), Some(oid)) = (parts.next(), parts.next(), parts.next())
            else {
                return Err(UNLISTED);
            };
            let path = record[tab + 1..].to_vec();
            if mode == "160000" {
                links.insert(path);
                continue;
            }
            let entry = Tracked {
                flag: *flag.as_bytes().first().ok_or(UNLISTED)?,
                mode: mode.to_owned(),
                oid: oid.to_owned(),
            };
            tracked.insert(path, entry);
        }
        Ok((tracked, links))
    }

    /// What Git itself finds changed or new on disk. Returns the new files.
    fn status(&mut self) -> Result<BTreeSet<Vec<u8>>, &'static str> {
        // The time and size of a file can be put back, but not the time that
        // the system changed it. A repository can tell Git not to look at it.
        let out = self.git(
            &[
                "-c",
                "core.trustctime=true",
                "-c",
                "core.checkStat=default",
                "status",
                "--porcelain",
                "-z",
                "--no-renames",
                "--untracked-files=all",
                "--ignore-submodules=dirty",
            ],
            UNLISTED,
        )?;
        self.seal.update(&out);
        let mut changed = Reason::new(Kind::Changed, []);
        let mut deleted = Reason::new(Kind::Deleted, []);
        let mut new = Reason::new(Kind::New, []);
        let (mut listed, mut edited) = (BTreeSet::new(), Vec::new());
        for record in out.split(|b| *b == 0).filter(|r| !r.is_empty()) {
            let &[_, disk, b' ', ref path @ ..] = record else {
                return Err(UNLISTED);
            };
            if disk == b'?' {
                // A repository of its own is a folder here. The walk finds it.
                if !path.ends_with(b"/") {
                    new.add(path, 0);
                }
                listed.insert(path.to_vec());
                continue;
            }
            if disk == b'D' {
                deleted.add(path, 0);
            } else if disk != b' ' {
                changed.add(path, 0);
                edited.extend_from_slice(path);
                edited.push(0);
            }
        }
        self.filtered(edited)?;
        self.reasons
            .extend([changed, deleted, new].into_iter().filter(|r| r.count > 0));
        Ok(listed)
    }

    // The user's own settings can hold a filter that Axio does not read. A
    // file that needs one then looks changed even if it is not.
    fn filtered(&self, names: Vec<u8>) -> Result<(), &'static str> {
        if names.is_empty() {
            return Ok(());
        }
        let args = ["check-attr", "--stdin", "-z", "filter"];
        let run = git(self.folder, &args, Some(names), LISTED, self.deadline)?;
        if !run.ok || run.capped {
            return Err(UNLISTED);
        }
        // Each file gives its path, the attribute's name and its value.
        let mut values = run.out.split(|b| *b == 0).skip(2).step_by(3);
        let plain = values.all(|v| matches!(v, b"unspecified" | b"unset" | b"set"));
        plain.then_some(()).ok_or(FILTERS)
    }

    /// Compares the files that Git's status leaves out.
    fn hidden(&mut self, files: &[(&File, &Tracked)]) -> Result<(), &'static str> {
        let mut reason = Reason::new(Kind::Hidden, []);
        let mut input = String::new();
        let mut asked = Vec::new();
        for (file, entry) in files {
            // Git reads one name from each line, and one in quotes as escaped.
            // It would follow a link.
            let name = file.path.to_str().filter(|name| {
                file.regular
                    && file
                        .runs
                        .is_none_or(|runs| runs == (entry.mode == "100755"))
                    && entry.mode != "120000"
                    && !name.contains(['\n', '\r'])
                    && !name.starts_with('"')
            });
            match name {
                Some(name) => {
                    let _ = writeln!(input, "{name}");
                    asked.push((&file.path, &entry.oid));
                }
                None => reason.add(&key(&file.path), 0),
            }
        }
        if !asked.is_empty() {
            let args = ["hash-object", "--no-filters", "--stdin-paths"];
            let input = Some(input.into_bytes());
            let run = git(self.folder, &args, input, LISTED, self.deadline)?;
            let found = std::str::from_utf8(&run.out).map_err(|_| UNLISTED)?;
            if !run.ok || run.capped || found.lines().count() != asked.len() {
                return Err(UNLISTED);
            }
            for ((path, oid), now) in asked.iter().zip(found.lines()) {
                if now != *oid {
                    reason.add(&key(path), 0);
                }
            }
        }
        if reason.count > 0 {
            self.reasons.push(reason);
        }
        Ok(())
    }

    /// Whether the main folder has the same file with the same content.
    fn copied(&self, main: &Path, file: &File) -> Result<bool, &'static str> {
        let (here, there) = (self.folder.join(&file.path), main.join(&file.path));
        // A link in the main folder could lead to the very file that goes.
        let Ok(meta) = there.symlink_metadata() else {
            return Ok(false);
        };
        let parent = there.parent().unwrap_or(main);
        let own = main.canonicalize().and_then(|main| {
            let inside = file.path.parent().unwrap_or(Path::new(""));
            Ok(parent.canonicalize()? == main.join(inside))
        });
        if !own.unwrap_or(false) {
            return Ok(false);
        }
        if file.link {
            let to = |path: &Path| fs::read_link(path).ok();
            return Ok(to(&here).is_some() && to(&here) == to(&there));
        }
        if !file.regular || !meta.is_file() || meta.len() != file.bytes {
            return Ok(false);
        }
        let (Ok(mut a), Ok(mut b)) = (
            axio_files::disk::read(&here),
            axio_files::disk::read(&there),
        ) else {
            return Ok(false);
        };
        let (mut one, mut two) = (vec![0; 128 * 1024], vec![0; 128 * 1024]);
        loop {
            if Instant::now() >= self.deadline {
                return Err(SLOW);
            }
            let read = a.read(&mut one).map_err(|_| UNREAD)?;
            if read == 0 {
                return Ok(b.read(&mut two).is_ok_and(|n| n == 0));
            }
            if b.read_exact(&mut two[..read]).is_err() || one[..read] != two[..read] {
                return Ok(false);
            }
        }
    }

    /// Separate repositories, and submodules, whose history is in the record.
    fn inside(
        &mut self,
        groups: &[Group],
        held: &[(usize, u64)],
        links: &BTreeSet<Vec<u8>>,
    ) -> Result<(), &'static str> {
        let mut repositories = Reason::new(Kind::Repository, []);
        let mut submodules = Reason::new(Kind::Submodule, []);
        for (group, (_, bytes)) in groups.iter().zip(held).filter(|(g, _)| g.repository) {
            let mut name = key(&group.path);
            if !links.contains(&name) {
                repositories.add(&name, *bytes);
            } else if self.own_work(&self.folder.join(&group.path))? {
                name.extend_from_slice(b" (has work of its own)");
                submodules.add(&name, 0);
            } else {
                submodules.add(&name, 0);
            }
        }
        self.reasons.extend(
            [submodules, repositories]
                .into_iter()
                .filter(|r| r.count > 0),
        );
        Ok(())
    }

    /// Whether a submodule holds changes, or commits that its remote lacks.
    fn own_work(&self, folder: &Path) -> Result<bool, &'static str> {
        if has_filters(folder, self.deadline)? {
            return Err(FILTERS);
        }
        let status = [
            "status",
            "--porcelain",
            "--untracked-files=all",
            "--ignore-submodules=dirty",
        ];
        let commits = [
            "rev-list",
            "--max-count=1",
            "--all",
            "--reflog",
            "--not",
            "--remotes",
        ];
        for args in [&status[..], &commits] {
            let run = git(folder, args, None, 1, self.deadline)?;
            if !run.ok {
                return Err(UNLISTED);
            }
            if !run.out.is_empty() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Commits that are out of reach once the worktree's own records are gone.
    fn commits(&mut self) -> Result<(), &'static str> {
        let admin = &self.place.admin;
        if self.row.head.is_empty() {
            let log = admin.join("logs/HEAD").symlink_metadata();
            return match log.is_ok_and(|log| log.len() > 0) {
                true => Err(UNBORN),
                false => Ok(()),
            };
        }
        let mut wanted = self.git(&["rev-list", "--walk-reflogs", "HEAD", "--"], HISTORY)?;
        let _ = writeln!(Text(&mut wanted), "{}", self.row.head);
        let own = ["refs/worktree", "refs/bisect", "refs/rewritten"];
        let args = [&["for-each-ref", "--format=%(objectname)"][..], &own].concat();
        wanted.extend(self.git(&args, HISTORY)?);
        for file in [
            "ORIG_HEAD",
            "MERGE_AUTOSTASH",
            "rebase-merge/autostash",
            "rebase-apply/autostash",
        ] {
            let mut id = String::new();
            let read = axio_files::disk::read(&admin.join(file))
                .and_then(|file| file.take(80).read_to_string(&mut id));
            let id = id.trim();
            if read.is_ok()
                && matches!(id.len(), 40 | 64)
                && id.bytes().all(|b| b.is_ascii_hexdigit())
            {
                let _ = writeln!(Text(&mut wanted), "{id}");
            }
        }
        // The branches stay with their own history, so what that holds is as
        // safe after the removal as it is now.
        let stay = self.git(&["rev-list", "--walk-reflogs", "--branches", "--"], HISTORY)?;
        for id in stay.split(|b| *b == b'\n').filter(|id| !id.is_empty()) {
            wanted.push(b'^');
            wanted.extend_from_slice(id);
            wanted.push(b'\n');
        }
        let args = [
            "rev-list",
            "--ignore-missing",
            "--format=%x00%h %s",
            "--stdin",
            "--not",
            "--branches",
            "--tags",
            "--remotes",
        ];
        let run = git(self.folder, &args, Some(wanted), LISTED, self.deadline)?;
        if !run.ok || run.capped {
            return Err(HISTORY);
        }
        // With the full ID of each.
        self.recorded.update(&run.out);
        let text = String::from_utf8_lossy(&run.out);
        let titles = text.lines().filter_map(|line| line.strip_prefix('\0'));
        let reason = Reason::new(Kind::Commits, titles.map(str::to_owned));
        if reason.count > 0 {
            self.reasons.push(reason);
        }
        Ok(())
    }

    /// Says what the removal leaves alone.
    fn kept(&mut self) -> Result<(), &'static str> {
        let branch = &self.row.branch;
        if !branch.is_empty() && !self.row.head.is_empty() {
            let name = format!("refs/heads/{branch}");
            let other = format!("--exclude={branch}");
            let args = ["rev-list", "--count", &name, "--not", &other];
            let args = [&args[..], &["--branches", "--tags", "--remotes"]].concat();
            let count = line(&self.git(&args, HISTORY)?);
            let of = match count.as_str() {
                "0" => String::new(),
                "1" => format!("1 commit is only on the branch {branch}. "),
                n => format!("{n} commits are only on the branch {branch}. "),
            };
            self.notes
                .insert(0, format!("{of}The branch {branch} stays."));
        }
        let args = ["show-ref", "--verify", "--quiet", "refs/stash"];
        if git(self.folder, &args, None, BRANCH, self.deadline)?.ok {
            self.notes
                .push("Stashes belong to the whole repository and stay.".into());
        }
        Ok(())
    }

    fn git(&self, args: &[&str], failed: &'static str) -> Result<Vec<u8>, &'static str> {
        match git(self.folder, args, None, LISTED, self.deadline) {
            Ok(Run { capped: true, .. }) => Err(MANY),
            Ok(Run { ok: true, out, .. }) => Ok(out),
            Err(_) if Instant::now() >= self.deadline => Err(SLOW),
            _ => Err(failed),
        }
    }
}

struct Text<'a>(&'a mut Vec<u8>);
impl Write for Text<'_> {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        self.0.extend_from_slice(text.as_bytes());
        Ok(())
    }
}

// Whether the settings that apply in a folder name a filter.
fn has_filters(folder: &Path, deadline: Instant) -> Result<bool, &'static str> {
    let run = git(folder, &["config", "--list", "-z"], None, LISTED, deadline)?;
    if !run.ok || run.capped {
        return Err("Git could not read this repository's settings.");
    }
    Ok(run
        .out
        .split(|b| *b == 0)
        .any(|entry| entry.starts_with(b"filter.")))
}

struct File {
    path: PathBuf,
    bytes: u64,
    regular: bool,
    link: bool,
    /// Whether it may be run, where the system keeps that for each file.
    runs: Option<bool>,
    group: Option<usize>,
}

/// A folder whose files are counted together: one that a tool fills again, or
/// a repository of its own.
struct Group {
    path: PathBuf,
    repository: bool,
}

fn walk(
    root: &Path,
    most: usize,
    deadline: Instant,
    seal: &mut Sha256,
) -> Result<(Vec<File>, Vec<Group>), &'static str> {
    let disk = |meta: &Metadata| {
        #[cfg(unix)]
        return meta.dev();
        #[cfg(windows)]
        {
            let _ = meta;
            0
        }
    };
    let home = disk(&root.symlink_metadata().map_err(|_| UNREAD)?);
    let (mut files, mut groups) = (Vec::new(), Vec::<Group>::new());
    let mut folders = vec![(PathBuf::new(), None::<usize>)];
    while let Some((folder, mut group)) = folders.pop() {
        let mut entries = Vec::new();
        for entry in fs::read_dir(root.join(&folder)).map_err(|_| UNREAD)? {
            let entry = entry.map_err(|_| UNREAD)?;
            // This is about a link itself, never about what it leads to.
            let meta = entry.metadata().map_err(|_| MOVING)?;
            entries.push((entry.file_name(), meta));
        }
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        let has = |name: &str| entries.iter().any(|(n, _)| n == name);
        let top = folder.as_os_str().is_empty();
        let repository = has(".git") || (has("HEAD") && has("objects") && has("refs"));
        let known = group.map(|g| groups[g].repository);
        if !top && known != Some(true) && (repository || known.is_none() && again(root, &folder)) {
            groups.push(Group {
                path: folder.clone(),
                repository,
            });
            group = Some(groups.len() - 1);
        }
        for (name, meta) in entries {
            if top && name == ".git" {
                continue;
            }
            if Instant::now() >= deadline {
                return Err(SLOW);
            }
            let path = folder.join(name);
            if meta.is_dir() && axio_files::disk::plain(&meta) {
                if disk(&meta) != home {
                    return Err(MOUNT);
                }
                folders.push((path, group));
                continue;
            }
            if files.len() == most {
                return Err(MANY);
            }
            seal.update(key(&path));
            seal.update(stamp(&meta));
            files.push(File {
                path,
                bytes: meta.len(),
                regular: meta.is_file(),
                link: !axio_files::disk::plain(&meta),
                #[cfg(unix)]
                runs: Some(meta.mode() & 0o100 != 0),
                #[cfg(windows)]
                runs: None,
                group,
            });
        }
        if folders.len() > most {
            return Err(MANY);
        }
    }
    Ok((files, groups))
}

// A tool that fills a folder again says so in a file. An install does not, but
// the lock file beside its folder says what it would bring back.
fn again(root: &Path, folder: &Path) -> bool {
    if folder
        .file_name()
        .is_some_and(|name| name == "node_modules")
    {
        let beside = root.join(folder);
        return LOCKS.iter().any(|lock| {
            let meta = beside.with_file_name(lock).symlink_metadata();
            meta.is_ok_and(|meta| meta.is_file())
        });
    }
    let mut head = Vec::new();
    axio_files::disk::read(&root.join(folder).join("CACHEDIR.TAG"))
        .and_then(|file| file.take(TAG.len() as u64).read_to_end(&mut head))
        .is_ok_and(|_| head == TAG)
}

// Changes whenever the file does.
#[cfg(unix)]
fn stamp(meta: &Metadata) -> String {
    format!(
        "\0{} {} {} {}.{} {}.{}\0",
        meta.ino(),
        meta.mode(),
        meta.len(),
        meta.mtime(),
        meta.mtime_nsec(),
        meta.ctime(),
        meta.ctime_nsec()
    )
}
#[cfg(windows)]
fn stamp(meta: &Metadata) -> String {
    use std::os::windows::fs::MetadataExt;
    format!(
        "\0{} {} {} {}\0",
        meta.file_attributes(),
        meta.len(),
        meta.last_write_time(),
        meta.creation_time()
    )
}

/// A path as Git writes it.
fn key(path: &Path) -> Vec<u8> {
    let bytes = path.as_os_str().as_encoded_bytes().to_vec();
    #[cfg(windows)]
    let bytes = bytes
        .into_iter()
        .map(|b| if b == b'\\' { b'/' } else { b })
        .collect();
    bytes
}

#[cfg(unix)]
fn native(path: &[u8]) -> std::ffi::OsString {
    std::os::unix::ffi::OsStringExt::from_vec(path.to_vec())
}
#[cfg(windows)]
fn native(path: &[u8]) -> std::ffi::OsString {
    String::from_utf8_lossy(path).replace('/', r"\").into()
}

/// A whole name with everything that would not show written out, so that no two
/// names look the same and none looks like a line of its own.
fn written(name: &[u8]) -> String {
    let mut text = String::new();
    for part in name.utf8_chunks() {
        for c in part.valid().chars() {
            match c {
                '\\' if cfg!(unix) => text.push_str(r"\\"),
                c if axio_protocol::review_text::hidden(c) => text.extend(c.escape_default()),
                c => text.push(c),
            }
        }
        for byte in part.invalid() {
            let _ = write!(text, "\\x{byte:02x}");
        }
    }
    if text.ends_with(' ') {
        text.pop();
        text.push_str(r"\u{20}");
    }
    text
}

/// As much of a name as fits among others.
fn short(name: &str) -> Cow<'_, str> {
    match name.char_indices().nth(80) {
        Some((end, _)) => format!("{}…", &name[..end]).into(),
        None => name.into(),
    }
}

pub fn size(bytes: u64) -> String {
    match bytes {
        1 => "1 byte".into(),
        0..1000 => format!("{bytes} bytes"),
        1000..1_000_000 => format!("{} KB", bytes / 1000),
        1_000_000..1_000_000_000 => format!("{} MB", bytes / 1_000_000),
        _ => format!("{:.1} GB", bytes as f64 / 1e9),
    }
}
