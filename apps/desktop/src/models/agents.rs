//! The other coding agents that can work in a chat: programs that the user
//! installed and signed in to. The bundled CLI looks for them and asks each
//! for its version and sign-in when the user opens the list, chooses
//! Check again or tries to send without a model. A send to another
//! agent checks that program again before starting the turn.
use super::*;
use crate::agent::{Mode, Who};
mod plan;
use axio_protocol::review_text::hidden;
pub use plan::Plan;
use serde_json::{Value, json};
use std::{ffi::OsString, sync::Arc};
mod list;

const ARGS: [&str; 2] = ["agents", "--json"];
// Two launcher questions may take ten seconds each. Version and
// sign-in then run together for up to ten more. Allow for startup and cleanup.
const LIST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(45);
const LIST_BYTES: usize = 256 * 1024;
const MOST: usize = 32;
/// The longest name, in bytes, that a turn's folder can hold.
const NAME: usize = 100;
/// The folder of the made-up programs in a window trial.
#[cfg(any(test, feature = "navigation-trial"))]
const TRIAL: &str = "AXIO_TRIAL_AGENTS";
const PROGRAM: usize = 4096;
/// What a turn that asks means for an agent which Axio does not hold back.
pub const ASKS: &str =
    "Axio shows you what this agent asks. It may do other things without asking.";
pub const REMEMBERED: &str = "Axio remembers your answer for this chat. It asks again if the program’s place changes or the agent reports a different kind of account or plan. Axio can see only the account type and plan the agent reports. It can’t tell two accounts on the same plan apart.";
const BAD: &str = "Axio’s list of other agents was not understood.";

/// Who works in a chat, if not Axio's own agent. The id says which agent it
/// is, and the name is only for people.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Other {
    pub id: String,
    pub name: String,
}

impl Other {
    pub fn json(&self) -> Value {
        json!({"id":self.id,"name":self.name})
    }

    pub fn read(doc: &Value) -> Option<Self> {
        let id = doc["id"].as_str().filter(|id| valid_id(id))?;
        Some(Self {
            id: id.to_owned(),
            name: visible(&doc["name"])?,
        })
    }
}

impl Other {
    /// What its own program takes to sign in. A terminal runs it, so the words
    /// never come from what a list carries.
    pub fn sign_in(&self) -> Option<&'static str> {
        match self.id.as_str() {
            "codex" => Some("codex login"),
            "claude" => Some("claude auth login"),
            _ => None,
        }
    }
}

pub(crate) fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && !id.starts_with('-')
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

const UNKNOWN_ACCOUNT: &str = "Axio can’t tell what kind of account you use.";

fn account(doc: &Value) -> Option<String> {
    let plan = visible(&doc["plan"]);
    let kind = match doc["account"].as_str()? {
        "subscription" => "a subscription",
        "api_key" => "an API key",
        _ => {
            return Some(match plan {
                Some(plan) => format!("{UNKNOWN_ACCOUNT} The reported plan is {plan}."),
                None => UNKNOWN_ACCOUNT.into(),
            });
        }
    };
    Some(match plan {
        Some(plan) => format!("It signs in with {kind}, {plan}."),
        None => format!("It signs in with {kind}."),
    })
}

// Text of another program that is short and shows all that it holds.
fn visible(text: &Value) -> Option<String> {
    let text = text.as_str()?;
    let fits = text.len() <= NAME && !text.trim().is_empty() && !text.starts_with('-');
    (fits && !text.contains(hidden)).then(|| text.to_owned())
}

/// Whether an agent can be used, as far as its program told.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Ready,
    NotInstalled,
    InsideProject,
    NotSignedIn,
    TooOld,
    Launcher,
    CantTell,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub agent: Other,
    pub state: State,
    version: Option<String>,
    lowest: Option<String>,
    next: Option<String>,
    /// Whether the user can sign in to it from here.
    pub can_sign_in: bool,
    kind: String,
    /// The absolute path of the program that would run.
    program: Option<String>,
    /// How its account pays, as far as the program tells it.
    account: Option<String>,
    modes: Vec<Mode>,
    /// Whether its own sandbox keeps a turn that only reads from writing.
    sandboxed: bool,
    pictures: bool,
}

// The agent list and turn notices show plain text.
pub(crate) fn quoted_commands(text: &str) -> String {
    let mut opening = true;
    text.chars()
        .map(|c| {
            if c != '`' {
                return c;
            }
            let quote = if opening { '“' } else { '”' };
            opening = !opening;
            quote
        })
        .collect()
}

