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
