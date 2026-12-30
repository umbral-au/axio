//! Pushes the branch a person works on and opens its pull request, through
//! their own `git` and `gh`. `look` only reads and says what would leave this
//! computer. `carry_out` checks that nothing changed since and then does it.
//! Axio never handles the token that `gh` keeps.
mod control;
mod gh;
mod hook;
pub mod pace;
mod programs;
mod remote;
mod run;
#[cfg(all(test, unix))]
mod tests;

pub use control::{Action, Note, OPEN, Pulls, branch};
#[cfg(all(test, unix))]
pub use gh::Decision;
#[cfg(test)]
pub use gh::sample;
pub use gh::{Pull, State, Words};
pub use run::{Stop, Tools};

use super::write::{self, Own};
use super::{TIME, compare, git, line};
use axio_files::secrets::sensitive;
use axio_protocol::review_text;
use gh::Gh;
use hook::{Hook, hook};
use remote::{Remote, Repository};
use run::{Halt, Keep, run};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const PUSH: Duration = Duration::from_secs(10 * 60);
const LOOK: Duration = Duration::from_secs(30);
const LISTED: usize = 50;
const PROPOSED: usize = 50;
const QUOTED: usize = 240;
const TITLE: usize = 256;
const TEXT: usize = 60_000;

const DETACHED: &str = "Switch to a branch first. Axio pushes a branch, never a loose commit.";
const UNBORN: &str = "Make a first commit before you push.";
const NAMED: &str =
    "Axio can’t pass on this branch name safely. Rename the branch, then try again.";
const COMMITS: &str = "Git could not list the commits of this branch.";
const CHANGED: &str = "The branch, its remote, its hook, the account of gh or the repository on GitHub changed, so nothing was pushed or opened. Look again.";
const UNKNOWN: &str =
    "Axio can’t tell whether the push arrived. Look again before you push once more.";
const STOPPED: &str =
    "Stopped, but the commits could still arrive on GitHub. Look again before you push once more.";
const HOOK: &str = "The pre-push hook stopped the push. Nothing arrived on GitHub.";
const NO_TITLE: &str = "Write a title of up to 256 characters on one line.";
const LONG: &str = "The text is too long for GitHub. Use up to 60,000 bytes.";
const HIDDEN: &str = "The title or text has characters that don’t show. Type that part again.";
const SECRET: &str = "The title or text may hold a credential. Take it out, then send it.";

