//! What stands behind a session: its provider, tools and log, and the worker
//! that starts at the first prompt.

use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Sender};
use std::thread::{self, JoinHandle};

use axio_core::permission::Rules;
use axio_engine::context;
use axio_engine::provider::{self, Provider};
use axio_engine::reasoning::View;
use axio_engine::session::{self, Choice, Found};
use axio_runtime::files::Files;
use axio_runtime::places::Places;
use axio_runtime::session::{Branch, Store, Writer};
use axio_runtime::shell::{Environment, Shell};
use axio_runtime::usage::Totals;
use axio_runtime::{Config, Runtime};
use axio_settings::instructions::{Instructions, Limits};
use axio_settings::settings::Settings;
use axio_term::{Notice, Transcript};

use super::Session;
use super::questions::{WAITING, Waiting};
use super::resume::continued;
use super::worker::{Job, Tools, Worker};

pub(super) const NO_MODEL: &str = "No model is configured. Open /model to choose one.\n\
                        Enter opens /provider · Ctrl+G keeps your draft.\n\
                        Keys: axio auth set PROVIDER · ChatGPT: axio auth login chatgpt\n\
                        /help for commands · Ctrl+D exits.";

pub(super) const SETUP_HELP: &str = "Set AXIO_MODEL or the model setting, or use /model.\n\
    openai:ID runs on OpenAI with the key in OPENAI_API_KEY.\n\
    anthropic:ID runs on Anthropic with the key in ANTHROPIC_API_KEY.\n\
    chatgpt:ID uses your plan after axio auth login chatgpt.\n\
    opencode-go:ID uses OPENCODE_GO_API_KEY.\n\
    Or save a key with axio auth set openai, anthropic or opencode-go.\n\
    Use NAME:ID on the endpoint NAME in your user settings.\n\
    For an OpenAI id containing a colon, use openai:ID.";

/// The provider and tools before the first prompt starts the worker.
pub(super) struct Model {
    pub(super) provider: Provider,
    store: Store,
    pub(super) files: Files,
    pub(super) found: Instructions,
    /// The approval rules and instruction limits the settings set.
    pub(super) rules: Rules,
    pub(super) limits: Limits,
    /// The environment for commands, without any key's variable.
    pub(super) environment: Environment,
    /// The user's compaction threshold for the model, if any.
    pub(super) threshold_setting: Option<u64>,
    /// The most requests one turn may send.
    pub(super) max_steps: u32,
    pub(super) log: Log,
}

/// What setting up the session needs besides the settings.
pub(super) struct Start {
    pub(super) choice: Choice,
    pub(super) places: Places,
    /// The working directory, canonical.
    pub(super) workspace: PathBuf,
    /// Whether its project is trusted, so Git may read its working tree.
    pub(super) trusted: bool,
    pub(super) trust_label: &'static str,
}

/// The session log the worker will record into.
pub(super) enum Log {
    /// Create one at the first prompt, with this id if one was chosen.
    New(Option<String>),
    /// Continue an opened session, whose log is in `store`, with what its
    /// replies used and cost so far and the environment section it
    /// recorded.
    Continue {
        store: Store,
        writer: Box<Writer>,
        branch: Box<Branch>,
        spent: Box<Totals>,
        environment: Option<String>,
    },
}

pub(super) enum Backend {
    /// No model is configured.
    None,
    Ready(Box<Model>),
    Started {
        jobs: Sender<Job>,
        thread: JoinHandle<()>,
    },
    /// The worker is closing its session, after which `next`, a session
    /// chosen with `/resume`, starts with the jobs sent meanwhile.
    Closing {
        thread: JoinHandle<()>,
        next: Box<Model>,
        waiting: Vec<Job>,
    },
    /// The worker could not start or has stopped.
    Broken(String),
}

