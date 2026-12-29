//! Which open projects are worktrees of one repository. A linked worktree
//! stays a project of its own, with its own files, chats and terminals. This
//! only says which of them a person sees as one, and it is never saved.
use crate::changes::worktrees::{BRANCH, PATH, Place, network, same};
use crate::project::Project;
use std::io::Read;
use std::path::{Path, PathBuf};

/// What Git's records say about a folder that is a linked worktree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Linked {
    // Only compared with folders that are open already. The records could
    // name any folder, so nothing is opened because of them.
    main: PathBuf,
    /// The branch, or the folder where there is none.
    pub name: String,
}

impl Linked {
    /// Reads the records without starting Git. Anything unusual about them
    /// leaves the folder a project of its own.
    pub fn read(root: &Path) -> Option<Linked> {
        if root.to_str().is_none_or(network) {
            return None;
        }
        let place = Place {
            top: root.to_owned(),
            admin: named(root, &line(&root.join(".git"))?, "gitdir: ")?,
            common: PathBuf::new(),
        };
        let place = Place {
            common: named(&place.admin, &line(&place.admin.join("commondir"))?, "")?,
            ..place
        };
        if place.admin == place.common || !same(&place.owner()?, root) {
            return None;
        }
        let folder = root.file_name()?.to_string_lossy();
        let head = line(&place.admin.join("HEAD"));
        let name = match head.as_deref().map(|head| head.strip_prefix("ref: ")) {
            Some(Some(head)) => head
                .strip_prefix("refs/heads/")
                .filter(|branch| branch.len() <= BRANCH && *branch != ".invalid")
                .map_or(folder.clone().into(), str::to_owned),
            Some(None) => format!("{folder} (detached)"),
            None => folder.into(),
        };
        let main = place.common.file_name()? == ".git";
        Some(Linked {
            main: place.common.parent().filter(|_| main)?.to_owned(),
            name,
        })
    }
}

