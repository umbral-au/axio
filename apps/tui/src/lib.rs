//! The interactive session: `axio` with no arguments in a terminal.
//!
//! The transcript is inline and scrollback-first, with the prompt editor
//! below it, drawn by `axio-term`. Each prompt runs as a turn on the
//! worker thread with the same engine, approval rules and session
//! records as `axio ask`. Where `ask` refuses a call because no one can
//! answer, the session asks: the approval shows the command, or the diff
//! of the change, and is answered with keys after a 300 ms guard. Keys
//! mean what [`Control`] says: Esc stops a command and the turn goes on,
//! Ctrl+C stops the turn, Ctrl+O lists finished calls to open their
//! details, Ctrl+D or Ctrl+C twice exits and Ctrl+Z suspends. A running
//! command shows its latest lines and its seconds.
//!
//! Three threads share the work. This one owns the terminal and draws.
//! An input thread reads standard input, so a lone Esc can time out on
//! every platform. The worker thread runs turns and blocks on approvals.
//! Input and updates arrive on one channel.
//!
//! A folder whose settings wait for trust asks with the first frame, and
//! the session is set up again with them if the user trusts it.
//!
//! Every request carries the built-in prompt and the instruction files
//! found at start, and each prompt is a turn that continues the earlier
//! ones of the session's active branch. A resumed session shows only its
//! last prompt, the folded answer and how it ended, and `/branch` goes
//! back to before an earlier prompt. `/resume` lists this folder's other
//! sessions and continues the chosen one in place of the current one,
//! which closes as on exit. `/compact`, with an optional note on
//! what to keep, replaces older entries with a summary between turns; the
//! log keeps every record. Enter steers after tools and Alt+Enter queues
//! a separate turn. `/permissions` lists the rules that apply, at any time,
//! and `s` on a command's approval approves it for the rest of the
//! session ([`permissions`]).
//!
//! One registry ([`commands`]) drives the menu that opens on a draft of
//! `/` and the start of a name, `/help` and what a sent draft means. A
//! command never reaches the model, and neither does an unknown one: it
//! stays in the editor with the closest known command named. `@` opens a
//! picker ([`mentions`]) over an index of the workspace's files. Enter
//! inserts the highlighted path, and sending `@path` or `@path:10-40`
//! reads that file or line range so a later edit of a changed file is
//! refused as stale. A path that was not selected is not read. `/model`
//! opens a picker of the models the registry and the user's endpoints
//! list ([`models`]); the choice applies from the next request, for this
//! session only, unless Ctrl+S also saves it as the default in the user's
//! settings. `/new` closes the session as on exit, so it can be resumed,
//! and starts a new one.
//!
//! The program calls [`main`] and hands in how to report. Its arguments and
//! commands never come in here, and neither does anything that `axio ask`
//! needs too: that belongs to the engine.

use std::collections::{HashMap, VecDeque};
use std::io::{self, Read, Write};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use axio_core::{Entry, Item, Stop};
use axio_runtime::files::mention::{self, Index};
use axio_runtime::places::Places;
use axio_runtime::session::{Branch, Store};
use axio_settings::settings::{self, Layer, Settings};
use axio_term::{
    BlockId, Capabilities, Colour, Command, Control, Decoder, Event, Inline, KeyCode, Modifiers,
    Notice, Outcome, Size, Style, Terminal, Transcript, Work,
};

use axio_engine::provider;
use axio_engine::reasoning::View;
use axio_engine::session::{self, Choice};
use axio_engine::{MAX_PROMPT, context, turn, usage};
use axio_settings::{Loaded, launcher};

mod activity;
mod appearance;
mod backend;
mod colours;
mod commands;
mod copy;
mod diff;
mod external;
mod history;
mod jobs;
mod key_entry;
mod keys;
mod layout;
mod mentions;
mod models;
mod pacing;
mod palette;
mod permissions;
mod questions;
mod resume;
mod session_search;
mod sessions;
mod status;
mod themes;
mod undo;
mod wording;
mod worker;
mod workspace;

use backend::{Backend, Log, SETUP_HELP, Start, setup};
use commands::{Name, Parsed, Spec};
use pacing::{Bell, frame_wait, next_in_frame, stream_deadline, submit_queue};
use permissions::Approved;
use questions::{Pending, Pick, Reply, Waiting};
use resume::resume_command;
use sessions::Sessions;
use wording::Shade;
use worker::{Answer, Approval, Job, Retrying, Running, UndoUpdate, Update};

const DUMB: &str = "The interactive session needs a terminal that can redraw, and TERM=dumb \
                    cannot. Use axio ask instead.";
/// A redraw may have committed some, all or none of the partial text.
const DISCARDED: &str =
    "The reply broke off. Axio discarded the partial reply and is trying again.";
/// Refresh changing hints and check for resize or resume during work.
const TICK: Duration = Duration::from_millis(250);
/// How long the exit warning shows; Ctrl+C again within it exits.
const WARNING: Duration = Duration::from_secs(2);
/// How long exit waits for the worker to stop its commands and close the
/// session before restoring the terminal anyway.
const CLOSE_LIMIT: Duration = Duration::from_secs(5);

/// The finished activity rows whose details Ctrl+O can open, newest last.
const DETAILED_ROWS: usize = 32;
/// The most of one row's details kept, cut at a character boundary.
const DETAILS_BYTES: usize = 64 * 1024;

const BOLD: Style = Style::PLAIN.bold();
const DIM: Style = Style::PLAIN.dim();
const ADDED: Style = Style::PLAIN.fg(Colour::Green);
const REMOVED: Style = Style::PLAIN.fg(Colour::Red);
const CHOSEN: Style = Style::PLAIN.reverse();

/// What the interface thread waits for.
enum Message {
    Input(Vec<u8>),
    InputClosed,
    Worker(Update),
    /// This folder's sessions, for the `/resume` picker.
    Sessions(std::sync::Weak<()>, Result<sessions::Catalog, String>),
    Matches(std::sync::Weak<()>, session_search::Results),
    /// The workspace file index, or why it could not be built. `generation`
    /// drops a result from an index that was cancelled.
    Index {
        generation: u64,
        result: Result<Index, String>,
    },
}

/// The picker open over the editor.
enum Picker {
    Workspace(workspace::Workspace),
    Appearance(appearance::Preview),
    Themes(themes::Themes),
    StatusFields(status::Editor),
    Palette(palette::Palette),
    /// `/branch`: the picked row, newest prompt first.
    Branch(usize),
    /// Ctrl+O: the picked activity row, newest first.
    Details(usize),
    Copy {
        blocks: Vec<(usize, String)>,
        picked: usize,
    },
    Jobs(jobs::View),
    Sessions(Sessions),
    Models(Box<models::Picker>),
    /// `/undo`: conflict prompt waiting for `r`, `d` or `Esc`.
    Undo(undo::Conflict),
    Changes(undo::List),
    /// Ctrl+R: a search of earlier prompts.
    Search(history::Search),
}

