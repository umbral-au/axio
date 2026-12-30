//! Continuing a session, leaving it for another one and going back to an
//! earlier prompt.

use std::path::Path;
use std::sync::Arc;
use std::thread;

use axio_core::{Entry, Item, Stop};
use axio_engine::provider;
use axio_engine::session::{self, Opened};
use axio_runtime::files::{self, Files};
use axio_runtime::session::{Branch, Ending, Store};
use axio_settings::settings::{Layer, Settings};
use axio_term::{Notice, Outcome, Transcript};

use super::backend::{Backend, Log, model};
use super::pickers::Picker;
use super::sessions::{self, Sessions};
use super::{Message, Session, activity, copy, status, wording, workspace};

/// Lines of the last answer a resumed session shows.
const RESUMED_LINES: usize = 12;

/// Only suggest known launchers and arguments safe to copy into a shell.
/// A model chosen with a flag or the picker might not be the next default.
pub(super) fn resume_command(id: &str, settings: &Settings) -> String {
    let launcher = crate::launcher::name();
    let mut command = format!("{launcher} --session {id}");
    if let Some(entry) = settings.model()
        && entry.layer == Layer::Flag
        && let Some(model) = entry.value.as_str()
        && model
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._:/".contains(&b))
    {
        command.push_str(" --model ");
        command.push_str(model);
    }
    command
}

/// The log of an opened session that continues, which `store` holds, or
/// why it opened read-only. Shows what it resumes.
pub(super) fn continued(
    transcript: &mut Transcript,
    prompts: &mut Vec<String>,
    session_id: &mut Option<String>,
    store: Store,
    opened: Opened,
    root: &Path,
) -> Result<Log, String> {
    resumed(transcript, &opened.id, &opened.branch, root);
    if let Err(reason) = &opened.writer {
        transcript.notice(Notice::Failure, reason);
    }
    *prompts = prompt_texts(&opened.branch);
    // A session that opens read-only takes no prompts.
    opened.writer.map(|writer| {
        *session_id = Some(opened.id);
        Log::Continue {
            store,
            writer: Box::new(writer),
            branch: Box::new(opened.branch),
            spent: Box::new(opened.spent),
            environment: opened.environment,
        }
    })
}

/// The prompts of a branch, oldest first. Compaction keeps every prompt.
fn prompt_texts(branch: &Branch) -> Vec<String> {
    branch
        .history
        .entries()
        .iter()
        .filter_map(|entry| match entry {
            Entry::Prompt(text) => Some(text),
            _ => None,
        })
        .zip(&branch.prompts)
        .map(|(text, point)| text[..point.draft_bytes].to_owned())
        .collect()
}

/// What a resumed session shows instead of its transcript: the last
/// prompt, the folded answer, how the session ended and a summary of
/// changed files.
fn resumed(transcript: &mut Transcript, id: &str, branch: &Branch, root: &Path) {
    let turns = branch.prompts.len();
    let plural = if turns == 1 { "" } else { "s" };
    transcript.notice(
        Notice::Info,
        &format!(
            "Resumed session {id} after {turns} turn{plural}. Earlier turns are not shown again."
        ),
    );
    let entries = branch.history.entries();
    let last = entries
        .iter()
        .rposition(|entry| matches!(entry, Entry::Prompt(_)));
    if let Some(index) = last
        && let Entry::Prompt(prompt) = &entries[index]
    {
        let point = branch.prompts.last().expect("a prompt has a branch point");
        transcript.prompt(&prompt[..point.draft_bytes]);
        // Compaction keeps the final answer, so it is still here.
        let answer = entries[index + 1..]
            .iter()
            .rev()
            .find_map(|entry| match entry {
                Entry::Item(Item::Message { text }) if !text.trim().is_empty() => Some(text),
                _ => None,
            });
        if let Some(answer) = answer {
            let lines: Vec<&str> = answer.trim_end().lines().collect();
            let mut text = lines[..lines.len().min(RESUMED_LINES)].join("\n");
            if lines.len() > RESUMED_LINES {
                text.push_str(&format!("\n… {} more lines", lines.len() - RESUMED_LINES));
            }
            let id = transcript.text();
            transcript.append(id, &text);
            transcript.finish(id, Outcome::Done);
        }
    }
    let ending = match branch.ending {
        Ending::Stopped(Stop::Cancelled) => "The last turn was stopped.",
        Ending::Stopped(_) => "The last turn ended early.",
        Ending::Unfinished => "Axio exited before the last turn ended.",
        _ => "",
    };
    if !ending.is_empty() {
        transcript.notice(Notice::Info, ending);
    }
    for (id, name, arguments) in session::uncertain(branch) {
        let call = wording::Call::new(id, name, arguments);
        transcript.notice(
            Notice::Failure,
            &format!(
                "May have partly run: {}. It was not run again.",
                wording::action(&call)
            ),
        );
    }
    if branch.unknown > 0 {
        let count = branch.unknown;
        let (records, are) = if count == 1 {
            ("record", "is")
        } else {
            ("records", "are")
        };
        transcript.notice(
            Notice::Info,
            &format!("{count} {records} from a newer version of Axio {are} not shown."),
        );
    }
    let summary = files::summarize_resume(&branch.changes);
    let lines = session::resume_lines(root, &summary);
    if let Some(intact) = lines.intact {
        transcript.notice(Notice::Info, &intact);
    }
    if let Some(outside) = lines.outside {
        transcript.notice(Notice::Failure, &outside);
    }
    if let Some(commands) = lines.commands {
        transcript.notice(Notice::Info, &commands);
    }
}

