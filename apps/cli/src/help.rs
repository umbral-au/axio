//! Help for each command. `axio --help` ([`HELP`]) is the short first
//! screen; the others hold each command's options in full.

pub(crate) const HELP: &str = "Axio

Usage: axio [SESSION] [--model ID] | axio [--help | --version]
       axio ask [OPTIONS] [PROMPT]
       axio COMMAND [OPTIONS]
       axio help [COMMAND [SUBCOMMAND]]

Get started:
  axio providers              See which providers are ready to use
  axio auth login chatgpt     Use your ChatGPT plan with chatgpt:ID
  axio auth set openai        Save a key, or set OPENAI_API_KEY; also
                              anthropic and opencode-go
  axio models --ready         List the models you can use now
  axio doctor                 Check the setup, with a fix for each problem
  axio --model ID             Start a session with a model from the list
  axio ask \"Fix the tests\"    Run one task without a terminal
  axio --continue             Continue this folder's latest session
  axio sessions export --latest -o session.md
                              Save the latest session as Markdown

Commands:
  ask, -p, --print  Run one task without a terminal
  auth              Sign in with ChatGPT or manage provider keys
  providers         Show whether each provider is ready, and its models
  models            List the models Axio knows, with prices and windows
  doctor            Check folders, settings, the default model and keys
  config            Inspect settings or change a user default
  sessions          List sessions; sessions export writes one as Markdown
  runs              List Axio Desktop's turns that still work, or stop one
  help, -h, --help  Show this help; axio COMMAND --help has a command's
  -V, --version     Print the version, and the commit of a stamped build

In an interactive session (no arguments, stdin and stdout terminals):
  Enter             Send the prompt; Axio asks before changing files or
                    running commands
  /model [ID]       Pick a model, or choose ID; Enter uses it for this
                    session and Ctrl+S also saves it as your default
  /provider [NAME]  Browse providers, add a key or view models
  /                 List the commands as you type; /help explains each
  Esc, Ctrl+C       Stop the turn; while a command runs, Esc stops only it
  Ctrl+D            Exit, as does Ctrl+C twice

SESSION is --continue, --session ID or --new-session ID; see axio help
ask. Ctrl+O opens the details of a finished call. /new and /resume start
or reopen sessions, /branch revises an earlier prompt, /undo reverts the
latest file changes, /undo list browses sets and /undo N reviews one. /compact
summarises older work, and a turn near a known model's context limit
does so first. /reasoning [LEVEL] shows or changes reasoning and
/permissions lists the approval rules. /status shows the workspace and
resume command, /usage shows totals, and /exit closes the session.
/jobs manages background work. /tasks shows the plan. /queue lists drafts.
/stop stops the turn and restores pending drafts.
/copy requests a clipboard copy of the reply. /palette searches commands.
/config inspects settings. /settings saves /composer and /activity choices.
/appearance previews /layout and /theme. /keybindings picks its shortcut.
Ctrl+G opens providers with a draft. F3 or /inspect opens session details.

Run axio COMMAND --help or axio help COMMAND for options and examples.

Exit status: 0 success, 1 failure, 2 usage or input error, 130 interrupted.";

pub(crate) const ASK: &str = "Usage: axio ask [SESSION] [OPTIONS] [PROMPT]
       axio -p [SESSION] [OPTIONS] [PROMPT]

Run one task without a terminal and print the answer. The prompt is the
argument, or the first line of stdin. -p, --print takes the same
options and, without a prompt argument, reads all of stdin as one
prompt, up to 65536 bytes.

Examples:
  axio ask \"Explain what src/main.rs does\"
  axio -p < task.md
  axio ask --continue \"Now add a test for it\"
  axio ask --allow \"shell:cargo test *\" \"Fix the failing test\"

SESSION chooses the session to record into, for axio and axio ask:
  --continue       Continue the latest session in this folder
  --session ID     Continue a session by its id, a unique start of it,
                   or the path of its log
  --new-session ID Start a session with this id, if it is unused

