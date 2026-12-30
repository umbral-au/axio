//! The agents Axio knows: how each is started, what its own commands say
//! about its version and sign-in, and what a person can do when it fails.

use serde_json::Value;

use crate::{
    Access, Cause, Driver, Raw, Setup, claude_code::ClaudeCode, codex::Codex, fields::text,
    text::clean,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Agent {
    ClaudeCode,
    Codex,
}

/// The command line that starts an agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    /// To be found on the person's search path.
    pub program: &'static str,
    pub arguments: Vec<String>,
    /// Variables that must not reach the agent.
    pub remove: &'static [Variable],
    /// These values replace any inherited ones for this launch alone.
    pub set: &'static [(&'static str, &'static str)],
}

/// An environment variable, and why the agent must not get it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Variable {
    pub name: &'static str,
    pub why: &'static str,
}

/// A value that cannot be part of a command line, such as a model that
/// would be read as an option.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unfit(pub &'static str);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignIn {
    In(Account),
    Out,
    /// The program said nothing that could be understood.
    Unknown,
}

/// How a person is signed in. Never who they are, and never a key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Account {
    /// With the name of the plan if the agent says it, such as `max`.
    Subscription(Option<Raw>),
    /// Billed by use.
    ApiKey,
    Other,
}

/// Set by Claude Code for the commands it runs. When Axio was opened from
/// such a command, they would tie the new conversation to the outer one.
const OUTER_CLAUDE_CODE: &[Variable] = &[
    Variable {
        name: "CLAUDECODE",
        why: "marks a command of Claude Code, which does not start inside itself",
    },
    Variable {
        name: "CLAUDE_CODE_CHILD_SESSION",
        why: "makes the conversation a part of the outer one",
    },
    Variable {
        name: "CLAUDE_CODE_ENTRYPOINT",
        why: "says how the outer one was started",
    },
    Variable {
        name: "CLAUDE_CODE_SESSION_ID",
        why: "names the outer conversation",
    },
    Variable {
        name: "CLAUDE_CODE_TASK_LIST_ID",
        why: "shares the outer one's list of tasks",
    },
    Variable {
        name: "CLAUDE_CODE_MESSAGING_SOCKET",
        why: "leads to the outer one's messages",
    },
    Variable {
        name: "CLAUDE_CODE_MESSAGING_TOKEN",
        why: "opens the outer one's messages and signs nobody in",
    },
];

/// Set by Codex for the commands it runs.
const OUTER_CODEX: &[Variable] = &[
    Variable {
        name: "CODEX_THREAD_ID",
        why: "names the outer conversation",
    },
    Variable {
        name: "CODEX_SANDBOX",
        why: "says that the outer one's sandbox holds this one too",
    },
    Variable {
        name: "CODEX_SANDBOX_NETWORK_DISABLED",
        why: "says that the outer one's sandbox has no network",
    },
    Variable {
        name: "CODEX_INTERNAL_ORIGINATOR_OVERRIDE",
        why: "gives the outer client's name in place of Axio's",
    },
];

impl Agent {
    pub const ALL: [Self; 2] = [Self::ClaudeCode, Self::Codex];