impl Found {
    fn read(line: &str) -> Option<Self> {
        let doc: Value = serde_json::from_str(line).ok()?;
        let agent = Other::read(&doc)?;
        let kind = doc["kind"].as_str().unwrap_or(&agent.id);
        let modes = doc["modes"].as_array().into_iter().flatten();
        Some(Self {
            kind: kind.to_owned(),
            program: doc["program"]
                .as_str()
                .filter(|path| path.len() <= PROGRAM && !path.contains(hidden))
                .filter(|path| Path::new(path).is_absolute())
                .map(str::to_owned),
            account: account(&doc),
            modes: modes
                .filter_map(|mode| match mode.as_str()? {
                    "read" if kind != "codex" && agent.id != "codex" => Some(Mode::ReadOnly),
                    "review" => Some(Mode::Review),
                    "alone" => Some(Mode::Alone),
                    _ => None,
                })
                .collect(),
            sandboxed: doc["can"]["read_only"] == true,
            pictures: doc["can"]["pictures"] == true,
            can_sign_in: agent.sign_in().is_some() && doc["sign_in"].as_str() == agent.sign_in(),
            agent,
            state: match doc["state"].as_str()? {
                "ready" => State::Ready,
                "not_installed" => State::NotInstalled,
                "inside_project" => State::InsideProject,
                "not_signed_in" => State::NotSignedIn,
                "too_old" => State::TooOld,
                "launcher" => State::Launcher,
                _ => State::CantTell,
            },
            version: visible(&doc["version"]),
            lowest: visible(&doc["lowest"]),
            next: doc["next"]
                .as_str()
                .filter(|s| s.len() <= 512 && !s.contains(hidden))
                .filter(|s| s.chars().any(|c| c != '`' && !c.is_whitespace()))
                .map(quoted_commands),
        })
    }

    /// Its state in the words of its line in the list.
    pub fn words(&self) -> String {
        match (self.state, &self.version) {
            (State::Ready, Some(version)) => format!("Ready · {version}"),
            (State::Ready, None) => "Ready".into(),
            (State::NotInstalled, _) => "Not installed".into(),
            (State::InsideProject, _) => "Inside this project".into(),
            (State::NotSignedIn, _) => "Not signed in".into(),
            (State::TooOld, Some(version)) => format!("Version {version} is too old"),
            (State::TooOld, None) => "Too old".into(),
            (State::Launcher, _) => "Launcher".into(),
            (State::CantTell, _) => "Can’t tell".into(),
        }
    }

    /// Whether a message may go to it although it did not say that it is
    /// ready. Without a version nobody knows whether it can keep to the
    /// user's choice.
    pub fn can_try(&self) -> bool {
        self.state == State::CantTell && self.version.is_some()
    }

    /// What it does its own way, whatever the user chooses here.
    pub fn limits(&self) -> Option<&'static str> {
        match self.agent.id.as_str() {
            "codex" => Some(
                "Commands allowed by your rules or a project you trust in Codex run without asking, outside its sandbox.",
            ),
            "claude" => Some(
                "Starts without your hooks, this project’s Claude Code settings or CLAUDE.md. Your organisation’s managed hooks can still run.",
            ),
            _ => None,
        }
    }

    /// What to do about it, for one that is not ready, and what it does its
    /// own way, for one that the user can choose.
    pub fn note(&self) -> Option<String> {
        let name = &self.agent.name;
        Some(match self.state {
            State::Ready => return self.limits().map(Into::into),
            State::NotInstalled => format!(
                "{name} isn’t on this computer. Install it the way its makers describe, then check again."
            ),
            State::InsideProject => format!(
                "Axio doesn’t ask programs inside this project. To use {name}, open a folder that it isn’t in."
            ),
            State::NotSignedIn => "Axio never handles this sign-in.".into(),
            State::TooOld => {
                let needs = self.lowest.as_ref().map_or(String::new(), |lowest| {
                    format!("Axio needs {lowest} or newer. ")
                });
                format!("{needs}Update it the way you installed it.")
            }
            State::CantTell if self.can_try() => {
                let said = self
                    .next
                    .clone()
                    .unwrap_or_else(|| format!("{name} didn’t say whether it is ready."));
                self.limits()
                    .map_or(said.clone(), |limits| format!("{said} {limits}"))
            }
            State::Launcher => self
                .next
                .clone()
                .unwrap_or_else(|| format!("Axio couldn’t find the program that starts {name}.")),
            State::CantTell => {
                if self.next.is_some() {
                    return self.next.clone();
                }
                let needs = self.lowest.as_ref().map_or(String::new(), |lowest| {
                    format!(" and needs {lowest} or newer")
                });
                format!("Axio couldn’t read {name}’s version{needs}.")
            }
        })
    }
}

fn parse(text: &str) -> Result<Vec<Found>, &'static str> {
    let mut found: Vec<Found> = Vec::new();
    for line in text.lines() {
        let next = Found::read(line).ok_or(BAD)?;
        if found.len() == MOST || found.iter().any(|f| f.agent.id == next.agent.id) {
            return Err(BAD);
        }
        found.push(next);
    }
    Ok(found)
}

// Trials and tests see only the programs they made up, never the ones that
// the person who runs them has.
pub(crate) fn search_path() -> Option<OsString> {
    #[cfg(any(test, feature = "navigation-trial"))]
    return Some(std::env::var_os(TRIAL).unwrap_or_default());
    #[cfg(all(unix, not(any(test, feature = "navigation-trial"))))]
    return shell::path();
    #[cfg(all(not(unix), not(any(test, feature = "navigation-trial"))))]
    std::env::var_os("PATH")
}

