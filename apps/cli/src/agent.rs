//! `axio agent --desktop-run ID`: runs one turn of another coding agent for
//! Axio Desktop. The agent is a program of its own that the user installed
//! and signed in to. Axio starts it, hands it the prompt, passes its
//! questions to the user and its reports to the window, and records the
//! chat. It decides nothing for the agent and keeps none of its sign-in.
//!
//! [`axio_runtime::runs`] describes the turn's folder. This process takes
//! the folder's lock, opens the chat's log and writes `turn.started`, and
//! only then looks for the agent and starts it, so a slow start never looks
//! like a turn that died. In between it takes the lock on the project folder
//! alone, in every mode, since nothing of Axio's keeps the agent from
//! changing files.
//!
//! The log has the message as `sending` on disk before its first byte goes
//! out, and later what came of it. A crash in between leaves that open. Axio
//! says so and never sends anything a second time by itself.
//!
//! # The record
//!
//! Standard output is the file `record`: one JSON object on each line, at
//! most 4 MiB long. Readers ignore types and fields they do not know. All
//! that the agent says is cut to a limit, stripped of control characters and
//! passed through the filter for credentials. Ids of items are numbers this
//! process gives, rising within the turn. The agent's own ids never appear.
//!
//! | Type | Fields |
//! | --- | --- |
//! | `turn.started` | `version`, `experimental` and `session`, Axio's id of the chat |
//! | `agent.starting` | `name`, `program`, the path on the search path that the person agreed to, and `started`, what Axio was about to start for it: the program itself, or Node and the script it runs. A stop or an error can come first |
//! | `agent.ready` | Once: `name`, `version`, `model`, `effort`, `can` with `resume`, `steer`, `pictures`, `plan`, `effort`, `reasons`, `usage` and `read_only`, and `models`, each with `id`, `name` and `efforts` |
//! | `agent.can` | `can` as in `agent.ready`, when it changes after that |
//! | `item.started`, `item.delta`, `item.completed` | A `message` or `reasoning`, as in a turn of Axio's own |
//! | `item.started`, `item.updated`, `item.completed` | An `agent_step`, whole each time, so the last one counts: `kind` (`read`, `search`, `edit`, `run`, `web` or `other`), `title`, `target`, `outside`, true if it names a path outside the folder, and then `places`, those paths, `actor` for a helper of the agent: `id`, a text that no other helper of the chat has, `parent` and `name`. At its end `status` (`done`, `failed`, `declined`, `interrupted` or `not_run`), which is `declined` or `not_run` only if none of it can have run, `output` and `omitted`, the bytes left out |
//! | `agent.plan` | `steps`, all of them each time: `text` and `state` (`pending`, `active` or `done`) |
//! | `desktop.review` | A question about one action: `request`, `id` of its step if known, `tool` (always `agent`), `kind`, `title`, `action`, `folder`, `why`, `actor`, `outside` and `places` as in a step, `repeat` for a command that may be allowed again when text, folder and actor are the same, `note` when the agent takes words with a refusal, and `tried`, only there if the agent has begun with it already and asks a second time. An action over the limit has `part` and `omitted` in place of `action` |
//! | `desktop.question` | `request`, `actor` and up to four `questions`: `text`, up to eight `options` with `label` and `detail`, `many` when several may be chosen, `free` when words may be given |
//! | `request.withdrawn` | `request`: the agent no longer asks |
//! | `agent.waiting` | `for`: the commands and helpers, each with a `title`, that the agent said still run after its answer |
//! | `agent.usage` | What the agent reports of `input`, `output`, `cached`, `context` (`used`, `window`) and `cost` (`usd`, `source` `agent`) |
//! | `agent.limit` | `name`, `used_percent`, `resets_at` |
//! | `agent.delivery` | `message` or `steer`, and the `state` of it: `arrived`, `not_arrived` or `unknown`. Only what did not arrive may be sent again. A `steer` that none names was never read |
//! | `agent.notice` | `text`, one short line. `axio` is true for Axio’s own notices, such as what it stopped |
//! | `turn.ended` | `outcome` and `stop` |
//! | `result` | The last line, as in a turn of Axio's own, with `cause` and `next` for a turn that failed, and `cleanup`: `complete`, `incomplete` or `unknown`, which is all that is said unless the end was seen. `items` is the last id that an item got and `steers` the last number of a `steer`, by which a reader knows that it lacks none. It never has `desktop_turn`, since Axio cannot undo what another program did. A `text` that is too long for the line is cut |
//!
//! `cause` is `not_installed`, `too_old`, `not_signed_in`, `start_timeout`,
//! `silent`, `crashed`, `protocol`, `limit`, `conversation_lost`,
//! `cannot_read_only`, `folder_busy`, `too_large`, `program_changed` or
//! `agent_error`, and `next` says in one sentence what to do about it. After
//! `conversation_lost`, `folder_busy`, `too_large` and `program_changed`
//! nothing was sent. A turn that was stopped because [nobody followed
//! it](#the-end) has the outcome `interrupted`, the cause `unattended` and no
//! `next`.
//!
//! Other events can follow while a question is open, since an agent can work
//! on several things at once.
//!
//! # Questions
//!
//! One question is open at a time. Others wait here and are asked after an
//! answer or a withdrawal. Reviews and questions share one rising number,
//! which a question gets when it is asked. It never changes after that: if
//! the agent asks for something else, this one is withdrawn and the new one
//! has its own number. `answer-N` counts only as exactly one of
//!
//! ```json
//! {"request":1,"allow":true}
//! {"request":1,"allow":false}
//! {"request":1,"allow":false,"note":"…"}
//! {"request":1,"answers":[{"options":[0],"text":"…"}]}
//! ```
//!
//! Each entry of `answers` is for the question at its place. `options` count
//! from 0, and `text`, which may be left out, has at most 4,096 bytes, no
//! character that does not show and no credential.
//!
//! - An answer that was there before its question, comes after the end of it
//!   or is damaged grants nothing. A damaged one cannot be replaced, so an
//!   `agent.notice` says so and the question is asked again.
//! - The log has the action on disk before the agent hears a yes. Without a
//!   result there its outcome is unknown, and it is never done again.
//! - `action` is all that gets approved. Characters that do not show are
//!   written out as codes, never hidden. What was cut or filtered cannot be
//!   allowed one at a time.
//! - The agent hears an approval for this one time. Axio never passes on one
//!   for longer, which would end up in the agent's own settings.
//! - A question waits for as long as it takes. Time, a crash or a closed
//!   window approves nothing, and Stop declines what is open.
//! - In a turn that works without asking, a review is answered as in a turn
//!   of Axio's own: by the window, or by this process once the user chose to
//!   let the turn work on. Then only what was asked after the window left is
//!   allowed here. What a window was there for or a person declined waits for
//!   a person, also when another step asks for the same under a new number or
//!   for another reason, and so does every `desktop.question`.
//! - In a read-only turn this process declines every request and shows none,
//!   also one to leave the agent's planning mode. Codex gets no such turn,
//!   as a command that a rule allows runs outside its sandbox there without
//!   a request.
//!
//! # The end
//!
//! Work that the agent said still runs is part of the turn. Stop interrupts
//! the agent in its own way. After 2 seconds Axio stops its process group and
//! [what left it](axio_runtime::process::Strays). A stuck turn has 5 seconds.
//! If the agent has exited or was never started, or if its group has been
//! told to stop, the turn has up to 6.5 seconds from the same Stop to finish
//! checking for strays and write the log and result. An end that the agent
//! reported before that stays what it was. What still ran then, or was never
//! announced, is ended and named in an `agent.notice`, which says "by force"
//! only if it was.
//!
//! An agent that can act without a question does not wait when nobody is
//! there to answer. So in a turn that works without asking, this process
//! looks for a window all the time. If none follows the turn and none left
//! `keep` or `stop`, as after a crash, it stops the turn in the same way, and
//! before the agent is started it starts none. What was changed until then
//! stays. `error` says that, and only if `cleanup` is `complete` that the
//! agent and all that it was seen to start were stopped. If no program of the
//! agent was started, not even for its version, it says that. The chat can go
//! on with another turn.

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, IsTerminal};
#[cfg(unix)]
use std::os::fd::AsFd;
#[cfg(windows)]
use std::os::windows::io::AsHandle;
use std::path::Path;
use std::sync::Arc;

