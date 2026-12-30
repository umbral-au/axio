//! Which programs of the person a pull request uses, and what those may know.
use super::Tools;

// What the two programs need to find the person's own settings, sign-in and
// network. Anything else, such as a provider's key, stays behind.
const PASSED: [&str; 28] = [
    "HOME",
    "USER",
    "LOGNAME",
    "LANG",
    "TMPDIR",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_STATE_HOME",
    "XDG_CACHE_HOME",
    "XDG_RUNTIME_DIR",
    "DBUS_SESSION_BUS_ADDRESS",
    "GH_CONFIG_DIR",
    "HTTPS_PROXY",
    "HTTP_PROXY",
    "NO_PROXY",
    "https_proxy",
    "http_proxy",
    "no_proxy",
    "USERPROFILE",
    "APPDATA",
    "LOCALAPPDATA",
    "ProgramData",
    "ProgramFiles",
    "SystemRoot",
    "SystemDrive",
    "ComSpec",
    "TEMP",
    "TMP",
];

/// Waits for the login shell to name its folders, so call it on a worker.
pub(super) fn current() -> Tools {
    // Tests and trials bring their own programs and never reach the
    // person's own gh, ssh or settings.
    if cfg!(any(test, feature = "navigation-trial")) {
        let var = |name| std::env::var_os(name).unwrap_or_default();
        return Tools::new(var("AXIO_TRIAL_PROGRAMS"), var("AXIO_DIR"));
    }
    #[cfg(unix)]
    let path = crate::shell::path();
    #[cfg(windows)]
    let path = std::env::var_os("PATH");
    let home = std::env::home_dir().filter(|p| p.is_absolute());
    Tools {
        path: path.unwrap_or_default(),
        home: home.unwrap_or_else(std::env::temp_dir),
        env: PASSED
            .into_iter()
            .filter_map(|name| Some((name, std::env::var_os(name)?)))
            .collect(),
        agent: std::env::var_os("SSH_AUTH_SOCK"),
        settings: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_variable_that_picks_another_repository_or_account_is_passed_on() {
        let own = |name: &&&str| name.starts_with("GH_") || name.starts_with("GIT");
        assert_eq!(
            PASSED.iter().filter(own).collect::<Vec<_>>(),
            [&"GH_CONFIG_DIR"]
        );
    }

    #[test]
    fn a_test_never_gets_the_programs_or_settings_of_whoever_runs_it() {
        let var = |name| std::env::var_os(name).unwrap_or_default();
        let tools = current();
        assert_eq!(tools.path, var("AXIO_TRIAL_PROGRAMS"));
        assert_eq!(tools.env, [("HOME", var("AXIO_DIR"))]);
        assert!(tools.agent.is_none() && !tools.settings);
    }
}
