//! Which open projects are worktrees of one repository. A linked worktree
//! stays a project of its own, with its own files, chats and terminals. This
//! only says which of them a person sees as one, and it is never saved.
use crate::changes::worktrees::{BRANCH, PATH, Place, network, same};
use crate::project::Project;
use crate::saved::Saved;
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
        if !ordinary(root) {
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
                .filter(|branch| !branch.trim().is_empty())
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

    /// Names the worktree while no folder of its repository is open.
    pub fn label(&self) -> String {
        let main = self.main.file_name().unwrap_or(self.main.as_os_str());
        format!("{} · {}", main.to_string_lossy(), short(&self.name, 60))
    }
}

/// Lets one reading of a folder's records run at a time, so that an older one
/// never replaces a newer one. All that is asked for meanwhile is one more.
#[derive(Default)]
pub struct Reads {
    runs: bool,
    again: bool,
}

impl Reads {
    /// Whether to start a reading now.
    pub fn begin(&mut self) -> bool {
        self.again = self.runs;
        !std::mem::replace(&mut self.runs, true)
    }
    /// Whether another one was asked for since.
    pub fn end(&mut self) -> bool {
        self.runs = false;
        std::mem::take(&mut self.again)
    }
    #[cfg(any(test, feature = "navigation-trial"))]
    pub fn runs(&self) -> bool {
        self.runs
    }
}

/// Takes what a reading found, and says whether that is new. The project on
/// screen stays in sight if it moves under a folded heading.
pub fn relate(projects: &mut [Project], i: usize, found: Option<Linked>, index: usize) -> bool {
    if projects[i].linked == found {
        return false;
    }
    let before = home(projects, i);
    projects[i].linked = found;
    let after = home(projects, i);
    if i == index && after != before {
        projects[after].collapsed = false;
    }
    true
}

const NAMED: usize = 8;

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

// Checked before the place is touched, and again where a link led.
fn named(from: &Path, line: &str, prefix: &str) -> Option<PathBuf> {
    let path = line.strip_prefix(prefix).filter(|path| !network(path))?;
    let place = from.join(path).canonicalize().ok()?;
    ordinary(&place).then_some(place)
}