/// Runs a session that records as `choice` says, with `model`, from
/// `--model`, over the settings' model. `report` writes a last line and gives
/// back the exit code, and `diagnostic` only writes.
pub fn main(
    choice: Choice,
    model: Option<String>,
    report: fn(u8, &str) -> u8,
    diagnostic: fn(&str),
) -> u8 {
    let mut caps = Capabilities::from_env(|name| std::env::var_os(name), false);
    caps.colours = caps.colours.extended(|name| std::env::var_os(name));
    if caps.plain {
        return report(2, &crate::launcher::hint(DUMB));
    }
    let places = match Places::from_env() {
        Ok(places) => places,
        Err(error) => return report(2, &format!("{error}.")),
    };
    let workspace = match std::env::current_dir().and_then(std::fs::canonicalize) {
        Ok(workspace) => workspace,
        Err(_) => return report(1, "Could not open the working directory."),
    };
    // Settings may name the model, so they are read first. Settings that
    // wait for a first answer stay off while the session is set up, and
    // the trust question opens with the first frame.
    let flags = model
        .iter()
        .map(|model| settings::Entry::model(model, Layer::Flag))
        .collect();
    let loaded = axio_settings::load(&workspace, &places, flags);
    let mut transcript = Transcript::new();
    for notice in &loaded.notices {
        transcript.notice(Notice::Failure, notice);
    }
    let bindings = keys::Bindings::load(places.config.as_deref(), &mut transcript);
    let (profiles, design) = appearance::Profiles::load(places.config.as_deref(), &workspace);
    if profiles.folders_damaged {
        transcript.notice(
            Notice::Failure,
            "Could not load workspace settings. Check workspace-appearance.json.",
        );
    }
    transcript.presentation(design.appearance(), design.spacing == "compact");
    if profiles.damaged() {
        transcript.notice(
            Notice::Failure,
            "Could not load appearance. Check appearance.json.",
        );
    }
    let undecided = loaded.undecided();
    if !undecided && let Some(line) = loaded.untrusted() {
        transcript.notice(Notice::Info, &line);
    }
    let unapplied = permissions::unapplied(&loaded.found.project, loaded.standing);
    let start = Start {
        choice,
        places,
        workspace,
        trusted: loaded.trusted(),
        trust_label: axio_settings::text::trust_name(&loaded),
    };
    let mut prompts = Vec::new();
    let mut session_id = None;
    let mut elsewhere = None;
    let settings = loaded.settings();
    let backend = match setup(
        &start,
        &settings,
        &mut transcript,
        &mut prompts,
        &mut session_id,
        &mut elsewhere,
    ) {
        Ok(backend) => backend,
        Err((code, message)) => return report(code, &message),
    };
    let terminal = match Terminal::enter() {
        Ok(terminal) => terminal,
        Err(error) => return report(1, &format!("Could not set up the terminal: {error}.")),
    };
    let size = window(&terminal);
    let (sender, messages) = mpsc::channel();
    let mut session = Session {
        monitor: Default::default(),
        tasks: Default::default(),
        terminal,
        inline: Inline::new(size, caps).with_links(
            (std::env::var_os("SSH_CONNECTION").is_none() && std::env::var_os("SSH_TTY").is_none())
                .then_some(start.workspace.as_path()),
        ),
        profiles,
        bindings,
        design,
        group: activity::Group::default(),
        fold: activity::Fold::default(),
        expanded: design.layout == "detailed",
        searching: None,

        transcript,
        control: Control::new(),
        colours: Default::default(),
        decoder: Decoder::new().with_colours(),
        waiting_since: None,
        messages,
        sender,
        backend,
        running: Arc::default(),
        turn: None,
        stopping: false,
        text: None,
        answer: copy::Answer::default(),
        replies: workspace::Replies::default(),
        reply: Vec::new(),
        rows: HashMap::new(),
        details: VecDeque::new(),
        compacting: None,
        retrying: None,
        approval: None,
        queued: VecDeque::new(),
        steering: None,
        next_follow_up: 1,
        warned: None,
        closing: false,
        closed: None,
        prompts,
        history: history::History::default(),
        picker: None,
        session_id,
        elsewhere,
        start,
        configured_rules: !settings.rules().is_empty(),
        settings,
        reasoning: None,
        trust: undecided.then(|| Box::new(loaded)),
        approved: Arc::default(),
        unapplied,
        menu: Menu::default(),
        mentions: mentions::List::default(),
        index: Index::default(),
        indexing: false,
        index_generation: 0,
        index_cancel: None,
        index_stale: false,
        pending_change: None,
        pending_prompt: None,
        running_model: None,
        status: status::Status::default(),
        usage_details: None,
        bell: Bell::default(),
        turn_started: Instant::now(),
    };
    let result = session.run();
    let Session {
        terminal,
        closed,
        settings,
        session_id,
        ..
    } = session;
    let restored = terminal.restore();
    let mut code = 0;
    if let Err(error) = result.and(restored) {
        code = report(1, &format!("The terminal failed: {error}."));
    }
    let mut spent = None;
    if let Some((lingering, failure, total)) = closed {
        if lingering {
            diagnostic("Some commands were still stopping when Axio exited.");
        }
        if let Some(failure) = failure {
            code = report(1, &failure);
        }
        spent = total;
    }
    if let Some(spent) = spent {
        let _ = writeln!(io::stdout().lock(), "{spent}");
    }
    if let Some(id) = session_id {
        let _ = writeln!(
            io::stdout().lock(),
            "Resume this session with: {}",
            resume_command(&id, &settings)
        );
    }
    code
}

struct Session {
    monitor: axio_runtime::background::Monitor,
    tasks: axio_runtime::tasks::Plan,
    terminal: Terminal,
    inline: Inline,
    bindings: keys::Bindings,
    profiles: appearance::Profiles,
    design: appearance::Design,
    group: activity::Group,
    fold: activity::Fold,
    expanded: bool,
    searching: Option<(String, Instant)>,

    transcript: Transcript,
    control: Control,
    colours: colours::Probe,
    decoder: Decoder,
    /// When the decoder started waiting for the rest of a sequence.
    waiting_since: Option<Instant>,
    messages: Receiver<Message>,
    sender: Sender<Message>,
    backend: Backend,
    running: Arc<Running>,
    /// Stops the running turn.
    turn: Option<axio_core::Cancel>,
    stopping: bool,
    /// The assistant text being streamed.
    text: Option<BlockId>,
    /// The text blocks of the reply in progress, which a reply that
    /// breaks off abandons.
    reply: Vec<BlockId>,
    answer: copy::Answer,
    replies: workspace::Replies,
    /// The rows of running calls, by the worker's key.
    rows: HashMap<u64, LiveRow>,
    /// Finished activity rows and their details, oldest first.
    details: VecDeque<Detail>,
    /// The row of the compaction under way.
    compacting: Option<BlockId>,
    /// The wait before the provider sends its request again.
    retrying: Option<Retrying>,
    approval: Option<Pending>,
    /// Drafts sent while Axio worked, to send when the turn ends.
    queued: VecDeque<FollowUp>,
    steering: Option<axio_core::Steering>,
    next_follow_up: u64,
    /// When Ctrl+C last warned that a second press exits.
    warned: Option<Instant>,
    closing: bool,
    /// What the worker reported when it stopped: whether commands were
    /// still stopping, a failure and what the session used and cost.
    closed: Option<(bool, Option<String>, Option<String>)>,
    /// The prompts of the session's active branch, oldest first.
    prompts: Vec<String>,
    /// Up and Down through `prompts`.
    history: history::History,
    picker: Option<Picker>,
    /// The session the exit line resumes.
    session_id: Option<String>,
    /// A session named from another folder, until the user answers
    /// whether to continue it here.
    elsewhere: Option<Box<Waiting>>,
    start: Start,
    configured_rules: bool,
    /// The settings that apply, to set up a session chosen with `/resume`.
    settings: Settings,
    /// The reasoning level of the worker's provider, once it has started.
    reasoning: Option<View>,
    /// The folder's settings while the trust question waits.
    trust: Option<Box<Loaded>>,
    /// The commands approved for this session, which the worker shares.
    approved: Arc<Approved>,
    /// What `/permissions` says about the project rules that do not apply.
    unapplied: Vec<String>,
    menu: Menu,
    /// The `@` picker beside a mention being typed.
    mentions: mentions::List,
    /// Workspace files for that picker, filled in the background.
    index: Index,
    /// A build is still walking the workspace.
    indexing: bool,
    /// The build whose result is still wanted. A newer one cancels the last.
    index_generation: u64,
    index_cancel: Option<axio_runtime::Cancel>,
    /// A tool call, command or `/undo` may have created or removed files
    /// since the last walk started.
    index_stale: bool,
    /// A prompt shown in the transcript that the session has not recorded
    /// yet. It is kept once the turn starts, or put back if the send is refused.
    pending_prompt: Option<String>,
    pending_change: Option<&'static str>,
    /// The model of the worker's provider, once it has started.
    running_model: Option<String>,
    status: status::Status,
    usage_details: Option<String>,
    bell: Bell,
    turn_started: Instant,
}

struct FollowUp {
    steer: bool,
    id: u64,
    text: String,
}

struct Detail {
    title: String,
    text: String,
    patch_path: Option<String>,
}

/// The row of a running call, whose sentence counts the seconds.
struct LiveRow {
    preview: String,
    id: BlockId,
    /// The sentence without the time.
    title: String,
    started: Instant,
    /// The whole seconds the row shows.
    shown: u64,
}

/// The command menu's state beside a draft that starts with `/`.
#[derive(Default)]
struct Menu {
    /// The highlighted command.
    picked: usize,
    /// The draft the highlight was chosen for; another starts it over.
    draft: String,
    /// Esc hid the menu until the draft no longer starts with `/`.
    hidden: bool,
}

impl Session {
    /// Runs the session until it exits, then closes it, even after a
    /// terminal error, so the session log is committed either way.
    fn run(&mut self) -> io::Result<()> {
        let result = self.serve();
        let closed = self.close();
        result.and(closed)
    }