pub(super) fn look(
    exe: &Path,
    root: &Path,
    path: Option<OsString>,
) -> Result<Vec<Found>, &'static str> {
    let mut cmd = saved::base(exe, root);
    if let Some(path) = path {
        cmd.env("PATH", path);
    }
    let text = saved::run_for(cmd, &ARGS, LIST_BYTES, None, None, LIST_TIMEOUT)
        .map_err(|e| e.unwrap_or("Axio could not look for other agents."))?;
    parse(&text)
}

/// Whether the user can choose another agent. Not yet. Tests and the window
/// trial say yes for themselves.
pub fn offered() -> bool {
    #[cfg(test)]
    return tests::OFFERED.get();
    #[cfg(all(not(test), feature = "navigation-trial"))]
    return std::env::var_os(TRIAL).is_some();
    #[cfg(not(any(test, feature = "navigation-trial")))]
    false
}

/// What this window knows of those who can work in a chat.
#[derive(Default)]
pub struct Agents {
    /// What the user chose last, for the first chat of the next project.
    pub last: choice::Choice,
    pub found: Vec<Found>,
    /// Why the last look at them failed.
    pub problem: Option<&'static str>,
    pub checking: bool,
    // The search path excludes this project. An old answer cannot describe
    // another folder, or even a later search in the same folder.
    root: Option<Arc<PathBuf>>,
}

impl Agents {
    pub(crate) fn here(&self, root: &Path) -> bool {
        self.root.as_deref().is_some_and(|path| path == root)
    }

    fn begin(&mut self, root: &Path) -> Option<Arc<PathBuf>> {
        if !self.here(root) {
            self.found.clear();
            self.problem = None;
        } else if self.checking {
            return None;
        }
        let request = Arc::new(root.to_owned());
        self.root = Some(request.clone());
        self.checking = true;
        Some(request)
    }

    fn finish(
        &mut self,
        request: &Arc<PathBuf>,
        here: &Path,
        answer: Result<Vec<Found>, &'static str>,
    ) -> bool {
        if !self
            .root
            .as_ref()
            .is_some_and(|root| Arc::ptr_eq(root, request))
        {
            return false;
        }
        if !self.here(here) {
            self.root = None;
            self.checking = false;
            self.found.clear();
            self.problem = None;
            return false;
        }
        self.learn(answer);
        true
    }

    // An agent seen before stays in the list while nothing newer is known.
    fn learn(&mut self, found: Result<Vec<Found>, &'static str>) {
        self.checking = false;
        self.problem = found.as_ref().err().copied();
        if let Ok(found) = found {
            self.found = found;
        }
    }
}

impl Axio {
    /// Asks which agents are here and in what state. One look at a time.
    pub(super) fn check_agents(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !offered() {
            return;
        }
        let root = self.project().root.clone();
        let Some(request) = self.agents.begin(&root) else {
            return;
        };
        let task = cx.background_executor().spawn(async move {
            let exe = work::executable().map_err(|_| "Could not find the bundled engine.")?;
            look(&exe, &root, search_path())
        });
        cx.spawn_in(window, async move |this, cx| {
            let found = task.await;
            let _ = this.update(cx, |app, cx| {
                let here = &app.projects[app.index].root;
                if app.agents.finish(&request, here, found) {
                    app.renew_agents();
                    cx.notify();
                }
            });
        })
        .detach();
        self.renew_agents();
        cx.notify();
    }

    /// Types an agent's own command to sign in. It runs only once the user
    /// presses Return.
    pub(super) fn sign_in_agent(
        &mut self,
        agent: &Other,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.decision_pending(window)
            || !offered()
            || !self.agents.here(&self.project().root)
            || !self.agents.found.iter().any(|row| {
                row.agent == *agent && row.can_sign_in && row.state == State::NotSignedIn
            })
        {
            return;
        }
        let Some(typed) = agent.sign_in() else {
            return;
        };
        let name = &agent.name;
        // A new tab avoids typing into an existing program. Shell startup
        // files can still read input before the prompt appears.
        let sent = self.launch_shell(false)
            && self
                .work_mut()
                .terminals
                .put_command(typed.as_bytes())
                .is_ok();
        if sent {
            self.show_terminal(window, cx);
            return self.tell(format!(
                "Press Return in the terminal to sign in to {name}. Axio never handles this sign-in."
            ));
        }
        let detail = format!("Run this in a terminal, then check again:\n\n{typed}");
        let copy = decision::ask_or(
            "Close",
            &format!("Sign in to {name} in a terminal"),
            &detail,
            vec![("Copy command", ())],
            window,
            cx,
        );
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let copy = copy.await.is_some();
            let _ = this.update(cx, |app, cx| {
                app.confirming = false;
                if copy {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(typed.to_owned()));
                    app.tell("Command copied.");
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(feature = "window-trial")]
pub use list::heads;
#[cfg(test)]
pub(crate) mod tests;
