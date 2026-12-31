//! What a turn may do: whether a call runs, asks first or is refused, and what is
//! said about a refusal. Every host of a turn asks here.

use std::path::Path;

use axio_core::permission::{Action, Decision, Rule, Rules, Syntax, Target, Verdict};
use axio_protocol::review_text::{INVISIBLE, TOO_LONG};
use axio_runtime::files::{self, Files};
use axio_runtime::{background, outputs, shell};
use serde_json::Value;

const SYNTAX: Syntax = if cfg!(windows) {
    Syntax::Cmd
} else {
    Syntax::Posix
};

/// Decides one call. A file call whose path cannot be resolved returns
/// the failure the tool would report.
pub fn gate(rules: &Rules, files: &Files, name: &str, arguments: &str) -> Result<Verdict, String> {
    let arguments: Value = serde_json::from_str(arguments).unwrap_or(Value::Null);
    let text = |key: &str| arguments.get(key).and_then(Value::as_str);
    let verdict = match name {
        shell::NAME => match text("command") {
            Some(line) => rules.check_with(
                name,
                Action::Command {
                    line,
                    syntax: SYNTAX,
                },
                &|folder| inside(files.root(), folder),
            ),
            None => rules.check(name, Action::Other),
        },
        files::READ | files::EDIT | files::WRITE => {
            let Some(path) = text("path") else {
                return Ok(rules.check(name, Action::Other));
            };
            let resolved = files.locate(path).map_err(|failure| failure.to_string())?;
            let absolute = files::rule_path(&resolved);
            let relative = resolved
                .strip_prefix(files.root())
                .ok()
                .map(files::rule_path);
            let target = Target {
                absolute: &absolute,
                relative: relative.as_deref(),
            };
            if name == files::READ {
                rules.check(name, Action::Read(target))
            } else {
                rules.check(name, Action::Change(target))
            }
        }
        // A search reads names, or lines, below one folder or of one file,
        // so rules judge it as a read of that path; no path searches the
        // working directory.
        files::FIND | files::SEARCH => {
            let path = text("path").unwrap_or("");
            let folder = match name {
                files::FIND => files.folder(path),
                _ => files.searched(path),
            }
            .map_err(|failure| failure.to_string())?;
            let absolute = files::rule_path(&folder);
            let relative = folder.strip_prefix(files.root()).ok().map(files::rule_path);
            rules.check(
                name,
                Action::Read(Target {
                    absolute: &absolute,
                    relative: relative.as_deref(),
                }),
            )
        }
        axio_runtime::tasks::NAME => rules.check(name, Action::Tasks),
        outputs::NAME => rules.check(name, Action::SavedOutput),
        // Input can make a command do anything, so it needs approval.
        background::NAME if text("action") == Some("write") => rules.check(name, Action::Other),
        background::NAME => rules.check(name, Action::OwnProcess),
        _ => rules.check(name, Action::Other),
    };
    Ok(verdict)
}

/// The exact rules that would let a shell call run without asking, as
/// [`Rules::exact_rules`] finds them, or `None` for any other call.
pub fn exact_rules(rules: &Rules, files: &Files, name: &str, arguments: &str) -> Option<Vec<Rule>> {
    if name != shell::NAME {
        return None;
    }
    let arguments: Value = serde_json::from_str(arguments).ok()?;
    let line = arguments.get("command")?.as_str()?;
    let action = Action::Command {
        line,
        syntax: SYNTAX,
    };
    rules.exact_rules(name, action, &|folder| inside(files.root(), folder))
}

/// Whether a `cd` to `folder` at the start of a command line stays inside
/// `root`, the canonical workspace where every command starts: the folder
/// exists and, through any links, is `root` or inside it. A relative
/// folder that the shell would look for in `CDPATH` first, which commands
/// inherit, does not count. The answer can go stale if the file system
/// changes before the command runs.
fn inside(root: &Path, folder: &str) -> bool {
    let searched = !Path::new(folder).is_absolute()
        && folder != "."
        && !folder.starts_with("./")
        && std::env::var_os("CDPATH").is_some_and(|path| !path.is_empty());
    !searched
        && std::fs::canonicalize(root.join(folder))
            .is_ok_and(|resolved| resolved.is_dir() && resolved.starts_with(root))
}

/// Whether a rule that allows the file tool `name` would let the call run.
/// The rule for any other tool would let every command run, or anything be
/// typed into one, so it is never the answer.
pub fn tool_rule_allows(rules: &Rules, files: &Files, name: &str, arguments: &str) -> bool {
    const FILE_TOOLS: [&str; 5] = [
        files::READ,
        files::EDIT,
        files::WRITE,
        files::FIND,
        files::SEARCH,
    ];
    let Ok(rule) = Rule::parse(Decision::Allow, name) else {
        return false;
    };
    let rules = Rules::new(rules.rules().iter().cloned().chain([rule]).collect());
    FILE_TOOLS.contains(&name)
        && gate(&rules, files, name, arguments)
            .is_ok_and(|verdict| verdict.decision == Decision::Allow)
}

/// What the user and the model are told about a call the rules refused.
/// A call that needs approval is refused only where no one can answer.
pub fn refusal(call_id: &str, tool: &str, verdict: &Verdict) -> (String, String) {
    let reason = &verdict.reason;
    if verdict.decision == Decision::Deny {
        (
            format!("Refused {tool} ({call_id}): {reason}."),
            format!("Refused: {reason}. {}", advice(reason)),
        )
    } else {
        (
            format!("Refused {tool} ({call_id}): {reason}, and a headless run cannot ask."),
            format!(
                "Refused: {reason}, and this run cannot ask the user. Do not try the same \
                 call again; continue without it, or say which approval the task needs."
            ),
        )
    }
}

/// What a person reads in place of the first half of [`refusal`], which
/// programs read: no call ID, and how to allow the call, with the tool's own
/// rule if `tool_rule` says that this is enough.
pub fn refused(tool: &str, verdict: &Verdict, tool_rule: bool) -> String {
    let reason = &verdict.reason;
    if verdict.decision == Decision::Deny {
        return format!("Refused {tool}: {reason}.");
    }
    let rule = match tool_rule {
        true => format!("add --allow {tool} or "),
        false => String::new(),
    };
    format!(
        "Refused {tool}: {reason}, and a headless run cannot ask. To allow it, {rule}run {} in a \
         terminal and answer there.",
        crate::launcher::name()
    )
}

/// What the model can do about a call that was refused for `reason`.
fn advice(reason: &str) -> &'static str {
    match reason {
        TOO_LONG => {
            "Make the same change in smaller parts, such as one edit_file call for each \
             place in the file."
        }
        INVISIBLE => {
            "Write it without them. They include control characters, zero-width spaces and \
             emoji variation selectors. If the file already has them there, tell the user \
             which lines to change by hand."
        }
        _ => "Do not try the same call again.",
    }
}