/// Why something did not happen, with the one next step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    Missing,
    SignedOut(String),
    /// Several remotes and no sign which one the person means.
    Which(Vec<String>),
    Limited,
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
        if text.is_empty() || sensitive("prompt", &text) {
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
            Self::Limited => "GitHub asks for a pause. Axio reads it again later.".into(),
            Self::Stopped => "Stopped. Nothing was pushed or opened.".into(),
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

fn oid(text: &str) -> bool {
    matches!(text.len(), 40 | 64) && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Enough of a commit's ID to find that one.
fn short(id: &str) -> &str {
    id.get(..10).unwrap_or(id)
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

fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

/// The branch on this computer, and how far it is past what GitHub has.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Glance {
    pub branch: String,
    pub head: String,
    /// None when GitHub's newest commit is not part of this branch.
    pub ahead: Option<usize>,
}

/// Reads only this computer. `known` is the newest commit GitHub is known to
/// have.
pub fn glance(root: &Path, known: Option<&str>) -> Option<Glance> {
    let deadline = Instant::now() + TIME;
    let (branch, head) = write::head(root, deadline).ok()?;
    let ahead = known
        .filter(|known| contains(root, &head, known))
        .and_then(|known| count(root, &[&head, "--not", known]).ok());
    Some(Glance {
        branch,
        head,
        ahead,
    })
}

fn contains(root: &Path, head: &str, older: &str) -> bool {
    let args = ["merge-base", "--is-ancestor", older, head];
    let known = oid(older) && oid(head);
    known && git(root, &args, None, 256, Instant::now() + TIME).is_ok_and(|r| r.code == Some(0))
}

fn count(root: &Path, revisions: &[&str]) -> Result<usize, Trouble> {
    let args = [&["rev-list", "--count"], revisions].concat();
    let run = git(root, &args, None, 64, Instant::now() + TIME)?;
    let number = line(&run.out).parse().ok().filter(|_| run.ok);
    number.ok_or(COMMITS.into())
}

struct Commit {
    id: String,
    subject: String,
    body: String,
}

// Newest first.
fn commits(root: &Path, revisions: &[&str], most: usize) -> Result<Vec<Commit>, Trouble> {
    let most = format!("--max-count={most}");
    let args = [
        "log",
        "-z",
        &most,
        "--topo-order",
        "--no-show-signature",
        "--no-notes",
        "--no-decorate",
        "--no-patch",
        "--no-color",
        "--format=%H%n%s%n%b",
    ];
    let args = [&args[..], revisions, &["--"]].concat();
    let run = git(root, &args, None, 1024 * 1024, Instant::now() + TIME)?;
    if !run.ok || run.capped {
        return Err(COMMITS.into());
    }
    let text = String::from_utf8_lossy(&run.out);
    Ok(text
        .split_terminator('\0')
        .map(|commit| {
            let (id, message) = commit.split_once('\n').unwrap_or((commit, ""));
            let (subject, body) = message.split_once('\n').unwrap_or((message, ""));
            Commit {
                id: short(id).into(),
                subject: clean(subject, TITLE - 1),
                body: plain_text(body),
            }
        })
        .collect())
}

// Several lines, without what a person could not see in them.
fn plain_text(text: &str) -> String {
    let text: String = text
        .replace("\r\n", "\n")
        .chars()
        .filter(|c| shows(*c))
        .collect();
    text.trim().to_owned()
}

// The selector and joiner in many emoji change how they look, not what a
// person can read.
fn shows(c: char) -> bool {
    matches!(c, '\n' | '\t' | '\u{fe0f}' | '\u{200d}') || !review_text::hidden(c)
}

/// Where a branch goes. It holds no address, only what that address names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    remote: String,
    print: String,
    pub head: Repository,
    pub base: Repository,
    pub main: String,
    pub public: Option<bool>,
    pub signed: gh::Signed,
}

impl Place {
    fn gh<'a>(&'a self, tools: &'a Tools, root: &'a Path, stop: &'a Stop) -> Gh<'a> {
        Gh {
            tools,
            root,
            host: &self.head.host,
            program: &self.signed.program,
            stop,
        }
    }
}

/// Asks `gh` who it speaks for and GitHub about the repository. Also says
/// whether the branch is a default one.
fn place(tools: &Tools, here: &Local, to: &Remote, stop: &Stop) -> Result<(Place, bool), Trouble> {
    let host = &to.repository.host;
    let signed = gh::check(tools, &here.root, host, stop)?;
    let ask = Gh {
        tools,
        root: &here.root,
        host,
        program: &signed.program,
        stop,
    };
    let home = ask.home(&to.repository)?;
    let is_main = here.branch == home.head_main || here.branch == home.base_main;
    let place = Place {
        remote: to.name.clone(),
        print: to.print.clone(),
        head: home.head,
        base: home.base,
        main: home.base_main,
        public: home.public,
        signed,
    };
    Ok((place, is_main))
}

/// What would leave this computer, for the person to agree to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    root: PathBuf,
    pub place: Place,
    pub branch: String,
    head: String,
    /// Whether the branch on GitHub is behind this one or absent.
    pushes: bool,
    /// The commits that neither this branch nor the main one has there.
    commits: usize,
    /// Whether more may go out, since the remote's newest commits aren't here.
    floor: bool,
    /// The newest of them, each with its ID.
    listed: Vec<String>,
    /// Changed files that are in no commit, and whether there may be more.
    left: (usize, bool),
    hook: Option<Hook>,
    /// The open pull request the commits join, or none for a new one.
    pub pull: Option<Pull>,
    /// What the commits suggest to call a new one.
    pub words: Words,
}

/// What a look at GitHub found. A branch can have a pull request and still
/// have nothing to push.
#[derive(Debug)]
pub struct Looked {
    pub place: Place,
    pub pull: Option<Pull>,
    pub glance: Glance,
    pub plan: Result<Plan, Trouble>,
}

