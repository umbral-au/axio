//! Made-up repositories for tests.
use super::{Change, Snapshot, git_command};
use std::fs;
use std::path::PathBuf;

pub struct Repo(pub PathBuf);

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Repo {
    pub fn new() -> Repo {
        static ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "axio-changes-{}-{}",
            std::process::id(),
            ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        let repo = Repo(path.canonicalize().unwrap());
        repo.git(&["init", "-q", "-b", "main"]);
        repo
    }
    pub fn git(&self, args: &[&str]) -> String {
        let out = git_command()
            .current_dir(&self.0)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
            ])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    }
    pub fn write(&self, name: &str, text: &str) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    pub fn commit(&self) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", "fixture"]);
    }
}

pub fn find<'a>(snap: &'a Snapshot, path: &str) -> &'a Change {
    snap.files.iter().find(|c| c.path == path).unwrap()
}

pub fn paths(snap: &Snapshot) -> Vec<&str> {
    snap.files.iter().map(|c| c.path.as_str()).collect()
}