    fn serve(&mut self) -> io::Result<()> {
        let input = self.sender.clone();
        let (resume_input, ready) = mpsc::channel();
        let mut chord = None;
        thread::Builder::new()
            .name("axio-input".into())
            .spawn(move || read_input(&input, ready))?;
        self.warn_scope();
        self.reindex();
        if self.trust.is_some() {
            self.ask_trust();
        } else {
            self.welcome();
        }
        let mut events = Vec::new();
        let mut commands = Vec::new();
        let mut redraw = true;
        loop {
            // Sample the guard before drawing so a slow write cannot leave
            // the opening hint on screen after its deadline.
            let changing = self.control.work() != Work::Idle
                || self.control.prompt_opening(Instant::now())
                || matches!(self.picker, Some(Picker::Jobs(_)))
                || self.warned.is_some()
                || matches!(&self.picker, Some(Picker::Models(p)) if p.hidden());
            self.refresh_index();
            let frame_start = Instant::now();
            if redraw {
                self.draw()?;
                if self.bell.take() && self.design.notifications == "bell" {
                    let mut out = io::stdout().lock();
                    out.write_all(b"\x07")?;
                    out.flush()?;
                }
            }
            redraw = true;
            let deadline = self
                .decoder
                .wait_for()
                .zip(self.waiting_since)
                .map(|(wait, since)| since + wait);
            let timeout = frame_wait(Instant::now(), changing, deadline);
            let mut next = match self.messages.recv_timeout(timeout) {
                Ok(message) => Some(message),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            };
            let idle = next.is_none();
            let mut exit = false;
            let mut reading = false;
            // Only a continuation of visible text may wait. Once input or a
            // state change arrives, drain ready messages without another wait.
            let mut frame = (self.text.is_some() && deadline.is_none())
                .then_some(frame_start + Duration::from_millis(16));
            while let Some(message) = next {
                frame = stream_deadline(frame, &message);
                match message {
                    Message::Input(bytes) => {
                        reading = true;
                        self.decoder.push(&bytes, &mut events);
                        self.waiting_since = self.decoder.wait_for().map(|_| Instant::now());
                    }
                    Message::InputClosed => exit = true,
                    Message::Worker(update) => self.update(update),
                    Message::Matches(token, result) => {
                        if let Some(Picker::Workspace(view)) = &mut self.picker {
                            view.found(token, result);
                        }
                    }
                    Message::Sessions(token, listed) => {
                        if let Some(Picker::Sessions(sessions)) = &mut self.picker {
                            sessions.listed(token, listed);
                        }
                    }
                    Message::Index { generation, result } => self.indexed(generation, result),
                }
                next = next_in_frame(&self.messages, frame, reading);
            }
            if let (Some(wait), Some(since)) = (self.decoder.wait_for(), self.waiting_since)
                && since.elapsed() >= wait
            {
                self.decoder.timeout(&mut events);
                self.waiting_since = self.decoder.wait_for().map(|_| Instant::now());
            }
            let resumed = self.terminal.resumed();
            if resumed {
                self.inline.leave();
                self.colours.resume(&self.inline)?;
            }
            let size = window(&self.terminal);
            // A resize or resume can arrive without an input message.
            // Otherwise a static editor needs no new layout or menu search.
            if idle
                && !changing
                && !resumed
                && events.is_empty()
                && size == self.inline.size()
                && !matches!(self.picker, Some(Picker::Sessions(_)))
            {
                redraw = false;
                continue;
            }
            self.resize(size);

            let now = Instant::now();
            if self
                .warned
                .is_some_and(|since| now.duration_since(since) >= WARNING)
            {
                self.warned = None;
            }
            // Each key's commands run before the next key is read, so a
            // key sees the menu, picker and work the keys before it left.
            if let Some(Picker::Models(picker)) = &mut self.picker {
                picker.expire();
            }
            for mut event in events.drain(..) {
                if let Event::Reply(reply) = event {
                    self.terminal.reply(reply)?;
                    self.colours.reply(reply, &mut self.inline)?;
                    continue;
                }
                if let Event::Focus(focused) = event {
                    self.bell.focused = focused;
                    continue;
                }
                if let Event::Key(key) = &mut event
                    && self.approval.is_none()
                    && !matches!(&self.picker, Some(Picker::Models(p)) if p.hidden())
                {
                    let Some(mapped) = self.bindings.resolve(*key) else {
                        chord = None;
                        continue;
                    };
                    *key = mapped;
                }
                if matches!(event, Event::Key(_) | Event::Paste(_)) {
                    let prefix = chord.take();
                    if self.picker.is_none()
                        && self.approval.is_none()
                        && self.pending_change.is_none()
                        && self.control.work() == Work::Idle
                        && reading
                    {
                        if event == Event::Key(axio_term::Key::ctrl('x')) {
                            chord = Some(now);
                            continue;
                        }
                        if event == Event::Key(axio_term::Key::ctrl('e'))
                            && prefix
                                .is_some_and(|at| now.duration_since(at) < Duration::from_secs(2))
                        {
                            self.external_editor()?;
                            self.refresh_menu();
                            // A trailing Enter must never submit the freshly loaded draft.
                            break;
                        }
                    }
                }
                // Never send wheel reports to the editor or an approval, even
                // when a report arrives in the same read as a view closing.
                if matches!(event, Event::WheelUp | Event::WheelDown) {
                    let code = if event == Event::WheelUp {
                        KeyCode::Up
                    } else {
                        KeyCode::Down
                    };
                    for _ in 0..3 {
                        if !self.diff_event(&Event::Key(axio_term::Key::plain(code)))
                            && let Some(Picker::Workspace(view)) = &mut self.picker
                        {
                            view.key(code, usize::from(self.inline.size().rows));
                        }
                    }
                    continue;
                }
                if self.reason_event(&event) || self.diff_event(&event) {
                    continue;
                }
                if let Some(Picker::Workspace(view)) = &mut self.picker
                    && view.search_event(&event)
                {
                    if let Some(request) = view.request() {
                        self.search_session(request);
                    }
                    continue;
                }
                if let Event::Key(key) = &event
                    && *key == axio_term::Key::plain(KeyCode::Tab)
                    && let Some(value) = self.completion()
                {
                    let editor = self.control.editor_mut();
                    let start = editor.text().find(' ').unwrap() + 1;
                    editor.replace_range(start..editor.cursor(), &value);
                    self.refresh_menu();
                    continue;
                }
                if let Event::Key(key) = &event
                    && *key == axio_term::Key::ctrl('t')
                    && self.pending_change.is_none()
                    && self.picker.is_none()
                    && self.approval.is_none()
                {
                    self.expanded = !self.expanded;
                    continue;
                }
                if let Event::Key(key) = &event
                    && *key == axio_term::Key::plain(KeyCode::F(3))
                    && self.pending_change.is_none()
                    && self.picker.is_none()
                    && self.approval.is_none()
                {
                    self.open_workspace();
                    continue;
                }
                if let Event::Key(key) = &event
                    && key.mods.is_empty()
                    && self.design.shortcut(key.code)
                    && self.control.work() == Work::Idle
                    && self.pending_change.is_none()
                    && self.picker.is_none()
                    && self.approval.is_none()
                {
                    self.open_appearance();
                    continue;
                }
                if let Event::Key(key) = &event
                    && self.control.work() == Work::Idle
                    && self.pending_change.is_none()
                    && self.approval.is_none()
                    && self.picker.is_none()
                    && (*key == axio_term::Key::ctrl('g')
                        || (*key == axio_term::Key::plain(KeyCode::Enter)
                            && self.control.editor().is_empty()
                            && matches!(self.backend, Backend::None)))
                {
                    self.model_command("", "", true);
                    continue;
                }
                // Keep drafts editable while the worker checks files or changes
                // branches. Wait for its reply before submitting anything.
                if self.pending_change.is_some()
                    && matches!(&event, Event::Key(key) if key.code == KeyCode::Enter)
                {
                    continue;
                }
                if matches!(&event, Event::Key(_) | Event::Paste(_))
                    && let Some(Picker::Models(picker)) = &mut self.picker
                    && picker.hidden()
                {
                    if picker.hidden_input(event) {
                        break;
                    }
                    continue;
                }
                match event {
                    Event::Resize(size) => self.resize(size),
                    Event::Paste(ref text) if matches!(self.picker, Some(Picker::Sessions(_))) => {
                        if let Some(Picker::Sessions(sessions)) = &mut self.picker {
                            sessions.paste(text);
                        }
                    }
                    Event::Paste(ref text) if matches!(self.picker, Some(Picker::Models(_))) => {
                        if let Some(Picker::Models(picker)) = &mut self.picker {
                            picker.paste_search(text);
                        }
                    }
                    event => {
                        self.control.event(event, now, &mut commands);
                        // Ctrl+C on an approval declines and stops the
                        // turn: the stop, not the decline, is the answer.
                        let stopping = commands.contains(&Command::StopTurn);
                        for command in commands.drain(..) {
                            exit |= self.command(command, stopping)?;
                        }
                        self.refresh_menu();
                    }
                }
                if exit || self.closing {
                    return Ok(());
                }
            }
            if reading {
                let _ = resume_input.send(());
            }
            self.refresh_menu();
            if exit {
                return Ok(());
            }
        }
        Ok(())
    }

