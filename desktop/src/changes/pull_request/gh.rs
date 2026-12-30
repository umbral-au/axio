//! What Axio asks `gh`, and what it takes from the answers. All of it comes
//! from outside, so nothing is used before its kind and length are checked.
use super::remote::Repository;
use super::run::{Done, Halt, Keep, Stop, Tools, run};
use super::{Trouble, branch_name, clean};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::Duration;

const TIME: Duration = Duration::from_secs(30);
const ANSWER: usize = 2 * 1024 * 1024;
const TITLE: usize = 200;
const ADDRESS: usize = 2048;

const STRANGE: &str = "gh answered in a way Axio doesn’t understand. Update gh, then try again.";
const SLOW: &str = "gh took too long. Check your connection, then try again.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Open,
    Draft,
    Merged,
    Closed,
}

impl State {
    pub fn word(self) -> &'static str {
        match self {
            Self::Open => "Open",
            Self::Draft => "Draft",
            Self::Merged => "Merged",
            Self::Closed => "Closed",
        }
    }
    pub fn open(self) -> bool {
        matches!(self, Self::Open | Self::Draft)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pull {
    pub number: u64,
    pub title: String,
    pub address: Option<String>,
    pub state: State,
}

impl Pull {
    // The shape of GitHub's own interface.
    pub(super) fn listed(value: &Value, of: &Repository) -> Option<Self> {
        let draft = value["draft"].as_bool().unwrap_or(false);
        let number = value["number"].as_u64().filter(|n| *n > 0)?;
        let own =
            |address: &&str| page(address, of).is_some_and(|rest| rest == format!("pull/{number}"));
        Some(Self {
            number,
            title: clean(value["title"].as_str().unwrap_or_default(), TITLE),
            address: value["html_url"].as_str().filter(own).map(Into::into),
            state: match value["state"].as_str()? {
                "open" if draft => State::Draft,
                "open" => State::Open,
                "closed" if value["merged_at"].is_string() => State::Merged,
                "closed" => State::Closed,
                _ => return None,
            },
        })
    }
}

#[cfg(test)]
pub fn sample() -> Pull {
    Pull {
        number: 12,
        title: "feat: follow the tide".into(),
        address: None,
        state: State::Open,
    }
}

/// The part of an address below this very repository. Nothing else that
/// GitHub sends may open in the browser.
pub(super) fn page<'a>(address: &'a str, of: &Repository) -> Option<&'a str> {
    let rest = address.strip_prefix("https://")?;
    let mut parts = rest.splitn(4, '/');
    let mut next = || parts.next();
    let (host, owner, name, inside) = (next()?, next()?, next()?, next()?);
    // A browser takes %2e for a dot as well.
    let climbs = inside.contains("..") || inside.to_ascii_lowercase().contains("%2e");
    (host == of.host
        && owner.eq_ignore_ascii_case(&of.owner)
        && name.eq_ignore_ascii_case(&of.name)
        && !climbs
        && address.len() <= ADDRESS
        && address.bytes().all(|b| b.is_ascii_graphic() && b != b'\\'))
    .then_some(inside)
}

/// Finds `gh` and whether it is signed in to `host`.
pub(super) fn check(
    tools: &Tools,
    root: &Path,
    host: &str,
    stop: &Stop,
) -> Result<PathBuf, Trouble> {
    let program = tools.find(root, "gh").ok_or(Trouble::Missing)?;
    let mut cmd = tools.gh(&program, root);
    cmd.args(["auth", "status", "--hostname", host]);
    let status = run(cmd, Keep::First(64 * 1024), TIME, stop).map_err(halted)?;
    if status.code != Some(0) {
        return Err(Trouble::SignedOut(host.into()));
    }
    Ok(program)
}

/// What GitHub says about the repository a remote names.
#[derive(Debug)]
pub(super) struct Home {
    pub head: Repository,
    /// Where pull requests go: the repository itself, or the one it was
    /// forked from.
    pub base: Repository,
    /// The default branches of both.
    pub head_main: String,
    pub base_main: String,
}

