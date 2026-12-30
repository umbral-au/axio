//! Which directories must stay off an agent's search path. Starting Git to
//! ask it would itself need a search path we already trust.
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

pub(super) struct Project(Vec<PathBuf>);

impl Project {
    pub(super) fn new(folder: &Path) -> Self {
        let home = std::env::home_dir().and_then(|home| home.canonicalize().ok());
        // Opening home itself still leaves the person's own bin available.
        if home.as_deref() == Some(folder) {
            return Self(Vec::new());
        }
        let mut roots = vec![folder.to_owned()];
        let holds_home = |root: &Path| home.as_ref().is_some_and(|home| home.starts_with(root));
        for top in folder.ancestors() {
            if top != folder && holds_home(top) {
                break;
            }
            let git = top.join(".git");
            let Ok(marker) = git.symlink_metadata() else {
                continue;
            };
            if top != folder {
                roots.push(top.to_owned());
            }
            if marker.is_dir() {
                linked_checkouts(&git, &mut roots);
            } else if marker.is_file()
                && let Some(common) = common_directory(&git)
            {
                linked_checkouts(&common, &mut roots);
                if common.file_name().is_some_and(|name| name == ".git")
                    && let Some(main) = common.parent()
                    && !holds_home(main)
                {
                    roots.push(main.to_owned());
                }
            }
        }
        Self(roots)
    }

    pub(super) fn outside(&self, path: &Path) -> bool {
        self.walk(path, &mut 16).is_some()
    }

    // canonicalize alone forgets intermediate links. A link outside can
    // point into a project and then back out, even in a parent directory.
    fn walk(&self, path: &Path, left: &mut u8) -> Option<PathBuf> {
        // Keep the root and drive together, including for a verbatim
        // Windows path reached through a relative link.
        let root = path.ancestors().last()?;
        let mut at = root.to_owned();
        if !root.is_absolute() || self.0.iter().any(|p| p == root) {
            return None;
        }
        for part in path.strip_prefix(root).ok()?.components() {
            at.push(part);
            let metadata = at.symlink_metadata().ok()?;
            #[cfg(windows)]
            let link = {
                use std::os::windows::fs::MetadataExt;
                // A directory junction is also a reparse point.
                metadata.file_attributes() & 0x400 != 0
            };
            #[cfg(not(windows))]
            let link = metadata.is_symlink();
            if link {
                *left = left.checked_sub(1)?;
                let target = at.read_link().ok()?;
                at.pop();
                at = self.walk(&at.join(target), left)?;
            } else {
                at = at.canonicalize().ok()?;
            }
            if self.0.iter().any(|root| {
                at.starts_with(root)
                    || cfg!(windows) && at.as_os_str().eq_ignore_ascii_case(root.as_os_str())
            }) {
                return None;
            }
        }
        Some(at)
    }
}

fn read_path(file_path: &Path, prefix: &str) -> Option<PathBuf> {
    if !file_path.symlink_metadata().ok()?.is_file() {
        return None;
    }
    let mut file = fs::File::options();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        file.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let mut line = String::new();
    if file
        .read(true)
        .open(file_path)
        .ok()?
        .take(8193)
        .read_to_string(&mut line)
        .ok()?
        > 8192
    {
        return None;
    }
    let name = line.trim_end_matches(['\r', '\n']).strip_prefix(prefix)?;
    if name.starts_with("//") || name.starts_with(r"\\") {
        return None;
    }
    Some(file_path.parent()?.join(name))
}

// A linked worktree points to COMMON/worktrees/NAME. A checkout
// with a separate Git directory points straight to COMMON.
fn common_directory(git: &Path) -> Option<PathBuf> {
    let admin = read_path(git, "gitdir: ")?.canonicalize().ok()?;
    if let Some(parent) = admin.parent()
        && parent.file_name().is_some_and(|name| name == "worktrees")
    {
        return Some(parent.parent()?.to_owned());
    }
    Some(admin)
}

fn linked_checkouts(git: &Path, roots: &mut Vec<PathBuf>) {
    let worktrees = git.join("worktrees");
    if !worktrees.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return;
    }
    let Ok(entries) = fs::read_dir(worktrees) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.file_type().is_ok_and(|kind| kind.is_dir())
            && let Some(marker) = read_path(&entry.path().join("gitdir"), "")
            && marker.file_name().is_some_and(|name| name == ".git")
            && let Some(folder) = marker.parent().and_then(|p| p.canonicalize().ok())
        {
            roots.push(folder);
        }
    }
}