    fn command(&mut self, command: Command, stopping: bool) -> io::Result<bool> {
        match command {
            Command::Submit(text) => self.submit(text),
            Command::Steer(text) => self.busy(text, true),
            Command::Queue(text) => self.busy(text, false),
            Command::StopTool => self.running.stop(),
            Command::StopTurn => self.stop_turn(),
            Command::Decline => {
                // Esc leaves the trust question for next time.
                let later = matches!(
                    self.approval,
                    Some(Pending {
                        reply: Reply::Trust,
                        ..
                    })
                );
                self.answer((!stopping && !later).then_some(Answer::No(None)));
            }
            Command::Answer(key) => {
                let plain = key.mods.without(Modifiers::SHIFT).is_empty();
                let Some(pending) = &mut self.approval else {
                    return Ok(false);
                };
                match key.code {
                    KeyCode::Char('r' | 'R')
                        if plain && matches!(pending.reply, Reply::Call(_)) =>
                    {
                        pending.reason = Some(Box::new(axio_term::Editor::new()));
                    }
                    KeyCode::Char('d') if plain && pending.has_diff() => {
                        pending.diff = Some(diff::View::default());
                    }
                    KeyCode::Char('y' | 'Y') if plain => self.choose(Pick::Yes),
                    KeyCode::Char('s' | 'S') if plain && pending.session.is_some() => {
                        self.choose(Pick::Session);
                    }
                    KeyCode::Char('n' | 'N') if plain => self.choose(Pick::No),
                    KeyCode::Backspace if plain && self.control.guarded() => {
                        self.control.editor_mut().key(key);
                    }
                    KeyCode::Enter if plain => {
                        let picked = pending.picked;
                        self.choose(picked);
                    }
                    KeyCode::Left | KeyCode::Up => pending.step(-1),
                    KeyCode::Right | KeyCode::Down | KeyCode::Tab => pending.step(1),
                    _ => {}
                }
            }
            Command::Warn => self.warned = Some(Instant::now()),
            Command::Exit => return Ok(true),
            Command::Recall => {
                let editor = self.control.editor_mut();
                if !self.history.browsing() && editor.is_empty() && !self.queued.is_empty() {
                    let next = self.queued.back().unwrap();
                    if !next.steer || self.steering.as_ref().is_some_and(|s| s.withdraw(next.id)) {
                        editor.set_text(&self.queued.pop_back().unwrap().text);
                    }
                } else {
                    self.history.older(&self.prompts, editor);
                }
            }
            Command::Newer => {
                self.history.newer(&self.prompts, self.control.editor_mut());
            }
            Command::Search if self.pending_change.is_some() => {}
            Command::Search => {
                self.picker = Some(Picker::Search(history::Search::new(self.prompts.len())));
                self.control.open_picker();
            }
            Command::Suspend => {
                self.terminal.close_view()?;
                self.inline.leave();
                let mut out = io::stdout().lock();
                while !self.inline.flush(&mut out)? {}
                out.flush()?;
                self.terminal.suspend()?;
            }
            Command::ClosePicker => {
                if let Some(Picker::Appearance(ref preview)) = self.picker {
                    self.design = preview.initial;
                }
                if matches!(
                    self.picker.take(),
                    Some(Picker::Undo(_) | Picker::Changes(_))
                ) {
                    self.transcript
                        .notice(Notice::Info, "Undo cancelled. Nothing was restored.");
                }
            }
            Command::PickerKey(key) => self.pick(key),
            Command::MenuKey(key) => self.menu_key(key.code),
            Command::Details => self.open_details(),
            Command::Redraw => {}
        }
        Ok(false)
    }

    /// Runs a draft sent while Axio is idle: a command, or a prompt as a
    /// turn. An unknown command stays in the editor.
    fn submit(&mut self, text: String) {
        self.history.reset();
        if text.trim().is_empty() {
            self.control.editor_mut().set_text(&text);
            return;
        }
        match commands::parse(&text) {
            Parsed::Prompt => self.turn(text, None),
            Parsed::Unknown { word, closest } => {
                let why = commands::unknown(word, closest);
                self.refuse(&text, Notice::Failure, &why);
            }
            Parsed::Command(spec, rest) => self.dispatch(spec, rest, &text),
        }
    }

    fn busy(&mut self, text: String, steer: bool) {
        self.history.reset();
        match commands::parse(&text) {
            Parsed::Prompt if text.trim().is_empty() => self.control.editor_mut().set_text(&text),
            Parsed::Prompt => {
                // Attachments and oversized drafts need the normal turn checks.
                let steer = steer
                    && !self.stopping
                    && text.len() <= crate::MAX_PROMPT
                    && !mention::has_token(&text)
                    && self.steering.is_some();
                if steer && let Some(inbox) = &self.steering {
                    inbox.push(self.next_follow_up, text.clone());
                }
                self.queued.push_back(FollowUp {
                    steer,
                    id: self.next_follow_up,
                    text,
                });
                self.next_follow_up += 1;
            }
            Parsed::Unknown { word, closest } => {
                let why = commands::unknown(word, closest);
                self.refuse(&text, Notice::Failure, &why);
            }
            Parsed::Command(spec, rest) => match spec.busy {
                None => self.dispatch(spec, rest, &text),
                Some(why) => self.refuse(&text, Notice::Info, why),
            },
        }
    }

    /// Puts a draft back in the editor and says why it did not run.
    fn refuse(&mut self, text: &str, notice: Notice, why: &str) {
        self.control.editor_mut().set_text(text);
        self.transcript.notice(notice, why);
    }

    fn stop_turn(&mut self) {
        if let Some(turn) = &self.turn {
            self.stopping = true;
            turn.request();
        }
        self.running.stop();
    }

    fn layout_changed(&mut self, previous: &str) {
        if previous != self.design.layout
            && (previous == "detailed" || self.design.layout == "detailed")
        {
            self.expanded = self.design.layout == "detailed";
        }
    }

    /// Runs a command with what followed it, `rest`, from the draft `text`.
    fn dispatch(&mut self, spec: &'static Spec, rest: &str, text: &str) {
        if spec.args.is_empty() && !rest.is_empty() {
            let why = format!("{} takes nothing after it.", spec.word);
            self.refuse(text, Notice::Failure, &why);
            return;
        }
        match spec.name {
            Name::Settings | Name::Appearance | Name::Layout | Name::Theme | Name::Keybindings => {
                let previous = self.design.layout;
                self.choose_design(spec.name, rest, text);
                self.layout_changed(previous);
                self.transcript
                    .presentation(self.design.appearance(), self.design.spacing == "compact");
            }
            Name::Inspect => self.open_workspace(),
            Name::Palette => {
                self.picker = Some(Picker::Palette(palette::Palette::default()));
                self.control.open_picker();
            }
            Name::Activity => match rest {
                "grouped" | "each" => {
                    self.design.activity = if rest == "grouped" { "grouped" } else { "each" };
                    self.transcript
                        .notice(Notice::Info, &format!("Activity set to {rest}."));
                }
                _ => self.refuse(
                    text,
                    Notice::Info,
                    "Use /activity grouped or /activity each.",
                ),
            },
            Name::Copy if rest == "code" => match self.answer.blocks() {
                Ok(blocks) => {
                    self.picker = Some(Picker::Copy { blocks, picked: 0 });
                    self.control.open_picker();
                }
                Err(why) => {
                    self.transcript.notice(Notice::Failure, why);
                }
            },
            Name::Copy => self.copy_reply(rest),
            Name::Composer => {
                self.design.frame = match rest {
                    "bare" => "bare",
                    "rules" => "rules",
                    "box" => "box",
                    "band" => "band",
                    "" => {
                        self.transcript
                            .notice(Notice::Info, "Choose /composer bare, rules, box or band.");
                        return;
                    }
                    _ => {
                        self.refuse(
                            text,
                            Notice::Failure,
                            "Use /composer bare, rules, box or band.",
                        );
                        return;
                    }
                };
                self.transcript
                    .notice(Notice::Info, &format!("Composer set to {rest}."));
            }
            Name::Help => self.show_help(),
            Name::Model | Name::Provider => {
                self.model_command(rest, text, spec.name == Name::Provider)
            }
            Name::New => self.new_session(),
            Name::Compact if self.prompts.is_empty() => {
                self.transcript
                    .notice(Notice::Info, "Nothing to compact yet.");
            }
            Name::Compact => self.turn(text.to_owned(), Some(rest.to_owned())),
            Name::Reasoning => self.reason(text, rest),
            Name::Resume => self.open_sessions(rest),
            Name::Branch => self.open_branches(),
            Name::Undo => {
                if rest.is_empty() {
                    self.undo_command(undo::Request::Latest);
                } else if rest == "list" {
                    self.undo_command(undo::Request::List);
                } else if let Ok(n) = rest.parse::<usize>()
                    && n > 0
                {
                    self.undo_command(undo::Request::Review(n));
                } else {
                    self.refuse(
                        text,
                        Notice::Failure,
                        "Use /undo, /undo list or /undo N with a positive number. 1 is the latest change set.",
                    );
                }
            }
            Name::Permissions => self.show_permissions(),
            Name::Config => {
                let id = self.transcript.output("Configuration");
                let lines = axio_settings::text::effective(&self.settings);
                self.transcript.append(id, &lines.join("\n"));
                self.transcript
                    .append(id, &format!("\nProject trust: {}", self.start.trust_label));
                self.transcript.finish(id, Outcome::Done);
            }
            Name::Status => match rest {
                "" => self.show_status(),
                "fields" if self.control.work() == Work::Idle => {
                    self.picker = Some(Picker::StatusFields(status::Editor::new(
                        status::Fields::for_design(self.design),
                    )));
                    self.control.open_picker();
                }
                "fields" => self.refuse(
                    text,
                    Notice::Info,
                    "Wait for the turn to end before editing status fields.",
                ),
                _ => self.refuse(text, Notice::Failure, "Use /status or /status fields."),
            },
            Name::Usage => self.show_usage(),
            Name::Stop if self.turn.is_some() => self.stop_turn(),
            Name::Stop => {
                self.transcript.notice(Notice::Info, "No turn is running.");
            }
            Name::Jobs => {
                if let Some(view) = jobs::View::open(&self.monitor) {
                    self.picker = Some(Picker::Jobs(view));
                    self.control.open_picker();
                } else {
                    self.transcript
                        .notice(Notice::Info, "No background commands.");
                }
            }
            Name::Tasks => {
                if let Some(title) = self.tasks.progress() {
                    let id = self.transcript.output(&title);
                    for line in self.tasks.lines() {
                        self.transcript.append(id, &format!("{line}\n"));
                    }
                    self.transcript.finish(id, Outcome::Done);
                } else {
                    self.transcript
                        .notice(Notice::Info, "No tasks in this session.");
                }
            }
            Name::Queue => self.queue_command(rest, text),
            Name::Exit => self.closing = true,
        }
    }

