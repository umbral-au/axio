//! What another agent asks the person to agree to before a turn.
use super::*;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
struct Rules {
    path: PathBuf,
    at_open_folder: bool,
}

/// What the user is asked about before the first message to an agent, and what
/// the turn's folder then says about it.
#[derive(Clone, Debug)]
pub struct Plan {
    found: Found,
    program: String,
    recipient: String,
    resolved: Option<PathBuf>,
    warned: Vec<Rules>,
}

impl Plan {
    /// Whether a turn can go to `agent`, by what its program told just now.
    pub fn new(agent: &Other, found: &[Found]) -> Result<Self, String> {
        let name = &agent.name;
        let Some(found) = found.iter().find(|f| f.agent.id == agent.id) else {
            return Err(format!("{name} is not in Axio’s list of agents any more."));
        };
        let version = found.version.as_deref().unwrap_or("This version");
        match (found.state, &found.program) {
            (State::Launcher, _) | (State::CantTell, None) => Err(found
                .note()
                .unwrap_or_else(|| format!("Axio couldn’t find {name}."))),
            (State::Ready | State::CantTell, Some(_)) if found.version.is_none() => {
                Err(format!("Axio couldn’t read {name}’s version."))
            }
            (State::Ready | State::CantTell, Some(program)) => {
                let resolved = std::fs::canonicalize(program).ok();
                Ok(Self {
                    recipient: found.recipient(program, resolved.as_deref()),
                    resolved,
                    warned: Vec::new(),
                    program: program.clone(),
                    found: found.clone(),
                })
            }
            (State::TooOld, _) => Err(format!("{name} {version} is too old for Axio.")),
            (State::NotSignedIn, _) => Err(format!("{name} isn’t signed in.")),
            _ => Err(format!("{name} isn’t on this computer.")),
        }
    }

    /// Scope the answer to this checkout. If its own rules appear before
    /// the next message, the question must mention them first.
    pub fn in_folder(mut self, root: &Path) -> Self {
        self.warned = self.local_rules(root);
        self.recipient = self.in_this_folder(root, &self.warned);
        self
    }

    fn in_this_folder(&self, root: &Path, rules: &[Rules]) -> String {
        let rules: Vec<_> = rules
            .iter()
            .map(|r| r.path.as_os_str().as_encoded_bytes())
            .collect();
        let folder = root.canonicalize().unwrap_or_else(|_| root.to_owned());
        json!([
            self.found
                .recipient(&self.program, self.resolved.as_deref()),
            folder.as_os_str().as_encoded_bytes(),
            rules
        ])
        .to_string()
    }

    fn local_rules(&self, root: &Path) -> Vec<Rules> {
        if self.found.kind != "codex" {
            return Vec::new();
        }
        // A linked worktree has a .git file. No need to read it or the settings.
        let top = root
            .ancestors()
            .find(|dir| dir.join(".git").symlink_metadata().is_ok())
            .unwrap_or(root);
        let mut rules = Vec::new();
        for dir in root.ancestors() {
            let path = dir.join(".codex");
            if path.symlink_metadata().is_ok() {
                rules.push(Rules {
                    path,
                    at_open_folder: dir == root,
                });
            }
            if dir == top {
                break;
            }
        }
        rules
    }

    pub fn check_in(&self, root: &Path, mode: Mode) -> Result<(), String> {
        if self.in_this_folder(root, &self.local_rules(root)) != self.recipient {
            return Err("The folder or its settings changed. Send again to review them.".into());
        }
        self.check(mode)
    }

    /// Whether a turn in `mode` may still start as the user was asked about
    /// it. It looks at the program again, so it belongs right before the start.
    pub fn check(&self, mode: Mode) -> Result<(), String> {
        let name = self.name();
        if !self.found.modes.contains(&mode) {
            return Err(format!(
                "{name} doesn’t offer {} any more. Choose again what this chat may do.",
                mode.label()
            ));
        }
        if !executable(Path::new(&self.program))
            || self.resolved.is_none()
            || self.resolved != std::fs::canonicalize(&self.program).ok()
        {
            return Err(format!("Axio can’t find {name}’s program any more."));
        }
        Ok(())
    }

    /// What the user agrees to send to. Another program, account or promise
    /// is another one, so Axio asks again.
    pub fn recipient(&self) -> &str {
        &self.recipient
    }

    /// The user named the new folder, but allowed only the agent and
    /// settings the question described.
    pub fn accepts_worktree(&self, other: &Self) -> bool {
        let recipient = |p: &Self| p.found.recipient(&p.program, p.resolved.as_deref());
        recipient(self) == recipient(other)
            && other.warned.iter().all(|rules| {
                self.warned.iter().any(|known| {
                    known.path == rules.path || known.at_open_folder && rules.at_open_folder
                })
            })
    }

    pub fn id(&self) -> &str {
        &self.found.agent.id
    }

    pub fn name(&self) -> &str {
        &self.found.agent.name
    }

    pub fn with(self, pictures: usize) -> Result<Self, String> {
        if pictures == 0 || self.found.pictures {
            return Ok(self);
        }
        Err(format!(
            "{} doesn’t take pictures. Remove them or choose another agent.",
            self.name()
        ))
    }

    pub fn choices(&self) -> Vec<(&'static str, Mode)> {
        self.found.choices()
    }

    /// Who gets what, and what Axio cannot hold back.
    pub fn detail(&self) -> String {
        self.describe(&self.warned)
    }