struct Local {
    root: PathBuf,
    branch: String,
    head: String,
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
    let (branch, head) = write::head(&root, deadline)?;
    if branch.is_empty() {
        return Err(DETACHED.into());
    }
    if head.is_empty() {
        return Err(UNBORN.into());
    }
    if !branch_name(&branch) {
        return Err(NAMED.into());
    }
    Ok(Local { root, branch, head })
}

/// Asks this repository, `gh` and GitHub what a push or a new pull request
/// would do. Changes nothing anywhere. `chosen` is a branch and the remote that
/// the person chose for it. `data` says where Axio keeps its own files, which
/// are not counted.
pub fn look(
    tools: &Tools,
    root: &Path,
    chosen: Option<&(String, String)>,
    stop: &Stop,
    data: &dyn Fn() -> Option<PathBuf>,
) -> Result<Looked, Trouble> {
    let here = current(root)?;
    let root = &here.root;
    let to = remote::choose(tools, root, &here.branch, here.remote(chosen))?;
    let (place, is_main) = place(tools, &here, &to, stop)?;
    let ask = place.gh(tools, root, stop);
    let found = if is_main {
        None
    } else {
        ask.find(&place.base, &place.head, &here.branch)?
    };
    let pull = match found {
        Some(pull) => Some(ask.view(&place.base, pull.number)?),
        None => None,
    };
    let glance = glance(root, pull.as_ref().map(|p| p.head.as_str())).ok_or(COMMITS)?;
    let plan = if is_main {
        Err(Trouble::Said(format!(
            "{} is the branch that pull requests go into. Start another branch for your work first.",
            here.branch
        )))
    } else {
        plan(tools, &here, &to, &place, pull.as_ref(), stop, data)
    };
    Ok(Looked {
        place,
        pull,
        glance,
        plan,
    })
}

fn plan(
    tools: &Tools,
    here: &Local,
    to: &Remote,
    place: &Place,
    pull: Option<&Pull>,
    stop: &Stop,
    data: &dyn Fn() -> Option<PathBuf>,
) -> Result<Plan, Trouble> {
    let Local { root, branch, head } = here;
    let pull = pull.filter(|pull| pull.state.open()).cloned();
    let names = [branch.as_str(), &place.main];
    let [there, main] = tips(tools, root, to, names, stop)?;
    if let Some(there) = &there
        && !contains(root, head, there)
    {
        return Err(ahead_of_us(branch));
    }
    // Only what the remote has right now counts as there. Its old names on
    // this computer may say too much, so they give no more than a lower bound.
    // A commit contains itself, unless it isn’t here at all.
    let main = main.filter(|id| contains(root, id, id));
    let old = there.is_none() && main.is_none();
    let old = old.then(|| copy(root, place)).flatten();
    let mut leaving = vec![head.as_str(), "--not"];
    leaving.extend(
        [&there, &main, &old]
            .into_iter()
            .flatten()
            .map(String::as_str),
    );
    let pushes = there.as_ref() != Some(head);
    let leaves = count(root, &leaving)?;
    if pull.is_some() && !pushes {
        return Err(Trouble::Said(format!(
            "GitHub already has every commit of {branch}. Commit your changes first."
        )));
    }
    let own = main.clone().or_else(|| base(root, place));
    let own = own.map(|base| [head.clone(), "--not".into(), base]);
    let own: Vec<&str> = match &own {
        Some(own) => own.iter().map(String::as_str).collect(),
        None => leaving.clone(),
    };
    if pull.is_none() && count(root, &own)? == 0 {
        return Err(Trouble::Said(format!(
            "{branch} has no commits that {} doesn’t have. Commit your changes first.",
            place.main
        )));
    }
    let listed = if leaves == 0 {
        Vec::new()
    } else {
        let list = commits(root, &leaving, LISTED)?;
        list.iter()
            .map(|commit| format!("• {} {}", commit.id, commit.subject))
            .collect()
    };
    Ok(Plan {
        root: root.clone(),
        place: place.clone(),
        branch: branch.clone(),
        head: head.clone(),
        pushes,
        commits: leaves,
        floor: old.is_some(),
        listed,
        left: left(root, data)?,
        hook: hook(tools, root)?,
        pull,
        words: propose(commits(root, &own, PROPOSED)?),
    })
}