    fn queue_command(&mut self, rest: &str, text: &str) {
        let count = self.queued.len();
        let mut args = rest.split_whitespace();
        match (args.next(), args.next(), args.next()) {
            (None | Some("edit"), None, None) if count == 0 => {
                self.transcript
                    .notice(Notice::Info, "No prompts are queued.");
            }
            (None, None, None) => {
                let noun = if count == 1 { "prompt" } else { "prompts" };
                let id = self.transcript.output(&format!(
                    "{count} queued {noun} · /queue edit N · /queue drop N"
                ));
                for item in &self.queued {
                    let preview = item.text.lines().next().unwrap_or_default();
                    self.transcript
                        .append(id, &format!("{} · {preview}\n", item.id));
                }
                self.transcript.finish(id, Outcome::Done);
            }
            (Some("edit"), None, None) => self.restore_drafts(None),
            (Some(action @ ("edit" | "drop")), Some(number), None) => {
                // A turn can finish while the command is being typed.
                let Some(at) = number
                    .parse::<u64>()
                    .ok()
                    .and_then(|id| self.queued.iter().position(|item| item.id == id))
                else {
                    self.refuse(text, Notice::Info, "No such queued prompt. Check /queue.");
                    return;
                };
                let item = &self.queued[at];
                if item.steer && !self.steering.as_ref().is_some_and(|s| s.withdraw(item.id)) {
                    self.refuse(text, Notice::Info, "That prompt has already been sent.");
                    return;
                }
                let item = self.queued.remove(at).unwrap();
                if action == "edit" {
                    self.control.editor_mut().set_text(&item.text);
                } else {
                    self.transcript
                        .notice(Notice::Info, &format!("Removed queued prompt {}.", item.id));
                }
            }
            _ => self.refuse(
                text,
                Notice::Failure,
                "Use /queue, /queue edit [N] or /queue drop N.",
            ),
        }
    }

    /// Starts a turn for a prompt, or a compaction with its `note`, or
    /// keeps the draft and says why not.
    fn turn(&mut self, text: String, note: Option<String>) {
        if matches!(self.backend, Backend::None) {
            self.restore_drafts(Some(text));
            self.transcript.notice(Notice::Info, &self.setup_hint());
            return;
        }
        if note.is_none() && text.len() > crate::MAX_PROMPT {
            self.restore_drafts(Some(text));
            self.transcript.notice(
                Notice::Failure,
                "A prompt holds at most 65,536 bytes. Shorten it, then send it again.",
            );
            return;
        }
        let reads = if note.is_none() {
            match self.mention_reads(&text) {
                Ok(reads) => reads,
                Err(message) => {
                    self.restore_drafts(Some(text));
                    self.transcript.notice(Notice::Info, &message);
                    return;
                }
            }
        } else {
            Vec::new()
        };
        let (turn, cancel) = axio_core::turn();
        let steering = note.is_none().then(|| turn.steering());
        let job = match &note {
            Some(note) => Job::Compact {
                note: note.clone(),
                turn,
            },
            None => Job::Prompt {
                prompt: text.clone(),
                reads,
                turn,
            },
        };
        if !self.send(job) {
            self.restore_drafts(Some(text));
            return;
        }
        if note.is_some() {
            self.status.context = None;
            self.compacting = Some(self.transcript.output("Compacting the conversation"));
        } else {
            self.transcript.prompt(&text);
            self.pending_prompt = Some(text);
        }
        self.fold = activity::Fold::default();
        self.turn_started = Instant::now();
        self.answer = copy::Answer::default();
        self.steering = steering;
        self.turn = Some(cancel);
        self.control.set_work(Work::Responding);
    }

    /// Lists the commands in the transcript.
    fn show_help(&mut self) {
        let id = self.transcript.output("Commands");
        let cols = usize::from(self.inline.size().cols).saturating_sub(2);
        self.transcript.append(id, &commands::help_within(cols));
        if matches!(self.backend, Backend::None) {
            self.transcript.append(id, "\n\n");
            self.transcript
                .append(id, &crate::launcher::hint(SETUP_HELP));
        }
        self.transcript.finish(id, Outcome::Done);
    }

