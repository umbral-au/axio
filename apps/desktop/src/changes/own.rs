//! What Git may use of the person's own when it writes: their settings, the
//! folders those lie in and where their hooks find programs.
use super::write::Own;
use std::path::Path;

/// For one command in the folder `root`.
pub(super) fn own(root: &Path) -> Own {
    // Only a test asks which folder it is.
    #[cfg(not(test))]
    let _ = root;
    #[cfg(not(any(test, feature = "navigation-trial")))]
    {
        let mut folders = Vec::new();
        for key in [
            "HOME",
            "USERPROFILE",
            "XDG_CONFIG_HOME",
            "APPDATA",
            "LOCALAPPDATA",
            "TMPDIR",
            "TMP",
            "TEMP",
        ] {
            let absolute = |v: &std::ffi::OsString| Path::new(v).is_absolute();
            if let Some(value) = std::env::var_os(key).filter(absolute) {
                folders.push((key, value));
            }
        }
        #[cfg(unix)]
        let path = crate::shell::path();
        #[cfg(windows)]
        let path = std::env::var_os("PATH");
        Own {
            settings: true,
            folders,
            path,
        }
    }
    // Tests and trials never use the name, keys or hooks of whoever runs them.
    #[cfg(any(test, feature = "navigation-trial"))]
    {
        #[cfg(test)]
        if std::env::var_os("AXIO_TEST_STAGE_ROOT").as_deref() == Some(root.as_os_str()) {
            return Own {
                folders: vec![
                    ("HOME", root.join("home").into()),
                    ("XDG_CONFIG_HOME", root.join("home/.config").into()),
                ],
                ..Own::default()
            };
        }
        Own::default()
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::own;
    use crate::changes::repo::Repo;
    use crate::changes::stage::{self, Action, Action::Stage, Plan};
    use std::path::Path;

    // As in the tests of staging: no template, and pinned what settings of the
    // person who runs this could change.
    fn pinned() -> Repo {
        let repo = Repo::new();
        std::fs::remove_dir_all(repo.0.join(".git")).unwrap();
        repo.git(&["init", "-q", "--template=", "-b", "main"]);
        for (key, value) in [
            ("core.autocrlf", "false"),
            ("core.fsmonitor", "false"),
            ("core.hooksPath", "hooks"),
        ] {
            repo.git(&["config", key, value]);
        }
        repo
    }
    fn prepare(root: &Path, path: &str, action: Action) -> Result<Plan, String> {
        stage::prepare(root, path, action, &crate::drafts::data_root)
    }
    fn apply(plan: &Plan) -> Result<(), String> {
        stage::apply(plan, &crate::drafts::data_root, &own)
    }

    #[test]
    fn respects_a_personal_ignore_file_and_the_axio_data_folder() {
        const FIXTURE: &str = "AXIO_TEST_STAGE_ROOT";
        if let Some(root) = std::env::var_os(FIXTURE) {
            let plan = prepare(Path::new(&root), "personal.txt", Stage).unwrap();
            assert!(apply(&plan).unwrap_err().contains("ignore"));
            let history = prepare(Path::new(&root), "state/history.txt", Stage);
            assert!(history.unwrap_err().contains("secrets"));
            return;
        }
        let repo = pinned();
        repo.write("personal.txt", "one\n");
        repo.write("state/history.txt", "one\n");
        repo.write("home/.config/git/ignore", "personal.txt\n");
        let home = repo.0.join("home");
        let done = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "respects_a_personal_ignore_file_and_the_axio_data_folder",
                "--test-threads=1",
            ])
            .env(FIXTURE, &repo.0)
            .env("AXIO_DIR", repo.0.join("state"))
            .env("HOME", &home)
            .env("XDG_CONFIG_HOME", home.join(".config"))
            .output()
            .unwrap();
        assert!(done.status.success(), "{done:?}");
        assert!(String::from_utf8_lossy(&done.stdout).contains("1 passed"));
        assert_eq!(repo.git(&["ls-files"]), "");
    }
}
