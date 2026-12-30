//! A folder that was a worktree until Git's record of it went, such as one that
//! somebody took out of the Trash again. All its files are there, but Git does
//! not work in it. Axio says how to make it a worktree again and runs none of
//! that itself.
use super::{BRANCH, Place, absent, aside, main_of, quoted, scan, visible};
pub use axio_git::changes::link::lost;
use axio_git::changes::link::{Link, link};
use axio_git::run::{TIME, git, line};
use std::path::Path;
use std::time::Instant;

pub const TITLE: &str = "Git no longer knows this folder as a worktree";

/// What the user can do, and the command for it if Axio knows one.
#[derive(Debug, Eq, PartialEq)]
pub struct Way {
    pub text: String,
    pub command: Option<String>,
}

/// How to make it a worktree again, for a folder that is `lost`.
pub fn way_back(folder: &Path) -> Option<Way> {
    let link = link(folder)?;
    let common = &link.common;
    let main = main_of(common);
    if !common.is_dir() {
        return Some(Way {
            text: format!(
                "All its files are here, but the repository it belongs to is not at {} now. If that is on a disk that isn’t connected, connect it and open this folder again.",
                main.display()
            ),
            command: None,
        });
    }
    let what = match &link.taken {
        None => "All its files are here, but Git has no record of it any more. That happens when a worktree went to the Trash and came back.".to_owned(),
        Some(other) => format!(
            "All its files are here, but Git’s record of it belongs to another worktree now, at {}.",
            other.display()
        ),
    };
    let told = "Until it has a record of its own, Axio shows no changes here and can’t commit.";
    let Some(from) = start(&link).filter(|_| cfg!(unix)) else {
        return Some(Way {
            text: format!(
                "{what} {told}\n\nMake a new worktree for the branch it was on, and copy your files into that."
            ),
            command: None,
        });
    };
    // Git makes a record only for a new folder. This one gets it from there.
    let beside = |n| {
        let mut name = folder.file_name().unwrap_or_default().to_owned();
        name.push(format!(".new{n}"));
        folder.with_file_name(name)
    };
    let new = (1..100).map(beside).find(|path| absent(path))?;
    let (main, here) = (quoted(main), quoted(folder));
    let steps = [
        format!(
            "git -C {main} worktree add --no-checkout {} {} {}",
            from.how,
            quoted(&new),
            from.at
        ),
        format!(
            "mv -f {} {}",
            quoted(&new.join(".git")),
            quoted(&folder.join(".git"))
        ),
        format!("rmdir {}", quoted(&new)),
        format!("git -C {here} worktree repair"),
        format!("git -C {here} reset -q"),
    ];
    Some(Way {
        text: format!(
            "{what} {told}\n\n{} The steps below change none of your files. What was staged is not staged afterwards. Axio doesn’t run them, so copy them into a terminal.",
            from.why
        ),
        command: Some(steps.join(" && ")),
    })
}

/// What the new record starts from, as arguments for Git.
struct Start {
    why: String,
    how: String,
    at: String,
}

fn start(link: &Link) -> Option<Start> {
    let common = &link.common;
    let deadline = Instant::now() + TIME;
    let id = |name: &str| {
        let name = format!("{name}^{{commit}}");
        let args = ["rev-parse", "-q", "--verify", "--end-of-options", &name];
        let run = git(common, &args, None, BRANCH, deadline).ok()?;
        run.ok.then(|| line(&run.out))
    };
    let tip = |branch: &str| id(&format!("refs/heads/{branch}"));
    let usable =
        |branch: &str| branch.len() <= BRANCH && visible(branch) && !branch.starts_with('-');
    let store = Place {
        top: common.clone(),
        common: common.clone(),
        admin: common.clone(),
    };
    let rows = scan(&store, deadline).ok()?.rows;
    let user = |branch: &str| rows.iter().find(|row| row.branch == branch);
    let new = |branch: &str| {
        let names = (1..100).map(|n| match n {
            1 => branch.to_owned(),
            n => format!("{branch}-{n}"),
        });
        names.into_iter().find(|name| tip(name).is_none())
    };
    let word = |text: &str| quoted(Path::new(text));
    // Without a note the folder may still have the name of its branch.
    let (branch, commit) = match aside::was(common, &link.name) {
        Some((branch, commit)) => (branch, id(&commit)),
        None => (link.name.clone(), None),
    };
    if branch.is_empty() {
        let commit = commit?;
        return Some(Start {
            why: format!("It was at the commit {}, on no branch.", &commit[..12]),
            how: "--detach".into(),
            at: commit,
        });
    }
    if !usable(&branch) {
        return None;
    }
    let now = tip(&branch);
    let why = match (&now, user(&branch)) {
        (Some(_), Some(row)) => format!(
            "The branch {branch} is in use at {} now",
            row.path.display()
        ),
        (Some(now), None) if commit.as_ref().is_none_or(|commit| commit == now) => {
            return Some(Start {
                why: format!("It gets the branch {branch} again."),
                how: String::new(),
                at: word(&branch),
            });
        }
        (Some(_), None) => format!("The branch {branch} has other commits now"),
        (None, _) => format!("The branch {branch} is gone"),
    };
    let from = commit.or(now)?;
    let name = new(&branch)?;
    Some(Start {
        why: format!(
            "{why}, so this folder gets a new branch {name} at the commit {}.",
            &from[..12]
        ),
        how: format!("-b {}", word(&name)),
        at: from,
    })
}

#[cfg(all(unix, test))]
mod tests;