    /// The commands the menu lists beside the draft, or `None` while it is
    /// closed: no command is being typed, Esc hid it, nothing matches, or a
    /// picker or question is open.
    fn menu(&self) -> Option<Vec<&'static Spec>> {
        if self.menu.hidden || self.picker.is_some() || self.approval.is_some() {
            return None;
        }
        commands::menu(self.control.editor().text()).filter(|specs| !specs.is_empty())
    }

    /// Opens or closes the menu for the draft as it is now, and starts the
    /// highlight over when the draft changed. A command menu wins over a
    /// file mention.
    fn refresh_menu(&mut self) {
        let draft = self.control.editor().text();
        if !draft.starts_with('/') {
            self.menu.hidden = false;
        }
        if draft != self.menu.draft {
            self.menu.draft = draft.to_owned();
            self.menu.picked = 0;
        }
        if self.picker.is_some() || self.approval.is_some() {
            self.control.set_menu(false);
            return;
        }
        let query = self.mention_token().map(|token| token.query.into_owned());
        // Editors and other processes can change the workspace between
        // visits. Refresh once per opening, never for each typed letter.
        if self.mentions.sync(query.as_deref()) {
            self.index_stale = true;
        }
        let files = self.menu().is_none() && !self.mentions.hidden && query.is_some();
        self.control.set_menu(self.menu().is_some() || files);
    }

    /// Moves through the menu, completes the highlighted command with
    /// Tab, runs it with Enter, or hides the menu with Esc.
    fn menu_key(&mut self, code: KeyCode) {
        if self.menu().is_none() {
            self.mention_key(code);
            return;
        }
        let Some(specs) = self.menu() else {
            return;
        };
        let picked = self.menu.picked.min(specs.len() - 1);
        if let Some(next) = palette::navigate(picked, specs.len(), code) {
            self.menu.picked = next;
            return;
        }
        let spec = specs[picked];
        match code {
            KeyCode::Escape => self.menu.hidden = true,
            KeyCode::Tab => {
                let completed = match spec.args {
                    "" => spec.word.to_owned(),
                    _ => format!("{} ", spec.word),
                };
                let editor = self.control.editor_mut();
                if editor.text() != completed || editor.cursor() != completed.len() {
                    editor.set_text(&completed);
                }
            }
            KeyCode::Enter => {
                let typed = self.control.editor_mut().take();
                // Only a deliberately typed /undo can restore files immediately.
                let text = if spec.name == Name::Undo && typed != spec.word {
                    "/undo list".to_owned()
                } else {
                    spec.word.to_owned()
                };
                if self.control.work() == Work::Idle {
                    self.submit(text);
                } else {
                    self.busy(text, false);
                }
            }
            _ => {}
        }
    }

    /// Reverts the latest changes or opens a numbered review.
    fn undo_command(&mut self, request: undo::Request) {
        match &self.backend {
            Backend::None => {
                self.transcript.notice(Notice::Info, "Nothing to undo.");
                return;
            }
            Backend::Broken(problem) => {
                let problem = problem.clone();
                self.transcript.notice(Notice::Failure, &problem);
                return;
            }
            Backend::Ready(model) => match &model.log {
                Log::New(_) => {
                    self.transcript.notice(Notice::Info, "Nothing to undo.");
                    return;
                }
                Log::Continue { branch, .. } if branch.changes.is_empty() => {
                    self.transcript.notice(Notice::Info, "Nothing to undo.");
                    return;
                }
                _ => {}
            },
            Backend::Started { .. } | Backend::Closing { .. } => {}
        }
        self.pending_change = self.send(Job::Undo(request)).then_some("Checking files…");
    }

    /// Lists the rules that apply and where each comes from, in the
    /// transcript. Nothing is sent to the model.
    fn show_permissions(&mut self) {
        let session = self.approved.rules();
        let text = permissions::listing(&self.settings, &session, &self.unapplied);
        let id = self.transcript.output("Permissions");
        self.transcript.append(id, &text);
        self.transcript.finish(id, Outcome::Done);
    }

    /// Keeps a finished row's details for Ctrl+O, within the bounds.
    fn keep_details(&mut self, title: &str, mut details: String, patch_path: Option<String>) {
        if details.is_empty() {
            return;
        }
        if details.len() > DETAILS_BYTES {
            let mut end = DETAILS_BYTES;
            while !details.is_char_boundary(end) {
                end -= 1;
            }
            details.truncate(end);
            details.push_str("\n… cut at 64 KiB");
        }
        if self.details.len() == DETAILED_ROWS {
            self.details.pop_front();
        }
        self.details.push_back(Detail {
            title: title.to_owned(),
            text: details,
            patch_path,
        });
    }

    /// Opens the list of finished activity rows, newest first.
    fn open_details(&mut self) {
        if self.pending_change.is_some() || self.picker.is_some() || self.approval.is_some() {
            return;
        }
        if self.details.is_empty() {
            self.transcript
                .notice(Notice::Info, "No activity has finished yet.");
            return;
        }
        self.picker = Some(Picker::Details(0));
        self.control.open_picker();
    }

    /// Moves through the list of rows, or shows the picked row's details
    /// in the transcript.
    fn pick_details(&mut self, row: usize, code: KeyCode) {
        let count = self.details.len();
        if let Some(next) = palette::navigate(row, count, code) {
            self.picker = Some(Picker::Details(next));
        } else if code == KeyCode::Enter {
            self.picker = None;
            self.control.close();
            if let Some(Detail {
                title,
                text: details,
                ..
            }) = self.details.get(count - 1 - row)
            {
                let id = self.transcript.output(&format!("Details: {title}"));
                self.transcript.append(id, details);
                self.transcript.finish(id, Outcome::Done);
            }
        }
    }

    fn copy_reply(&mut self, rest: &str) {
        match self.answer.copy(rest, &mut io::stdout().lock()) {
            Ok(()) => self.transcript.notice(
                Notice::Info,
                "Clipboard request sent. Your terminal decides whether to allow it.",
            ),
            Err(why) => self.transcript.notice(Notice::Failure, why),
        };
    }

    fn pick(&mut self, key: axio_term::Key) {
        let row = match &mut self.picker {
            Some(Picker::Workspace(view)) => {
                if matches!(key.code, KeyCode::F(3) | KeyCode::Char('q')) {
                    self.control.close();
                    self.picker = None;
                } else {
                    view.key(key.code, usize::from(self.inline.size().rows));
                }
                return;
            }
            Some(Picker::StatusFields(editor)) => {
                if key.code == KeyCode::Enter {
                    self.design.fields = Some(editor.fields);
                    self.design.status = "custom";
                    self.control.close();
                    self.picker = None;
                    self.transcript.notice(
                        Notice::Info,
                        "Status fields applied. Use /settings to save them.",
                    );
                } else {
                    editor.key(key.code);
                }
                return;
            }
            Some(Picker::Themes(themes)) => {
                if key.code == KeyCode::Enter {
                    let (name, pair) = themes.selected();
                    self.design.theme = "custom";
                    self.design.custom = Some(pair);
                    self.transcript
                        .presentation(self.design.appearance(), self.design.spacing == "compact");
                    self.transcript.notice(
                        Notice::Info,
                        &format!("Theme set to {name}. Use /settings to save it."),
                    );
                    self.control.close();
                    self.picker = None;
                } else {
                    themes.navigate(key.code);
                }
                return;
            }
            Some(Picker::Appearance(preview)) => {
                if key.code == KeyCode::Enter {
                    let (kind, message) = if let Some(profile) = &preview.target {
                        if self
                            .start
                            .places
                            .config
                            .as_deref()
                            .is_some_and(|dir| match profile {
                                appearance::Target::Profile(name) => {
                                    self.profiles.save(dir, name, self.design)
                                }
                                appearance::Target::Workspace => {
                                    self.profiles.save_workspace(dir, Some(self.design))
                                }
                            })
                        {
                            (
                                Notice::Info,
                                format!("Settings saved to {}.", profile.label()),
                            )
                        } else {
                            self.design = preview.initial;
                            (Notice::Failure, "Could not save settings. Preview reverted. Check the user appearance files or restart if another session changed it.".into())
                        }
                    } else {
                        (
                            Notice::Info,
                            "Appearance applied. Use /appearance save NAME to keep it.".into(),
                        )
                    };
                    let previous = preview.initial.layout;
                    self.control.close();
                    self.picker = None;
                    self.layout_changed(previous);
                    self.transcript
                        .presentation(self.design.appearance(), self.design.spacing == "compact");
                    self.transcript.notice(kind, &message);
                } else {
                    preview.edit(&mut self.design, key.code);
                }
                return;
            }
            Some(Picker::Palette(palette)) => {
                if let Some(command) = palette.key(key) {
                    self.picker = None;
                    self.control.close();
                    self.control.editor_mut().set_text(&command);
                }
                return;
            }
            Some(Picker::Branch(row)) => *row,
            Some(Picker::Search(search)) => {
                match (key.code, key.mods) {
                    (KeyCode::Char('r'), Modifiers::CTRL) => {
                        let count = search.matches(&self.prompts).len();
                        search.picked = (search.picked + 1).min(count.saturating_sub(1));
                    }
                    (KeyCode::Backspace, _) => search.edit(None),
                    (KeyCode::Char(c), Modifiers::NONE | Modifiers::SHIFT) => search.edit(Some(c)),
                    (KeyCode::Enter, _) => {
                        let found = search.matches(&self.prompts).get(search.picked).copied();
                        self.picker = None;
                        self.control.close();
                        if let Some(at) = found {
                            self.history
                                .select(&self.prompts, at, self.control.editor_mut());
                        }
                    }
                    (code, _) => {
                        let count = search.matches(&self.prompts).len();
                        if let Some(next) = palette::navigate(search.picked, count, code) {
                            search.picked = next;
                        }
                    }
                }
                return;
            }
            Some(Picker::Copy { blocks, picked }) => {
                if let Some(next) = palette::navigate(*picked, blocks.len(), key.code) {
                    *picked = next;
                } else if key == axio_term::Key::plain(KeyCode::Enter) {
                    let number = blocks[*picked].0;
                    self.picker = None;
                    self.control.close();
                    self.copy_reply(&number.to_string());
                }
                return;
            }
            Some(Picker::Details(row)) => {
                let row = *row;
                self.pick_details(row, key.code);
                return;
            }
            Some(Picker::Models(picker)) => {
                let (spec, save) = match picker.key(key) {
                    models::Action::Stay => return,
                    models::Action::Connect(name) => {
                        picker.connect(&name);
                        return;
                    }
                    models::Action::Use(spec) => (spec, false),
                    models::Action::Save(spec) => (spec, true),
                };
                self.picker = None;
                self.control.close();
                self.use_model(&spec, save);
                return;
            }
            Some(Picker::Jobs(view)) => {
                if key.code == KeyCode::Char('q') {
                    self.picker = None;
                    self.control.close();
                } else {
                    view.key(&self.monitor, key);
                }
                return;
            }
            Some(Picker::Sessions(sessions)) => {
                if let Some(id) = sessions.key(key) {
                    self.picker = None;
                    self.control.close();
                    self.resume(&id);
                }
                return;
            }
            Some(Picker::Changes(list)) => {
                if let Some(number) = list.key(key) {
                    self.picker = None;
                    self.control.close();
                    self.undo_command(undo::Request::Review(number));
                }
                return;
            }
            Some(Picker::Undo(conflict)) => {
                let action = conflict.key(key);
                match action {
                    undo::Action::Stay => return,
                    undo::Action::ShowDiff => {
                        let plan = Box::new(conflict.plan().clone());
                        self.send(Job::UndoChoice { plan, action });
                    }
                    undo::Action::RestoreClean => {
                        let plan = Box::new(conflict.plan().clone());
                        self.picker = None;
                        self.control.close();
                        self.pending_change = self
                            .send(Job::UndoChoice { plan, action })
                            .then_some("Restoring files…");
                    }
                }
                return;
            }
            None => return,
        };
        let count = self.prompts.len();
        if let Some(next) = palette::navigate(row, count, key.code) {
            self.picker = Some(Picker::Branch(next));
        } else if key.code == KeyCode::Enter {
            self.picker = None;
            self.control.close();
            let index = count - 1 - row;
            self.pending_change = self.send(Job::Branch(index)).then_some("Opening branch…");
        }
    }

    fn update(&mut self, update: Update) {
        if let Some(Picker::Workspace(view)) = &mut self.picker {
            match &update {
                Update::Ended { .. }
                | Update::Refused { .. }
                | Update::Closed { .. }
                | Update::Approval(_)
                | Update::Failure(_) => self.close_workspace(),
                Update::Text(_)
                | Update::Step
                | Update::Discarded
                | Update::Progress { .. }
                | Update::Started { .. }
                | Update::Finished { .. }
                | Update::Compacting(_)
                | Update::Compacted { .. }
                | Update::TextEnd
                | Update::Retrying(_) => view.invalidate(),
                _ => {}
            }
        }
        if !matches!(
            &update,
            Update::Step
                | Update::Meter(_)
                | Update::Started { search: true, .. }
                | Update::Finished {
                    operation: Some(_),
                    ..
                }
        ) {
            self.group.finish(&mut self.transcript);
        }
        // Whatever else the worker reports, the wait is over.
        self.retrying = None;
        match update {
            Update::Tasks(tasks) => self.tasks = tasks,
            Update::Steered => {
                if let Some(index) = self.queued.iter().position(|item| item.steer) {
                    let item = self.queued.remove(index).unwrap();
                    self.group.finish(&mut self.transcript);
                    self.transcript.prompt(&item.text);
                }
            }
            Update::Thinking => self.fold.start(),
            Update::Summary(text) => self.fold.finish(text),
            Update::Meter(status) => self.status = status,
            Update::Retrying(retrying) => self.retrying = Some(retrying),
            Update::Text(delta) => {
                let id = match self.text {
                    Some(id) => id,
                    None => {
                        let id = self.transcript.text();
                        self.reply.push(id);
                        *self.text.insert(id)
                    }
                };
                self.answer.append(&delta);
                self.transcript.append(id, &delta);
            }
            Update::Step => {
                self.answer = copy::Answer::default();
                self.reply.clear();
            }
            Update::Discarded => {
                self.fold.clear_summary();
                self.answer = copy::Answer::default();
                self.text = None;
                // Lines already in scrollback stay, so a notice says they
                // are not part of the answer; the rest is dropped.
                let had_text = !self.reply.is_empty();
                for id in self.reply.drain(..) {
                    self.transcript.abandon(id);
                }
                if had_text {
                    self.transcript.notice(Notice::Info, DISCARDED);
                }
            }
            Update::TextEnd => {
                if let Some(id) = self.text.take() {
                    self.transcript.finish(id, Outcome::Done);
                }
            }
            Update::Started { key, title, search } => {
                if search && self.design.activity == "grouped" {
                    self.searching = Some((title, Instant::now()));
                    self.control.set_work(Work::Tool);
                    return;
                }
                let id = self.transcript.output(&title);
                let row = LiveRow {
                    preview: String::new(),
                    id,
                    title,
                    started: Instant::now(),
                    shown: 0,
                };
                self.rows.insert(key, row);
                self.control.set_work(Work::Tool);
            }
            Update::Progress { key, lines } => {
                if let Some(row) = self.rows.get_mut(&key) {
                    self.transcript.replace(row.id, &lines);
                    let start = lines.ceil_char_boundary(lines.len().saturating_sub(8192));
                    row.preview = lines[start..].to_owned();
                }
            }
            Update::RefreshFiles => self.index_stale = true,
            Update::Finished {
                operation,
                key,
                title,
                failed,
                body,
                details,
                patch_path,
            } => {
                self.searching = None;
                if !details.is_empty() {
                    self.fold.calls += 1;
                }
                self.keep_details(&title, details, patch_path);
                if self.design.activity == "grouped"
                    && let Some(op) = operation
                {
                    self.group.push(&mut self.transcript, op, &title);
                    self.control.set_work(Work::Responding);
                    return;
                }
                let id = match self.rows.remove(&key) {
                    Some(row) => {
                        // The latest lines go; only the result stays.
                        self.transcript.replace(row.id, "");
                        self.transcript.set_title(row.id, &title);
                        row.id
                    }
                    None => self.transcript.output(&title),
                };
                if !body.is_empty() {
                    self.transcript.append(id, &body);
                }
                let outcome = if failed {
                    Outcome::Failed
                } else {
                    Outcome::Done
                };
                self.transcript.finish(id, outcome);
                if self.control.work() == Work::Tool {
                    self.control.set_work(Work::Responding);
                }
            }
            Update::Approval(Approval {
                can_explain,
                full_diff,
                title,
                rows,
                session,
                reply,
            }) => {
                let reply = if can_explain {
                    Reply::Call(reply)
                } else {
                    Reply::Attachment(reply)
                };
                self.open(title, rows, session, reply, full_diff);
            }
            Update::Compacting(title) => {
                self.status.context = None;
                self.compacting = Some(self.transcript.output(&title));
            }
            Update::Compacted {
                title,
                body,
                failed,
            } => {
                let id = self
                    .compacting
                    .take()
                    .unwrap_or_else(|| self.transcript.output(""));
                self.transcript.set_title(id, &title);
                if !body.is_empty() {
                    self.transcript.append(id, &body);
                }
                let outcome = if failed {
                    Outcome::Failed
                } else {
                    Outcome::Done
                };
                self.transcript.finish(id, outcome);
            }
            Update::Branch(result) => {
                self.pending_change = None;
                match result {
                    Ok(index) => {
                        self.status.context = None;
                        self.answer = copy::Answer::default();
                        self.details.clear();
                        self.fold = activity::Fold::default();
                        self.replies.truncate(index);
                        let text = sessions::restore_branch(
                            &mut self.prompts,
                            index,
                            self.control.editor_mut(),
                        );
                        let first = text.lines().next().unwrap_or("");
                        self.transcript.notice(
                            Notice::Info,
                            &format!(
                                "Branched before “{first}”. Revise it and press Enter; the earlier \
                                 branch stays in the session log."
                            ),
                        );
                    }
                    Err(message) => {
                        self.transcript.notice(Notice::Failure, &message);
                    }
                }
            }
            Update::Failure(failure) => {
                self.transcript.notice(Notice::Failure, &failure);
            }
            Update::Undo(update) => self.undo_update(update),
            Update::Refused { prompt, message } => self.refused(prompt, message),
            Update::Ended {
                outcome,
                failure,
                usage,
                details,
            } => {
                if details.is_some() {
                    self.usage_details = details;
                }
                if self.turn.is_some() {
                    self.bell.finished(self.turn_started.elapsed());
                }
                self.ended(outcome, failure, usage);
            }
            Update::Closed {
                lingering,
                failure,
                spent,
            } => {
                let closed = Backend::Broken("The session has closed.".into());
                match std::mem::replace(&mut self.backend, closed) {
                    // The session left with /resume has closed.
                    Backend::Closing {
                        thread,
                        next,
                        waiting,
                    } => {
                        let _ = thread.join();
                        if lingering {
                            self.transcript.notice(
                                Notice::Failure,
                                "Some commands of the last session were still stopping.",
                            );
                        }
                        if let Some(failure) = failure {
                            self.transcript.notice(Notice::Failure, &failure);
                        }
                        self.backend = Backend::Ready(next);
                        for job in waiting {
                            if !self.send(job) {
                                self.pending_change = None;
                                // The worker could not start, and has said why.
                                self.ended(Ok(()), None, None);
                                break;
                            }
                        }
                    }
                    _ => self.closed = Some((lingering, failure, spent)),
                }
            }
        }
    }

    /// Handles an `/undo` result or conflict prompt from the worker.
    fn undo_update(&mut self, update: UndoUpdate) {
        if !matches!(update, UndoUpdate::Diff(_)) {
            self.pending_change = None;
        }
        match update {
            UndoUpdate::List(list) => {
                self.picker = Some(Picker::Changes(list));
                self.control.open_picker();
            }
            UndoUpdate::Nothing => {
                self.transcript.notice(Notice::Info, "Nothing to undo.");
            }
            UndoUpdate::UntrackedOnly {
                earlier,
                paths,
                incomplete,
            } => {
                let mut text = undo::untracked_only(&self.start.workspace, &paths, incomplete);
                if earlier {
                    text.push_str(" Use /undo 2 to review the previous set.");
                }
                self.transcript.notice(Notice::Info, &text);
            }
            UndoUpdate::Unavailable(reason) => {
                self.transcript.notice(Notice::Info, &reason);
            }
            UndoUpdate::Review(plan, number) => {
                self.picker = Some(Picker::Undo(undo::Conflict::new(
                    *plan,
                    self.start.workspace.clone(),
                    number,
                )));
                self.control.open_picker();
            }
            UndoUpdate::Diff(diff) => {
                let id = self.transcript.output("Changes since Axio edited");
                if !diff.is_empty() {
                    self.transcript.append(id, &diff);
                }
                self.transcript.finish(id, Outcome::Done);
            }
            UndoUpdate::Applied {
                outcome,
                command_paths,
                command_incomplete,
            } => {
                self.index_stale = true;
                let (title, body, failed) = undo::summary(
                    &self.start.workspace,
                    &outcome,
                    &command_paths,
                    command_incomplete,
                );
                let id = self.transcript.output(&title);
                if !body.is_empty() {
                    self.transcript.append(id, &body);
                }
                self.transcript.finish(
                    id,
                    if failed {
                        Outcome::Failed
                    } else {
                        Outcome::Done
                    },
                );
            }
        }
    }

    /// Puts a prompt back when its files could not be attached, or when the
    /// user stopped before it was sent. It was not recorded.
    fn refused(&mut self, prompt: String, message: Option<String>) {
        self.steering = None;
        self.pending_prompt = None;
        self.stopping = false;
        self.turn = None;
        self.control.set_work(Work::Idle);
        if self.approval.take().is_some() {
            self.control.close();
        }
        self.restore_drafts(Some(prompt));
        match message {
            Some(message) => self.transcript.notice(Notice::Failure, &message),
            None => self.transcript.notice(Notice::Info, "Stopped."),
        };
    }

    /// Puts `prompt` and the queued drafts back ahead of the draft being
    /// typed, one per line, each with its large pastes as placeholders.
    fn restore_drafts(&mut self, prompt: Option<String>) {
        // A claimed steer may still have its acknowledgement in flight.
        let mut recalled = Vec::new();
        self.queued.retain_mut(|item| {
            if item.steer && self.steering.as_ref().is_some_and(|s| !s.withdraw(item.id)) {
                return true;
            }
            recalled.push(std::mem::take(&mut item.text));
            false
        });
        let drafts: Vec<String> = prompt.into_iter().chain(recalled).collect();
        let drafts: Vec<&str> = drafts.iter().map(String::as_str).collect();
        self.control.editor_mut().put_back(&drafts);
    }

    /// Ends the turn's rows and shows what its replies used and cost, and
    /// how it stopped.
    fn ended(&mut self, outcome: Result<(), Stop>, failure: Option<String>, usage: Option<String>) {
        self.group.finish(&mut self.transcript);
        self.searching = None;
        if outcome.is_err() || failure.is_some() {
            self.fold.clear_summary();
            self.answer = copy::Answer::default();
        }
        if let Some(text) = self.pending_prompt.take() {
            self.replies
                .record(self.prompts.len(), self.answer.preview());
            self.prompts.push(text);
        }
        if let Some(id) = self.text.take() {
            self.transcript.finish(id, Outcome::Done);
        }
        for (_, row) in self.rows.drain() {
            self.transcript.replace(row.id, "");
            self.transcript.finish(row.id, Outcome::Done);
        }
        if let Some(id) = self.compacting.take() {
            self.transcript.finish(id, Outcome::Failed);
        }
        if self.approval.take().is_some() {
            self.control.close();
        }
        let stopping = std::mem::take(&mut self.stopping);
        self.turn = None;
        self.control.set_work(Work::Idle);
        if let Some(usage) = &usage {
            self.transcript.notice(Notice::Info, usage);
        }
        if outcome == Err(Stop::Cancelled) {
            self.transcript.notice(Notice::Info, "Stopped.");
        }
        if let Some(failure) = &failure {
            self.transcript.notice(Notice::Failure, failure);
        }
        self.steering = None;
        for draft in &mut self.queued {
            draft.steer = false;
        }
        if self.queued.is_empty() || self.closing {
            return;
        }
        if submit_queue(outcome, stopping, failure.as_deref()) {
            let next = self.queued.pop_front().unwrap();
            self.history.reset();
            self.turn(next.text, None);
        } else {
            let count = self.queued.len();
            let noun = if count == 1 { "prompt" } else { "prompts" };
            self.restore_drafts(None);
            self.transcript.notice(
                Notice::Info,
                &format!("{count} queued {noun} restored to the draft."),
            );
        }
    }

    fn resize(&mut self, size: Size) {
        if size != self.inline.size()
            && let Some(Picker::Undo(conflict)) = &mut self.picker
        {
            conflict.resized();
        }
        self.inline.resize(size);
    }

    /// Half the window, which the live region keeps to.
    fn half(&self) -> usize {
        self.inline.size().live_rows()
    }

    /// Stops the turn, lets the worker stop its commands and close the
    /// session, and leaves the transcript in scrollback.
    fn close(&mut self) -> io::Result<()> {
        self.closing = true;
        self.close_workspace();
        let close_view = self.terminal.close_view();
        if let Some(cancel) = &self.index_cancel {
            cancel.cancel();
        }
        if let Some(turn) = self.turn.take() {
            turn.request();
        }
        self.running.stop();
        self.answer(None);
        let thread = match std::mem::replace(&mut self.backend, Backend::None) {
            Backend::Started { jobs, thread } => {
                drop(jobs);
                Some(thread)
            }
            // The chosen session never started, and its lock goes with it,
            // with any job that waited for it.
            Backend::Closing { thread, .. } => Some(thread),
            _ => None,
        };
        if let Some(thread) = thread {
            let deadline = Instant::now() + CLOSE_LIMIT;
            while self.closed.is_none() {
                self.draw()?;
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    break;
                }
                match self.messages.recv_timeout(left.min(TICK)) {
                    Ok(Message::Worker(update)) => self.update(update),
                    Ok(_) | Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
            if self.closed.is_some() {
                let _ = thread.join();
            }
        }
        self.inline.set_footer(&[]);
        self.inline.set_cursor(None);
        self.queued.clear();
        self.draw_frame()?;
        self.inline.leave();
        let mut out = io::stdout().lock();
        while !self.inline.flush(&mut out)? {}
        close_view.and(out.flush())
    }
}