    /// What people call it.
    pub fn name(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
        }
    }

    /// The word that stands for it in files.
    pub fn kind(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude",
            Self::Codex => "codex",
        }
    }

    pub fn from_kind(kind: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|agent| agent.kind() == kind)
    }

    pub fn driver(self, setup: Setup) -> Box<dyn Driver> {
        match self {
            Self::ClaudeCode => Box::new(ClaudeCode::new(setup)),
            Self::Codex => Box::new(Codex::new(setup)),
        }
    }

    /// Starts one conversation. Ask Claude Code for user settings only,
    /// skipping the project's settings and disabling hooks. An organisation's
    /// managed hooks can still run.
    pub fn launch(self, setup: &Setup) -> Result<Launch, Unfit> {
        let arguments = match self {
            Self::ClaudeCode => claude_code_arguments(setup)?,
            Self::Codex => vec!["app-server".into()],
        };
        let mut launch = self.command(arguments);
        if self == Self::ClaudeCode && setup.access == Access::Read {
            launch.set = &[("CLAUDE_CODE_DISABLE_GIT_INSTRUCTIONS", "1")];
        }
        Ok(launch)
    }

    /// Prints its version, for [`Self::read_version`].
    pub fn version_command(self) -> Launch {
        self.command(vec!["--version".into()])
    }

    /// Prints whether someone is signed in, for [`Agent::sign_in`]. It asks
    /// the agent, which alone reads its own files, and signs nobody in. Run
    /// it outside of any project, whose settings could claim a sign-in.
    pub fn sign_in_status_command(self) -> Launch {
        let words: &[&str] = match self {
            Self::ClaudeCode => &["auth", "status"],
            Self::Codex => &["login", "status"],
        };
        self.command(words.iter().map(ToString::to_string).collect())
    }

    fn command(self, arguments: Vec<String>) -> Launch {
        Launch {
            program: self.program(),
            arguments,
            set: &[],
            remove: match self {
                Self::ClaudeCode => OUTER_CLAUDE_CODE,
                Self::Codex => OUTER_CODEX,
            },
        }
    }

    fn program(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude",
            Self::Codex => "codex",
        }
    }

    /// The npm package that brings its program.
    pub fn package(self) -> &'static str {
        match self {
            Self::ClaudeCode => "@anthropic-ai/claude-code",
            Self::Codex => "@openai/codex",
        }
    }

    /// What a person types in a terminal to sign in. Axio never runs it.
    pub fn sign_in_command(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude auth login",
            Self::Codex => "codex login",
        }
    }

    /// A single version line from this program. A runtime or a launcher
    /// may also print its own version number.
    pub fn read_version(self, printed: &str) -> Option<String> {
        let printed = clean(printed);
        let mut lines = printed
            .lines()
            .map(str::trim)
            .filter_map(|line| match self {
                Self::ClaudeCode => line.strip_suffix(" (Claude Code)"),
                Self::Codex => line.strip_prefix("codex-cli "),
            });
        let word = lines.next()?;
        if lines.next().is_some() || word.contains(char::is_whitespace) {
            return None;
        }
        let value = version(word)?;
        let base = value.split(['-', '+']).next()?;
        let mut numbers = base.split('.');
        for _ in 0..3 {
            numbers.next()?.parse::<u64>().ok()?;
        }
        numbers.next().is_none().then_some(value)
    }

    /// The oldest version that keeps what the driver promises.
    pub fn lowest_version(self) -> &'static str {
        match self {
            // Before it, settings files that were shut out still had a say
            // in some things. Before 2.1.285, a request of a helper in the
            // background was declined without a word to Axio.
            Self::ClaudeCode => "2.1.314",
            // The oldest one looked at. Of others nothing is known.
            Self::Codex => "0.180.0",
        }
    }

    /// Whether a version, as [`version`] reads it, is older than the lowest
    /// one. A trial version counts as the one it leads to.
    pub fn is_too_old(self, version: &str) -> bool {
        let numbers = |version: &str| {
            let version = version.split(['-', '+']).next().unwrap_or_default();
            let mut numbers = version.split('.').map(|it| it.parse().unwrap_or(0));
            [(); 3].map(|()| numbers.next().unwrap_or(0_u64))
        };
        numbers(version) < numbers(self.lowest_version())
    }

    /// What a turn of it can be. Claude Code has no tool then that runs a
    /// command or changes a file, no helper and no tool server. Managed
    /// hooks are outside these limits.
    /// Codex keeps its commands, and one that a rule allows runs outside the
    /// sandbox without a request, so it is not there to only read.
    pub fn accesses(self) -> &'static [Access] {
        match self {
            Self::ClaudeCode => &[Access::Read, Access::Review, Access::Alone],
            Self::Codex => &[Access::Review, Access::Alone],
        }
    }

    /// Whether the agent can change something when nobody answers it, so that
    /// a turn nobody follows has to end. Every agent can when it works alone:
    /// Codex writes inside its sandbox without a request, and with Claude
    /// Code the tool servers and commands that the person's settings allow
    /// run without one. For an agent of which nobody can tell, it is true
    /// as well.
    pub fn acts_unasked(self, access: Access) -> bool {
        match self {
            Self::ClaudeCode | Self::Codex => access == Access::Alone,
        }
    }

    /// Reads what [`Agent::sign_in_status_command`] printed to its output and its
    /// error output together. `succeeded` tells whether it ended well.
    pub fn sign_in(self, succeeded: bool, printed: &str) -> SignIn {
        let printed = clean(printed);
        match self {
            Self::ClaudeCode => claude_code_sign_in(&printed),
            Self::Codex => codex_sign_in(succeeded, &printed),
        }
    }

    /// The one thing to do next, for the person to read. None when nothing
    /// is wrong with the agent.
    pub fn next_step(self, cause: Cause) -> Option<String> {
        let (name, program, sign_in) = (self.name(), self.program(), self.sign_in_command());
        let again = "then send the message again";
        Some(match cause {
            Cause::Completed | Cause::Interrupted | Cause::Unattended => return None,
            Cause::NotInstalled => {
                format!("Install {name} so that `{program}` runs in a terminal, {again}.")
            }
            Cause::NotSignedIn => format!("Run `{sign_in}` in a terminal, {again}."),
            Cause::TooOld | Cause::Protocol => {
                format!("Run `{program} update` in a terminal, {again}.")
            }
            Cause::StartTimeout | Cause::Crashed => {
                format!("Run `{program}` in a terminal to see what is wrong, {again}.")
            }
            Cause::Limit => {
                format!("Wait until {name}'s limit starts over, or go on with another agent.")
            }
            Cause::ConversationLost => format!(
                "Start a new conversation with {name}. It gets the earlier text of this chat."
            ),
            Cause::CannotReadOnly => {
                "Choose Review actions, or Axio's own agent for Read only.".into()
            }
            Cause::FolderBusy => {
                format!("Wait until the other turn in this folder is over, {again}.")
            }
            Cause::TooLarge => "Send a shorter message or a smaller picture.".into(),
            Cause::ProgramChanged => {
                format!("Allow {name} again, because its program is another one now, {again}.")
            }
            Cause::Silent | Cause::Failed => "Send the message again.".into(),
        })
    }
}