    fn describe(&self, rules: &[Rules]) -> String {
        let name = self.name();
        let account = self.found.account.as_deref().unwrap_or(UNKNOWN_ACCOUNT);
        let mut words = format!(
            "Its program\n{}\n\nYour message and what the agent reads go to the provider you use in {name}, under your account there. {account} {name} uses its own default model.\n\nLike a program you start in a terminal, {name} gets the environment variables that Axio has. They can hold keys.\n\n{}",
            self.program,
            self.found.promise()
        );
        if self.found.kind == "codex" {
            words.push_str(
                "\n\nCodex’s own settings can add more folders to check for project rules.",
            );
            if !rules.is_empty() {
                words.push_str(" Rules in the following folders may apply here.");
                for rule in rules {
                    words.push('\n');
                    words.push_str(&rule.path.to_string_lossy().replace(hidden, "�"));
                }
            }
        }
        words
    }

    pub fn detail_in(&self, root: &Path) -> String {
        let mut rules = self.local_rules(root);
        // The original list is what the answer covers at the final check.
        for known in &self.warned {
            if !rules.contains(known) {
                rules.push(known.clone());
            }
        }
        self.describe(&rules)
    }

    /// The agent as the turn's folder names it, for one more message.
    pub fn who(&self) -> Who {
        Who {
            message: message_id(),
            id: self.found.agent.id.clone(),
            kind: self.found.kind.clone(),
            name: self.name().to_owned(),
            program: self.program.clone().into(),
            command: Vec::new(),
            // One that is left out is the agent's own default.
            model: None,
            effort: None,
            anew: false,
        }
    }
}

impl Found {
    fn recipient(&self, program: &str, resolved: Option<&Path>) -> String {
        let account = self.account.as_deref().unwrap_or_default();
        let modes: Vec<_> = self.modes.iter().map(|mode| mode.label()).collect();
        json!([
            self.agent.id,
            self.kind,
            program,
            resolved.map(|p| p.as_os_str().as_encoded_bytes()),
            account,
            modes,
            self.sandboxed
        ])
        .to_string()
    }

    /// Each mode the agent offers, with its button.
    pub fn choices(&self) -> Vec<(&'static str, Mode)> {
        let offered = |mode: &Mode| self.modes.contains(mode);
        let all = [Mode::ReadOnly, Mode::Review, Mode::Alone];
        all.into_iter()
            .filter(offered)
            .map(|mode| (mode.label(), mode))
            .collect()
    }

    /// What the modes mean here, who keeps to them and what goes past them.
    pub fn promise(&self) -> String {
        let name = &self.agent.name;
        let (keeps, hooks) = if self.kind == "claude" {
            (
                format!("{name} keeps to your choice itself. Axio can’t check that from outside."),
                "Axio turns off your Claude Code hooks in every mode, because a hook could allow something without asking you. Your organisation’s managed hooks can still run.".to_owned(),
            )
        } else if self.kind == "codex" {
            (
                "Commands you have allowed, your rules and the rules of a project you trust in Codex can let commands run without asking and outside its sandbox.".to_owned(),
                "Hooks set up in Codex run outside its sandbox.".to_owned()
            )
        } else if self.sandboxed {
            (
                format!(
                    "{name} keeps to your choice with its own sandbox. Axio can’t check that from outside."
                ),
                format!("Hooks set up in {name} run outside its sandbox."),
            )
        } else {
            (
                format!("{name} keeps to your choice itself. Axio can’t check that from outside."),
                format!("Your hooks and settings in {name} go on applying."),
            )
        };
        let mut parts = vec![
            format!(
                "{ASKS} A command you allow can reach files outside this folder and the network."
            ),
            format!(
                "What you have already allowed in {name} runs without asking here too. {hooks}"
            ),
            keeps,
        ];
        // The driver starts it so.
        if self.kind == "claude" {
            parts.push(format!(
                "Axio starts {name} with your own settings only. The settings this project has for it and its CLAUDE.md are left out."
            ));
            if self.modes.contains(&Mode::ReadOnly) {
                parts.push(format!("With Read only, {name} has no commands, edits, helpers or external tool servers. Axio still treats it as able to write and gives it the folder to itself."));
                parts.push(format!(
                    "With Read only, {name} also has none of its web tools, because a web address could carry away what it has just read."
                ));
            }
        }
        parts.push(
            "With Work without asking the agent can change files and run commands without telling Axio first. Axio normally allows what the agent asks to do. Axio can’t hold back a change to a file with unsaved edits unless the agent asks first. Such a turn ends when Axio is gone, unless you chose to let it keep working.".into(),
        );
        if !self.modes.contains(&Mode::ReadOnly) {
            parts.push(format!(
                "Read only isn’t available, because {name} can’t promise it."
            ));
        }
        parts.push("Axio’s deny rules and web search switch don’t reach it. Axio can’t undo what this agent changes. Save your work first.".into());
        parts.join("\n\n")
    }
}

/// An id for one message, in the usual form of a random UUID.
pub fn message_id() -> String {
    use std::hash::{BuildHasher, RandomState};
    let part = |n: u8| RandomState::new().hash_one(n);
    let bits = u128::from(part(0)) << 64 | u128::from(part(1));
    let bits = bits & !(0xf << 76) & !(0xc << 60) | 4 << 76 | 8 << 60;
    let hex = format!("{bits:032x}");
    [
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..],
    ]
    .join("-")
}

fn executable(path: &Path) -> bool {
    let meta = std::fs::metadata(path);
    #[cfg(unix)]
    return meta.is_ok_and(|meta| {
        use std::os::unix::fs::PermissionsExt;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    });
    #[cfg(not(unix))]
    meta.is_ok_and(|meta| meta.is_file())
}
