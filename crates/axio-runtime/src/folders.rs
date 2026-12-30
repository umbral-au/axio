//! One turn at a time changes a folder.
//!
//! Each turn that Axio Desktop starts, of Axio's own agent or of another,
//! takes a lock on the folder it works in before it sends anything. One
//! that may change files holds it alone, and so does every turn of another
//! agent, which only promises not to. Axio's own turns that cannot change
//! any share it. The command line in a terminal does not take it.
//!
//! The locks are files in `folders` in the data folder, each named by the
//! digest of a folder's real path, so every way to a folder finds the same
//! one. They stay, since removing a lock that someone waits for would let
//! two hold it. The system lets go of a lock however its process ends.

use std::fs::{self, File};
use std::io;
use std::path::Path;
use std::sync::OnceLock;

use crate::files::digest;
use crate::session::storage::{self, Access};

const FOLDERS: &str = "folders";

/// The lock this process keeps for good.
static KEPT: OnceLock<File> = OnceLock::new();

/// A lock on a folder. Dropping it lets others in.
pub struct Lock(File);

/// Locks `folder`, or returns `None` when another turn has it. A turn that
/// may change files there takes it `alone`.
pub fn lock(data: &Path, folder: &Path, alone: bool) -> io::Result<Option<Lock>> {
    storage::private_if_present(data)?;
    let folders = data.join(FOLDERS);
    storage::directory(&folders, true)?;
    storage::private(&folders, &fs::symlink_metadata(&folders)?)?;
    let real = fs::canonicalize(folder)?;
    let name = digest(real.as_os_str().as_encoded_bytes()).to_string();
    let file = storage::open(&folders.join(name), Access::Lock)?;
    let held = storage::hold(|| match alone {
        true => file.try_lock(),
        false => file.try_lock_shared(),
    })?;
    Ok(held.then_some(Lock(file)))
}

impl Lock {
    /// Keeps the folder locked until this process and all the commands it
    /// started have ended, however that comes about. The [watcher] of the
    /// commands shares the lock, so it outlasts a crash of this process.
    ///
    /// [watcher]: crate::process
    pub fn keep(self) {
        // One process works in one folder.
        let _ = KEPT.set(self.0);
    }
}

/// The lock that a watcher started now has to share.
#[cfg(unix)]
pub(crate) fn kept() -> Option<&'static File> {
    KEPT.get()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Scratch {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("axio-folders-{}-{number}", std::process::id()));
            fs::create_dir_all(path.join("Work/inner")).unwrap();
            Scratch(path)
        }

        fn lock(&self, folder: &str, alone: bool) -> Option<Lock> {
            lock(&self.0.join("data"), &self.0.join(folder), alone).unwrap()
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_turn_that_may_change_files_has_the_folder_alone() {
        let scratch = Scratch::new();
        let first = scratch.lock("Work", true).unwrap();
        assert!(scratch.lock("Work", true).is_none());
        assert!(scratch.lock("Work", false).is_none());
        assert!(scratch.lock("Work/inner", true).is_some());
        drop(first);
        assert!(scratch.lock("Work", true).is_some());
    }

    #[test]
    fn turns_that_change_nothing_share_a_folder() {
        let scratch = Scratch::new();
        let first = scratch.lock("Work", false).unwrap();
        let second = scratch.lock("Work", false).unwrap();
        assert!(scratch.lock("Work", true).is_none());
        drop((first, second));
        assert!(scratch.lock("Work", true).is_some());
    }

    #[test]
    fn every_way_to_a_folder_finds_the_same_lock() {
        let scratch = Scratch::new();
        let _held = scratch.lock("Work", true).unwrap();
        let mut ways = vec!["Work/inner/.."];
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(scratch.0.join("Work"), scratch.0.join("alias")).unwrap();
            ways.push("alias");
        }
        if scratch.0.join("wORK").exists() {
            ways.push("wORK");
        }
        for way in ways {
            assert!(scratch.lock(way, true).is_none(), "{way}");
        }
        assert_eq!(
            fs::read_dir(scratch.0.join("data/folders"))
                .unwrap()
                .count(),
            1
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_lock_in_a_folder_that_others_can_change_is_refused() {
        use std::os::unix::fs::PermissionsExt;
        let scratch = Scratch::new();
        drop(scratch.lock("Work", true));
        let folders = scratch.0.join("data/folders");
        fs::set_permissions(&folders, fs::Permissions::from_mode(0o777)).unwrap();
        assert!(lock(&scratch.0.join("data"), &scratch.0.join("Work"), true).is_err());
    }
}