fn ahead_of_us(branch: &str) -> Trouble {
    Trouble::Said(format!(
        "{branch} on GitHub has commits that yours doesn’t have, so nothing was changed. Bring them in with git pull, then look again."
    ))
}

// Where this computer last saw the branch that a pull request goes into.
fn copy(root: &Path, place: &Place) -> Option<String> {
    commit(
        root,
        &format!("refs/remotes/{}/{}", place.remote, place.main),
    )
}

fn base(root: &Path, place: &Place) -> Option<String> {
    copy(root, place).or_else(|| commit(root, &format!("refs/heads/{}", place.main)))
}

fn commit(root: &Path, name: &str) -> Option<String> {
    let args = ["show-ref", "--verify", "--hash", name];
    let run = git(root, &args, None, 256, Instant::now() + TIME).ok()?;
    Some(line(&run.out)).filter(|id| run.ok && oid(id))
}

fn left(root: &Path, data: &dyn Fn() -> Option<PathBuf>) -> Result<(usize, bool), Trouble> {
    let changes = compare(root, super::Scope::All, None, data().as_deref())?;
    let unlisted = changes.withheld + changes.unsupported + changes.hidden + changes.beyond;
    let mut names: Vec<_> = changes.files.iter().map(|file| &file.path).collect();
    names.dedup();
    Ok((names.len() + unlisted, changes.truncated))
}

// The oldest commit usually says what a branch is for.
fn propose(mut list: Vec<Commit>) -> Words {
    list.reverse();
    let title = list.first().map(|c| c.subject.clone()).unwrap_or_default();
    let text = match &mut list[..] {
        [only] => std::mem::take(&mut only.body),
        many => {
            let lines: Vec<_> = many.iter().map(|c| format!("- {}", c.subject)).collect();
            lines.join("\n")
        }
    };
    Words {
        title,
        text,
        draft: true,
    }
}

/// Checks what a person has typed for a new pull request.
pub fn check_words(words: &Words) -> Result<(), &'static str> {
    let all = || words.title.chars().chain(words.text.chars());
    if words.title.trim().is_empty()
        || words.title.chars().count() > TITLE
        || words.title.contains(['\n', '\r', '\t'])
    {
        Err(NO_TITLE)
    } else if words.text.len() > TEXT {
        Err(LONG)
    } else if !all().all(shows) {
        Err(HIDDEN)
    } else if [&words.title, &words.text]
        .iter()
        .any(|text| sensitive("prompt", text))
    {
        Err(SECRET)
    } else {
        Ok(())
    }
}

impl Plan {
    /// What leaves this computer and where it goes, a line each. Names at most
    /// `most` commits.
    pub fn says(&self, most: usize) -> Vec<String> {
        let place = &self.place;
        let folder = self.root.file_name().unwrap_or_default();
        let to = format!("{} on {}", place.head.full(), place.head.host);
        let mut lines = vec![
            format!(
                "From: {} in the folder {}, at commit {}.",
                self.branch,
                clean(&folder.to_string_lossy(), QUOTED),
                short(&self.head)
            ),
            match place.public {
                Some(true) => format!(
                    "To: {} in {to}, which is public. Everyone can read it.",
                    self.branch
                ),
                Some(false) => format!("To: {} in {to}, which is private.", self.branch),
                None => format!(
                    "To: {} in {to}. Axio can’t tell whether that is public.",
                    self.branch
                ),
            },
            match self.commits {
                0 if self.pushes => {
                    "No commit was found that is new there, only the branch.".into()
                }
                0 => "These commits are on GitHub already.".into(),
                1 if self.floor => "At least 1 commit goes out:".into(),
                1 => "1 commit goes out:".into(),
                n if self.floor => format!("At least {n} commits go out:"),
                n => format!("{n} commits go out:"),
            },
        ];
        lines.extend(self.listed.iter().take(most).cloned());
        let more = self.commits.saturating_sub(self.listed.len().min(most));
        if more > 0 {
            lines.push(format!("and {more} more"));
        }
        lines.push(match &self.pull {
            Some(pull) => format!("They join pull request #{} into {}.", pull.number, pull.base),
            None if place.base == place.head => format!(
                "The pull request asks to merge them into {}. Its title and text go to GitHub too.",
                place.main
            ),
            None => format!(
                "The pull request opens in {}, which yours was forked from, and asks to merge them into {}. Its title and text go there too.",
                place.base.full(),
                place.main
            ),
        });
        if self.left != (0, false) {
            let (files, more) = self.left;
            lines.push(format!(
                "Not committed, so staying on this computer: {}{}.",
                if more { "at least " } else { "" },
                plural(files, "changed file")
            ));
        }
        if let Some(hook) = self.hook.as_ref().filter(|_| self.pushes) {
            lines.push(format!(
                "First Git runs this repository’s pre-push hook, a program that can do whatever you can: {}.",
                hook.names.join(", ")
            ));
        }
        lines.push(format!(
            "gh {} is signed in as {}.",
            place.signed.version, place.signed.account
        ));
        lines
    }

