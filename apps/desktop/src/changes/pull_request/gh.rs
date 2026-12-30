//! What Axio asks `gh`, and what it takes from the answers. All of it comes
//! from outside, so nothing is used before its kind and length are checked.
use super::remote::Repository;
use super::run::{Done, Halt, Keep, Stop, Tools, run};
use super::{Trouble, branch_name, clean, oid, plural, short};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;

const TIME: Duration = Duration::from_secs(30);
const ANSWER: usize = 2 * 1024 * 1024;
const TITLE: usize = 200;
const NAME: usize = 80;
const ADDRESS: usize = 2048;
const BROKEN: usize = 20;
const VIEW: &str = "number,title,url,state,isDraft,mergeable,reviewDecision,baseRefName,headRefOid,statusCheckRollup";

const STRANGE: &str = "gh answered in a way Axio doesn’t understand. Update gh, then try again.";
const SLOW: &str = "gh took too long. Check your connection, then try again.";

/// A usable `gh`, and who it speaks for. Its token never comes here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signed {
    pub(super) program: PathBuf,
    pub version: String,
    pub account: String,
}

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Approved,
    Changes,
    Waiting,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Broken {
    pub name: String,
    pub address: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Checks {
    pub passed: usize,
    pub running: usize,
    pub failed: usize,
    pub skipped: usize,
    /// The first of those that failed.
    pub broken: Vec<Broken>,
}

impl Checks {
    /// The one thing worth knowing at a glance.
    pub fn summary(&self) -> Option<String> {
        let ended = self.passed + self.skipped;
        Some(if self.failed > 0 {
            format!("{} failing", plural(self.failed, "check"))
        } else if self.running > 0 {
            format!("Checks running · {ended} of {}", ended + self.running)
        } else if self.passed > 1 && self.skipped == 0 {
            format!("All {} checks passed", self.passed)
        } else if self.passed > 0 {
            format!("{} passed", plural(self.passed, "check"))
        } else if self.skipped > 0 {
            format!("{} skipped", plural(self.skipped, "check"))
        } else {
            return None;
        })
    }

    /// Every number, for a screen reader and the pointer.
    pub fn all(&self) -> String {
        let parts: Vec<String> = [
            (self.passed, "passed"),
            (self.running, "running"),
            (self.failed, "failed"),
            (self.skipped, "skipped"),
        ]
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, word)| format!("{n} {word}"))
        .collect();
        if parts.is_empty() {
            "No checks".into()
        } else {
            format!("Checks: {}", parts.join(", "))
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pull {
    pub number: u64,
    pub title: String,
    pub address: Option<String>,
    pub state: State,
    pub base: String,
    /// Full ID of the newest commit GitHub has, or empty if it did not say.
    pub head: String,
    /// Whether GitHub can merge it, once GitHub has worked that out.
    pub merges: Option<bool>,
    pub review: Option<Decision>,
    pub checks: Checks,
}

impl Pull {
    /// How the checks stand, and which commit they are about.
    pub fn checked(&self) -> Option<String> {
        let summary = self.checks.summary()?;
        Some(match short(&self.head) {
            "" => summary,
            commit => format!("{summary} on {commit}"),
        })
    }

    /// What stands between an open pull request and its merge.
    pub fn needs(&self) -> Option<String> {
        if self.merges == Some(false) {
            return Some(format!("Conflicts with {}", self.base));
        }
        let word = match self.review? {
            Decision::Approved => "Approved",
            Decision::Changes => "Changes requested",
            Decision::Waiting => "Waiting for review",
        };
        Some(word.into())
    }

    // The shape of `gh pr view --json`.
    pub(super) fn viewed(value: &Value, of: &Repository) -> Option<Self> {
        let draft = value["isDraft"].as_bool().unwrap_or(false);
        Some(Self {
            state: match value["state"].as_str()? {
                "OPEN" if draft => State::Draft,
                "OPEN" => State::Open,
                "MERGED" => State::Merged,
                "CLOSED" => State::Closed,
                _ => return None,
            },
            merges: match value["mergeable"].as_str() {
                Some("MERGEABLE") => Some(true),
                Some("CONFLICTING") => Some(false),
                _ => None,
            },
            review: match value["reviewDecision"].as_str() {
                Some("APPROVED") => Some(Decision::Approved),
                Some("CHANGES_REQUESTED") => Some(Decision::Changes),
                Some("REVIEW_REQUIRED") => Some(Decision::Waiting),
                _ => None,
            },
            checks: checks(&value["statusCheckRollup"], of),
            ..Self::common(
                value,
                &value["url"],
                &value["baseRefName"],
                &value["headRefOid"],
                of,
            )?
        })
    }

    // The shape of GitHub's own interface, which knows less.
    fn listed(value: &Value, of: &Repository) -> Option<Self> {
        let draft = value["draft"].as_bool().unwrap_or(false);
        Some(Self {
            state: match value["state"].as_str()? {
                "open" if draft => State::Draft,
                "open" => State::Open,
                "closed" if value["merged_at"].is_string() => State::Merged,
                "closed" => State::Closed,
                _ => return None,
            },
            ..Self::common(
                value,
                &value["html_url"],
                &value["base"]["ref"],
                &value["head"]["sha"],
                of,
            )?
        })
    }

    fn common(
        value: &Value,
        address: &Value,
        base: &Value,
        head: &Value,
        of: &Repository,
    ) -> Option<Self> {
        let text = |value: &Value, limit| clean(value.as_str().unwrap_or_default(), limit);
        let number = value["number"].as_u64().filter(|n| *n > 0)?;
        let own =
            |address: &&str| page(address, of).is_some_and(|rest| rest == format!("pull/{number}"));
        Some(Self {
            number,
            title: text(&value["title"], TITLE),
            address: address.as_str().filter(own).map(Into::into),
            state: State::Closed,
            base: text(base, NAME),
            head: head.as_str().filter(|h| oid(h)).unwrap_or_default().into(),
            merges: None,
            review: None,
            checks: Checks::default(),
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
        base: "main".into(),
        head: "a".repeat(40),
        merges: None,
        review: None,
        checks: Checks::default(),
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

fn checks(list: &Value, of: &Repository) -> Checks {
    // A check that ran again is listed twice. Its last start counts.
    let mut rows: Vec<(String, &str, &Value)> = Vec::new();
    for row in list.as_array().into_iter().flatten() {
        let name = [&row["name"], &row["context"]]
            .into_iter()
            .find_map(Value::as_str);
        let name = clean(name.unwrap_or_default(), NAME);
        let key = format!(
            "{}\n{name}",
            row["workflowName"].as_str().unwrap_or_default()
        );
        let start = row["startedAt"].as_str().unwrap_or_default();
        match rows.iter_mut().find(|(other, ..)| *other == key) {
            Some(old) if old.1 <= start => *old = (key, start, row),
            Some(_) => {}
            None => rows.push((key, start, row)),
        }
    }
    let mut found = Checks::default();
    for (key, _, row) in rows {
        let word = |field: &str| row[field].as_str().unwrap_or_default();
        // A commit status has only a state. A check run has two fields.
        let result = match (word("status"), word("conclusion"), word("state")) {
            ("", "", state) => state,
            ("COMPLETED", conclusion, _) => conclusion,
            _ => "PENDING",
        };
        match result {
            "SUCCESS" => found.passed += 1,
            "NEUTRAL" | "SKIPPED" => found.skipped += 1,
            "PENDING" | "EXPECTED" => found.running += 1,
            // A word that Axio doesn't know is no success.
            _ => {
                found.failed += 1;
                if found.broken.len() < BROKEN {
                    let name = key.split_once('\n').map_or("", |(_, name)| name);
                    let address = [&row["detailsUrl"], &row["targetUrl"]]
                        .into_iter()
                        .find_map(Value::as_str);
                    found.broken.push(Broken {
                        name: if name.is_empty() { "a check" } else { name }.into(),
                        address: address.filter(|a| page(a, of).is_some()).map(Into::into),
                    });
                }
            }
        }
    }
    found
}

/// Finds `gh`, its version and whether it is signed in to `host`.
pub(super) fn check(
    tools: &Tools,
    root: &Path,
    host: &str,
    stop: &Stop,
) -> Result<Signed, Trouble> {
    let program = tools.find(root, "gh").ok_or(Trouble::Missing)?;
    let ask = |args: &[&str]| {
        let mut cmd = tools.gh(&program, root);
        cmd.args(args);
        run(cmd, None, Keep::First(64 * 1024), TIME, stop).map_err(halted)
    };
    let version = ask(&["--version"])?;
    let version = String::from_utf8_lossy(&version.out)
        .strip_prefix("gh version ")
        .and_then(|rest| rest.split_whitespace().next())
        .map(|v| clean(v, 40))
        .ok_or(STRANGE)?;
    let status = ask(&["auth", "status", "--hostname", host])?;
    if status.code != Some(0) {
        return Err(Trouble::SignedOut(host.into()));
    }
    // Older versions write this to the other stream.
    let account = [&status.out, &status.err]
        .into_iter()
        .find_map(|text| account(&String::from_utf8_lossy(text)));
    Ok(Signed {
        program,
        version,
        account: account.ok_or(STRANGE)?,
    })
}

// "Logged in to HOST account NAME (keyring)", or "as NAME" in older versions.
// With several accounts, the one in use is marked on a line of its own.
fn account(status: &str) -> Option<String> {
    let mut found = None;
    let mut last = None;
    for line in status.lines() {
        if let Some((_, rest)) = line.split_once("Logged in to ") {
            let mut words = rest.split_whitespace().skip(1);
            last = words
                .next()
                .filter(|word| matches!(*word, "account" | "as"))
                .and_then(|_| words.next())
                .filter(|name| {
                    name.len() <= 100
                        && name
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
                })
                .map(str::to_owned);
            found = found.or_else(|| last.clone());
        } else if line.trim() == "- Active account: true" && last.is_some() {
            return last;
        }
    }
    found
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
    /// Whether everybody can read what is pushed.
    pub public: Option<bool>,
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
    fn call(&self, args: &[&str], input: Option<Value>) -> Result<Value, Trouble> {
        let mut cmd = self.tools.gh(self.program, self.root);
        cmd.args(args);
        let input = input.map(|v| v.to_string().into_bytes());
        let done = run(cmd, input, Keep::First(ANSWER), TIME, self.stop).map_err(halted)?;
        if done.code != Some(0) {
            return Err(self.refused(&done));
        }
        serde_json::from_slice(&done.out).map_err(|_| STRANGE.into())
    }

    fn api(&self, args: &[&str], input: Option<Value>) -> Result<Value, Trouble> {
        self.call(&[&["api", "--hostname", self.host], args].concat(), input)
    }

    fn refused(&self, done: &Done) -> Trouble {
        let text = String::from_utf8_lossy(&done.err);
        let lower = text.to_ascii_lowercase();
        let says = |words: &[&str]| words.iter().any(|word| lower.contains(word));
        if says(&["rate limit", "http 429"]) {
            Trouble::Limited
        } else if done.code == Some(4) || says(&["http 401", "gh auth login", "bad credentials"]) {
            Trouble::SignedOut(self.host.into())
        } else {
            let text = text.trim();
            Trouble::quoting(
                "GitHub didn’t do that.",
                text.strip_prefix("gh: ").unwrap_or(text),
            )
        }
    }

    pub fn home(&self, repository: &Repository) -> Result<Home, Trouble> {
        let found = self.api(&[&format!("repos/{}", repository.full())], None)?;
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
            public: found["private"].as_bool().map(|private| !private),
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
        let found = self.api(&args, None)?;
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

    pub fn view(&self, base: &Repository, number: u64) -> Result<Pull, Trouble> {
        let repository = format!("{}/{}", self.host, base.full());
        let number_text = number.to_string();
        let args = ["pr", "view", &number_text, "--repo", &repository];
        let found = self.call(&[&args[..], &["--json", VIEW]].concat(), None)?;
        Pull::viewed(&found, base)
            .filter(|pull| pull.number == number)
            .ok_or(STRANGE.into())
    }

    /// Opens a pull request. The words go through standard input, since other
    /// programs of this computer can read a command line.
    pub fn open(
        &self,
        base: (&Repository, &str),
        head: (&Repository, &str),
        words: &Words,
    ) -> Result<Pull, Trouble> {
        let path = format!("repos/{}/pulls", base.0.full());
        let body = json!({
            "title": words.title,
            "body": words.text,
            "head": format!("{}:{}", head.0.owner, head.1),
            "base": base.1,
            "draft": words.draft,
        });
        let found = self.api(&["--method", "POST", &path, "--input", "-"], Some(body))?;
        Pull::listed(&found, base.0).ok_or(STRANGE.into())
    }
}

/// What the person has written for a new pull request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Words {
    pub title: String,
    pub text: String,
    pub draft: bool,
}

fn halted(halt: Halt) -> Trouble {
    match halt {
        Halt::Absent => Trouble::Missing,
        Halt::Stopped => Trouble::Stopped,
        Halt::Slow => SLOW.into(),
        Halt::Endless => STRANGE.into(),
    }
}
