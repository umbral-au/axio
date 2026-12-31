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

use axio_core::{Entry, Item};
use axio_runtime::files::mention::Index;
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
mod details;
mod diff;
mod external;
mod history;
mod jobs;
mod key_entry;
mod keys;
mod layout;
mod mentions;
mod menu;
mod models;
mod pacing;
mod palette;
mod permissions;
mod pickers;
mod prompts;
mod questions;
mod resume;
mod session_search;
mod sessions;
mod status;
mod themes;
mod undo;
mod updates;
mod wording;
mod worker;
mod workspace;
mod wrap;

use backend::{Backend, Start, setup};
use commands::Name;
use details::Detail;
use menu::Menu;
use pacing::{Bell, frame_wait, next_in_frame, stream_deadline};
use permissions::Approved;
use pickers::Picker;
use prompts::FollowUp;
use questions::{Pending, Pick, Reply, Waiting};
use resume::resume_command;
use updates::LiveRow;
use wording::Shade;
use worker::{Answer, Job, Retrying, Running, Update};

const DUMB: &str = "The interactive session needs a terminal that can redraw, and TERM=dumb \
                    cannot. Use axio ask instead.";
/// Refresh changing hints and check for resize or resume during work.
const TICK: Duration = Duration::from_millis(250);
/// How long the exit warning shows; Ctrl+C again within it exits.
const WARNING: Duration = Duration::from_secs(2);
/// How long exit waits for the worker to stop its commands and close the
/// session before restoring the terminal anyway.
const CLOSE_LIMIT: Duration = Duration::from_secs(5);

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