impl Session {
    /// Closes the session as on exit, so it can be resumed, and starts a
    /// new one with the same model, reasoning level and settings. It is
    /// created when its first prompt is sent.
    pub(super) fn new_session(&mut self) {
        match &self.backend {
            Backend::None => {
                self.transcript.notice(Notice::Info, &self.setup_hint());
                return;
            }
            Backend::Broken(problem) => {
                let problem = problem.clone();
                self.transcript.notice(Notice::Failure, &problem);
                return;
            }
            Backend::Ready(model) if matches!(model.log, Log::New(_)) => {
                self.transcript
                    .notice(Notice::Info, "This session is new already.");
                return;
            }
            _ => {}
        }
        let made = Store::locate()
            .map_err(|error| format!("Could not use a folder for sessions: {error}."))
            .and_then(|store| {
                let mut provider = provider::choose(&self.settings)?;
                if let Some(view) = self.view() {
                    provider.set_reasoning(view.requested());
                }
                let files = Files::new(&self.start.workspace)
                    .map_err(|_| "Could not open the working directory.".to_owned())?;
                Ok((store, provider, files))
            });
        let (store, provider, files) = match made {
            Ok(made) => made,
            Err(problem) => {
                self.transcript.notice(Notice::Failure, &problem);
                return;
            }
        };
        let next = Box::new(model(
            &self.start,
            &self.settings,
            provider,
            store,
            files,
            Log::New(None),
        ));
        self.backend = match std::mem::replace(&mut self.backend, Backend::None) {
            Backend::Started { jobs, thread } => {
                drop(jobs);
                Backend::Closing {
                    thread,
                    next,
                    waiting: Vec::new(),
                }
            }
            Backend::Closing { thread, .. } => Backend::Closing {
                thread,
                next,
                waiting: Vec::new(),
            },
            _ => Backend::Ready(next),
        };
        let said = match self.session_id.take() {
            Some(id) => format!(
                "Started a new session. Continue the previous one with /resume or {}.",
                resume_command(&id, &self.settings)
            ),
            None => "Started a new session.".to_owned(),
        };
        self.status = status::Status::default();
        self.usage_details = None;
        self.monitor = Default::default();
        self.tasks = Default::default();
        self.prompts.clear();
        self.replies = workspace::Replies::default();
        self.details.clear();
        self.fold = activity::Fold::default();
        self.answer = copy::Answer::default();
        self.approved = Arc::default();
        self.transcript.notice(Notice::Info, &said);
    }

    /// Opens the picker of earlier prompts to branch before.
    pub(super) fn open_branches(&mut self) {
        if self.prompts.is_empty() {
            self.transcript
                .notice(Notice::Info, "There is no earlier prompt to branch from.");
            return;
        }
        if let Backend::Broken(problem) = &self.backend {
            self.transcript.notice(Notice::Failure, problem);
            return;
        }
        self.picker = Some(Picker::Branch(0));
        self.control.open_picker();
    }