use axio_runtime::files::Files;
use axio_runtime::places::Places;
use axio_runtime::runs::Run as Folder;

use crate::ask::desktop;
use crate::report;

mod asked;
mod events;
pub(crate) mod filter;
mod log;
pub(crate) mod program;
pub(crate) mod record;
mod turn;

pub(crate) fn main(mut args: impl Iterator<Item = OsString>) -> u8 {
    let id = match (args.next(), args.next(), args.next()) {
        (Some(flag), Some(id), None) if flag == "--desktop-run" => id.into_string().ok(),
        _ => None,
    };
    let Some(id) = id.filter(|_| !io::stdout().is_terminal()) else {
        return report(
            2,
            "Axio Desktop uses this command to run other coding agents.",
        );
    };
    let places = match Places::from_env() {
        Ok(places) => places,
        Err(error) => return report(2, &format!("{error}.")),
    };
    let data = places.data.as_deref().unwrap_or(Path::new(""));
    let (folder, agent) = match Folder::open_for_agent(data, &id) {
        Ok(opened) => opened,
        Err(error) => return report(2, &format!("Could not start the Desktop turn: {error}.")),
    };
    #[cfg(unix)]
    if let Err(error) = crate::end_as_interrupt() {
        return report(1, &format!("Could not start the Desktop turn: {error}."));
    }
    let files = match std::env::current_dir().and_then(Files::new) {
        Ok(files) => files,
        Err(_) => return report(1, "Could not open the working directory."),
    };
    let folder = Arc::new(folder);
    let (turn, cancel) = match crate::start_turn() {
        Ok(started) => started,
        Err(code) => return code,
    };
    let Ok(watch) = desktop::watch(&folder, cancel) else {
        return report(1, "Could not watch for a request to stop.");
    };
    let Ok(record) = output() else {
        return report(1, "Could not open the turn's record.");
    };
    let log = match log::Log::open(&folder, &agent, files.root()) {
        Ok(log) => log,
        Err(message) => return report(1, &message),
    };
    let (root, stop) = (files.root(), turn.stop_token());
    let record = record::Record::new(Box::new(record));
    turn::Turn::new(folder, agent, root, data, stop, log, record).run(watch)
}

/// Standard output without the library's buffer, which would not tell how
/// much of a line was written.
fn output() -> io::Result<File> {
    #[cfg(unix)]
    let output = io::stdout().as_fd().try_clone_to_owned()?;
    #[cfg(windows)]
    let output = io::stdout().as_handle().try_clone_to_owned()?;
    Ok(output.into())
}
