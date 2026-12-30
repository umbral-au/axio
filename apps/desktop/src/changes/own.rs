//! What Git may use of the person's own when it writes: their settings, the
//! folders those lie in and where their hooks find programs.
use super::write::Own;

pub(super) fn own() -> Own {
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
            let absolute = |v: &std::ffi::OsString| std::path::Path::new(v).is_absolute();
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
        if let Some(root) = std::env::var_os("AXIO_TEST_STAGE_ROOT") {
            let home = std::path::Path::new(&root).join("home");
            return Own {
                folders: vec![
                    ("XDG_CONFIG_HOME", home.join(".config").into()),
                    ("HOME", home.into()),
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

    fn prepare(root: &Path, path: &str, action: Action) -> Result<Plan, String> {
        stage::prepare(root, path, action, crate::drafts::data_root().as_deref())
    }
    fn apply(plan: &Plan) -> Result<(), String> {
        stage::apply(plan, crate::drafts::data_root().as_deref(), &own())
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
        let repo = Repo::new();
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
