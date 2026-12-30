//! Whether Git still knows a folder that was a worktree, read from the files
//! that link both.
use axio_files::identity::identity;
use std::io::{ErrorKind, Read};
use std::path::{Component, Path, PathBuf};

pub const LOST: &str = "Git no longer knows this folder as a worktree. All its files are here. Choose Get this worktree back… in Commands to see how.";

pub const PATH: usize = 4096;

/// Where the folder looks for its record.
pub struct Link {
    pub common: PathBuf,
    pub name: String,
    /// Another worktree got a record of the same name meanwhile.
    pub taken: Option<PathBuf>,
}

pub fn lost(folder: &Path) -> bool {
    link(folder).is_some()
}

/// `None` for every folder whose record is there, and for one that is no
/// worktree. One that was only moved still has its record.
pub fn link(folder: &Path) -> Option<Link> {
    let file = axio_files::disk::read(&folder.join(".git")).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut text = String::new();
    let most = PATH as u64 + 16;
    file.take(most).read_to_string(&mut text).ok()?;
    let to = text.strip_prefix("gitdir: ")?;
    let to = to.trim_end_matches(['\r', '\n']);
    if network(to) {
        return None;
    }
    let record = plain(&folder.join(to));
    let all = record.parent()?;
    if all.file_name()? != "worktrees" {
        return None;
    }
    let taken = if absent(&record) {
        None
    } else {
        let other = made_for(&record).filter(|other| !absent(other))?;
        if identity(&other) == identity(folder) {
            return None;
        }
        Some(other)
    };
    Some(Link {
        common: all.parent()?.to_owned(),
        name: record.file_name()?.to_str()?.to_owned(),
        taken,
    })
}

/// The folder of a record as it is written there, whether it exists or not.
pub fn made_for(admin: &Path) -> Option<PathBuf> {
    let link = String::from_utf8(backlink(admin).ok()?).ok()?;
    // It can be relative to the record.
    let link = admin.join(link.trim_end_matches(['\r', '\n']));
    if link.file_name()? != ".git" {
        return None;
    }
    Some(plain(link.parent()?))
}

/// The path without `..`, for one that may lead nowhere.
pub fn plain(path: &Path) -> PathBuf {
    let mut plain = PathBuf::new();
    for part in path.components() {
        if part == Component::ParentDir {
            plain.pop();
        } else {
            plain.push(part);
        }
    }
    plain
}

/// Whether nothing is there. What cannot be ruled out counts as present.
pub fn absent(path: &Path) -> bool {
    path.symlink_metadata()
        .is_err_and(|e| matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory))
}

pub fn backlink(admin: &Path) -> std::io::Result<Vec<u8>> {
    let mut link = Vec::new();
    axio_files::disk::read(&admin.join("gitdir"))?
        .take(PATH as u64 + 16)
        .read_to_end(&mut link)?;
    Ok(link)
}

// The plain form of a Windows drive path, with or without a verbatim prefix.
pub fn drive(path: &str) -> Option<String> {
    let path = path.replace('/', r"\");
    let path = path.strip_prefix(r"\\?\").unwrap_or(&path);
    matches!(path.as_bytes(), [letter, b':', b'\\', ..] if letter.is_ascii_alphabetic())
        .then(|| path.to_owned())
}

pub fn network(path: &str) -> bool {
    let slashed = path.replace('\\', "/");
    // Windows opens a share by its device name as well.
    (slashed.starts_with("//") || slashed.starts_with("/??/")) && drive(path).is_none()
}
