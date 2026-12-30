//! Which folder a repository's records belong to. Whoever writes asks this
//! first, so that a copied or edited link never leads into another one.
use super::git;
#[cfg(windows)]
use super::link::drive;
use super::link::{PATH, backlink, network};
use std::path::{Path, PathBuf};
use std::time::Instant;

pub(super) const NETWORK: &str = "Worktrees on a network share are not supported.";
pub(super) const FOREIGN: &str = "This folder is no longer a worktree of the project.";

/// Whether two paths name the same place as written. On Windows a verbatim
/// prefix, slash direction and ASCII case make no difference.
pub fn same(a: &Path, b: &Path) -> bool {
    #[cfg(windows)]
    if let (Some(a), Some(b)) = (a.to_str().and_then(drive), b.to_str().and_then(drive)) {
        return a.eq_ignore_ascii_case(&b);
    }
    a == b
}

/// Whether `path` is `folder` or inside it, as `same` compares them.
pub fn within(path: &Path, folder: &Path) -> bool {
    key(path).starts_with(key(folder))
}

pub(crate) struct Place {
    pub(crate) top: PathBuf,
    pub(crate) common: PathBuf,
    pub(crate) admin: PathBuf,
}

impl Place {
    pub(super) fn find(folder: &Path, deadline: Instant) -> Result<Option<Place>, &'static str> {
        let args = [
            "rev-parse",
            "--show-toplevel",
            "--git-common-dir",
            "--absolute-git-dir",
        ];
        let run = git(folder, &args, None, 4 * PATH, deadline)?;
        let text = match std::str::from_utf8(&run.out) {
            Ok(text) if run.ok && !run.capped => text,
            _ => return Ok(None),
        };
        let mut paths = text
            .lines()
            .map(|path| folder.join(path).canonicalize().ok());
        let (Some(Some(top)), Some(Some(common)), Some(Some(admin)), None) =
            (paths.next(), paths.next(), paths.next(), paths.next())
        else {
            return Ok(None);
        };
        Ok(Some(Place { top, common, admin }))
    }
    // A copied or edited .git file can point at another worktree's records.
    // Follow those records back to the folder they were made for.
    pub(crate) fn owner(&self) -> Option<PathBuf> {
        let link = if self.admin == self.common {
            self.common.clone()
        } else if self.admin.parent()? == self.common.join("worktrees") {
            let link = String::from_utf8(backlink(&self.admin).ok()?).ok()?;
            if network(&link) {
                return None;
            }
            self.admin.join(link.trim_end_matches(['\r', '\n']))
        } else {
            return None;
        };
        if link.file_name()? != ".git" {
            return None;
        }
        link.parent()?.canonicalize().ok()
    }
}

pub(super) fn owned_storage(
    root: &Path,
    top_only: bool,
    deadline: Instant,
) -> Result<(PathBuf, PathBuf), &'static str> {
    if root.to_str().is_some_and(network) {
        return Err(NETWORK);
    }
    let place = Place::find(root, deadline)?.ok_or(FOREIGN)?;
    if top_only && !same(root, &place.top) {
        return Err("Open the top folder of the working tree to commit.");
    }
    if !place.owner().is_some_and(|owner| same(&owner, &place.top)) {
        return Err(FOREIGN);
    }
    Ok((place.admin, place.common))
}

pub(super) fn key(path: &Path) -> PathBuf {
    #[cfg(windows)]
    if let Some(path) = path.to_str().and_then(drive) {
        return path.to_ascii_lowercase().into();
    }
    path.to_owned()
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn compares_windows_paths_without_prefix_or_case() {
        let plain = Path::new("c:/Work/One");
        assert!(same(Path::new(r"\\?\C:\work\one"), plain));
        assert!(!same(Path::new(r"\\?\UNC\server\work\one"), plain));
    }
}