    /// Opens the picker of this folder's other sessions, which are listed
    /// on another thread.
    pub(super) fn open_sessions(&mut self, query: &str) {
        if matches!(self.backend, Backend::None) {
            self.transcript.notice(Notice::Info, &self.setup_hint());
            return;
        }
        let store = match Store::locate() {
            Ok(store) => store,
            Err(error) => {
                self.transcript.notice(
                    Notice::Failure,
                    &format!("Could not use a folder for sessions: {error}."),
                );
                return;
            }
        };
        let workspace = self.start.workspace.to_string_lossy().into_owned();
        let current = self.session_id.clone();
        let (picker, token) = Sessions::loading(query);
        let sender = self.sender.clone();
        let spawned = thread::Builder::new()
            .name("axio-sessions".into())
            .spawn(move || {
                let listed = sessions::list(&store, &workspace, current.as_deref());
                let _ = sender.send(Message::Sessions(token, listed));
            });
        if spawned.is_err() {
            self.transcript
                .notice(Notice::Failure, "Could not start listing the sessions.");
            return;
        }
        self.picker = Some(Picker::Sessions(picker));
        self.control.open_picker();
    }

    /// Continues the session `id` in place of the current one. The chosen
    /// session is opened first, so if it cannot be, nothing changes. The
    /// current one closes as on exit; a worker that has started closes on
    /// its own thread, and the chosen session is ready when it has.
    pub(super) fn resume(&mut self, id: &str) {
        let opened = Store::locate()
            .map_err(|error| format!("Could not use a folder for sessions: {error}."))
            .and_then(|store| {
                let mut provider = provider::choose(&self.settings)?;
                // A level chosen with /reasoning holds for the session chosen next.
                if let Some(view) = self.view() {
                    provider.set_reasoning(view.requested());
                }
                let files = Files::new(&self.start.workspace)
                    .map_err(|_| "Could not open the working directory.".to_owned())?;
                let here = files.root().to_string_lossy().into_owned();
                let opened = session::open(&store, id, Some(&here))?;
                Ok((store, provider, files, opened))
            });
        let (store, provider, files, opened) = match opened {
            Ok(opened) => opened,
            Err(problem) => {
                self.transcript.notice(Notice::Failure, &problem);
                return;
            }
        };
        let Opened {
            id,
            branch,
            writer,
            spent,
            environment,
        } = opened;
        // A log the listing could read may since be in use or read-only.
        let writer = match writer {
            Ok(writer) => writer,
            Err(read_only) => {
                self.transcript.notice(Notice::Failure, &read_only);
                return;
            }
        };
        resumed(&mut self.transcript, &id, &branch, files.root());
        self.usage_details = Some(crate::usage::details(None, &spent, None));
        self.status = status::Status {
            context: None,
            cost: spent.cost(),
        };
        self.details.clear();
        self.fold = activity::Fold::default();
        self.answer = copy::Answer::default();
        self.prompts = prompt_texts(&branch);
        self.monitor = Default::default();
        self.tasks.clone_from(&branch.tasks);
        self.replies.restore(&branch);
        self.session_id = Some(id);
        // The chosen session starts with no session rules.
        self.approved = Arc::default();
        let log = Log::Continue {
            store: store.clone(),
            writer: Box::new(writer),
            branch: Box::new(branch),
            spent: Box::new(spent),
            environment,
        };
        let next = Box::new(model(
            &self.start,
            &self.settings,
            provider,
            store,
            files,
            log,
        ));
        self.backend = match std::mem::replace(&mut self.backend, Backend::None) {
            Backend::Started { jobs, thread } => {
                drop(jobs);
                Backend::Closing {
                    thread,
                    next,
                    waiting: Vec::new(),
                }
            }
            // Jobs waiting for the session chosen before belonged to it.
            Backend::Closing { thread, .. } => Backend::Closing {
                thread,
                next,
                waiting: Vec::new(),
            },
            _ => Backend::Ready(next),
        };
    }
}