/// The version in what a program prints about itself.
pub fn version(printed: &str) -> Option<String> {
    let printed = clean(printed);
    let mut words = printed
        .split_whitespace()
        .map(|word| word.trim_start_matches('v'));
    words
        .find(|word| {
            word.len() <= 64
                && word.starts_with(|it: char| it.is_ascii_digit())
                && word.contains('.')
                && word
                    .bytes()
                    .all(|it| it.is_ascii_alphanumeric() || b".-+_".contains(&it))
        })
        .map(str::to_string)
}

/// Claude Code gets no command, edit or helper when it may only read.
/// A web address could carry away what it read, so it gets no web tools
/// either. This is no sandbox, so [`Abilities::read_only`](crate::Abilities::read_only)
/// stays false.
const READERS: &str = "Read,Glob,Grep,TodoWrite,AskUserQuestion,ExitPlanMode";

/// Exclude project and local settings because `-p` asks nobody whether
/// to trust the folder. Managed policy still applies.
const SETTING_SOURCES: &str = "user";

/// The permission mode to request from Claude Code.
pub(crate) fn permission_mode(access: Access) -> &'static str {
    match access {
        Access::Read => "plan",
        Access::Review | Access::Alone => "default",
    }
}

fn claude_code_arguments(setup: &Setup) -> Result<Vec<String>, Unfit> {
    let mut arguments: Vec<&str> = vec![
        "-p",
        "--verbose",
        "--include-partial-messages",
        "--include-hook-events",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        // Requests come as messages. Without it they would be refused.
        "--permission-prompt-tool",
        "stdio",
        "--setting-sources",
        SETTING_SOURCES,
        "--permission-mode",
        permission_mode(setup.access),
    ];
    let settings = if setup.access == Access::Read {
        // Planning alone still allows commands and the person's tool servers.
        arguments.extend(["--tools", READERS, "--strict-mcp-config"]);
        r#"{"disableAllHooks":true,"disableSkillShellExecution":true}"#
    } else {
        r#"{"disableAllHooks":true}"#
    };
    arguments.extend(["--settings", settings]);
    let conversation = match &setup.resume {
        Some(old) => ("--resume", "conversation", Some(old)),
        None => ("--session-id", "conversation", Some(&setup.fresh)),
    };
    for (flag, what, value) in [
        ("--model", "model", setup.model.as_ref()),
        ("--effort", "effort", setup.effort.as_ref()),
        conversation,
    ] {
        if let Some(value) = value {
            if !can_name(value) {
                return Err(Unfit(what));
            }
            arguments.extend([flag, value]);
        }
    }
    Ok(arguments.into_iter().map(str::to_string).collect())
}

/// Whether `value` can stand in an argument as a model, an effort or a
/// conversation, also of a batch file on Windows.
fn can_name(value: &str) -> bool {
    let fits = |c: char| c.is_ascii_alphanumeric() || "._:/@-[]".contains(c);
    !value.is_empty() && !value.starts_with('-') && value.chars().all(fits)
}

fn claude_code_sign_in(printed: &str) -> SignIn {
    // A note can stand before or after the object.
    let object = printed
        .find('{')
        .zip(printed.rfind('}'))
        .and_then(|(from, to)| printed.get(from..=to));
    let Some(status) = object.and_then(|it| serde_json::from_str::<Value>(it).ok()) else {
        return SignIn::Unknown;
    };
    match status["loggedIn"].as_bool() {
        Some(false) => SignIn::Out,
        None => SignIn::Unknown,
        Some(true) => {
            let plan = text(&status["subscriptionType"]);
            let method = text(&status["authMethod"]).to_lowercase();
            SignIn::In(if !plan.is_empty() {
                Account::Subscription(Some(Raw::line(&plan)))
            } else if method.contains("key") {
                Account::ApiKey
            } else if method.contains("claude.ai") {
                Account::Subscription(None)
            } else {
                Account::Other
            })
        }
    }
}

fn codex_sign_in(succeeded: bool, printed: &str) -> SignIn {
    let printed = printed.to_lowercase();
    if printed.contains("not logged in") {
        return SignIn::Out;
    }
    // The rest of the line can hold a part of the key.
    match printed.split_once("logged in using ") {
        Some((_, how)) if how.starts_with("chatgpt") => SignIn::In(Account::Subscription(None)),
        Some((_, how)) if how.lines().next().unwrap_or_default().contains("api key") => {
            SignIn::In(Account::ApiKey)
        }
        Some(_) => SignIn::In(Account::Other),
        None if succeeded => SignIn::In(Account::Other),
        None => SignIn::Unknown,
    }
}