/// Chooses the provider and finds the session to record into, as `axio
/// ask` does without its flags. Without a model nothing is read or
/// created. An error is an exit code and one line.
pub(super) fn setup(
    start: &Start,
    settings: &Settings,
    transcript: &mut Transcript,
    prompts: &mut Vec<String>,
    session_id: &mut Option<String>,
    waiting: &mut Option<Box<Waiting>>,
) -> Result<Backend, (u8, String)> {
    let provider = match provider::select(settings) {
        Ok(provider) => provider,
        Err(provider::SelectionError::MissingKey(_, _)) => return Ok(Backend::None),
        Err(provider::SelectionError::Other(message)) if message == provider::NO_MODEL => {
            return Ok(Backend::None);
        }
        Err(provider::SelectionError::Other(message)) => return Err((2, message)),
    };
    let store = match Store::locate() {
        Ok(store) => store,
        Err(error) if error.kind() == io::ErrorKind::InvalidInput => {
            return Err((2, format!("{error}.")));
        }
        Err(error) => {
            return Err((1, format!("Could not use a folder for sessions: {error}.")));
        }
    };
    let files = Files::new(&start.workspace)
        .map_err(|_| (1, "Could not open the working directory.".to_owned()))?;
    let workspace = files.root().to_string_lossy().into_owned();
    let log = match session::find(&store, start.choice.clone(), &workspace) {
        Ok(Found::New(id)) => Ok(Log::New(id)),
        Ok(Found::NoLatest) => {
            transcript.notice(
                Notice::Info,
                "No earlier session in this folder, so this one is new.",
            );
            Ok(Log::New(None))
        }
        Ok(Found::Existing { store, id }) => {
            let opened =
                session::open(&store, &id, Some(&workspace)).map_err(|message| (1, message))?;
            continued(transcript, prompts, session_id, store, opened, files.root())
        }
        // Nothing is opened until the user answers.
        Ok(Found::Elsewhere(elsewhere)) => {
            *waiting = Some(Box::new(Waiting { elsewhere, store }));
            return Ok(Backend::Broken(WAITING.to_owned()));
        }
        Err(message) => return Err((2, message)),
    };
    Ok(ready(start, settings, provider, store, files, log))
}

/// The backend for `log`, or a broken one for a session that opened
/// read-only.
pub(super) fn ready(
    start: &Start,
    settings: &Settings,
    provider: Provider,
    store: Store,
    files: Files,
    log: Result<Log, String>,
) -> Backend {
    match log {
        Ok(log) => Backend::Ready(Box::new(model(
            start, settings, provider, store, files, log,
        ))),
        Err(read_only) => Backend::Broken(read_only),
    }
}

/// The provider and tools of a session, with the settings' rules and the
/// instruction files they allow.
pub(super) fn model(
    start: &Start,
    settings: &Settings,
    provider: Provider,
    store: Store,
    files: Files,
    log: Log,
) -> Model {
    let limits = settings.limits();
    Model {
        threshold_setting: provider.threshold_setting(settings),
        max_steps: settings.max_steps(),
        provider,
        store,
        found: context::load(files.root(), &start.places, limits),
        files,
        rules: Rules::new(settings.rules()),
        limits,
        environment: provider::environment(settings),
        log,
    }
}