    /// The question before anything leaves, and all there is to know for it.
    pub fn question(&self) -> (String, String) {
        let title = match &self.pull {
            Some(pull) if self.commits == 0 => {
                format!("Push {} to pull request #{}?", self.branch, pull.number)
            }
            Some(pull) => format!("Push {} to pull request #{}?", self.leaving(), pull.number),
            None if self.pushes => format!("Push {} and open a pull request?", self.branch),
            None => format!("Open a pull request for {}?", self.branch),
        };
        (title, self.says(LISTED).join("\n"))
    }

    fn leaving(&self) -> String {
        let least = if self.floor { "at least " } else { "" };
        format!("{least}{}", plural(self.commits, "commit"))
    }

    /// The name of the button that leads to the question.
    pub fn verb(&self) -> String {
        match &self.pull {
            Some(_) if self.commits == 0 => "Push".into(),
            Some(_) => format!("Push {}", self.leaving()),
            None => self.yes().into(),
        }
    }

    /// The answer that agrees to it. The question itself has the numbers.
    fn yes(&self) -> &'static str {
        match &self.pull {
            Some(_) => "Push",
            None if self.pushes => "Push and open",
            None => "Open pull request",
        }
    }

    /// What is left of it once the commits have arrived.
    fn pushed(&mut self) {
        self.pushes = false;
        self.commits = 0;
        self.listed.clear();
    }

    // The answer is only good for exactly what the person saw.
    fn holds(&self, tools: &Tools) -> Result<bool, Trouble> {
        let here = current(&self.root)?;
        let to = remote::choose(tools, &here.root, &here.branch, Some(&self.place.remote))?;
        Ok(here.root == self.root
            && here.branch == self.branch
            && here.head == self.head
            && to.print == self.place.print
            && hook(tools, &self.root)? == self.hook)
    }

    // The same for what gh and GitHub said. They take their time to answer, so
    // this computer is checked after them.
    fn stands(&self, tools: &Tools, stop: &Stop) -> Result<bool, Trouble> {
        let here = current(&self.root)?;
        let to = remote::choose(tools, &here.root, &here.branch, Some(&self.place.remote))?;
        // A server that the person never saw is not asked.
        if to.print != self.place.print {
            return Ok(false);
        }
        let (now, is_main) = place(tools, &here, &to, stop)?;
        Ok(!is_main && now == self.place && self.holds(tools)?)
    }
}

/// What was done, in words. Pushing and opening are two results.
#[derive(Debug)]
pub enum Done {
    /// The pull request as it is now.
    All { pull: Box<Pull>, say: String },
    /// The commits are on GitHub, but there is no pull request that Axio knows
    /// of. Trying again looks for one first.
    Pushed { say: String, why: Trouble },
}

impl Done {
    fn all(pull: Pull, say: String) -> Self {
        let pull = Box::new(pull);
        Self::All { pull, say }
    }
}

