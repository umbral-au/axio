//! The session's worker thread. It runs each prompt as a turn with the
//! same engine, rules and session records as `axio ask`, adds a task list and asks
//! the user where `ask` would refuse. Each turn continues the
//! conversation, which compaction shortens on request. It reports what
//! happens to the interface thread as owned [`Update`]s.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender};
use std::time::Instant;

use axio_core::permission::{Rule, Rules};
use axio_core::{Stop, Turn};
use axio_engine::provider::Provider;
use axio_engine::turn::end;
use axio_providers::provider::Retry;
use axio_runtime::Runtime;
use axio_runtime::background::Processes;
use axio_runtime::files::mention::Spec;
use axio_runtime::files::{Files, Seen, UndoOutcome, UndoPlan};
use axio_runtime::outputs::Outputs;
use axio_runtime::reasoning::Level;
use axio_runtime::session::{Branch, Store, Writer};
use axio_runtime::shell::Shell;
use axio_runtime::usage::Totals;

use super::permissions::Approved;
use super::wording::Shade;
use super::{Message, activity, status, undo};

mod calls;
mod changes;
mod turn;

pub(super) use calls::Running;

/// Why a mention was not attached.
enum AttachError {
    /// The user stopped while a read was waiting for approval.
    Stopped,
    /// Tell the user this, and send nothing.
    Failed(String),
}

/// A mention read, kept so the session log can record what the model saw.
struct Attached {
    spec: Spec,
    output: String,
    seen: Seen,
}

/// Work for the worker. A prompt and a compaction come with the turn
/// that can stop them.
pub(super) enum Job {
    /// A prompt to run as one turn after the earlier ones. `reads` are the
    /// `@path` mentions to attach as real reads before the model is asked.
    Prompt {
        prompt: String,
        reads: Vec<Spec>,
        turn: Turn,
    },
    /// Compact the conversation, with the user's note on what to keep.
    Compact {
        note: String,
        turn: Turn,
    },
    /// Go back to just before the prompt at this position of the active
    /// branch. The next prompt starts a branch there.
    Branch(usize),
    Search(super::session_search::Request),
    /// Reason at this level, or the model's own with `None`, from the next
    /// request on.
    Reasoning(Option<Level>),
    /// Send the next requests with this provider, whose model the user
    /// chose, and the user's compaction threshold for it.
    Model {
        provider: Box<Provider>,
        threshold_setting: Option<u64>,
    },
    /// Inspect a numbered change set or undo the latest clean set.
    Undo(undo::Request),
    /// Carry out the user's choice (`r` or `d`) on a conflicted `/undo`.
    UndoChoice {
        plan: Box<UndoPlan>,
        action: undo::Action,
    },
}

/// Result of an `/undo` request reported to the interface thread.
pub(super) enum UndoUpdate {
    List(undo::List),
    Nothing,
    UntrackedOnly {
        earlier: bool,
        paths: Vec<PathBuf>,
        incomplete: bool,
    },
    Review(Box<UndoPlan>, Option<usize>),
    Unavailable(String),
    Diff(String),
    Applied {
        outcome: UndoOutcome,
        command_paths: Vec<PathBuf>,
        command_incomplete: bool,
    },
}

