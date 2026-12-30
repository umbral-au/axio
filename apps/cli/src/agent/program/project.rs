//! Which directories must stay off an agent's search path. Starting Git to
//! ask it would itself need a search path we already trust.
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use super::Missing;

pub(super) struct Project(Vec<Folder>);

struct Folder {
    path: PathBuf,
    id: Option<Id>,
}

impl Folder {
    fn new(path: &Path) -> Self {
        Self {
            path: path.to_owned(),
            id: id(path),
        }
    }

    fn is(&self, other: &Self) -> bool {
        self.path == other.path || self.id.is_some() && self.id == other.id
    }
}

/// A file outside the project, and where all its links lead.
#[derive(Debug)]
pub(super) struct File {
    pub path: PathBuf,
    pub end: PathBuf,
    id: Option<Id>,
}

/// One folder can have several names that `canonicalize` keeps apart, such
/// as the ones below `/System/Volumes/Data` on macOS and other capitals on a
/// mounted disk that ignores case.
#[cfg(unix)]
type Id = (u64, u64);
#[cfg(not(unix))]
type Id = std::ffi::OsString;

#[cfg(unix)]
fn id(path: &Path) -> Option<Id> {
    use std::os::unix::fs::MetadataExt;
    let metadata = path.metadata().ok()?;
    Some((metadata.dev(), metadata.ino()))
}

#[cfg(not(unix))]
fn id(path: &Path) -> Option<Id> {
    Some(path.as_os_str().to_ascii_lowercase())
}

impl Project {
    pub(super) fn new(folder: &Path) -> Self {
        let home = std::env::home_dir().and_then(|home| home.canonicalize().ok());
        let homes = home.iter().flat_map(|home| home.ancestors());
        let homes: Vec<_> = homes.map(Folder::new).collect();
        // Opening home itself still leaves the person's own bin available.
        if homes
            .first()
            .is_some_and(|home| home.is(&Folder::new(folder)))
        {
            return Self(Vec::new());
        }
        // A checkout that holds home would take the person's own programs along.
        let holds_home = |top: &Path| {
            let top = Folder::new(top);
            homes.iter().any(|it| it.is(&top))
        };
        let mut roots = vec![folder.to_owned()];
        for top in folder.ancestors() {
            if top != folder && holds_home(top) {
                break;
            }
            let git = top.join(".git");
            if git.symlink_metadata().is_err() {
                continue;
            }
            if top != folder {
                roots.push(top.to_owned());
            }
            let Some(common) = common_directory(&git) else {
                continue;
            };
            // A list can be old or name any folder, so each has to agree.
            let leads_back = |checkout: &Path| {
                common_directory(&checkout.join(".git")).and_then(|it| id(&it)) == id(&common)
            };
            let found = checkouts(&common).into_iter();
            roots.extend(found.filter(|it| !holds_home(it) && leads_back(it)));
        }
        Self(roots.iter().map(|root| Folder::new(root)).collect())
    }

    fn holds(&self, at: &Path) -> bool {
        let id = id(at);
        let mut folders = self.0.iter();
        folders.any(|folder| at.starts_with(&folder.path) || id.is_some() && folder.id == id)
    }

    /// That the project has no part in `path`, not even by a link on the way.
    /// A launcher of Scoop leads to the program that the file beside it names.
    pub(super) fn check(&self, path: &Path) -> Result<File, Missing> {
        let end = self.walk(path, &mut 16)?;
        let names = path.with_extension("shim");
        if names.symlink_metadata().is_ok() {
            let text = read(&self.walk(&names, &mut 16)?, 1 << 16);
            let program = text.and_then(|text| shimmed(&text));
            self.walk(&program.ok_or(Missing::Unread)?, &mut 16)?;
        }
        Ok(File {
            path: path.to_owned(),
            id: id(&end),
            end,
        })
    }

    /// Whether `file` still is the one that was checked.
    pub(super) fn still(&self, file: &File) -> bool {
        let now = self.check(&file.path);
        now.is_ok_and(|now| now.end == file.end && now.id == file.id)
    }

    // canonicalize alone forgets intermediate links. A link outside can
    // point into a project and then back out, even in a parent directory.
    fn walk(&self, path: &Path, left: &mut u8) -> Result<PathBuf, Missing> {
        let unread = |_| Missing::Unread;
        // Keep the root and drive together, including for a verbatim
        // Windows path reached through a relative link.
        let root = path.ancestors().last().filter(|root| root.is_absolute());
        let root = root.ok_or(Missing::Unread)?;
        // A drive letter can stand for a folder, and has two spellings.
        let mut at = root.canonicalize().map_err(unread)?;
        if self.holds(&at) {
            return Err(Missing::InsideProject);
        }
        for part in path.components().skip(root.components().count()) {
            at.push(part);
            let metadata = at.symlink_metadata().map_err(unread)?;
            #[cfg(windows)]
            let link = {
                use std::os::windows::fs::MetadataExt;
                // A directory junction is also a reparse point.
                metadata.file_attributes() & 0x400 != 0
            };
            #[cfg(not(windows))]
            let link = metadata.is_symlink();
            if link {
                *left = left.checked_sub(1).ok_or(Missing::Unread)?;
                let target = at.read_link().map_err(unread)?;
                at.pop();
                at = self.walk(&at.join(target), left)?;
            } else {
                at = at.canonicalize().map_err(unread)?;
            }
            if self.holds(&at) {
                return Err(Missing::InsideProject);
            }
        }
        Ok(at)
    }
}