/// Does what the person agreed to: pushes, and opens a pull request if `words`
/// has one. Looks for an open one first, so there are never two. `own` says
/// what Git may use when it notes in the settings of the repository where the
/// branch went.
pub fn carry_out(
    tools: &Tools,
    plan: &Plan,
    words: Option<&Words>,
    stop: &Stop,
    own: &dyn Fn(&Path) -> Own,
) -> Result<Done, Trouble> {
    if let Some(words) = words {
        check_words(words)?;
    }
    if !plan.holds(tools)? {
        return Err(CHANGED.into());
    }
    let Place {
        head, base, main, ..
    } = &plan.place;
    let ask = plan.place.gh(tools, &plan.root, stop);
    let open = |ask: &Gh| {
        let found = ask.find(base, head, &plan.branch);
        found.map(|pull| pull.filter(|pull| pull.state.open()))
    };
    match (open(&ask)?, &plan.pull) {
        (Some(pull), None) => {
            let say = format!(
                "{} already has pull request #{}, so nothing was {}.",
                plan.branch,
                pull.number,
                if plan.pushes {
                    "pushed or opened"
                } else {
                    "opened"
                }
            );
            return Ok(Done::all(ask.view(base, pull.number).unwrap_or(pull), say));
        }
        (now, Some(before)) if now.as_ref().map(|p| p.number) != Some(before.number) => {
            return Err(Trouble::Said(format!(
                "Pull request #{} is no longer open. Nothing was pushed. Look again.",
                before.number
            )));
        }
        _ => {}
    }
    if !plan.stands(tools, stop)? {
        return Err(CHANGED.into());
    }
    if plan.pushes {
        push(tools, plan, stop, own)?;
    }
    let to = head.full();
    let pushed = match plan.commits {
        0 => format!("Pushed {} to {to}", plan.branch),
        _ => format!("Pushed {} to {to}", plan.leaving()),
    };
    // Whatever was asked for has happened. A late Stop only leaves out details.
    let ask = Gh {
        stop: &Stop::default(),
        ..ask
    };
    if let Some(before) = &plan.pull {
        // What GitHub said before belongs to the commit before.
        let after = Pull {
            head: plan.head.clone(),
            merges: None,
            review: None,
            checks: gh::Checks::default(),
            ..before.clone()
        };
        return Ok(Done::all(
            ask.view(base, before.number).unwrap_or(after),
            format!("{pushed}, for pull request #{}.", before.number),
        ));
    }
    let Some(words) = words else {
        return Err(NO_TITLE.into());
    };
    let created = if stop.asked() {
        Err(Trouble::Stopped)
    } else {
        let ask = plan.place.gh(tools, &plan.root, stop);
        ask.open((base, main), (head, &plan.branch), words)
    };
    // An error can also mean that GitHub did it and the answer got lost.
    let pull = match created {
        Ok(pull) => pull,
        Err(trouble) => match open(&ask) {
            Ok(Some(pull)) => pull,
            found => {
                return Ok(Done::Pushed {
                    say: not_opened(plan, &trouble, found.is_ok()),
                    why: trouble,
                });
            }
        },
    };
    let opened = format!("pull request #{} in {}.", pull.number, base.full());
    Ok(Done::all(
        ask.view(base, pull.number).unwrap_or(pull),
        if plan.pushes {
            format!("{pushed} and opened {opened}")
        } else {
            format!("Opened {opened}")
        },
    ))
}

fn not_opened(plan: &Plan, trouble: &Trouble, sure: bool) -> String {
    let pushed = if plan.pushes { "Pushed. " } else { "" };
    match trouble {
        Trouble::Stopped if sure => {
            format!("{pushed}You stopped before the pull request was opened.")
        }
        trouble if sure => format!(
            "{pushed}The pull request couldn’t be opened: {}",
            trouble.say()
        ),
        trouble => format!(
            "{pushed}Axio can’t tell whether the pull request was opened: {}",
            trouble.say()
        ),
    }
}

