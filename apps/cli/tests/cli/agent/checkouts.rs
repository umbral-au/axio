//! Which folders belong to the project, for the ways Git can lay out a
//! repository.

use super::*;

/// What Git writes for the worktree `name` in `folder`, whose repository
/// keeps its Git folder in `git`. All three are paths inside the workspace.
fn add_worktree(w: &Workspace, git: &str, name: &str, folder: &str) {
    let entry = format!("{git}/worktrees/{name}");
    let marker = w.0.join(folder).join(".git");
    w.put(&format!("{entry}/commondir"), "../..\n");
    w.put(
        &format!("{entry}/gitdir"),
        &format!("{}\n", marker.display()),
    );
    let entry = w.0.join(entry);
    w.put(
        &format!("{folder}/.git"),
        &format!("gitdir: {}\n", entry.display()),
    );
}

/// The agent outside every checkout is still the one that is found.
fn finds_the_installed_agent(w: &Workspace, home: &Path) {
    finds_it_from(w, &w.work(), home)
}

fn finds_it_from(w: &Workspace, project: &Path, home: &Path) {
    install(w, "claude", &[]);
    let output = quiet(w, &["agents", "--json"])
        .current_dir(project)
        .env("HOME", home)
        .env("USERPROFILE", home)
        .output();
    let shown = ok(&output.unwrap());
    let row: Value = serde_json::from_str(shown.lines().next().unwrap()).unwrap();
    assert_eq!(row["version"], "9.8.7", "{row}");
}

#[test]
fn a_worktree_of_a_submodule_skips_the_submodules_programs() {
    for (name, written) in [
        ("sub", "../../../sub"),
        ("two; words", r#""../../../two; words" ; made by hand"#),
    ] {
        let w = Workspace::new();
        let git = "super/.git/modules/sub";
        let config = format!(
            "[core]\n\tbare = false\n\tworktree = {written}\n[remote \"a\"]\n\tworktree = b\n"
        );
        w.put(&format!("{git}/config"), &config);
        w.put(
            &format!("super/{name}/.git"),
            "gitdir: ../.git/modules/sub\n",
        );
        add_worktree(&w, git, "work", "work");
        let bin = w.0.join("super").join(name).join("bin");
        marked_program(&w, &bin, "claude");
        none_asked(&w, &bin, &w.0, &["claude"]);
    }
}

#[test]
fn a_worktree_of_a_repository_at_home_does_not_hide_an_installed_agent() {
    let w = Workspace::new();
    add_worktree(&w, ".git", "work", "work");
    finds_the_installed_agent(&w, &w.0);
    // Nor does one whose other worktree holds the home folder.
    let w = Workspace::new();
    let home = w.0.join("home");
    fs::create_dir(&home).unwrap();
    fs::create_dir(w.work().join(".git")).unwrap();
    add_worktree(&w, "work/.git", "above", ".");
    finds_the_installed_agent(&w, &home);
}

#[cfg(target_os = "macos")]
#[test]
fn a_second_name_of_home_is_still_home() {
    let w = Workspace::new();
    let home = w.0.canonicalize().unwrap();
    let other = Path::new("/System/Volumes/Data").join(home.strip_prefix("/").unwrap());
    assert!(other.is_dir());
    finds_it_from(&w, &other, &home);
    finds_it_from(&w, &home, &other);
    // The repository around the project is the one at home.
    fs::create_dir(home.join(".git")).unwrap();
    finds_it_from(&w, &other.join("work"), &home);
    finds_it_from(&w, &home.join("work"), &other);
}

#[cfg(target_os = "macos")]
#[test]
fn a_second_name_of_the_project_is_still_skipped() {
    let w = Workspace::new();
    let bin = w.work().join("bin");
    marked_program(&w, &bin, "claude");
    let bin = bin.canonicalize().unwrap();
    let other = Path::new("/System/Volumes/Data").join(bin.strip_prefix("/").unwrap());
    assert!(other.is_dir());
    none_asked(&w, &other, &w.0, &["claude"]);
}

#[test]
fn opening_a_whole_drive_skips_every_program_on_it() {
    let w = Workspace::new();
    let bin = w.0.join("bin");
    marked_program(&w, &bin, "claude");
    let drive = w.0.ancestors().last().unwrap();
    none_asked_from(&w, drive, &bin, &w.0, &["claude"]);
}

#[test]
fn a_listed_worktree_counts_only_if_it_leads_back() {
    for listed in ["/.git\n".to_owned(), "../../../../bin/.git\n".to_owned()] {
        let w = Workspace::new();
        w.put("work/.git/worktrees/a/commondir", "../..\n");
        w.put("work/.git/worktrees/a/gitdir", &listed);
        finds_the_installed_agent(&w, &w.0);
    }
}

#[test]
fn a_git_folder_beside_others_in_worktrees_lists_its_checkouts() {
    let w = Workspace::new();
    w.put("work/.git", "gitdir: ../worktrees/store\n");
    add_worktree(&w, "worktrees/store", "two", "two");
    let bin = w.0.join("two/bin");
    marked_program(&w, &bin, "codex");
    none_asked(&w, &bin, &w.0, &["codex"]);
}

#[cfg(unix)]
#[test]
fn a_linked_git_folder_lists_its_checkouts() {
    let w = Workspace::new();
    add_worktree(&w, "store", "two", "two");
    std::os::unix::fs::symlink("../store", w.work().join(".git")).unwrap();
    let bin = w.0.join("two/bin");
    marked_program(&w, &bin, "codex");
    none_asked(&w, &bin, &w.0, &["codex"]);
}