/// What the worker tells the interface.
pub(super) enum Update {
    Steered,
    Tasks(axio_runtime::tasks::Plan),
    Branch(Result<usize, String>),
    Meter(super::status::Status),
    /// Assistant text arrived; it starts a text block if none is open.
    Text(String),
    /// The assistant message ended.
    TextEnd,
    Thinking,
    Summary(String),
    /// A request's reply begins.
    Step,
    /// The reply in progress broke off and is sent again: none of it is
    /// part of the answer.
    Discarded,
    /// The provider sends its request again after a wait.
    Retrying(Retrying),
    /// A command started; Esc stops it.
    Started {
        search: bool,
        key: u64,
        title: String,
    },
    /// A running command's latest lines, which replace those shown.
    Progress {
        key: u64,
        lines: String,
    },
    /// A call ended, or was refused or declined, with text below its row
    /// and the details its row opens to.
    Finished {
        operation: Option<super::activity::Operation>,
        key: u64,
        title: String,
        failed: bool,
        body: String,
        details: String,
        patch_path: Option<String>,
    },
    /// An attempted change can affect the picker even when a command fails.
    RefreshFiles,
    /// A call waits for the user.
    Approval(Approval),
    /// An automatic compaction started, with its row's title.
    Compacting(String),
    /// A compaction ended: its row's title, the text below it and whether
    /// it failed.
    Compacted {
        title: String,
        body: String,
        failed: bool,
    },
    /// The turn ended. `failure` says why, when it failed, and `usage`
    /// what its replies used and cost, with only what is known.
    /// `details` is the latest turn's usage, the session's and the
    /// context use, saying what is unknown, for `/usage`.
    Ended {
        outcome: Result<(), Stop>,
        failure: Option<String>,
        usage: Option<String>,
        details: Option<String>,
    },
    /// A prompt was not sent. `message` is why, or `None` when the user
    /// stopped it. The draft is `prompt`.
    Refused {
        prompt: String,
        message: Option<String>,
    },
    /// Something failed outside a turn.
    Failure(String),
    /// Progress or result of `/undo`.
    Undo(UndoUpdate),
    /// The worker stopped, after its commands and the session closed.
    /// `spent` is what the whole session used and cost.
    Closed {
        lingering: bool,
        failure: Option<String>,
        spent: Option<String>,
    },
}

/// A request the provider sends again: its name, the wait and when the
/// wait ends.
pub(super) struct Retrying {
    pub(super) name: String,
    pub(super) retry: Retry,
    pub(super) until: Instant,
}

/// A call that needs the user's approval.
pub(super) struct Approval {
    pub(super) can_explain: bool,
    pub(super) full_diff: Option<axio_runtime::files::ReviewDiff>,
    pub(super) title: String,
    pub(super) rows: Vec<(String, Shade)>,
    /// The exact rules that would let the call run without asking, which
    /// `s` approves for the session, when any could.
    pub(super) session: Option<Vec<Rule>>,
    pub(super) reply: Sender<Answer>,
}

/// The user's answer to an approval.
#[derive(Debug, Eq, PartialEq)]
pub(super) enum Answer {
    Yes,
    No(Option<String>),
    /// The turn stopped, or the interface went away.
    Stopped,
}

/// Everything a turn needs, owned by the worker thread.
pub(super) struct Worker {
    pub(super) provider: Provider,
    /// The store the session's log is in, read again to branch.
    pub(super) store: Store,
    pub(super) session: Writer,
    /// The active branch: the conversation every request carries, marked
    /// with session sequence numbers, and where its prompts are.
    pub(super) branch: Branch,
    pub(super) runtime: Runtime,
    pub(super) tools: Tools,
    /// The built-in prompt and instruction files, sent with every turn.
    pub(super) instructions: String,
    /// What every reply of the session used and cost, earlier runs too.
    pub(super) spent: Totals,
    /// The user's compaction threshold for the model, if any. Without one
    /// the threshold follows the output limit of the turn's level.
    pub(super) threshold_setting: Option<u64>,
    /// The most requests one turn may send.
    pub(super) max_steps: u32,
    /// The context use the latest turn ended with, as its replies counted
    /// it. `None` until a turn ends, and after a compaction or a branch,
    /// when the next turn's first request is estimated whole.
    pub(super) context: Option<u64>,
}

/// The executor's state, kept across turns so the file ledger guards
/// later changes with earlier reads. A branch restores the ledger as the
/// log holds it at the branch's start.
pub(super) struct Tools {
    /// The settings' rules.
    pub(super) rules: Rules,
    /// The commands approved for the session, which judge calls too.
    pub(super) approved: Arc<Approved>,
    pub(super) files: Files,
    pub(super) shell: Shell,
    /// The session's saved command output, which `read_output` reads.
    pub(super) outputs: Outputs,
    pub(super) running: Arc<Running>,
    pub(super) out: Sender<Message>,
    /// The key of the latest call's row.
    pub(super) next: u64,
}