fn line(path: &Path) -> Option<String> {
    let mut text = String::new();
    let file = crate::disk::read(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let limit = PATH as u64 + 16;
    file.take(limit + 1).read_to_string(&mut text).ok()?;
    let text = text.trim_end_matches(['\r', '\n']);
    (text.len() as u64 <= limit && crate::agent::review_text::visible(text, false))
        .then(|| text.to_owned())
}

fn named(from: &Path, line: &str, prefix: &str) -> Option<PathBuf> {
    let path = line.strip_prefix(prefix).filter(|path| !network(path))?;
    from.join(path).canonicalize().ok()
}

fn open(p: &Project) -> bool {
    !p.root.as_os_str().is_empty()
}

/// The project whose heading this one is under: the open main folder of a
/// linked worktree, or the project itself.
pub fn home(projects: &[Project], index: usize) -> usize {
    let Some(linked) = &projects[index].linked else {
        return index;
    };
    projects
        .iter()
        .position(|p| open(p) && p.linked.is_none() && same(&p.root, &linked.main))
        .unwrap_or(index)
}

/// The projects under one heading, the main folder first.
pub fn members(projects: &[Project], home: usize) -> Vec<usize> {
    let linked = (0..projects.len()).filter(|&i| i != home && self::home(projects, i) == home);
    std::iter::once(home).chain(linked).collect()
}

/// The branch of a worktree that is listed under its main folder.
pub fn branch(projects: &[Project], index: usize) -> Option<&str> {
    let linked = projects[index].linked.as_ref()?;
    (home(projects, index) != index).then_some(linked.name.as_str())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::project::fixture;
    use std::fs;

    pub(crate) fn linked(main: &str, name: &str) -> Linked {
        let (main, name) = (main.into(), name.into());
        Linked { main, name }
    }

    /// Records like the ones Git writes for a linked worktree.
    pub(crate) fn link(main: &Path, folder: &Path, branch: &str) {
        let admin = main.join(".git/worktrees").join(branch);
        fs::create_dir_all(&admin).unwrap();
        fs::write(admin.join("commondir"), "../..\n").unwrap();
        fs::write(admin.join("HEAD"), format!("ref: refs/heads/{branch}\n")).unwrap();
        let link = folder.join(".git");
        fs::write(admin.join("gitdir"), format!("{}\n", link.display())).unwrap();
        fs::write(link, format!("gitdir: {}\n", admin.display())).unwrap();
    }

    fn name(root: &Path) -> Option<String> {
        Linked::read(&root.canonicalize().unwrap()).map(|linked| linked.name)
    }

    #[test]
    fn git_records_name_the_main_folder_and_the_branch() {
        let base = fixture();
        let base = base.canonicalize().unwrap();
        let git = |folder: &str, args: &[&str]| {
            let out = crate::changes::git_command()
                .current_dir(base.join(folder))
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .args(["-c", "user.name=Test", "-c", "commit.gpgsign=false"])
                .args(["-c", "user.email=test@example.invalid"])
                .args(["-c", "protocol.file.allow=always"])
                .args(args)
                .output()
                .unwrap();
            assert!(out.status.success(), "{args:?}: {out:?}");
        };
        for folder in ["reef", "part"] {
            fs::create_dir(base.join(folder)).unwrap();
            git(folder, &["init", "-q", "-b", "main"]);
            git(folder, &["commit", "-q", "--allow-empty", "-m", "fixture"]);
        }
        let add = ["worktree", "add", "-q"];
        git(
            "reef",
            &[&add[..], &["-b", "tide/table", "../one"]].concat(),
        );
        git("reef", &[&add[..], &["--detach", "../loose"]].concat());
        // A worktree can lie inside the main folder or inside another one.
        git(
            "reef",
            &[&add[..], &["-b", "inner", "nested/tree"]].concat(),
        );
        git("one", &[&add[..], &["-b", "deep", "deeper"]].concat());
        for (folder, shown) in [
            ("one", "tide/table"),
            ("loose", "loose (detached)"),
            ("reef/nested/tree", "inner"),
            ("one/deeper", "deep"),
        ] {
            let linked = Linked::read(&base.join(folder)).unwrap();
            assert_eq!(
                (linked.main, linked.name.as_str()),
                (base.join("reef"), shown)
            );
        }
        git("one", &["switch", "-q", "-c", "renamed"]);
        assert_eq!(name(&base.join("one")).unwrap(), "renamed");
        // A submodule has a .git file as well, and is a repository of its own.
        git("reef", &["submodule", "--quiet", "add", "../part", "part"]);
        assert!(base.join("reef/part/.git").is_file());
        for own in ["reef", "reef/part", "part", "reef/nested", "src"] {
            assert_eq!(name(&base.join(own)), None, "{own}");
        }
    }

    #[test]
    fn records_that_do_not_belong_to_the_folder_are_refused() {
        let base = fixture();
        let base = base.canonicalize().unwrap();
        let (main, tree) = (base.join("reef"), base.join("one"));
        for folder in [&main, &tree] {
            fs::create_dir(folder).unwrap();
        }
        link(&main, &tree, "tide");
        assert_eq!(name(&tree).unwrap(), "tide");
        let admin = main.join(".git/worktrees/tide");
        let good = fs::read_to_string(tree.join(".git")).unwrap();
        for bad in [
            String::new(),
            good.replace("gitdir: ", ""),
            good.replace("tide", "gone"),
            good.replace("tide", "tide\u{202e}"),
            format!("{good}{}", " ".repeat(PATH + 32)),
            "gitdir: //server/share/.git/worktrees/tide\n".into(),
            format!("gitdir: {}\n", main.join(".git").display()),
        ] {
            fs::write(tree.join(".git"), &bad).unwrap();
            assert_eq!(name(&tree), None, "{:?}", &bad[..bad.len().min(80)]);
        }
        // Copied or moved without Git, the records still name the old folder.
        let copy = base.join("copy");
        fs::create_dir(&copy).unwrap();
        fs::write(copy.join(".git"), &good).unwrap();
        fs::write(tree.join(".git"), &good).unwrap();
        assert_eq!(name(&copy), None);
        assert_eq!(name(&tree).unwrap(), "tide");
        fs::rename(&tree, base.join("moved")).unwrap();
        assert_eq!(name(&base.join("moved")), None);
        fs::rename(base.join("moved"), &tree).unwrap();
        for (record, bad) in [
            ("commondir", "."),
            ("commondir", "../../.."),
            ("commondir", "//server/share/.git"),
            ("gitdir", "//server/share/one/.git"),
            ("gitdir", ""),
        ] {
            let kept = fs::read(admin.join(record)).unwrap();
            fs::write(admin.join(record), bad).unwrap();
            assert_eq!(name(&tree), None, "{record} {bad:?}");
            fs::write(admin.join(record), kept).unwrap();
        }
        for (head, shown) in [
            (
                "1234567890abcdef1234567890abcdef12345678\n",
                "one (detached)",
            ),
            ("ref: refs/heads/.invalid\n", "one"),
            ("ref: refs/heads/a\u{7}b\n", "one"),
            ("ref: refs/remotes/reef\n", "one"),
        ] {
            fs::write(admin.join("HEAD"), head).unwrap();
            assert_eq!(name(&tree).unwrap(), shown);
        }
        fs::remove_file(admin.join("HEAD")).unwrap();
        assert_eq!(name(&tree).unwrap(), "one");
        #[cfg(unix)]
        {
            fs::rename(tree.join(".git"), base.join("elsewhere")).unwrap();
            std::os::unix::fs::symlink(base.join("elsewhere"), tree.join(".git")).unwrap();
            assert_eq!(name(&tree), None);
        }
    }

    #[test]
    fn worktrees_belong_to_a_main_folder_only_while_it_is_open() {
        let base = fixture();
        let base = base.canonicalize().unwrap();
        for folder in ["reef", "one", "two", "part"] {
            fs::create_dir(base.join(folder)).unwrap();
        }
        link(&base.join("reef"), &base.join("one"), "tide");
        link(&base.join("reef"), &base.join("two"), "shore");
        let mut projects = vec![Project::default()];
        for folder in ["one", "part", "two"] {
            projects.push(Project::open(&base.join(folder)).unwrap());
        }
        let homes = |projects: &[Project]| {
            let homes = (0..projects.len()).map(|i| home(projects, i));
            homes.collect::<Vec<_>>()
        };
        assert_eq!(homes(&projects), [0, 1, 2, 3]);
        assert_eq!(branch(&projects, 1), None);
        projects.push(Project::open(&base.join("reef")).unwrap());
        assert_eq!(homes(&projects), [0, 4, 2, 4, 4]);
        assert_eq!(members(&projects, 4), [4, 1, 3]);
        assert_eq!(members(&projects, 2), [2]);
        assert_eq!(branch(&projects, 3), Some("shore"));
        assert_eq!(branch(&projects, 4), None);
        projects[4] = Project::default();
        assert_eq!(homes(&projects), [0, 1, 2, 3, 4]);
        assert_eq!(members(&projects, 0), [0]);
    }
}