/// The one program that a `.shim` file of Scoop names.
fn shimmed(text: &str) -> Option<PathBuf> {
    let mut paths = text.lines().filter_map(|line| {
        let (name, value) = line.split_once('=')?;
        name.trim().eq_ignore_ascii_case("path").then_some(value)
    });
    let path = paths.next().filter(|_| paths.next().is_none())?.trim();
    let bare = path.strip_prefix('"').and_then(|it| it.strip_suffix('"'));
    Some(bare.unwrap_or(path).into())
}

/// The path that a small file of Git holds, seen from the folder `from`.
fn read_path(file_path: &Path, prefix: &str, from: &Path) -> Option<PathBuf> {
    let line = read(file_path, 8192)?;
    local(
        line.trim_end_matches(['\r', '\n']).strip_prefix(prefix)?,
        from,
    )
}

fn read(file_path: &Path, most: u64) -> Option<String> {
    if !file_path.symlink_metadata().ok()?.is_file() {
        return None;
    }
    let mut file = fs::File::options();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        file.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let mut text = String::new();
    let file = file.read(true).open(file_path).ok()?;
    let length = file.take(most + 1).read_to_string(&mut text).ok()?;
    (length as u64 <= most).then_some(text)
}

/// A name that the project supplies, unless it would lead over the network.
fn local(name: &str, from: &Path) -> Option<PathBuf> {
    // Windows takes either slash in either place.
    let slashes = name.bytes().take_while(|it| matches!(it, b'/' | b'\\'));
    if slashes.count() > 1 {
        return None;
    }
    Some(from.join(name))
}

/// The folder that all checkouts of a repository share, for the `.git` of one
/// of them. That is a folder or a file which names one, or a link to either.
fn common_directory(git: &Path) -> Option<PathBuf> {
    let checkout = git.parent()?;
    let mut git = git.to_owned();
    let mut left = 16_u8;
    while let Ok(target) = git.read_link() {
        left = left.checked_sub(1)?;
        git = local(target.to_str()?, git.parent()?)?;
    }
    let own = if git.is_dir() {
        git
    } else {
        read_path(&git, "gitdir: ", checkout)?
    };
    let own = own.canonicalize().ok()?;
    if let Some(common) = read_path(&own.join("commondir"), "", &own) {
        return common.canonicalize().ok();
    }
    // Only the entry of a linked worktree names the checkout it is for.
    if own.join("gitdir").is_file() {
        return Some(own.parent()?.parent()?.to_owned());
    }
    Some(own)
}

/// Where the main and the linked checkouts of a repository should be.
fn checkouts(common: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    if common.file_name().is_some_and(|name| name == ".git") {
        found.extend(common.parent().map(Path::to_owned));
    }
    // A submodule keeps its Git folder apart and names its checkout here.
    for config in ["config", "config.worktree"] {
        let named = read(&common.join(config), 1 << 20).and_then(|text| worktree(&text));
        let folder = named.and_then(|it| local(&it, common)?.canonicalize().ok());
        found.extend(folder);
    }
    let worktrees = common.join("worktrees");
    if worktrees.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        let entries = fs::read_dir(worktrees).into_iter().flatten().flatten();
        for entry in entries.filter(|it| it.file_type().is_ok_and(|kind| kind.is_dir())) {
            let marker = read_path(&entry.path().join("gitdir"), "", &entry.path());
            let marker = marker.filter(|it| it.file_name().is_some_and(|name| name == ".git"));
            found.extend(marker.and_then(|it| it.parent()?.canonicalize().ok()));
        }
    }
    found
}

/// The value of `core.worktree` in the text of a Git configuration.
fn worktree(config: &str) -> Option<String> {
    let mut core = false;
    let mut found = None;
    for line in config.lines().map(str::trim) {
        if let Some(section) = line.strip_prefix('[') {
            core = section
                .split(']')
                .next()
                .is_some_and(|it| it.trim().eq_ignore_ascii_case("core"));
        } else if core
            && let Some((name, value)) = line.split_once('=')
            && name.trim().eq_ignore_ascii_case("worktree")
        {
            found = Some(value.trim());
        }
    }
    let (mut quoted, mut value) = (false, String::new());
    let mut left = found?.chars();
    while let Some(next) = left.next() {
        match next {
            '"' => quoted = !quoted,
            '\\' => value.extend(left.next()),
            '#' | ';' if !quoted => {
                value.truncate(value.trim_end().len());
                break;
            }
            next => value.push(next),
        }
    }
    Some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_spelling_of_a_network_path_is_followed() {
        let from = Path::new("work");
        for name in [
            r"\\host\share",
            "//host/share",
            r"/\host\share",
            r"\/host/share",
        ] {
            assert_eq!(local(name, from), None, "{name}");
        }
        assert_eq!(local("../store", from), Some(from.join("../store")));
        assert_eq!(local("/store", from), Some(PathBuf::from("/store")));
    }
}