/// The newest commit that the place that gets a push has for each of these
/// branches. The first is the one to push.
fn tips<const N: usize>(
    tools: &Tools,
    root: &Path,
    to: &Remote,
    branches: [&str; N],
    stop: &Stop,
) -> Result<[Option<String>; N], Trouble> {
    let names = branches.map(|branch| format!("refs/heads/{branch}"));
    let asked: Vec<_> = names
        .iter()
        .flat_map(|name| [name.clone(), format!("{name}/HEAD")])
        .collect();
    let cmd = to.list(tools, root, &asked);
    let done = match run(cmd, None, Keep::First(64 * 1024), LOOK, stop) {
        Ok(done) => done,
        Err(Halt::Stopped) => return Err(Trouble::Stopped),
        Err(_) => return Err("Git could not read the remote. Check your connection.".into()),
    };
    if done.code != Some(0) {
        return Err(refused(&String::from_utf8_lossy(&done.err)));
    }
    let text = String::from_utf8_lossy(&done.out);
    let rows: Vec<_> = text
        .lines()
        .filter_map(|row| row.split_once('\t'))
        .collect();
    if !rows.iter().all(|(id, _)| oid(id)) {
        return Err("Git could not read the remote.".into());
    }
    // Git would push to one of these if the branch itself isn’t there.
    if let Some(name) = names.first() {
        let mistaken = ["refs/", "refs/tags/", "refs/heads/", "refs/remotes/"]
            .map(|start| format!("{start}{name}"));
        let head = format!("{}/HEAD", mistaken[3]);
        let row = rows
            .iter()
            .find(|(_, found)| *found == head || mistaken.iter().any(|m| m == found));
        if let Some((_, found)) = row {
            return Err(Trouble::Said(format!(
                "GitHub has something called {found}, which Git can take for a branch of yours. Nothing was pushed. Rename or delete it there first."
            )));
        }
    }
    Ok(names.map(|name| {
        let row = rows.iter().find(|(_, found)| *found == name);
        row.map(|(id, _)| (*id).to_owned())
    }))
}

// Pushes the one reviewed commit to the one reviewed branch. Git itself
// refuses if the remote has other commits, since nothing here forces it.
fn push(
    tools: &Tools,
    plan: &Plan,
    stop: &Stop,
    own: &dyn Fn(&Path) -> Own,
) -> Result<(), Trouble> {
    // A branch can be called like the ID, but not like this.
    let to = format!("{}^0:refs/heads/{}", plan.head, plan.branch);
    let mut cmd = tools.git(&plan.root);
    // A person's settings must not add anything the review didn't name.
    cmd.args(["-c", "push.pushOption="]).args([
        "push",
        "--porcelain",
        "--no-progress",
        "--no-follow-tags",
        "--no-signed",
        "--recurse-submodules=no",
        "--",
        &plan.place.remote,
        &to,
    ]);
    let result = run(cmd, None, Keep::Last(64 * 1024), PUSH, stop);
    let trouble = match &result {
        Ok(done) if done.code == Some(0) => None,
        Ok(done) => {
            let (out, err) = (
                String::from_utf8_lossy(&done.out),
                String::from_utf8_lossy(&done.err),
            );
            if let Some(certain) = answer(plan, &out, &err) {
                return Err(certain);
            }
            Some(refused(&err))
        }
        Err(Halt::Absent) => return Err("Git is not available.".into()),
        Err(_) => Some(STOPPED.into()),
    };
    if let Some(trouble) = trouble {
        // It may have arrived all the same, so ask rather than guess.
        match arrived(tools, plan) {
            Some(true) => {}
            Some(false) => return Err(trouble),
            None => return Err(UNKNOWN.into()),
        }
    }
    follow(plan, own);
    Ok(())
}

// Whether the place that got the push has the commit. None if that can’t be
// told, also because the remote leads somewhere else by now.
fn arrived(tools: &Tools, plan: &Plan) -> Option<bool> {
    let Plan {
        root,
        place,
        branch,
        head,
        ..
    } = plan;
    let to = remote::choose(tools, root, branch, Some(&place.remote)).ok()?;
    if to.print != place.print {
        return None;
    }
    let [there] = tips(tools, root, &to, [branch.as_str()], &Stop::default()).ok()?;
    Some(there.as_ref() == Some(head))
}