fn ordinary(place: &Path) -> bool {
    let shows = |path: &str| crate::agent::review_text::visible(path, false);
    place
        .to_str()
        .is_some_and(|path| !network(path) && shows(path))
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

/// The projects that have a heading of their own, as the list has them.
pub fn homes(projects: &[Project]) -> impl Iterator<Item = usize> {
    (1..projects.len()).filter(|&i| open(&projects[i]) && home(projects, i) == i)
}

/// The branch of a worktree that is listed under its main folder.
pub fn branch(projects: &[Project], index: usize) -> Option<&str> {
    let linked = projects[index].linked.as_ref()?;
    (home(projects, index) != index).then_some(linked.name.as_str())
}

// Something here would be lost or stopped if nobody found the way back.
fn holds_work(p: &Project) -> bool {
    p.dirty() || p.recoverable || p.queues_found || p.work.terminals.running()
}

/// The chats under one heading, in the order of the screen and the keyboard:
/// pinned ones first, then the newest. `shown` is the chat on screen. Another
/// one that was never used has no row when a worktree is open as well, unless
/// it is the only way to a folder with work in it.
pub fn rows(
    projects: &[Project],
    home: usize,
    query: &str,
    archived: bool,
    shown: (usize, usize),
) -> Vec<(usize, usize)> {
    let members = members(projects, home);
    let query = query.trim().to_lowercase();
    let says = |text: &str| text.to_lowercase().contains(&query);
    let whole = says(&projects[home].root.to_string_lossy());
    let mut rows = Vec::new();
    for &i in &members {
        let p = &projects[i];
        let all = whole || branch(projects, i).is_some_and(says);
        let found = p.matching(if all { "" } else { &query }, archived);
        rows.extend(found.into_iter().map(|n| (i, n)));
    }
    let chat = |(i, n): (usize, usize)| &projects[i].work.chats[n];
    if members.len() > 1 {
        let mut spare = rows.clone();
        rows.retain(|&(i, n)| !unused(&projects[i], n, (i, n) == shown));
        spare.sort_by_key(|&(i, n)| n != projects[i].selected);
        for &i in members.iter().filter(|&&i| holds_work(&projects[i])) {
            if rows.iter().all(|at| at.0 != i) {
                rows.extend(spare.iter().find(|at| at.0 == i));
            }
        }
        // A heading without any row would look like a project without chats.
        if rows.is_empty() && query.is_empty() {
            rows.extend(spare.first());
        }
    }
    rows.sort_by_key(|&at| (!chat(at).pinned, std::cmp::Reverse(chat(at).added)));
    rows
}

/// Every chat in the order of the list, from the one below `here` around to
/// `here` itself.
pub fn after(projects: &[Project], here: (usize, usize)) -> Vec<(usize, usize)> {
    let mut order: Vec<_> = homes(projects)
        .flat_map(|home| rows(projects, home, "", false, here))
        .collect();
    let next = order
        .iter()
        .position(|&at| at == here)
        .map_or(0, |at| at + 1);
    order.rotate_left(next);
    order
}

/// Starts a chat in the main folder, or in the folder on screen, and says
/// which project that is. The chat on screen sets what the new one may do.
pub fn start_chat(
    projects: &mut [Project],
    index: usize,
    here: bool,
    voice_chat: Option<(usize, usize)>,
) -> usize {
    let to = if here { index } else { home(projects, index) };
    let agent = projects[index].chat().agent.next(to == index);
    let recording = voice_chat.and_then(|(i, n)| (i == to).then_some(n));
    projects[to].start_chat(agent, recording);
    to
}

// Never used, not on screen, and not the chat of the last window that is
// still being read.
fn unused(p: &Project, n: usize, shown: bool) -> bool {
    !shown && p.work.chats[n].untouched() && p.returning.as_ref().is_none_or(|r| r.0 != n)
}

/// Takes back what unused chats of a group may do. Nobody sees them, so none
/// may bring a permission along when it comes on screen again.
pub fn drop_rights(projects: &mut [Project], shown: (usize, usize)) {
    for i in 1..projects.len() {
        if members(projects, home(projects, i)).len() < 2 {
            continue;
        }
        let p = &mut projects[i];
        for n in 0..p.work.chats.len() {
            if unused(p, n, (i, n) == shown) {
                p.work.chats[n].agent.forget_rights();
            }
        }
    }
}

/// What closes with a main folder, for the question about it. `members` has
/// that folder first.
pub fn closes_with(projects: &[Project], members: &[usize]) -> String {
    let worktrees = &members[1..];
    let s = |n: usize| if n == 1 { "" } else { "s" };
    let used = worktrees.iter().flat_map(|&i| &projects[i].work.chats);
    let chats = used.filter(|c| !c.deleted && !c.untouched()).count();
    let trees = format!("{} worktree{}", worktrees.len(), s(worktrees.len()));
    let (what, one) = match chats {
        0 => (trees, worktrees.len() == 1),
        n => (format!("{n} chat{} in {trees}", s(n)), n == 1),
    };
    let names = worktrees.iter().filter_map(|&i| branch(projects, i));
    let mut names: Vec<_> = names.take(NAMED).map(|name| short(name, 60)).collect();
    if worktrees.len() > NAMED {
        names.push(format!("and {} more", worktrees.len() - NAMED));
    }
    format!(
        "{what} close{} with it: {}. The folders and branches stay on disk.",
        if one { "s" } else { "" },
        names.join(", ")
    )
}

/// A name that fits, with its beginning and its end.
pub fn short(name: &str, limit: usize) -> String {
    let count = name.chars().count();
    if count <= limit {
        return name.to_owned();
    }
    let end = (limit - 1) / 2;
    let start = name.chars().take(limit - 1 - end);
    start
        .chain(['…'])
        .chain(name.chars().skip(count - end))
        .collect()
}

/// Every expanded project shows its saved chats. Search and archive
/// results still belong to the project on screen.
pub fn saved<'a>(
    projects: &'a [Project],
    home: usize,
    query: &str,
    archived: bool,
    index: usize,
) -> Vec<(usize, &'a Saved)> {
    let members = members(projects, home);
    let mut rows = Vec::new();
    for &i in &members {
        let p = &projects[i];
        if members.contains(&index) || query.is_empty() && !archived && !projects[home].collapsed {
            rows.extend(
                p.visible_saved(query, archived)
                    .into_iter()
                    .map(|row| (i, row)),
            );
        }
    }
    if members.len() > 1 {
        rows.sort_by_key(|&(i, row)| {
            let pinned = projects[i].is_pinned(row);
            (!pinned, std::cmp::Reverse(&row.modified))
        });
    }
    rows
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

    /// Opens a folder and reads its relation, as the window does after it.
    pub(crate) fn opened(root: &Path) -> Project {
        let mut project = Project::open(root).unwrap();
        assert!(project.linked.is_none(), "read while the window waits");
        project.linked = Linked::read(&project.root);
        project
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
            ("ref: refs/heads/\n", "one"),
            ("ref: refs/heads/ \u{3000}\n", "one"),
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

    // A record can name a harmless link that leads somewhere else.
    #[test]
    #[cfg(unix)]
    fn a_record_is_judged_by_the_place_it_leads_to() {
        use std::os::unix::fs::symlink;
        let base = fixture();
        let base = base.canonicalize().unwrap();
        for (n, hidden) in ["re\u{202e}ef", "re\nef"].into_iter().enumerate() {
            let (main, tree) = (base.join(hidden), base.join(format!("tree-{n}")));
            let plain = base.join(format!("plain-{n}"));
            for folder in [&main, &tree] {
                fs::create_dir(folder).unwrap();
            }
            symlink(&main, &plain).unwrap();
            link(&plain, &tree, "tide");
            assert!(crate::agent::review_text::visible(
                fs::read_to_string(tree.join(".git")).unwrap().trim(),
                false
            ));
            assert_eq!(name(&tree), None, "{hidden:?}");
        }
        // The name of the place a link leads to is what counts elsewhere too.
        let (main, tree) = (base.join("reef"), base.join("tree"));
        for folder in [&main, &tree] {
            fs::create_dir(folder).unwrap();
        }
        symlink(&main, base.join("shore")).unwrap();
        link(&base.join("shore"), &tree, "tide");
        assert_eq!(Linked::read(&tree).unwrap().main, main);
    }

    #[test]
    fn records_with_relative_paths_are_found_from_a_canonical_folder() {
        let base = fixture();
        let base = base.canonicalize().unwrap();
        #[cfg(windows)]
        assert!(base.to_str().unwrap().starts_with(r"\\?\"));
        let (main, tree) = (base.join("reef"), base.join("one"));
        for folder in [&main, &tree] {
            fs::create_dir(folder).unwrap();
        }
        link(&main, &tree, "tide");
        // Git writes these with worktree.useRelativePaths, and commondir always.
        let admin = main.join(".git").join("worktrees").join("tide");
        fs::write(tree.join(".git"), "gitdir: ../reef/.git/worktrees/tide\n").unwrap();
        fs::write(admin.join("gitdir"), "../../../../one/.git\n").unwrap();
        fs::write(admin.join("commondir"), "../..\n").unwrap();
        let read = Linked::read(&tree).unwrap();
        assert_eq!(read.name, "tide");
        let projects = [Project::default(), opened(&main), opened(&tree)];
        assert_eq!(members(&projects, 1), [1, 2]);
    }

    #[test]
    fn one_reading_runs_at_a_time_and_is_repeated_once() {
        let mut reads = Reads::default();
        assert!(reads.begin() && reads.runs());
        // Whatever is asked for meanwhile, however often, is one more reading.
        assert!(!reads.begin() && !reads.begin());
        assert!(reads.end() && !reads.runs());
        assert!(reads.begin());
        assert!(!reads.end() && !reads.runs());
    }

    #[test]
    fn a_worktree_on_screen_stays_in_sight_when_it_joins_its_project() {
        let mut projects = projects();
        let linked = projects[1].linked.take();
        projects[2].collapsed = true;
        assert!(!relate(&mut projects, 1, None, 1), "nothing new");
        assert!(relate(&mut projects, 1, linked.clone(), 1));
        assert_eq!(home(&projects, 1), 2);
        assert!(!projects[2].collapsed);
        // Another branch leaves a folded heading folded.
        projects[2].collapsed = true;
        let renamed = Some(self::linked("/work/reef", "renamed"));
        assert!(relate(&mut projects, 1, renamed, 1) && projects[2].collapsed);
        // So does one that joins behind the project on screen.
        assert!(relate(&mut projects, 1, None, 3));
        assert!(relate(&mut projects, 1, linked, 3) && projects[2].collapsed);
    }

    fn chat(title: &str) -> crate::project::Chat {
        crate::project::Chat {
            data: crate::chats::ChatData {
                title: title.into(),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    // A main folder in slot 2, its worktrees in 1 and 4, another project in 3.
    fn projects() -> [Project; 5] {
        let project = |root: &str, linked: Option<&str>| Project {
            open: crate::project::OpenProject {
                root: root.into(),
                linked: linked.map(|name| self::linked("/work/reef", name)),
                ..Default::default()
            },

            ..Default::default()
        };
        [
            Project::default(),
            project("/trees/one", Some("fix-tide")),
            project("/work/reef", None),
            project("/work/shore", None),
            project("/trees/two", Some("add-lamp")),
        ]
    }

    fn titles(projects: &[Project], rows: &[(usize, usize)]) -> Vec<String> {
        rows.iter()
            .map(|&(i, n)| projects[i].work.chats[n].label())
            .collect()
    }

    #[test]
    fn chats_of_a_group_are_one_list_with_pins_first_and_the_newest_next() {
        let mut projects = projects();
        for (i, title) in [
            (2, "first"),
            (1, "second"),
            (4, "third"),
            (3, "elsewhere"),
            (2, "fourth"),
            (1, "fifth"),
        ] {
            projects[i].work.chats.push(chat(title));
        }
        projects[1].work.chats[1].pinned = true;
        projects[2].work.chats[1].pinned = true;
        let rows = |query: &str, archived| rows(&projects, 2, query, archived, (3, 0));
        let all = ["second", "first", "fifth", "fourth", "third"];
        assert_eq!(titles(&projects, &rows("", false)), all);
        assert_eq!(rows("", false)[0], (1, 1));
        assert_eq!(titles(&projects, &rows("fif", false)), ["fifth"]);
        // The name of the project finds all its chats, a branch only its own.
        assert_eq!(titles(&projects, &rows("work/reef", false)), all);
        assert_eq!(titles(&projects, &rows(" Add-Lamp", false)), ["third"]);
        assert!(rows("", true).is_empty());
        projects[4].work.chats[1].archived = true;
        let archived = self::rows(&projects, 2, "", true, (3, 0));
        assert_eq!(titles(&projects, &archived), ["third"]);
        // Going through chats by keyboard follows the list and comes around.
        let on = [(3, 0), (1, 1), (2, 1), (1, 2), (2, 2), (4, 1), (3, 1)];
        projects[4].work.chats[1].archived = false;
        assert_eq!(after(&projects, (3, 0)).last(), Some(&(3, 0)));
        let mut from = after(&projects, (3, 1));
        from.rotate_right(1);
        assert_eq!(
            from,
            [(3, 1), (3, 0), (1, 1), (2, 1), (1, 2), (2, 2), (4, 1)]
        );
        assert_eq!(after(&projects, (0, 0))[0], on[1]);
        // One folder alone keeps the order it has.
        let alone = self::rows(&projects, 3, "", false, (0, 0));
        assert_eq!(alone, [(3, 1), (3, 0)]);
        assert_eq!(alone.len(), projects[3].matching("", false).len());
    }

    #[test]
    fn saved_chats_of_a_group_are_one_list_from_the_latest_on() {
        let mut projects = projects();
        for (i, id, day) in [(2, "old", 1), (2, "new", 4), (1, "tide", 3), (4, "lamp", 2)] {
            // The list of one folder is from the latest on already.
            let row = format!(
                r#"{{"first":"{id}","id":"{id}","modified":"2026-01-0{day}T00:00:00Z","state":"ready","turns":1}}"#
            );
            let mut page = crate::saved::page(&row, 0, None).unwrap();
            if let Some(earlier) = projects[i].history.catalog.take() {
                page.rows.extend(earlier.rows);
            }
            projects[i].history.catalog = Some(page);
        }
        let ids = |home, query: &str, index| {
            let rows = saved(&projects, home, query, false, index);
            rows.iter()
                .map(|(_, row)| row.id.clone())
                .collect::<Vec<_>>()
        };
        for index in [1, 2, 4] {
            assert_eq!(ids(2, "", index), ["new", "tide", "lamp", "old"]);
        }
        assert_eq!(ids(2, "tid", 2), ["tide"]);
        // Each expanded project lists its own chats, even after switching away.
        assert_eq!(ids(2, "", 3), ["new", "tide", "lamp", "old"]);
        assert!(ids(3, "", 3).is_empty());
        assert!(ids(2, "tid", 3).is_empty());
        assert_eq!(homes(&projects).collect::<Vec<_>>(), [2, 3]);
        projects[2] = Project::default();
        assert_eq!(homes(&projects).collect::<Vec<_>>(), [1, 3, 4]);
    }

    #[test]
    fn the_question_about_closing_counts_what_goes_with_the_project() {
        let mut projects = projects();
        let said = |projects: &[Project]| closes_with(projects, &members(projects, 2));
        assert_eq!(
            said(&projects),
            "2 worktrees close with it: fix-tide, add-lamp. The folders and branches stay on disk."
        );
        projects[4].work.chats.push(chat("lamp"));
        assert!(said(&projects).starts_with("1 chat in 2 worktrees closes with it: fix-tide,"));
        projects[1].work.chats.push(chat("tide"));
        assert!(said(&projects).starts_with("2 chats in 2 worktrees close with it: "));
        projects[4] = Project::default();
        assert!(said(&projects).starts_with("1 chat in 1 worktree closes with it: fix-tide."));
        let mut many = projects.into_iter().collect::<Vec<_>>();
        for n in 0..9 {
            many.push(Project {
                open: crate::project::OpenProject {
                    root: format!("/trees/more-{n}").into(),
                    linked: Some(linked("/work/reef", &format!("more-{n}"))),
                    ..Default::default()
                },

                ..Default::default()
            });
        }
        assert!(said(&many).contains("more-6, and 2 more. The folders"));
    }

    #[test]
    fn a_long_name_keeps_both_ends() {
        assert_eq!(short("fix-tide", 8), "fix-tide");
        assert_eq!(short("fix-the-tide", 8), "fix-…ide");
        assert_eq!(short("ééééééééé", 4), "éé…é");
    }

    #[test]
    fn a_chat_that_was_never_used_has_a_row_only_on_screen_or_alone() {
        let mut projects = projects();
        let rows = |projects: &[Project], shown| rows(projects, 2, "", false, shown);
        assert_eq!(rows(&projects, (0, 0)), [(2, 0)]);
        assert_eq!(rows(&projects, (4, 0)), [(4, 0)]);
        projects[1].work.chats[0].note = "check the lamp".into();
        assert_eq!(rows(&projects, (0, 0)), [(1, 0)]);
        assert_eq!(rows(&projects, (2, 0)), [(2, 0), (1, 0)]);
        assert_eq!(self::rows(&projects, 3, "", false, (0, 0)), [(3, 0)]);
        // New chat goes to it again, and it comes first like any new one.
        start_chat(&mut projects, 2, false, None);
        assert_eq!(projects[2].work.chats.len(), 1);
        assert_eq!(rows(&projects, (2, 0)), [(2, 0), (1, 0)]);
        projects[1].work.chats[0].note.clear();
        start_chat(&mut projects, 1, true, None);
        projects[1].chat_mut().note = "check the lamp".into();
        assert_eq!(rows(&projects, (2, 0)), [(1, 0), (2, 0)]);
        start_chat(&mut projects, 1, true, None);
        assert_eq!(projects[1].work.chats.len(), 2);
        // Without its worktrees the project lists every chat, as before.
        for i in [1, 4] {
            projects[i] = Project::default();
        }
        projects[2].work.chats.push(chat("tide"));
        assert_eq!(rows(&projects, (0, 0)), [(2, 1), (2, 0)]);
    }

    #[test]
    fn a_folder_with_work_in_it_stays_in_the_list_without_a_used_chat() {
        let base = fixture();
        fs::write(base.join("wave.txt"), "low").unwrap();
        let mut projects = projects();
        projects[2].work.chats.push(chat("tide"));
        projects[4].new_chat();
        projects[4].choose_chat(0);
        let listed = |projects: &[Project]| rows(projects, 2, "", false, (2, 1));
        assert_eq!(listed(&projects), [(2, 1)]);
        type Set = fn(&mut Project, bool);
        let settle: [(&str, Set); 3] = [
            ("copies to recover", |p, on| p.recoverable = on),
            ("follow-ups to recover", |p, on| p.queues_found = on),
            ("unsaved edits", |p, on| {
                let buffer = p.buffers.get_mut("wave.txt").unwrap();
                buffer.text = if on { "high" } else { "low" }.into();
            }),
        ];
        let mut opened = Project::open(&base).unwrap();
        opened.select("wave.txt").unwrap();
        projects[4].buffers = std::mem::take(&mut opened.buffers);
        for (what, set) in settle {
            set(&mut projects[4], true);
            // One row leads there, the chat that was last on screen.
            assert_eq!(listed(&projects), [(2, 1), (4, 0)], "{what}");
            assert!(rows(&projects, 2, "tide", false, (2, 1)).len() == 1);
            projects[4].work.chats[1].title = "lamp".into();
            assert_eq!(listed(&projects), [(4, 1), (2, 1)], "{what}");
            projects[4].work.chats[1].title.clear();
            // Its unused chat is no way to bring an inherited permission back.
            let mut previous = crate::agent::Agent::default();
            let _ = previous.agree(crate::agent::Mode::Alone);
            projects[4].chat_mut().agent = previous.next(true);
            drop_rights(&mut projects, (2, 1));
            assert!(projects[4].chat().agent.access.is_none());
            set(&mut projects[4], false);
            assert_eq!(listed(&projects), [(2, 1)], "{what}");
        }
        #[cfg(unix)]
        {
            let shell = crate::terminal::Terminal::launch(&base, &base, 16, 78).unwrap();
            projects[4].work.terminals.fixture(shell);
            assert_eq!(listed(&projects), [(2, 1), (4, 0)], "an open terminal");
        }
    }

    #[test]
    fn new_chat_reuses_an_untouched_chat_in_its_folder_in_list_and_keyboard_order() {
        let mut projects = projects();
        for _ in 0..4 {
            assert_eq!(start_chat(&mut projects, 3, false, None), 3);
            assert_eq!(projects[3].work.chats.len(), 1);
        }
        let p = &mut projects[3];
        p.work.chats.push(chat("newer"));
        p.work.chats.push(chat("pinned"));
        p.work.chats[2].pinned = true;
        p.choose_chat(1);
        p.collapsed = true;
        p.work.expanded = true;
        start_chat(&mut projects, 3, false, None);
        let p = &projects[3];
        assert_eq!((p.selected, p.work.chats.len()), (0, 3));
        assert!(!p.collapsed && !p.work.expanded && p.chat().untouched());
        assert_eq!(
            rows(&projects, 3, "", false, (3, 0)),
            [(3, 2), (3, 0), (3, 1)]
        );
        assert_eq!(after(&projects, (3, 2))[0], (3, 0));

        // The other worktree and the main folder each have an empty chat.
        projects[1].chat_mut().note = "stay here".into();
        assert_eq!(start_chat(&mut projects, 1, true, None), 1);
        assert_eq!(projects[1].selected, 1);
        assert_eq!(projects[1].work.chats[0].note, "stay here");
        assert_eq!(start_chat(&mut projects, 1, false, Some((4, 0))), 2);
        assert_eq!(projects[2].work.chats.len(), 1);
        assert_eq!(start_chat(&mut projects, 1, false, Some((2, 0))), 2);
        assert_eq!(projects[2].selected, 1);
    }

    #[test]
    fn new_chat_keeps_chosen_rights_and_reuses_only_the_inherited_ones() {
        use crate::agent::Mode;
        let mut projects = projects();
        let agent = &mut projects[1].chat_mut().agent;
        let _ = agent.agree(Mode::Review);
        agent.consent = Some("openai".into());
        for _ in 0..2 {
            start_chat(&mut projects, 1, true, None);
            assert_eq!(projects[1].selected, 1);
            assert!(projects[1].chat().agent.agreed("openai") == Some(Mode::Review));
        }
        // Choosing even the same rights explicitly gives this chat its own row.
        let _ = projects[1].chat_mut().agent.agree(Mode::Review);
        projects[4].chat_mut().agent.set_web_search(true);
        projects[1].work.chats.push(chat("lamp"));
        projects[1].choose_chat(2);
        start_chat(&mut projects, 1, true, None);
        assert_eq!(projects[1].selected, 3);
        drop_rights(&mut projects, (1, 3));
        let listed = rows(&projects, 2, "", false, (1, 3));
        assert!(listed.contains(&(4, 0)) && projects[4].chat().agent.web_search());
        for n in [0, 1] {
            assert!(listed.contains(&(1, n)));
            assert!(projects[1].work.chats[n].agent.agreed("openai") == Some(Mode::Review));
        }
    }

    #[test]
    fn a_new_chat_may_do_what_the_one_on_screen_may_and_only_in_that_folder() {
        use crate::agent::Mode;
        let agreed = |chat: &mut crate::project::Chat, mode, provider: &str| {
            let _ = chat.agent.agree(mode);
            chat.agent.consent = Some(provider.into());
            chat.agent.choice.model = Some(format!("{provider}/tide"));
        };
        let mut projects = projects();
        for i in [1, 2] {
            // Unused, with inherited rights. The one after it is on screen.
            agreed(projects[i].chat_mut(), Mode::Alone, "openai");
            projects[i].chat_mut().agent = projects[i].chat().agent.next(true);
            projects[i].work.chats.push(chat("lamp"));
            projects[i].choose_chat(1);
            agreed(projects[i].chat_mut(), Mode::ReadOnly, "anthropic");
        }
        let has = |p: &Project| {
            let agent = &p.chat().agent;
            let (model, consent) = (agent.choice.model.clone(), agent.consent.clone());
            (p.selected, agent.access, consent, model)
        };
        let (own, model) = (Some("anthropic".to_owned()), Some("anthropic/tide".into()));
        // In the same folder it is the unused one, as the one on screen is.
        assert_eq!(start_chat(&mut projects, 1, true, None), 1);
        assert!(has(&projects[1]) == (0, Some(Mode::ReadOnly), own.clone(), model.clone()));
        // From a worktree to the main folder only the model goes along,
        // whatever the chats there may do.
        assert_eq!(start_chat(&mut projects, 1, false, None), 2);
        assert!(has(&projects[2]) == (0, None, None, model.clone()));
        projects[2].chat_mut().title = "used".into();
        projects[2].choose_chat(1);
        assert_eq!(start_chat(&mut projects, 1, false, None), 2);
        assert!(has(&projects[2]) == (2, None, None, model.clone()));
        // Reusing the current chat also carries over its own permissions.
        agreed(projects[3].chat_mut(), Mode::Review, "anthropic");
        projects[3].chat_mut().agent = projects[3].chat().agent.next(true);
        assert_eq!(start_chat(&mut projects, 3, false, None), 3);
        assert!(has(&projects[3]) == (0, Some(Mode::Review), own.clone(), model.clone()));
        projects[3].chat_mut().title = "used".into();
        assert_eq!(start_chat(&mut projects, 3, false, None), 3);
        assert!(has(&projects[3]) == (1, Some(Mode::Review), own, model));
    }

    #[test]
    fn an_unused_chat_that_nobody_sees_keeps_no_rights() {
        use crate::agent::Mode;
        let mut projects = projects();
        let mut previous = crate::agent::Agent::default();
        let _ = previous.agree(Mode::Review);
        previous.consent = Some("openai".into());
        previous.choice.model = Some("openai/tide".into());
        previous.set_web_search(true);
        for p in &mut projects[1..] {
            p.new_chat();
            for chat in &mut p.work.chats {
                chat.agent = previous.next(true);
                assert!(!chat.agent.web_search());
            }
        }
        projects[4].work.chats[1].note = "check the lamp".into();
        drop_rights(&mut projects, (2, 1));
        let keeps = |i: usize, n: usize| {
            let agent = &projects[i].work.chats[n].agent;
            assert!(agent.choice.model.is_some());
            let any = agent.access.is_some() || agent.consent.is_some() || agent.web_search();
            assert_eq!(any, agent.agreed("openai").is_some());
            any
        };
        assert!(keeps(2, 1), "on screen");
        assert!(keeps(4, 1), "has a draft and its own row");
        assert!(keeps(3, 0) && keeps(3, 1), "a folder alone lists all");
        assert!(!keeps(1, 0) && !keeps(1, 1) && !keeps(2, 0) && !keeps(4, 0));
    }

    #[test]
    fn two_chats_of_one_project_may_write_at_once_only_in_two_folders() {
        use crate::agent::{Mode, tests::left_behind};
        let (base, data) = (fixture(), fixture());
        let base = base.canonicalize().unwrap();
        for folder in ["reef", "one"] {
            fs::create_dir(base.join(folder)).unwrap();
        }
        link(&base.join("reef"), &base.join("one"), "tide");
        let mut projects = vec![Project::default()];
        for folder in ["reef", "one"] {
            projects.push(opened(&base.join(folder)));
        }
        assert_eq!(members(&projects, 1), [1, 2]);
        let mut engines = Vec::new();
        for i in [1, 2] {
            assert!(projects[i].allows_turn(Mode::Review), "folder {i} is free");
            let started = serde_json::json!({"type":"turn.started","session":"bay","version":1});
            let (turn, engine) = left_behind(&data, Some(Mode::Review), None, &[started]);
            projects[i].chat_mut().agent.attach(&turn).unwrap();
            engines.push(engine);
            // Another chat of the same folder still waits for this one.
            projects[i].new_chat();
            assert!(!projects[i].allows_turn(Mode::Review));
            assert!(!projects[i].allows_turn(Mode::ReadOnly));
        }
        assert!(projects[1..].iter().all(|p| p.work.running()));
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
            projects.push(opened(&base.join(folder)));
        }
        let homes = |projects: &[Project]| {
            let homes = (0..projects.len()).map(|i| home(projects, i));
            homes.collect::<Vec<_>>()
        };
        assert_eq!(homes(&projects), [0, 1, 2, 3]);
        assert_eq!(branch(&projects, 1), None);
        projects.push(opened(&base.join("reef")));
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