Options:
  --json           Write events as JSON Lines (experimental)
  --strict         Exit 1 if any tool call failed, was refused or did
                   not finish, or if command cleanup was incomplete.
                   A later success does not clear an earlier failure.
                   Completed edits stay in place.
  --model ID       Answer with this model instead of AXIO_MODEL.
                   Use chatgpt:ID after axio auth login chatgpt, or
                   use openai:ID, anthropic:ID, opencode-go:ID or
                   NAME:ID for a configured endpoint. Any other NAME is
                   refused; write openai:ID for an ID with a colon.
                   API key providers use OPENAI_API_KEY,
                   ANTHROPIC_API_KEY or OPENCODE_GO_API_KEY before a
                   saved key
  --reasoning LEVEL
                   Reason at LEVEL: off, minimal, low, medium, high,
                   xhigh or max, or default for the model's own. A level
                   the model lacks becomes the nearest it has, and none
                   is sent to a model whose levels are unknown
  --max-steps N    Send at most N requests in the turn, 1 to 1000,
                   instead of turn.max_steps (200 by default). A turn
                   whose last reply still calls tools then fails
  --allow RULE     Run calls that match RULE without approval
  --ask RULE       Require approval for calls that match RULE
  --deny RULE      Refuse calls that match RULE
  -h, --help       Show this help