/// Reads standard input until it ends, passing every byte on.
fn read_input(sender: &Sender<Message>, ready: Receiver<()>) {
    let mut stdin = io::stdin();
    let mut buffer = [0; 8192];
    loop {
        match stdin.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => {
                if sender
                    .send(Message::Input(buffer[..count].to_vec()))
                    .is_err()
                    // The foreground editor may need stdin for this batch.
                    || ready.recv().is_err()
                {
                    return;
                }
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    let _ = sender.send(Message::InputClosed);
}

fn window(terminal: &Terminal) -> Size {
    match terminal.size() {
        Ok(size) if size.cols > 0 && size.rows > 0 => size,
        _ => Size { cols: 80, rows: 24 },
    }
}

/// Keep the end of a search and a cell for the cursor in view.
fn query_tail(prefix: &str, query: &str, width: usize) -> (String, usize) {
    use axio_term::width as cells;
    let room = width.saturating_sub(cells(prefix) + 1);
    let mut shown = Vec::new();
    let mut used = 0;
    for c in query.chars().rev() {
        let n = cells(c.encode_utf8(&mut [0; 4]));
        if used + n > room {
            break;
        }
        used += n;
        shown.push(c);
    }
    let shown: String = shown.into_iter().rev().collect();
    let column = (cells(prefix) + used).min(width.saturating_sub(1));
    (shown, column)
}
