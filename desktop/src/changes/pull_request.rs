//! Finds the pull request of the branch a person works on, through their own
//! `git` and `gh`. It only reads. Axio never handles the token that `gh`
//! keeps.
mod control;
mod gh;
mod remote;
mod run;
#[cfg(all(test, unix))]
mod tests;

pub use control::{Action, Note, Pulls, SHOW, branch};
pub use gh::Pull;
#[cfg(any(all(test, unix), feature = "window-trial"))]
pub use gh::State;
#[cfg(test)]
pub use gh::sample;
pub use run::{Stop, Tools};

use super::{TIME, write};
use crate::agent::review_text;
use gh::Gh;
use std::path::{Path, PathBuf};
use std::time::Instant;

const QUOTED: usize = 240;

const DETACHED: &str = "Switch to a branch first. A pull request belongs to a branch.";
const NAMED: &str =
    "Axio can’t pass on this branch name safely. Rename the branch, then try again.";

/// Why something did not happen, with the one next step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    Missing,
    SignedOut(String),
    /// Several remotes and no sign which one the person means.
    Which(Vec<String>),
    Stopped,
    Said(String),
}

impl From<&str> for Trouble {
    fn from(text: &str) -> Self {
        Self::Said(text.into())
    }
}

impl Trouble {
    /// Adds what a program said, once it is short, plain and free of logins.
    fn quoting(start: &str, text: &str) -> Self {
        let text = clean(&without_logins(text), QUOTED);
        if text.is_empty() || crate::drafts::sensitive("prompt", &text) {
            return start.into();
        }
        Self::Said(format!("{start} It said: {text}"))
    }

    /// What signs `gh` in to the server it doesn't know. The host has only
    /// letters, digits, dots and hyphens.
    pub fn sign_in(&self) -> Option<String> {
        match self {
            Self::SignedOut(host) => Some(format!("gh auth login --hostname {host}")),
            _ => None,
        }
    }

    pub fn say(&self) -> String {
        match self {
            Self::Missing => "Axio uses the gh program for pull requests. It isn’t installed: get it from cli.github.com, then try again.".into(),
            Self::SignedOut(host) if host == "github.com" => {
                "Axio uses the gh program for pull requests. It isn’t signed in: run gh auth login in a terminal, then try again.".into()
            }
            Self::SignedOut(host) => format!(
                "gh doesn’t know {host}. If it is a GitHub server, run gh auth login --hostname {host} in a terminal."
            ),
            Self::Which(_) => "Choose the remote this branch goes to.".into(),
            Self::Stopped => "Stopped.".into(),
            Self::Said(text) => text.clone(),
        }
    }
}

/// One line of outside text: no controls, nothing hidden, no more than
/// `limit` characters.
fn clean(text: &str, limit: usize) -> String {
    let mut line = String::new();
    let shown = text
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !review_text::hidden(*c));
    let mut length = 0;
    for c in shown {
        if c == ' ' && (line.is_empty() || line.ends_with(' ')) {
            continue;
        }
        if length == limit {
            line.truncate(line.trim_end().len());
            line.push('…');
            return line;
        }
        line.push(c);
        length += 1;
    }
    line.truncate(line.trim_end().len());
    line
}

// Git repeats a remote's address in its errors, with a password if it has one.
fn without_logins(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let (before, after) = rest.split_at(at + 3);
        out.push_str(before);
        let end = after
            .find(|c: char| c == '/' || c.is_whitespace())
            .unwrap_or(after.len());
        rest = match after[..end].rfind('@') {
            Some(login) => &after[login + 1..],
            None => after,
        };
    }
    out + rest
}

// A name for a command line. Git's own rules leave out the rest.
fn visible_name(name: &str) -> bool {
    name.len() <= 244
        && !name.starts_with('-')
        && review_text::visible(name, false)
        && !name.contains(char::is_whitespace)
}

fn branch_name(name: &str) -> bool {
    visible_name(name)
        && !name.contains(['*', '?', '[', ':', '^', '~', '\\'])
        && !name.contains("..")
        && !name.contains("@{")
}

/// What a look at GitHub found.
#[derive(Debug)]
pub struct Looked {
    pub branch: String,
    pub pull: Option<Pull>,
}

struct Local {
    root: PathBuf,
    branch: String,
}

impl Local {
    // A person chose it for one branch, and says nothing about another.
    fn remote<'a>(&self, chosen: Option<&'a (String, String)>) -> Option<&'a str> {
        let (_, remote) = chosen.filter(|(branch, _)| *branch == self.branch)?;
        Some(remote)
    }
}

fn current(root: &Path) -> Result<Local, Trouble> {
    let deadline = Instant::now() + TIME;
    let (root, _) = super::working_tree(root, deadline)?;
    let (branch, _) = write::head(&root, deadline)?;
    if branch.is_empty() {
        return Err(DETACHED.into());
    }
    if !branch_name(&branch) {
        return Err(NAMED.into());
    }
    Ok(Local { root, branch })
}

/// Asks this repository, `gh` and GitHub for the pull request of this branch.
/// Changes nothing anywhere. `chosen` is a branch and the remote that
/// the person chose for it.
pub fn look(
    tools: &Tools,
    root: &Path,
    chosen: Option<&(String, String)>,
    stop: &Stop,
) -> Result<Looked, Trouble> {
    let here = current(root)?;
    let root = &here.root;
    let there = remote::choose(tools, root, &here.branch, here.remote(chosen))?;
    let program = gh::check(tools, root, &there.host, stop)?;
    let ask = Gh {
        tools,
        root,
        host: &there.host,
        program: &program,
        stop,
    };
    let home = ask.home(&there)?;
    let is_main = here.branch == home.head_main || here.branch == home.base_main;
    let pull = if is_main {
        None
    } else {
        ask.find(&home.base, &home.head, &here.branch)?
    };
    Ok(Looked {
        branch: here.branch,
        pull,
    })
}