A RULE names a tool, optionally with a pattern: edit_file,
edit_file:src/** or \"shell:cargo test *\". The tools are read_file,
edit_file, write_file, find_files, search_files, shell, process and
read_output. The process and read_output rules take no pattern. The
terminal also accepts update_tasks without a pattern to update its
task list, allowed by default. A find_files or
search_files pattern matches the folder or file searched. Deny wins
over ask, and ask over allow. By default reads and searches inside the
working directory run, as do reads of command output the session saved
and polling or stopping the session's background commands. Other
calls, including writes to a background command's input, need
approval, which a headless run cannot give, so it refuses them. A
search never lists a path that a read_file deny rule or a deny rule for
that search tool matches, and search_files never reads a file that a
read_file ask rule matches.

Requests carry AGENTS.md instruction files: a personal one from
~/.config/axio (%APPDATA%\\axio on Windows), then the project's from
the repository root to the working directory.

Settings are JSON files: user-settings.json in that same folder, then
the project's .axio/project-settings.json and .axio/local-settings.json.
AXIO_MODEL and flags override them. A project's settings can add ask and
deny rules, which apply at once unless you decline its folder. They can
choose the model and reasoning level, which wait until you trust it, but
never allow rules or endpoints. axio asks about a folder once, and again
when what those files would apply changes.

Exit status: 0 success, 1 failure, 2 usage or input error, 130 interrupted.";

pub(crate) const AUTH: &str = "Usage: axio auth set PROVIDER [--stdin]
       axio auth list
       axio auth login chatgpt [--new | NUMBER]
       axio auth logout chatgpt [NUMBER]
       axio auth storage chatgpt [file | keychain]  (macOS)
       axio auth remove PROVIDER

Use axio auth login chatgpt to continue with ChatGPT in a browser.
Select chatgpt:ID to use your plan. Run axio models --provider chatgpt
after signing in. Login leaves your default and API keys unchanged.

Save a provider's key so axio can use it without a variable. PROVIDER
is openai, anthropic or opencode-go. A set OPENAI_API_KEY,
ANTHROPIC_API_KEY or OPENCODE_GO_API_KEY comes before a saved key.

Examples:
  axio auth set anthropic            Type the key at a hidden prompt
  axio auth set openai --stdin < key.txt
  axio auth list                     See where each key comes from
  axio doctor                        Check the default model's key

  set PROVIDER     Save a key at the hidden prompt, which
                   waits 5 minutes; a key is never an argument
    --stdin        Read the key from a pipe instead, up to 4096 bytes
  list             Show whether each provider's key is available, and
                   whether it comes from its variable or was saved,
                   never the key itself
  remove PROVIDER  Delete the saved key for PROVIDER
  -h, --help       Show this help

Run axio help auth SUBCOMMAND for one subcommand.";

const LOGIN: &str = "Usage: axio auth login chatgpt [--new | NUMBER]

Continue with ChatGPT in your system browser. Requires a terminal, or
Axio Desktop, which has a button for it and uses --app.
Approve plan access there. Ctrl+C cancels. Sign-in expires after five
minutes. Run axio auth list for account numbers. Use --new to add an
account or NUMBER to sign in again and make that account active.

On macOS, new ChatGPT sign-ins default to file storage. Programs
running as you can read the key and account file. To use Keychain,
run axio auth storage chatgpt keychain before signing in.

Run axio models --provider chatgpt for the account's eligible models.
Choose chatgpt:ID to use your ChatGPT plan or credits. Sign-in does
not change your default model. Manage usage at
https://chatgpt.com/settings/usage";

const STORAGE: &str = "Usage: axio auth storage chatgpt [file | keychain]

On macOS, omit the last argument to check storage without unlocking
ChatGPT. New data folders default to file storage. Existing accounts
keep their setting. You can choose Keychain before your first sign-in.
Confirm changes in the terminal. All ChatGPT accounts in this data
folder switch together. Sign-in and API keys stay in place. No network
request is made.

File storage avoids ChatGPT Keychain prompts on later launches.
Programs running as you can read both the local key and account file.

Examples:
  axio auth storage chatgpt file
  axio auth storage chatgpt keychain";

const LOGOUT: &str = "Usage: axio auth logout chatgpt [NUMBER]

End the active or numbered ChatGPT session and clear its local tokens.
The account number and registration remain for the next sign-in.
Run axio auth list for numbers. Saved API keys stay in place.";

pub(crate) const AUTH_SET: &str = "Usage: axio auth set PROVIDER [--stdin]

Save PROVIDER's key: openai, anthropic or opencode-go. Type it at the
hidden prompt, which waits 5 minutes; a key is never an argument. A set
variable, such as OPENAI_API_KEY, comes before the saved key.

Examples:
  axio auth set anthropic            Type the key at a hidden prompt
  axio auth set openai --stdin < key.txt

  --stdin      Read the key from a pipe instead, up to 4096 bytes
  -h, --help   Show this help";

pub(crate) const AUTH_LIST: &str = "Usage: axio auth list

Show whether each provider's key is available, and whether it comes
from its variable or was saved, never the key itself. List ChatGPT
account numbers and the active account, or how to sign in, without
connecting.

Examples:
  axio auth list               See where each key comes from
  axio providers               See which providers are ready

  -h, --help   Show this help";

pub(crate) const AUTH_REMOVE: &str = "Usage: axio auth remove PROVIDER

Delete the saved key for PROVIDER: openai, anthropic or opencode-go. A
key set in its variable stays in use.

Examples:
  axio auth remove openai
  axio auth list               Check that it is gone

  -h, --help   Show this help";

pub(crate) const MODELS: &str = "Usage: axio models [--provider NAME] [--ready] [--json] [WORD...]

List the models /model offers, with each one's window, prices and
reasoning levels where known, and the variable its key needs when that
is unset. WORDs keep the models whose provider:id holds every one.

Examples:
  axio models                  Every model Axio knows
  axio models --ready          Only the models you can use now
  axio models --provider opencode-go flash
                               OpenCode Go models matching flash
  axio ask --model openai:ID \"...\"
                               Use one for a task

  --provider NAME  Only NAME's models; axio providers lists the names.
                   Also --provider=NAME
  --ready          Only models with local credentials or that need none
  --json           One JSON object per line
  -h, --help       Show this help

To choose a default, use /model in a session, where Ctrl+S saves it, or
set AXIO_MODEL or model in user-settings.json.";

pub(crate) const PROVIDERS: &str = "Usage: axio providers [--json]

List each provider once: the built-in openai, anthropic and opencode-go,
then your endpoints and chatgpt, whose models come with your account.
See readiness, model counts and the default model without displaying
credentials or contacting a provider.

Examples:
  axio providers               See which providers are ready
  axio auth set anthropic      Save the key one needs
  axio models --provider anthropic
                               List one provider's models

  authenticated  Signed in or a key is present. API keys are unchecked.
  needs key      Set the named variable, or run axio auth set PROVIDER
  not signed in  Run axio auth login chatgpt. --json leaves this row out.
  local          An endpoint on this machine
  no key         An endpoint that takes no key
  unavailable    Rename a custom endpoint that conflicts with chatgpt

  --json       One JSON object per line: provider, kind, availability,
               key_variable, models and default
  -h, --help   Show this help";

pub(crate) const DOCTOR: &str = "Usage: axio doctor [--json]

Check the folders, settings, project trust, default model, its key and
the endpoints, with a fix for each problem. Exits 1 when a check fails.

Examples:
  axio doctor                  Read the report and follow each Fix
  axio auth set openai         Save a key the report says is missing
  axio doctor --json           One JSON object per check

  --json       One JSON object per line
  -h, --help   Show this help";

pub(crate) const CONFIG: &str = "Usage: axio config [--json]
       axio config get NAME [--json]
       axio config set --user NAME VALUE [--json]
       axio config unset --user NAME [--json]

Show the settings that apply in this folder, the layer and file each
comes from, the order of the layers and whether the project's settings
apply. Endpoints and approval rules appear as counts. Works offline.

Set or unset a user default for model, reasoning or turn.max_steps
(1 to 1,000). Only --user writes user-settings.json. Other settings
and project files stay intact. Each edit shows the effective value,
including any override. With --json the result has the same shape as get.

Examples:
  axio config                  List every setting and its origin
  axio config get model        Show the model that applies, and why
  axio config --json           One JSON object with the whole report
  axio config set --user reasoning high
  axio config unset --user reasoning

  --json       Print JSON
  -h, --help   Show this help";

pub(crate) const SESSIONS: &str =
    "Usage: axio sessions [--search TEXT | --search-stdin | --select-stdin] [--offset N] [--limit N] [--json]
           [--search-in (prompts | messages)]
       axio sessions export (ID | --latest) [--full] [--output FILE]
       axio sessions export (ID | --latest) --json
       axio sessions export ID --json --page (N | latest)
           [--snapshot TOKEN] [--search-stdin [--search-in messages]]
           [--with-recall]
       axio sessions export ID --json --page all --snapshot TOKEN
       axio sessions delete ID [--snapshot TOKEN] [--json]

List this folder's sessions, newest first: id, when each was last
written in UTC, turns and first prompt. Reads the logs only and opens
no connection.

Examples:
  axio sessions --search parser    Find a session by its prompts
  axio --session ID                Continue it in a terminal
  axio ask --session ID \"...\"      Continue it without one
  axio sessions export --latest -o session.md

  --search TEXT  Only sessions with a prompt that contains TEXT,
                 ignoring case
  --select-stdin Select 1–128 unique session IDs by lowercase SHA-256 hash, one per line from a pipe
  --search-stdin Read the phrase from a pipe (one line, up to 4096 bytes)
  --search-in messages
                 Search the questions and replies of each session's
                 active branch instead of prompts, the default
  --offset N     Skip N matching sessions before applying the limit
  --limit N      List at most N sessions (default 50)
  --json         One JSON object per line: id, modified, turns,
                 partial, state and first. Searching messages adds
                 match, with the role and an excerpt
  -h, --help     Show this help
  export         Write Markdown or redacted JSON. See
                 axio sessions export --help
  delete         Delete one for good. See axio sessions delete --help";

pub(crate) const DELETE: &str = "Usage: axio sessions delete ID [--snapshot TOKEN] [--json]

Delete one of this folder's sessions for good, with its pictures, saved
output and the file versions it kept for undo. What another session uses
stays, and so do the files in your project.

The first call deletes nothing. It shows what would go and prints the
command that goes ahead. That command deletes only what was shown. If the
session changed since, or is in use, it stays.

Axio Desktop keeps the name you gave a chat there, its draft and queued
follow-ups. To remove those too, delete the chat in Desktop instead.

Examples:
  axio sessions                  Find the id
  axio sessions delete ID        See what goes
  axio sessions delete ID --snapshot TOKEN

  ID                The whole id of the session
  --snapshot TOKEN  Delete exactly what was shown with this token
  --json            Print one JSON object: what would go, with its
                    snapshot token, or that it is deleted
  -h, --help        Show this help";

pub(crate) const EXPORT: &str =
    "Usage: axio sessions export (ID | --latest) [--full] [--output FILE]
       axio sessions export (ID | --latest) --json
       axio sessions export ID --json --page (N | latest)
           [--snapshot TOKEN] [--search-stdin [--search-in messages]]
           [--with-recall]
       axio sessions export ID --json --page all --snapshot TOKEN

Write the active branch of a session to stdout as Markdown by default.
Include prompts, replies and tool calls. Credentials are redacted.
Reasoning and settings are omitted.

Examples:
  axio sessions export --latest
  axio sessions export --latest --full -o session.md
  axio sessions export ID > session.md
  axio sessions export --latest --json

  ID | --latest  The session by id, unique start or log path, or the
                 latest in this folder
  --json         Write redacted, role-tagged parts to stdout only
  --page N       Read one page by exact ID, starting at 1, or latest
  --page all     Stream one JSON line per page with --snapshot and no recall
  --snapshot TOKEN  Keep the same history across page reads
  --search-stdin With --page latest, look for a piped question phrase
  --search-in messages
                 With --search-stdin, look in replies too and open the
                 page with the oldest match
  --with-recall  Include up to 64 recent prompts on a paged read
  --full         Add each call's arguments and output
  -o, --output FILE
                 Write a new file instead; an existing one is kept
  -h, --help     Show this help";

pub(crate) const RUNS: &str = "Usage: axio runs [--json]
       axio runs stop ID

List the turns that Axio Desktop started and that have not ended, also
when you closed it: id, state and for how long, what each does and its
project. A turn of another coding agent has the agent's name. Turns in a
terminal are not listed. The list never shows a prompt, a command or a
file's name or contents.

Examples:
  axio runs                    See what works and what waits for you
  axio runs stop ID            End one turn now and save its chat

  starting     Sent, and its engine has yet to begin
  working      With the time since it was sent
  waiting      With the time since it asked. Answer in Axio Desktop
  stopping     Asked to stop, and still ending its commands
  unknown      Axio cannot tell whether it still works

  stop ID      Stop one turn by its id, or a unique start of it. Ends
               its commands and approves nothing. Changes already made
               stay. Exits 1 unless it has ended after 10 seconds
  --json       One JSON object per line: id, state, doing, tool,
               project, started and waiting_since, and agent for a turn
               of another coding agent
  -h, --help   Show this help";

/// The help `axio help WORDS` shows: the first screen, or a command's or
/// subcommand's own.
pub(crate) fn topic(words: &[&str]) -> Option<&'static str> {
    Some(match words {
        [] | ["help" | "-h" | "--help"] => HELP,
        ["ask" | "-p" | "--print"] => ASK,
        ["auth"] => AUTH,
        ["auth", "set"] => AUTH_SET,
        ["auth", "list"] => AUTH_LIST,
        ["auth", "login"] => LOGIN,
        ["auth", "storage"] => STORAGE,
        ["auth", "logout"] => LOGOUT,
        ["auth", "remove"] => AUTH_REMOVE,
        ["models"] => MODELS,
        ["providers"] => PROVIDERS,
        ["doctor"] => DOCTOR,
        ["config"] | ["config", "get" | "set" | "unset"] => CONFIG,
        ["sessions"] => SESSIONS,
        ["sessions", "export"] => EXPORT,
        ["sessions", "delete"] => DELETE,
        ["runs"] | ["runs", "stop"] => RUNS,
        _ => return None,
    })
}

/// The help for `command`, given its arguments, when they ask for help
/// with `-h` or `--help`: a subcommand's when the first one names it.
pub(crate) fn asked(command: &str, args: &[Option<&str>]) -> Option<&'static str> {
    let mut value = false;
    let requested = args.iter().any(|arg| {
        if value {
            value = false;
            return false;
        }
        value = command == "sessions"
            && matches!(
                arg,
                Some("--search" | "--search-in" | "--offset" | "--limit" | "--output" | "-o")
            );
        matches!(arg, Some("-h" | "--help"))
    });
    if !requested {
        return None;
    }
    match args.first() {
        Some(Some(sub)) if topic(&[command, sub]).is_some() => topic(&[command, sub]),
        _ => topic(&[command]),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_usage_names_every_command_of_a_session() {
        let documented = include_str!("../../../docs/commands.txt");
        let words: Vec<&str> = documented
            .lines()
            .filter_map(|line| line.split_whitespace().next())
            .collect();
        assert!(words.len() > 5 && words.iter().all(|word| word.starts_with('/')));
        for word in words {
            assert!(super::HELP.contains(word), "usage lacks {word}");
        }
    }
}