// Refusals that leave no doubt about what the remote has.
fn answer(plan: &Plan, out: &str, err: &str) -> Option<Trouble> {
    let row = out.lines().rev().find(|row| row.starts_with("!\t"));
    if let Some(row) = row {
        if row.contains("[rejected]") {
            return Some(ahead_of_us(&plan.branch));
        }
        if !row.contains("[remote rejected]") {
            return None;
        }
        let words: Vec<_> = err
            .lines()
            .filter_map(|line| line.strip_prefix("remote:"))
            .chain(row.rsplit('\t').next())
            .collect();
        let start = format!("{} refused the push.", plan.place.head.full());
        return Some(Trouble::quoting(&start, &words.join(" ")));
    }
    let hooked = plan.hook.is_some()
        && !out.lines().any(|row| row.starts_with("To "))
        && err.contains("failed to push some refs");
    hooked.then(|| {
        let words: Vec<_> = err
            .lines()
            .filter(|line| !line.trim().is_empty() && !line.contains("failed to push some refs"))
            .collect();
        let last = words[words.len().saturating_sub(3)..].join(" ");
        Trouble::quoting(HOOK, &last)
    })
}

fn refused(err: &str) -> Trouble {
    let lower = err.to_ascii_lowercase();
    let says = |words: &[&str]| words.iter().any(|word| lower.contains(word));
    if says(&[
        "could not read username",
        "could not read password",
        "terminal prompts disabled",
        "authentication failed",
    ]) {
        "Git can’t sign in to this remote. Run gh auth setup-git in a terminal, then try again."
            .into()
    } else if says(&["permission denied (", "host key verification failed"]) {
        "The remote didn’t accept this computer’s SSH key. Run git fetch in a terminal to see why."
            .into()
    } else {
        Trouble::quoting("Git could not reach the remote.", err)
    }
}

// Makes a later git pull and git push in a terminal find the same branch. In a
// fork's checkout the branch may follow another remote on purpose.
fn follow(plan: &Plan, own: &dyn Fn(&Path) -> Own) {
    let key = |name: &str| format!("branch.{}.{name}", plan.branch);
    let args = ["config", "--get", &key("remote")];
    let now = git(&plan.root, &args, None, 4096, Instant::now() + TIME);
    let Ok(now) = now.map(|run| line(&run.out)) else {
        return;
    };
    if now.is_empty() || now == "." || now == plan.place.remote {
        let name = format!("refs/heads/{}", plan.branch);
        let set =
            |key: &str, value: &str| write::run(&plan.root, &["config", key, value], None, own);
        // The push is done, and Git says itself when a branch has no upstream.
        let _ = set(&key("remote"), &plan.place.remote).and_then(|()| set(&key("merge"), &name));
    }
}

/// What a repeated read found.
#[derive(Debug, PartialEq, Eq)]
pub struct Seen {
    pub pull: Option<Pull>,
    pub glance: Glance,
}

/// Reads the state again. None if the branch now goes to a place that the
/// person has not agreed to ask about.
pub fn read(
    tools: &Tools,
    root: &Path,
    place: &Place,
    chosen: Option<&(String, String)>,
    last: Option<(&str, &Pull)>,
    stop: &Stop,
) -> Result<Option<Seen>, Trouble> {
    let here = current(root)?;
    let to = match remote::choose(tools, &here.root, &here.branch, here.remote(chosen)) {
        Err(Trouble::Which(_)) => return Ok(None),
        to => to?,
    };
    if to.print != place.print {
        return Ok(None);
    }
    let ask = place.gh(tools, &here.root, stop);
    let known = last
        .filter(|(branch, pull)| *branch == here.branch && pull.state.open())
        .map(|(_, pull)| pull.number);
    let number = match known {
        Some(number) => Some(number),
        None if here.branch == place.main => None,
        None => {
            let found = ask.find(&place.base, &place.head, &here.branch)?;
            found.map(|pull| pull.number)
        }
    };
    let pull = match number {
        Some(number) => Some(ask.view(&place.base, number)?),
        None => None,
    };
    let known = pull.as_ref().map(|pull| pull.head.as_str());
    let glance = glance(&here.root, known).ok_or(COMMITS)?;
    Ok(Some(Seen { pull, glance }))
}
