//! A made-up project for tests.
use axio_git::run::git_command;
use std::fs;
use std::path::{Path, PathBuf};

pub struct Fixture(pub PathBuf);
pub fn fixture() -> Fixture {
    Fixture::new()
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Fixture {
    pub(crate) fn empty() -> Fixture {
        static ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "axio-task-worktree-{}-{}",
            std::process::id(),
            ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        let f = Fixture(path.canonicalize().unwrap());
        fs::create_dir_all(f.main()).unwrap();
        f.git(&["init", "-q", "-b", "main"]);
        f
    }
    pub(crate) fn new() -> Fixture {
        let f = Fixture::empty();
        f.write("a file.txt", "one\n");
        f.write("folder/b.txt", "two\n");
        f.commit();
        f
    }
    pub fn main(&self) -> PathBuf {
        self.0.join("two words").join("main")
    }
    pub fn beside(&self, name: &str) -> PathBuf {
        self.main().with_file_name(name)
    }
    pub(crate) fn write(&self, name: &str, text: &str) {
        let path = self.main().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    pub(crate) fn at(&self, folder: &Path, args: &[&str]) -> String {
        let out = git_command()
            .current_dir(folder)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            // Detached maintenance after a fixture commit can race the
            // byte-for-byte snapshots of the entire repository.
            .args(["-c", "maintenance.auto=false"])
            .args(["-c", "user.name=Test", "-c", "commit.gpgsign=false"])
            .args(["-c", "user.email=test@example.invalid"])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
        String::from_utf8(out.stdout).unwrap().trim_end().to_owned()
    }
    pub(crate) fn git(&self, args: &[&str]) -> String {
        self.at(&self.main(), args)
    }
    pub(crate) fn commit(&self) {
        self.git(&["add", "."]);
        self.git(&["commit", "-q", "--allow-empty", "-m", "fixture"]);
    }
    // Every file in the fixture, with its content.
    pub fn files(&self) -> Vec<(PathBuf, Vec<u8>)> {
        let (mut found, mut folders) = (Vec::new(), vec![self.0.clone()]);
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(&folder).unwrap() {
                let path = entry.unwrap().path();
                if path.symlink_metadata().unwrap().is_dir() {
                    found.push((path.clone(), Vec::new()));
                    folders.push(path);
                } else {
                    let data = fs::read(&path).unwrap_or_default();
                    found.push((path, data));
                }
            }
        }
        found.sort();
        found
    }
}
