//! Takes Git's record of a removed worktree out of the way before it goes. Git
//! and other programs find a record only by its place in `worktrees`, so once
//! it is somewhere else nothing changes it any more. If Axio is stopped, the
//! name says what to do: one that was still being compared goes back whole,
//! and one that the user agreed to lose goes for good. Its branch and commit
//! stay as two lines, so that `lost` can say how a folder gets a record again.
use super::{BRANCH, Worktree};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::{ffi::OsStr, fs};

/// Beside `worktrees`, on the same disk and out of Git's sight.
const FOLDER: &str = "axio-worktrees";
const CHECKING: &str = "checking-";
const DONE: &str = "done-";
const WAS: &str = "was-";

pub(super) fn take(common: &Path, record: &Path) -> io::Result<PathBuf> {
    let name = record.file_name().and_then(OsStr::to_str);
    let folder = common.join(FOLDER);
    into(
        record,
        &folder,
        CHECKING,
        name.ok_or(ErrorKind::InvalidInput)?,
    )
}

/// Puts a record where Git finds it again.
pub(super) fn back(common: &Path, aside: &Path) -> io::Result<()> {
    let name = named(aside, CHECKING)?;
    into(aside, &common.join("worktrees"), "", name)?;
    // It only goes if nothing else is in it.
    let _ = fs::remove_dir(common.join(FOLDER));
    Ok(())
}

/// From the first move on, nothing brings the record back.
pub(super) fn finish(common: &Path, aside: &Path) -> io::Result<()> {
    let done = into(aside, &common.join(FOLDER), DONE, named(aside, CHECKING)?)?;
    // What stays now goes with the next look.
    let _ = fs::remove_dir_all(done);
    // Each only goes if nothing else is in it. Git does the same.
    let _ = fs::remove_dir(common.join(FOLDER));
    let _ = fs::remove_dir(common.join("worktrees"));
    Ok(())
}

/// Ends what an earlier removal left when it was stopped.
pub(super) fn settle(common: &Path) {
    let folder = common.join(FOLDER);
    if !real(&folder) {
        return;
    }
    for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if real(&path) && named(&path, DONE).is_ok() {
            let _ = fs::remove_dir_all(&path);
        } else if real(&path) {
            let _ = back(common, &path);
        }
    }
    let _ = fs::remove_dir(folder);
}

pub(super) fn note(common: &Path, record: &Path, row: &Worktree) {
    let name = record.file_name().and_then(OsStr::to_str);
    if let Some(name) = name.filter(|_| !row.head.is_empty()) {
        let path = common.join(FOLDER).join(format!("{WAS}{name}"));
        let _ = fs::remove_file(&path);
        let text = format!("{}\n{}\n", row.head, row.branch);
        let file = axio_files::disk::create(&path);
        let _ = file.and_then(|mut file| file.write_all(text.as_bytes()));
    }
}

/// The branch, or nothing for a worktree on none, and the commit that the
/// record of this name had when Axio removed it.
pub(super) fn was(common: &Path, name: &str) -> Option<(String, String)> {
    let folder = common.join(FOLDER);
    let file = real(&folder).then(|| axio_files::disk::read(&folder.join(format!("{WAS}{name}"))));
    let mut text = String::new();
    let most = BRANCH as u64 + 80;
    file?.ok()?.take(most).read_to_string(&mut text).ok()?;
    let (head, branch) = text.strip_suffix('\n')?.split_once('\n')?;
    let hex = matches!(head.len(), 40 | 64) && head.bytes().all(|b| b.is_ascii_hexdigit());
    hex.then(|| (branch.to_owned(), head.to_owned()))
}

fn named<'a>(path: &'a Path, state: &str) -> io::Result<&'a str> {
    let name = path.file_name().and_then(OsStr::to_str);
    let name = name.and_then(|name| name.strip_prefix(state));
    name.ok_or_else(|| ErrorKind::InvalidInput.into())
}

fn real(folder: &Path) -> bool {
    folder.symlink_metadata().is_ok_and(|meta| meta.is_dir())
}

/// Never replaces anything, so a name that is taken gets a number.
fn into(from: &Path, folder: &Path, state: &str, name: &str) -> io::Result<PathBuf> {
    match fs::create_dir(folder) {
        Err(e) if e.kind() != ErrorKind::AlreadyExists => return Err(e),
        _ if !real(folder) => return Err(ErrorKind::NotADirectory.into()),
        _ => {}
    }
    for n in 1..100 {
        let to = folder.join(match n {
            1 => format!("{state}{name}"),
            n => format!("{state}{name}-{n}"),
        });
        match axio_files::disk::move_new(from, &to) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            moved => return moved.map(|()| to),
        }
    }
    Err(ErrorKind::AlreadyExists.into())
}
