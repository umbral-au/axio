//! The Git that the tests start on Windows. Axio starts `Git/cmd/git.exe`,
//! which only starts the real program and takes a third of the time. The tests
//! start Git thousands of times, so they ask it once where the real one is.
use super::git_command;
use std::cell::Cell;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

thread_local!(static KEPT: Cell<bool> = const { Cell::new(false) });
static REAL: OnceLock<Option<PathBuf>> = OnceLock::new();

pub(super) struct Kept(());
impl Kept {
    fn new() -> Kept {
        KEPT.set(true);
        Kept(())
    }
}
impl Drop for Kept {
    fn drop(&mut self) {
        KEPT.set(false);
    }
}

/// Two tests hold this to use Git exactly as Axio does for a person, through
/// its starter and with almost no environment. One reads, stages and commits a
/// change, the other commits with a hook. Without them only the window trials
/// would notice that this no longer works.
pub(super) fn keep() -> Kept {
    let real = REAL.get_or_init(find);
    let kept = Kept::new();
    if let Some(real) = real {
        let used = git_command();
        let same = fs::read(used.get_program()).unwrap() == fs::read(real).unwrap();
        assert!(!same, "{used:?} is not Git's starter");
    }
    kept
}

pub(super) fn replace(starter: PathBuf) -> PathBuf {
    if KEPT.get() {
        return starter;
    }
    REAL.get_or_init(find).clone().unwrap_or(starter)
}

fn find() -> Option<PathBuf> {
    let _kept = Kept::new();
    let said = git_command().arg("--exec-path").output().ok();
    let helpers = said
        .filter(|said| said.status.success())
        .and_then(|said| String::from_utf8(said.stdout).ok())
        .unwrap_or_default();
    let top = Path::new(helpers.trim_end()).ancestors().nth(2);
    let real = top
        .map(|top| top.join("bin/git.exe"))
        .filter(|path| path.is_absolute() && path.is_file());
    // The test runner hides what a passing test prints, but not this. GitHub
    // shows the warning on the page of the run.
    let mut out = std::io::stderr();
    let _ = match &real {
        Some(path) => writeln!(out, "The Git tests start {}", path.display()),
        None => writeln!(
            out,
            "::warning::Git's real program was not found, so the Git tests are slow"
        ),
    };
    real
}