/// Asks GitHub about one host through the person's `gh`.
pub(super) struct Gh<'a> {
    pub tools: &'a Tools,
    pub root: &'a Path,
    pub host: &'a str,
    pub program: &'a Path,
    pub stop: &'a Stop,
}

impl Gh<'_> {
    fn call(&self, args: &[&str]) -> Result<Value, Trouble> {
        let mut cmd = self.tools.gh(self.program, self.root);
        cmd.args(args);
        let done = run(cmd, Keep::First(ANSWER), TIME, self.stop).map_err(halted)?;
        if done.code != Some(0) {
            return Err(self.refused(&done));
        }
        serde_json::from_slice(&done.out).map_err(|_| STRANGE.into())
    }

    fn api(&self, args: &[&str]) -> Result<Value, Trouble> {
        self.call(&[&["api", "--hostname", self.host], args].concat())
    }

    fn refused(&self, done: &Done) -> Trouble {
        let text = String::from_utf8_lossy(&done.err);
        let lower = text.to_ascii_lowercase();
        let says = |words: &[&str]| words.iter().any(|word| lower.contains(word));
        if done.code == Some(4) || says(&["http 401", "gh auth login", "bad credentials"]) {
            Trouble::SignedOut(self.host.into())
        } else {
            let text = text.trim();
            Trouble::quoting(
                "GitHub didn’t answer as asked.",
                text.strip_prefix("gh: ").unwrap_or(text),
            )
        }
    }

    pub fn home(&self, repository: &Repository) -> Result<Home, Trouble> {
        let found = self.api(&[&format!("repos/{}", repository.full())])?;
        let read = |value: &Value| {
            let full = value["full_name"].as_str()?;
            let main = value["default_branch"]
                .as_str()
                .filter(|b| branch_name(b))?;
            Some((Repository::named(self.host, full)?, main.to_owned()))
        };
        let (head, head_main) = read(&found).ok_or(STRANGE)?;
        let forked = found["fork"].as_bool() == Some(true);
        let (base, base_main) = if forked {
            read(&found["parent"]).ok_or(STRANGE)?
        } else {
            (head.clone(), head_main.clone())
        };
        Ok(Home {
            head,
            base,
            head_main,
            base_main,
        })
    }

    /// The pull request of this branch: an open one, or else the newest.
    pub fn find(
        &self,
        base: &Repository,
        head: &Repository,
        branch: &str,
    ) -> Result<Option<Pull>, Trouble> {
        let path = format!("repos/{}/pulls", base.full());
        let from = format!("head={}:{branch}", head.owner);
        let args = [
            "--method",
            "GET",
            &path,
            "-f",
            &from,
            "-f",
            "state=all",
            "-f",
            "per_page=20",
        ];
        let found = self.api(&args)?;
        // GitHub leaves out a filter it can't read, so check each row for it.
        let ours = |row: &&Value| {
            let owner = &row["head"]["user"]["login"];
            row["head"]["ref"].as_str() == Some(branch)
                && owner
                    .as_str()
                    .is_some_and(|o| o.eq_ignore_ascii_case(&head.owner))
        };
        let rows = found.as_array().ok_or(STRANGE)?;
        let rows: Option<Vec<Pull>> = rows
            .iter()
            .filter(ours)
            .map(|row| Pull::listed(row, base))
            .collect();
        let rows = rows.ok_or(STRANGE)?;
        Ok(rows
            .into_iter()
            .max_by_key(|pull| (pull.state.open(), pull.number)))
    }
}

fn halted(halt: Halt) -> Trouble {
    match halt {
        Halt::Absent => Trouble::Missing,
        Halt::Stopped => Trouble::Stopped,
        Halt::Slow => SLOW.into(),
        Halt::Endless => STRANGE.into(),
    }
}