impl Worker {
    /// Runs jobs until the interface closes the channel, then stops the
    /// runtime's commands and commits the session.
    pub(super) fn run(mut self, jobs: Receiver<Job>) {
        let declared = [
            Files::tools(),
            vec![
                self.tools.shell.tool(),
                Processes::tool(),
                Outputs::tool(),
                axio_runtime::tasks::tool(),
            ],
        ]
        .concat();
        for job in jobs {
            let (outcome, failure, usage, details) = match job {
                Job::Prompt {
                    prompt,
                    reads,
                    turn,
                } => match self.attach(&turn, &prompt, &reads) {
                    Ok((model_prompt, attached)) => {
                        self.turn(model_prompt, prompt.len(), attached, turn, &declared)
                    }
                    Err(AttachError::Stopped) => {
                        let _ = turn.reject();
                        self.tools.send(Update::Refused {
                            prompt,
                            message: None,
                        });
                        continue;
                    }
                    Err(AttachError::Failed(message)) => {
                        let stop = turn.reject();
                        let message = (stop != Stop::Cancelled).then_some(message);
                        self.tools.send(Update::Refused { prompt, message });
                        continue;
                    }
                },
                Job::Compact { note, turn } => {
                    let (outcome, failure) = self.compact(&note, turn);
                    let details = crate::usage::details(None, &self.spent, None);
                    (outcome, failure, None, Some(details))
                }
                Job::Search(request) => {
                    request.run(
                        &self.store,
                        self.session.id(),
                        self.session.head(),
                        &self.tools.out,
                    );
                    continue;
                }
                Job::Branch(index) => {
                    let result = self
                        .branch(index)
                        .map(|()| index)
                        .map_err(|error| format!("Could not record the session: {error}."));
                    self.tools.send(Update::Branch(result));
                    continue;
                }
                Job::Reasoning(level) => {
                    self.provider.set_reasoning(level);
                    continue;
                }
                Job::Model {
                    provider,
                    threshold_setting,
                } => {
                    self.provider = provider.session(self.session.id());
                    self.threshold_setting = threshold_setting;
                    // The new model counts tokens its own way, so the next
                    // turn estimates its context afresh.
                    self.context = None;
                    continue;
                }
                Job::Undo(request) => {
                    self.undo(request);
                    continue;
                }
                Job::UndoChoice { plan, action } => {
                    self.undo_choice(*plan, action);
                    continue;
                }
            };
            self.tools.send(Update::Ended {
                outcome,
                failure,
                usage,
                details,
            });
        }
        let failure = self
            .session
            .commit()
            .err()
            .map(|error| format!("Could not record the session: {error}."));
        let lingering = self.runtime.shutdown(end::SHUTDOWN_GRACE).is_err();
        self.tools.send(Update::Closed {
            lingering,
            failure,
            spent: crate::usage::total(&self.spent),
        });
    }

    /// Goes back to just before the prompt at `index` of the active branch.
    /// The branch is rebuilt from the log, so a compaction recorded after
    /// that prompt no longer applies.
    fn branch(&mut self, index: usize) -> Result<(), axio_runtime::session::Error> {
        let Some(point) = self.branch.prompts.get(index).copied() else {
            return Err(axio_runtime::session::Error::NoRecord);
        };
        self.session.commit()?;
        let log = self.store.read(self.session.id())?;
        self.session.branch(point.parent)?;
        self.branch = log.branch_from(point.parent);
        self.tools.send(Update::Tasks(self.branch.tasks.clone()));
        self.context = None;
        self.tools.files.restore(&self.branch.seen);
        Ok(())
    }
}

impl Tools {
    fn send(&self, update: Update) {
        let _ = self.out.send(Message::Worker(update));
    }
}
