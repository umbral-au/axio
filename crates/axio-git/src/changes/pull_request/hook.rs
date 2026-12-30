//! The person's own programs that Git runs before a push. They are named in
//! the review, and a push is only good for the ones that were named.
use super::remote::local;
use super::run::{self, Tools};
use super::{QUOTED, Trouble, clean};
use std::path::Path;

const HOOKS: &str = "Git could not say which hooks run before a push.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Hook {
    pub names: Vec<String>,
    print: String,
}

pub(super) fn hook(tools: &Tools, root: &Path) -> Result<Option<Hook>, Trouble> {
    let mut names = Vec::new();
    let mut seen = Vec::new();
    // Only Git knows where a relative core.hooksPath starts, and a path that
    // Axio joined itself would not open on Windows.
    let args = [
        "rev-parse",
        "--path-format=absolute",
        "--git-path",
        "hooks/pre-push",
    ];
    let file = local(tools, root, &args)?.ok_or(HOOKS)?;
    if !Path::new(&file).is_absolute() {
        return Err(HOOKS.into());
    }
    // Windows has a second name for a program.
    let program = format!("{file}{}", std::env::consts::EXE_SUFFIX);
    if let Some(file) = [file, program]
        .iter()
        .find(|f| run::executable(Path::new(f)))
    {
        seen = std::fs::read(file).map_err(|_| HOOKS)?;
        names.push(clean(shown(&root.to_string_lossy(), file), QUOTED));
    }
    let args = ["config", "-z", "--get-regexp", r"^hook\."];
    let settings = local(tools, root, &args)?.unwrap_or_default();
    for entry in settings.split('\0') {
        let Some((key, "pre-push")) = entry.split_once('\n') else {
            continue;
        };
        if let Some(name) = key
            .strip_prefix("hook.")
            .and_then(|key| key.strip_suffix(".event"))
        {
            names.push(clean(name, QUOTED));
        }
    }
    seen.extend(settings.into_bytes());
    Ok((!names.is_empty()).then(|| Hook {
        names,
        print: axio_files::digest::fingerprint(&seen),
    }))
}

// Git writes a Windows path with slashes and without the prefix that the
// folder of a project has there.
fn shown<'a>(root: &str, file: &'a str) -> &'a str {
    let folder = root.strip_prefix(r"\\?\").map(|r| r.replace('\\', "/"));
    file.strip_prefix(folder.as_deref().unwrap_or(root))
        .and_then(|rest| rest.strip_prefix('/'))
        .unwrap_or(file)
}

// These run on every system, since each writes its paths in its own way.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::changes::tests::Repo;

    fn tools(home: &Repo) -> Tools {
        Tools::new(std::env::var_os("PATH").unwrap_or_default(), &home.0)
    }

    fn place(file: &Path) {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, "#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
    }

    #[test]
    fn a_hook_is_found_wherever_the_settings_put_it() {
        let (work, home) = (Repo::new(), Repo::new());
        let tools = tools(&home);
        let names = || hook(&tools, &work.0).unwrap().map(|hook| hook.names);
        assert_eq!(names(), None);
        place(&work.0.join(".git").join("hooks").join("pre-push"));
        assert_eq!(names().unwrap(), [".git/hooks/pre-push"]);

        work.git(&["config", "core.hooksPath", "tide/hooks"]);
        assert_eq!(names(), None, "Git no longer runs the first one");
        place(&work.0.join("tide").join("hooks").join("pre-push"));
        assert_eq!(names().unwrap(), ["tide/hooks/pre-push"]);

        let far = home.0.join("far hooks");
        place(&far.join("pre-push"));
        // As a person writes it, without the prefix that Windows adds.
        let far = far.to_string_lossy().replace(r"\\?\", "");
        work.git(&["config", "core.hooksPath", &far]);
        let found = names().unwrap();
        assert!(found[0].ends_with("far hooks/pre-push"), "{found:?}");
        assert!(!found[0].contains('\\'), "{found:?}");
    }

    #[test]
    fn a_hook_inside_the_project_is_named_from_there() {
        for (root, file, expected) in [
            (
                "/work/tide",
                "/work/tide/.git/hooks/pre-push",
                ".git/hooks/pre-push",
            ),
            (
                "/work/tide",
                "/work/tide-2/pre-push",
                "/work/tide-2/pre-push",
            ),
            (
                r"\\?\C:\work\tide",
                "C:/work/tide/.git/hooks/pre-push",
                ".git/hooks/pre-push",
            ),
            (
                r"\\?\C:\work\tide",
                "D:/hooks/pre-push",
                "D:/hooks/pre-push",
            ),
        ] {
            assert_eq!(shown(root, file), expected);
        }
    }

    #[test]
    fn a_linked_worktree_shares_the_hooks_of_its_repository() {
        let (work, home) = (Repo::new(), Repo::new());
        work.write("story.txt", "one\n");
        work.commit();
        place(&work.0.join(".git").join("hooks").join("pre-push"));
        work.git(&["worktree", "add", "-q", "-b", "tide-fix", "linked"]);
        let root = work.0.join("linked").canonicalize().unwrap();
        let found = hook(&tools(&home), &root).unwrap().unwrap();
        assert!(found.names[0].ends_with(".git/hooks/pre-push"), "{found:?}");
    }

    #[test]
    fn a_hook_in_the_settings_is_named_and_a_change_of_it_shows() {
        let (work, home) = (Repo::new(), Repo::new());
        let tools = tools(&home);
        work.git(&["config", "hook.tide.event", "pre-push"]);
        work.git(&["config", "hook.tide.command", "echo one"]);
        work.git(&["config", "hook.ebb.event", "pre-commit"]);
        let before = hook(&tools, &work.0).unwrap().unwrap();
        assert_eq!(before.names, ["tide"]);
        work.git(&["config", "hook.tide.command", "echo two"]);
        let after = hook(&tools, &work.0).unwrap().unwrap();
        assert_eq!(after.names, ["tide"]);
        assert_ne!(before, after);
    }
}