impl Session {
    pub(super) fn missing_model(&self) -> Option<provider::Route<'_>> {
        if !matches!(self.backend, Backend::None) {
            return None;
        }
        let entry = self.settings.model()?;
        provider::route(entry.value.as_str()?, &self.settings, "model").ok()
    }

    pub(super) fn setup_hint(&self) -> String {
        if let Some(route) = self.missing_model()
            && let Some(key) = provider::key_variable(route.provider())
        {
            return format!(
                "{key} is missing. Enter opens /provider to add a key or choose another model. Ctrl+G keeps your draft."
            );
        }
        crate::launcher::hint(NO_MODEL).into_owned()
    }

    /// The notices of a session that is set up: no model, or the
    /// instruction files that loaded and any cut or left out.
    pub(super) fn welcome(&mut self) {
        if self.elsewhere.is_some() {
            self.ask_elsewhere();
            return;
        }
        match &self.backend {
            Backend::None => {
                self.transcript.notice(Notice::Info, &self.setup_hint());
            }
            Backend::Ready(model) => {
                if let Log::Continue { spent, branch, .. } = &model.log {
                    self.tasks.clone_from(&branch.tasks);
                    self.replies.restore(branch);
                    self.usage_details = Some(crate::usage::details(None, spent, None));
                    self.status.cost = spent.cost();
                }
                if let Some(notice) = View::of(&model.provider).notice() {
                    self.transcript.notice(Notice::Info, &notice);
                }
                if let Some(loaded) = context::loaded(&model.found) {
                    self.transcript.notice(Notice::Info, &loaded);
                }
                for warning in context::warnings(&model.found, model.limits) {
                    self.transcript.notice(Notice::Failure, &warning);
                }
            }
            _ => {}
        }
    }

    /// Opens the session log and starts the worker, at the first prompt.
    fn start(&mut self, model: Model) -> Result<(Sender<Job>, JoinHandle<()>), String> {
        let Model {
            provider,
            store,
            mut files,
            found,
            rules,
            environment,
            threshold_setting,
            max_steps,
            log,
            ..
        } = model;
        let workspace = files.root().to_string_lossy().into_owned();
        let runtime = Runtime::start(Config::default())
            .map_err(|_| "Could not start the I/O thread.".to_owned())?;
        let shell =
            Shell::new(files.root(), environment).with_colour_scheme(self.colours.scheme.clone());
        let (store, mut session, branch, spent, environment) = match log {
            Log::Continue {
                store,
                writer,
                branch,
                spent,
                environment,
            } => (store, *writer, *branch, *spent, environment),
            Log::New(id) => {
                // Gathered once, as the session starts, and recorded with it.
                let environment = context::environment(
                    files.root(),
                    self.start.trusted,
                    false,
                    &runtime,
                    &provider,
                    shell.interpreter(),
                );
                let writer = store
                    .create_with_environment(id.as_deref(), &workspace, &environment)
                    .map_err(|error| format!("Could not start a session: {error}."))?;
                (
                    store,
                    writer,
                    context::initial_branch(&provider),
                    Totals::default(),
                    Some(environment),
                )
            }
        };
        files.restore(&branch.seen);
        shell.processes().follow(branch.background);
        self.monitor = shell.processes().monitor();
        let outputs = store.outputs(&session);
        let shell = shell.outputs(outputs.clone());
        self.session_id = Some(session.id().to_owned());
        let listing = context::listing(&found);
        if !listing.is_empty() {
            session
                .instructions(&listing)
                .map_err(|error| format!("Could not record the session: {error}."))?;
        }
        let provider = provider.session(session.id());
        self.reasoning = Some(View::of(&provider));
        self.running_model = provider.spec();
        let (jobs, receiver) = mpsc::channel();
        let worker = Worker {
            provider,
            store,
            session,
            branch,
            runtime,
            tools: Tools {
                rules,
                approved: Arc::clone(&self.approved),
                shell,
                outputs,
                files,
                running: Arc::clone(&self.running),
                out: self.sender.clone(),
                next: 0,
            },
            instructions: context::instructions(&found, environment.as_deref()),
            spent,
            threshold_setting,
            max_steps,
            context: None,
        };
        let thread = thread::Builder::new()
            .name("axio-turns".into())
            .spawn(move || worker.run(receiver))
            .map_err(|_| "Could not start the session's worker.".to_owned())?;
        Ok((jobs, thread))
    }

    /// Sends a job to the worker, starting it first if need be. When it
    /// cannot, says why and returns false.
    pub(super) fn send(&mut self, job: Job) -> bool {
        let backend = std::mem::replace(&mut self.backend, Backend::None);
        let started = match backend {
            Backend::Ready(model) => self.start(*model),
            Backend::Started { jobs, thread } => Ok((jobs, thread)),
            Backend::Closing {
                thread,
                next,
                mut waiting,
            } => {
                waiting.push(job);
                self.backend = Backend::Closing {
                    thread,
                    next,
                    waiting,
                };
                return true;
            }
            Backend::None => Err(crate::launcher::hint(NO_MODEL).into_owned()),
            Backend::Broken(problem) => Err(problem),
        };
        let problem = match started {
            Ok((jobs, thread)) => {
                let sent = jobs.send(job).is_ok();
                self.backend = Backend::Started { jobs, thread };
                if sent {
                    return true;
                }
                "The session stopped. Exit and start Axio again.".to_owned()
            }
            Err(problem) => problem,
        };
        let no_model = problem == crate::launcher::hint(NO_MODEL);
        let notice = if no_model {
            Notice::Info
        } else {
            Notice::Failure
        };
        self.transcript.notice(notice, &problem);
        self.backend = if no_model {
            Backend::None
        } else {
            Backend::Broken(problem)
        };
        false
    }
}
