//! Which directories must stay off an agent's search path. Starting Git to
//! ask it would itself need a search path we already trust.
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

pub(super) struct Project(Vec<PathBuf>);

impl Project {
    pub(super) fn new(folder: Option<&Path>) -> Self {
        let Some(folder) = folder else {
            return Self(Vec::new());
        };
        let top = folder
            .ancestors()
            .find(|p| p.join(".git").symlink_metadata().is_ok())
            .unwrap_or(folder);
        let mut roots = vec![top.to_owned()];
        if let Some(main) = main_checkout(top) {
            roots.push(main);
        }
        Self(roots)
    }

    pub(super) fn outside(&self, path: &Path) -> bool {
        self.walk(path, &mut 16).is_some()
    }

    // canonicalize alone forgets intermediate links. A link outside can
    // point into a project and then back out, even in a parent directory.
    fn walk(&self, path: &Path, left: &mut u8) -> Option<PathBuf> {
        let mut at = PathBuf::new();
        for part in path.components() {
            at.push(part);
            if !at.is_absolute() {
                continue; // The drive prefix, before its root.
            }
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

fn main_checkout(top: &Path) -> Option<PathBuf> {
    let git = top.join(".git");
    if !git.symlink_metadata().ok()?.is_file() {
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
        .open(git)
        .ok()?
        .take(8193)
        .read_to_string(&mut line)
        .ok()?
        > 8192
    {
        return None;
    }
    // A linked worktree's records are in MAIN/.git/worktrees/NAME.
    let name = line
        .trim_end_matches(['\r', '\n'])
        .strip_prefix("gitdir: ")?;
    if name.starts_with("//") || name.starts_with(r"\\") {
        return None;
    }
    let admin = top.join(name).canonicalize().ok()?;
    let worktrees = admin.parent()?;
    let common = worktrees.parent()?;
    if worktrees.file_name()? != "worktrees" || common.file_name()? != ".git" {
        return None;
    }
    Some(common.parent()?.to_owned())
}
