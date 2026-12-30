//! One turn from its start to its result: the agent's program, the time it
//! gets and the order in which things are made durable, sent and told.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use axio_agents::{
    Access, Agent, Cause, Command, Driver, Line, Lines, Output, Picture, Prompt, Setup,
};
use axio_core::StopToken;
use axio_protocol::status;
use axio_runtime::process::{self, Dialogue, ERRORS_KEPT, InputError, Said, Strays};
use axio_runtime::runs::{self, Mode, POLL, Run as Folder};
use axio_runtime::session::{Cleanup, Delivery};
use axio_runtime::{Cancel, Config, Runtime, folders, pictures};
use serde_json::Value;

use super::asked::Asked;
use super::events::Items;
use super::filter::Filter;
use super::log::Log;
use super::program;
use super::record::{self, Parcel, Record};
use crate::ask::desktop::{BUSY, Watch};
use crate::context::without_prefix;

/// How long the agent may take to end the turn after an interrupt. Its
/// group gets a second to stop then. The time for the final search for
/// strays and the result never extends the wait for the agent.
const INTERRUPT: Duration = Duration::from_secs(2);
const GRACE: Duration = Duration::from_secs(1);
const STOPPED: Duration = Duration::from_millis(4500);
/// How long the agent may take to leave after its last turn.
const LEAVE: Duration = Duration::from_secs(5);
/// How long an agent that no longer reads may go on with a turn.
const DEAF: Duration = Duration::from_secs(5);
/// How long one look at the agent's output may take.
const TICK: Duration = Duration::from_millis(25);

const UNATTENDED: &str = "Axio closed before you chose to let this go on, so";

/// How the agent's part of the turn ended.
#[derive(Clone, Debug)]
pub(super) struct Over {
    pub(super) cause: Cause,
    /// What there is to say beyond the cause.
    pub(super) said: Option<String>,
}

impl Over {
    pub(super) fn new(cause: Cause) -> Over {
        Over { cause, said: None }
    }

    pub(super) fn failed(said: impl Into<String>) -> Over {
        Over {
            cause: Cause::Failed,
            said: Some(said.into()),
        }
    }
}

/// A message on its way to the agent, under an id that is new for each try.
struct Sent {
    id: String,
    parcel: Parcel,
    /// The id that Desktop gave it.
    message: String,
}

impl Sent {
    fn is_prompt(&self) -> bool {
        matches!(self.parcel, Parcel::Message(_))
    }
}

pub(super) struct Turn {
    pub(super) folder: Arc<Folder>,
    agent: runs::Agent,
    /// `None` for one that Axio cannot drive.
    known: Option<Agent>,
    project: PathBuf,
    data: PathBuf,
    token: StopToken,
    pub(super) filter: Filter,
    pub(super) record: Record,
    pub(super) log: Log,
    pub(super) items: Items,
    pub(super) asked: Asked,
    pub(super) version: Option<String>,
    driver: Option<Box<dyn Driver>>,
    dialogue: Option<Dialogue>,
    /// What the agent started outside its group, such as its commands.
    strays: Option<Strays>,
    /// Keeps the agent's program going. Dropped after it.
    runtime: Option<Arc<Runtime>>,
    lines: Lines,
    /// The agent says nothing more.
    gone: bool,
    /// Since when it takes nothing more.
    deaf: Option<Instant>,
    /// Its program was asked for, also only for its version, and may come
    /// yet.
    starting: bool,
    /// Its program may still be telling its version.
    checking: bool,
    /// It has answered the greeting, and `agent.ready` was told.
    pub(super) ready: bool,
    /// Whether the agent works on a turn.
    pub(super) running: bool,
    /// How its last turn ended.
    pub(super) ended: Option<Over>,
    /// What it said still runs beside its turn, by its own ids.
    pub(super) work: Vec<(String, String)>,
    /// Something on Axio's side that ends the turn.
    pub(super) broken: Option<Over>,
    pub(super) stopping: Option<Instant>,
    looked: Instant,
    sent: Vec<Sent>,
    /// The next word to the agent at work.
    steer: u64,
    /// Whether it is known what came of the prompt.
    settled: bool,
    /// The agent is only asked to end now.
    ending: bool,
    /// The agent can act without a question, so none of its turns goes on
    /// when nobody follows it and the user had not let it.
    unasked: bool,
    /// That was the case, so the turn is stopped.
    unattended: bool,
}

impl Turn {
    pub(super) fn new(
        folder: Arc<Folder>,
        agent: runs::Agent,
        project: &Path,
        data: &Path,
        token: StopToken,
        log: Log,
        record: Record,
    ) -> Turn {
        Turn {
            items: Items::new(folder.id()),
            folder,
            known: Agent::from_kind(&agent.kind),
            agent,
            project: project.to_owned(),
            data: data.to_owned(),
            token,
            filter: Filter::new(),
            record,
            log,
            asked: Asked::default(),
            version: None,
            driver: None,
            dialogue: None,
            strays: None,
            runtime: None,
            lines: Lines::default(),
            gone: false,
            deaf: None,
            starting: false,
            checking: false,
            ready: false,
            running: false,
            ended: None,
            work: Vec::new(),
            broken: None,
            stopping: None,
            looked: Instant::now(),
            sent: Vec::new(),
            steer: 1,
            settled: false,
            ending: false,
            unasked: true,
            unattended: false,
        }
    }

    pub(super) fn name(&self) -> &str {
        &self.agent.name
    }

    pub(super) fn chosen(&self) -> (Option<&str>, Option<&str>) {
        (self.agent.model.as_deref(), self.agent.effort.as_deref())
    }

    /// Runs the turn and gives the exit code.
    pub(super) fn run(mut self, watch: Watch) -> u8 {
        self.tell(&record::started(self.log.id()));
        let mut over = match self.begin() {
            Ok(ready_by) => self.work(ready_by),
            Err(over) => over,
        };
        if self.unattended && over.cause == Cause::Interrupted {
            over.cause = Cause::Unattended;
        }
        self.finish(over, watch)
    }

    pub(super) fn tell(&mut self, event: &Value) {
        self.record.line(event);
    }

    pub(super) fn notice(&mut self, text: &str) {
        self.tell(&record::notice(text));
    }

    /// Why the agent must not get anything more: nobody could tell later
    /// what it was given, or see what it does with it.
    fn unkept(&self) -> Option<Over> {
        let failed = self.log.failed.as_deref();
        failed.or(self.record.broken).map(Over::failed)
    }

    fn stopped(&self) -> bool {
        self.token.register(|| {}).is_err()
    }

    /// Whether the agent could go on by itself with nobody to hold it back.
    fn alone(&self) -> bool {
        self.unasked && self.folder.abandoned()
    }

    /// Checks what has to be so before anything is started, starts the agent
    /// and sends it the message. Gives when it has to be ready.
    fn begin(&mut self) -> Result<Instant, Over> {
        self.unkept().map_or(Ok(()), Err)?;
        let access = match self.folder.mode() {
            Mode::Read => Access::Read,
            Mode::Review => Access::Review,
            Mode::Alone => Access::Alone,
        };
        let Some(known) = self.known else {
            return Err(match access {
                Access::Read => Over::new(Cause::CannotReadOnly),
                _ => Over::failed("This version of Axio cannot run this agent."),
            });
        };
        if !known.accesses().contains(&access) {
            return Err(Over::new(Cause::CannotReadOnly));
        }
        self.unasked = known.acts_unasked(access);
        if self.alone() {
            return Err(Over::new(Cause::Unattended));
        }
        // Even one that is told to only read can change files, as nothing
        // of Axio's holds it back.
        match folders::lock(&self.data, &self.project, true) {
            Ok(Some(lock)) => lock.keep(),
            Ok(None) => return Err(Over::new(Cause::FolderBusy)),
            Err(error) => {
                return Err(Over::failed(format!(
                    "Could not lock the project folder: {error}."
                )));
            }
        }
        let folder = self.project.to_str();
        let folder = folder.ok_or_else(|| Over::failed("The folder's name is not text."))?;
        let setup = Setup {
            // The driver compares it with what the agent names.
            folder: without_prefix(folder),
            resume: self.log.resume(),
            fresh: uuid(),
            model: self.agent.model.clone(),
            effort: self.agent.effort.clone(),
            access,
        };
        let launch = known
            .launch(&setup)
            .map_err(|unfit| Over::failed(format!("This {} cannot be passed on.", unfit.0)))?;
        let program = program::find(launch.program, Some(&self.project))
            .ok_or_else(|| Over::new(Cause::NotInstalled))?;
        if program != self.agent.program {
            return Err(Over::new(Cause::ProgramChanged));
        }

        let name = self.agent.name.clone();
        self.tell(&record::starting(&name));
        self.unkept().map_or(Ok(()), Err)?;
        let ready_by = Instant::now() + program::start_limit();
        let runtime = Runtime::start(Config::default())
            .map_err(|_| Over::failed("Could not start the I/O thread."))?;
        let runtime = Arc::new(runtime);
        // The start has no limit of its own, so this thread only waits for
        // it. An agent that starts too late ends as soon as it has.
        let (tell, started) = mpsc::channel();
        let spec = program::spec(&program, &launch, &self.project).grace(GRACE);
        self.starting = true;
        self.runtime = Some(runtime.clone());
        let starter = runtime.clone();
        thread::spawn(move || {
            let _ = tell.send(starter.start_dialogue(spec));
        });
        let (tell, version) = mpsc::channel();
        let quit = Cancel::new();
        let (command, project, stop) =
            (known.version_command(), self.project.clone(), quit.clone());
        thread::spawn(move || {
            let (printed, left) = program::ask(&runtime, &program, &command, &project, &stop);
            let version = printed.and_then(|(_, text)| axio_agents::version(&text));
            let _ = tell.send((version, left));
        });
        self.checking = true;
        let started = self.wait_for(&started, ready_by).and_then(|started| {
            self.dialogue = Some(started.map_err(|error| Over {
                cause: Cause::Crashed,
                said: Some(format!("{name} could not be started: {error}.")),
            })?);
            self.strays = self.dialogue.as_ref().and_then(Strays::of);
            let (version, left) = self.wait_for(&version, ready_by)?;
            self.checking = left != process::Cleanup::Done;
            Ok(version)
        });
        quit.cancel();
        let version = started?.and_then(|it| self.filter.name(&it));
        if let Some(old) = version.as_deref().filter(|it| known.is_too_old(it)) {
            let lowest = known.lowest_version();
            return Err(Over {
                cause: Cause::TooOld,
                said: Some(format!(
                    "This is version {old}. Axio needs {lowest} or later."
                )),
            });
        }
        self.version = version;

        let prompt = Prompt {
            id: uuid(),
            text: self.folder.prompt().to_owned(),
            pictures: self.pictures(),
            model: setup.model.clone(),
            effort: setup.effort.clone(),
            access,
            earlier: self.log.earlier(),
        };
        // The agent is up by now, but it need not begin.
        if self.folder.stopping() {
            return Err(Over::new(Cause::Interrupted));
        }
        let mut driver = known.driver(setup);
        let mut out = Output::default();
        driver.start(&mut out);
        self.driver = Some(driver);
        self.take(out);
        self.send(prompt);
        Ok(ready_by)
    }

    fn pictures(&self) -> Vec<Picture> {
        let shown = self.folder.pictures().iter();
        shown
            .filter_map(|picture| {
                Some(Picture {
                    media: picture.format.media_type().into(),
                    base64: pictures::encoded(picture)?,
                })
            })
            .collect()
    }

    /// Waits for another thread, unless the turn is stopped or it takes too
    /// long.
    fn wait_for<T>(&self, from: &mpsc::Receiver<T>, until: Instant) -> Result<T, Over> {
        loop {
            match from.recv_timeout(TICK) {
                Ok(found) => return Ok(found),
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(Over::new(Cause::Crashed));
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            if self.stopped() {
                return Err(Over::new(Cause::Interrupted));
            }
            if self.alone() {
                return Err(Over::new(Cause::Unattended));
            }
            if Instant::now() > until {
                return Err(Over::new(Cause::StartTimeout));
            }
        }
    }

    /// Hands over the message. The log says so first, so that after a crash
    /// nobody takes it for one that was never sent.
    fn send(&mut self, prompt: Prompt) {
        if self.broken.is_some() || self.unkept().is_some() {
            return;
        }
        let folder = self.folder.clone();
        self.log.prompt(folder.prompt(), folder.pictures());
        self.log.delivery(folder.message(), Delivery::Sending);
        self.log.commit();
        if self.log.failed.is_some() {
            return;
        }
        self.sent.push(Sent {
            id: prompt.id.clone(),
            parcel: Parcel::Message(folder.message().to_owned()),
            message: folder.message().to_owned(),
        });
        self.running = true;
        self.command(Command::Send(prompt));
    }

    /// Follows the agent until its part is over.
    fn work(&mut self, ready_by: Instant) -> Over {
        loop {
            // Right before anything goes out, so that none of it is for an
            // agent that is gone or for a turn that is over.
            if let Some(over) = self.over(ready_by) {
                return over;
            }
            let mut stop = false;
            if self.looked.elapsed() >= POLL {
                self.looked = Instant::now();
                if self.stopping.is_none() {
                    self.unattended = self.alone();
                    if !self.unattended {
                        self.look();
                        self.steer();
                    }
                    // The thread that waits for a stop can be late.
                    stop = self.folder.stopping();
                }
                // It can still start something after it was asked to stop.
                self.follow();
            }
            self.listen(TICK);
            if self.stopping.is_none() && (self.unattended || stop || self.stopped()) {
                self.stopping = Some(Instant::now());
                self.follow();
                self.command(Command::Interrupt);
            }
        }
    }

    /// Finds what the agent started, as long as it can be found.
    fn follow(&mut self) {
        if let Some(strays) = &mut self.strays {
            strays.look();
        }
    }

    /// How it ended, once it has. What the agent said about it counts more
    /// than that it was asked to stop, since it may have been done by then.
    fn over(&mut self, ready_by: Instant) -> Option<Over> {
        if let Some(over) = self.broken.take() {
            return Some(over);
        }
        if let Some(over) = self.unkept() {
            return Some(over);
        }
        let waits = !self.work.is_empty() && self.stopping.is_none() && !self.gone;
        let done = !self.running && !waits;
        if done && let Some(ended) = self.ended.take() {
            return Some(ended);
        }
        if self.gone {
            return Some(Over::new(Cause::Crashed));
        }
        if self.stopping.is_some_and(|at| at.elapsed() >= INTERRUPT) {
            return Some(Over::new(Cause::Interrupted));
        }
        // One that took the message is at work, whether or not it has
        // answered the greeting.
        if !self.ready && !self.settled && Instant::now() > ready_by {
            return Some(Over::new(Cause::StartTimeout));
        }
        let deaf = self.dialogue.as_ref().is_some_and(Dialogue::input_failed);
        if deaf && self.running {
            let since = *self.deaf.get_or_insert_with(Instant::now);
            if since.elapsed() >= DEAF {
                return Some(Over::new(Cause::Crashed));
            }
        }
        None
    }

    /// Takes in what the agent says, waiting for it for at most `limit`.
    fn listen(&mut self, limit: Duration) {
        let Some(dialogue) = self.dialogue.as_ref().filter(|_| !self.gone) else {
            return thread::sleep(limit);
        };
        match dialogue.read(limit) {
            Said::Bytes(bytes) => {
                for line in self.lines.push(&bytes) {
                    self.heard(&line);
                }
            }
            Said::Nothing => {}
            Said::Over | Said::Lost => {
                // Its last words on standard error often come with its end.
                dialogue.wait(Duration::from_millis(500));
                let errors = String::from_utf8_lossy(&dialogue.errors()).into_owned();
                if let Some(line) = self.lines.finish() {
                    self.heard(&line);
                }
                self.gone = true;
                self.drive(|driver, out| driver.closed(&errors, out));
            }
        }
    }

    fn heard(&mut self, line: &Line) {
        self.drive(|driver, out| driver.line(line, out));
    }

    pub(super) fn command(&mut self, command: Command) {
        self.drive(|driver, out| driver.command(command, out));
    }

    fn drive(&mut self, act: impl FnOnce(&mut dyn Driver, &mut Output)) {
        let mut out = Output::default();
        if let Some(driver) = &mut self.driver {
            act(driver.as_mut(), &mut out);
        }
        self.take(out);
    }

    /// Does what the driver wants: first what is to be kept and told, then
    /// what goes to the agent, once the log is on disk. Without a record it
    /// is only asked to end.
    fn take(&mut self, out: Output) {
        for event in out.events {
            self.event(event);
        }
        if !out.messages.is_empty() {
            self.log.commit();
        }
        if self.log.failed.is_some() || self.record.broken.is_some() && !self.ending {
            return;
        }
        for message in &out.messages {
            self.write(message);
        }
        if out.close
            && let Some(dialogue) = &self.dialogue
        {
            // An agent that is gone has no input to close.
            let _ = dialogue.write(&[], true);
        }
    }

    fn write(&mut self, message: &Value) {
        let Some(dialogue) = self.dialogue.as_ref().filter(|_| self.broken.is_none()) else {
            return;
        };
        let line = format!("{message}\n");
        // Whether it ended shows in its output.
        if dialogue.write(line.as_bytes(), false) == Err(InputError::Full) {
            self.broken = Some(Over::new(Cause::TooLarge));
        }
    }

    /// What came of something that was sent.
    pub(super) fn delivered(&mut self, id: &str, state: axio_agents::Delivery) {
        let Some(at) = self.sent.iter().position(|sent| sent.id == id) else {
            return;
        };
        let sent = self.sent.remove(at);
        self.settled |= sent.is_prompt();
        let state = match state {
            axio_agents::Delivery::Accepted => {
                self.log.delivery(&sent.message, Delivery::Arrived);
                status::ARRIVED
            }
            axio_agents::Delivery::Refused => {
                self.log.delivery(&sent.message, Delivery::NotArrived);
                status::NOT_ARRIVED
            }
            axio_agents::Delivery::Unknown => status::UNKNOWN,
        };
        self.tell(&record::delivery(&sent.parcel, state));
    }

    /// Asks what the agent wants to know and passes on what was answered.
    fn look(&mut self) {
        let mut events = Vec::new();
        let answered = self.asked.look(&self.folder, &mut events);
        for event in &events {
            self.tell(event);
        }
        if self.record.broken.is_some() {
            return;
        }
        match answered {
            Ok(None) => {}
            Ok(Some((question, decision))) => self.decided(question, decision),
            Err(why) => self.broken = Some(Over::failed(why)),
        }
    }

    /// Passes on what the user said since. It waits until the agent has the
    /// message that it adds to, and does not arrive once that turn is over.
    /// One goes out at a time, so that the end of the turn or a stop is
    /// noticed before the next.
    fn steer(&mut self) {
        while (self.settled || !self.running) && self.broken.is_none() && self.unkept().is_none() {
            let number = self.steer;
            let steer = self.folder.steer(number);
            // After it was read, so that none goes ahead of a stop that was
            // there first. The end of the turn tells what stayed here.
            if self.folder.stopping() {
                return;
            }
            let steer = match steer {
                Ok(None) => return,
                Ok(Some(steer)) => steer,
                Err(error) if error.kind() != io::ErrorKind::InvalidInput => return,
                Err(_) => {
                    self.steer += 1;
                    self.notice("Axio could not read a message to the agent.");
                    self.unsent(number);
                    continue;
                }
            };
            self.steer += 1;
            if !self.running {
                self.unsent(number);
                continue;
            }
            let id = uuid();
            let mut out = Output::default();
            if let Some(driver) = &mut self.driver {
                let command = Command::Steer {
                    id: id.clone(),
                    text: steer.text.clone(),
                    pictures: Vec::new(),
                };
                driver.command(command, &mut out);
            }
            if out.messages.is_empty() {
                // It was turned down before it left.
                self.unsent(number);
                continue;
            }
            // Before it goes out, as the prompt.
            self.log.item(&axio_core::Item::Steer { text: steer.text });
            self.log.delivery(&steer.message, Delivery::Sending);
            self.log.commit();
            if self.log.failed.is_some() {
                return self.unsent(number);
            }
            self.sent.push(Sent {
                id,
                parcel: Parcel::Steer(number),
                message: steer.message,
            });
            return self.take(out);
        }
    }

    fn unsent(&mut self, steer: u64) {
        self.tell(&record::delivery(
            &Parcel::Steer(steer),
            status::NOT_ARRIVED,
        ));
    }

    /// Ends the turn: tells what came of everything, ends the agent, and
    /// writes the log and the result.
    fn finish(mut self, over: Over, watch: Watch) -> u8 {
        self.stopping = self.stopping.or(self.stopped().then(Instant::now));
        self.ending = true;
        // Once it leaves, what it started has lost its parent.
        self.follow();
        if !self.gone {
            // The driver knows what never left it, and says so here.
            self.command(Command::End);
        }
        self.settle(matches!(over.cause, Cause::Interrupted | Cause::Unattended));
        for sent in std::mem::take(&mut self.sent) {
            self.tell(&record::delivery(&sent.parcel, status::UNKNOWN));
            self.settled |= sent.is_prompt();
        }
        if !self.settled {
            let parcel = Parcel::Message(self.folder.message().to_owned());
            self.tell(&record::delivery(&parcel, status::NOT_ARRIVED));
        }
        // What cannot be looked for at all is named by nobody.
        while match self.folder.steer(self.steer) {
            Ok(steer) => steer.is_some(),
            Err(error) => error.kind() == io::ErrorKind::InvalidInput,
        } {
            self.unsent(self.steer);
            self.steer += 1;
        }
        self.log.commit();
        self.tell(&record::ended(over.cause));
        let patience = match over.cause {
            // There is nothing to wait for from one that never answered or
            // cannot be understood.
            Cause::StartTimeout | Cause::Protocol => GRACE,
            _ if self.gone => GRACE,
            _ => LEAVE,
        };
        let cleanup = self.close(patience, watch);
        if let Some(dialogue) = &self.dialogue {
            let errors = dialogue.errors();
            let cut = errors.len() == ERRORS_KEPT;
            let errors = self.filter.errors(&errors, cut);
            // Nobody misses them as much as the result.
            let _ = io::stderr().write_all(errors.as_bytes());
        }
        self.log.end(over.cause, cleanup);

        // A turn that Axio could not keep went wrong, however it ended.
        let lost = self.log.failed.clone();
        let lost = lost.filter(|_| over.cause == Cause::Completed);
        let cause = if lost.is_some() {
            Cause::Failed
        } else {
            over.cause
        };
        let error = lost.or_else(|| self.error(&over, cleanup));
        let next = self.known.and_then(|known| known.next_step(cause));
        self.record.last(record::result(&record::Result {
            turn: over.cause,
            cause,
            error: error.as_deref(),
            next: next.as_deref(),
            text: self.items.last(),
            session: self.log.id(),
            cleanup: match cleanup {
                Cleanup::Complete => status::COMPLETE,
                Cleanup::Incomplete => status::INCOMPLETE,
                Cleanup::Unknown => status::UNKNOWN,
            },
        }));
        if self.record.lost {
            return crate::report(1, "Axio could not write the turn's record.");
        }
        record::outcome(cause).2
    }

    /// Lets the agent leave for as long as `patience`, and ends it and what
    /// it left running if it does not. What had to be ended is told by its
    /// name.
    fn close(&mut self, patience: Duration, watch: Watch) -> Cleanup {
        if self.dialogue.is_none() {
            // One that was still being started ends with this process.
            if self.starting {
                return Cleanup::Unknown;
            }
            watch.finishing();
            return Cleanup::Complete;
        }
        // Its driver does this, but there may be none yet, and once the log
        // cannot be written nothing of the driver's goes out.
        if (self.driver.is_none() || self.log.failed.is_some())
            && let Some(dialogue) = &self.dialogue
        {
            let _ = dialogue.write(&[], true);
        }
        let left: Vec<String> = self.work.iter().map(|(_, title)| title.clone()).collect();
        let start = Instant::now();
        let ended = |turn: &Turn| turn.dialogue.as_ref().is_some_and(|it| it.exit().is_some());
        while !ended(self) {
            let late = match self.stopping {
                Some(at) => at.elapsed() >= INTERRUPT,
                None => start.elapsed() >= patience,
            };
            if late {
                break;
            }
            self.follow();
            self.listen(TICK);
            self.stopping = self.stopping.or(self.stopped().then(Instant::now));
        }
        let Some(dialogue) = &self.dialogue else {
            return Cleanup::Unknown;
        };
        let forced = dialogue.exit().is_none();
        if forced {
            dialogue.stop();
            if let Some(strays) = &mut self.strays {
                strays.stop();
            }
        }
        watch.finishing();
        if forced {
            let asked = Instant::now();
            let limit = match self.stopping {
                Some(at) => STOPPED.saturating_sub(at.elapsed()),
                None => LEAVE,
            };
            while asked.elapsed() < limit && !dialogue.wait(TICK) {
                if let Some(strays) = &mut self.strays {
                    strays.look();
                }
            }
        }
        let (mut strayed, mut gone, mut killed) = (false, true, false);
        if let Some(strays) = &mut self.strays {
            // What the agent has told to end may need a moment for it.
            strayed = !strays.wait(if forced { Duration::ZERO } else { GRACE / 2 });
            gone = !strayed || strays.end(GRACE);
            killed = strays.killed();
        }
        let cleanup = match dialogue.exit() {
            Some(Ok(exit)) => match exit.cleanup {
                process::Cleanup::Done if !gone => Cleanup::Incomplete,
                process::Cleanup::Done if self.checking => Cleanup::Unknown,
                process::Cleanup::Done => Cleanup::Complete,
                process::Cleanup::Missed(_) => Cleanup::Incomplete,
                process::Cleanup::Pending => Cleanup::Unknown,
            },
            _ => Cleanup::Unknown,
        };
        let how = match dialogue.killed() || killed {
            true => "ended by force",
            false => "ended",
        };
        let name = &self.agent.name;
        let left_behind = strayed || dialogue.left_behind();
        let notice = if (forced || left_behind) && !left.is_empty() {
            Some(format!("Still running, and {how}: {}.", left.join(", ")))
        } else if left_behind {
            Some(format!("{name} left something running, which was {how}."))
        } else if forced {
            Some(format!("{name} did not leave by itself and was {how}."))
        } else {
            None
        };
        if let Some(notice) = notice {
            self.notice(&notice);
        }
        cleanup
    }

    fn error(&self, over: &Over, cleanup: Cleanup) -> Option<String> {
        let name = &self.agent.name;
        let text = match over.cause {
            Cause::Completed | Cause::Interrupted => return None,
            Cause::NotInstalled => format!("Axio did not find {name} on this computer."),
            Cause::TooOld => format!("This version of {name} is too old."),
            Cause::NotSignedIn => format!("{name} is not signed in."),
            Cause::StartTimeout => format!("{name} did not answer in time after it was started."),
            Cause::Silent => format!("{name} said nothing for too long."),
            Cause::Crashed => format!("{name} ended in the middle of the turn."),
            Cause::Protocol => format!("Axio could not understand {name}."),
            Cause::Limit => format!("{name} has reached a usage limit."),
            Cause::ConversationLost => format!("{name} no longer has this conversation."),
            Cause::CannotReadOnly => format!("{name} cannot be kept from changing files."),
            Cause::FolderBusy => return Some(BUSY.into()),
            Cause::TooLarge => format!("The message is too large for {name}."),
            Cause::ProgramChanged => {
                format!("The program that runs as {name} is not the one you allowed.")
            }
            Cause::Unattended if !self.starting => {
                return Some(
                    "Axio closed before this began, so the agent didn't start. Nothing was \
                     changed."
                        .into(),
                );
            }
            Cause::Unattended if cleanup == Cleanup::Complete => {
                return Some(format!(
                    "{UNATTENDED} it stopped the agent and everything it saw it start. What it \
                     changed stays."
                ));
            }
            Cause::Unattended => {
                return Some(format!(
                    "{UNATTENDED} the turn was told to stop. Axio cannot tell whether all of it \
                     has ended. What it changed stays."
                ));
            }
            Cause::Failed => String::new(),
        };
        let said = over.said.as_deref().unwrap_or_default().trim();
        if over.cause == Cause::Crashed && !said.is_empty() {
            // It never ran.
            return Some(said.into());
        }
        Some(match (text.is_empty(), said.is_empty()) {
            (true, true) => format!("{name} gave up without a reason."),
            (true, false) => said.into(),
            (false, true) => text,
            (false, false) => format!("{text} {said}"),
        })
    }
}

/// An id that was never used before.
fn uuid() -> String {
    use std::hash::{BuildHasher, RandomState};
    // Each state has keys of its own, which the system made at random.
    let part = |at: u8| RandomState::new().hash_one((at, std::process::id(), Instant::now()));
    let (a, b) = (part(0), part(1));
    format!(
        "{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}",
        a >> 32,
        a >> 16 & 0xffff,
        a & 0xfff,
        b >> 48 & 0x3fff | 0x8000,
        b & 0xffff_ffff_ffff
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_stopped_turn_can_finish_writing_its_result() {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        child.args([
            "--exact",
            "agent::turn::tests::a_stopped_turn_can_finish_writing_its_result",
        ]);
        slow_result(child, false);
    }

    #[test]
    fn a_stopped_turn_can_finish_after_ending_a_running_agent() {
        if std::env::var_os("AXIO_TEST_WAIT_FOR_STOP").is_some() {
            // The agent stays alive even after its input closes.
            fs::write("ready", "").unwrap();
            thread::sleep(Duration::from_secs(20));
            return;
        }
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        child.args([
            "--exact",
            "agent::turn::tests::a_stopped_turn_can_finish_after_ending_a_running_agent",
        ]);
        slow_result(child, true);
    }

    fn start_agent(task: &mut Turn, data: &Path) {
        let runtime = Runtime::start(Config::default()).unwrap();
        let spec = process::Spec::new(std::env::current_exe().unwrap(), data)
            .arg("--exact")
            .arg("agent::turn::tests::a_stopped_turn_can_finish_after_ending_a_running_agent")
            .env("AXIO_TEST_WAIT_FOR_STOP", "1")
            .grace(GRACE);
        let dialogue = runtime.start_dialogue(spec).unwrap();
        let started = Instant::now();
        while !data.join("ready").exists() {
            assert!(started.elapsed() < Duration::from_secs(10) && dialogue.exit().is_none());
            thread::sleep(TICK);
        }
        task.runtime = Some(Arc::new(runtime));
        task.starting = true;
        task.strays = Strays::of(&dialogue);
        task.dialogue = Some(dialogue);
    }

    fn slow_result(mut child: std::process::Command, running: bool) {
        const CHILD: &str = "AXIO_TEST_SLOW_RESULT";
        if let Some(data) = std::env::var_os(CHILD) {
            struct Slow(fs::File);
            impl Write for Slow {
                fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                    if serde_json::from_slice::<Value>(bytes).unwrap()["type"] == "result" {
                        // Longer than the stop watchdog's 200 ms in unit tests.
                        thread::sleep(Duration::from_millis(400));
                    }
                    self.0.write_all(bytes)?;
                    Ok(bytes.len())
                }
                fn flush(&mut self) -> io::Result<()> {
                    self.0.flush()
                }
            }

            let data = Path::new(&data);
            let (folder, agent) = Folder::open_for_agent(data, "one").unwrap();
            let folder = Arc::new(folder);
            let log = Log::open(&folder, &agent, data).unwrap();
            let record = Record::new(Box::new(Slow(
                fs::File::create(data.join("record")).unwrap(),
            )));
            let (turn, cancel) = axio_core::turn();
            let token = turn.stop_token();
            let (seen, wait) = mpsc::channel();
            let _wake = token
                .register(move || {
                    let _ = seen.send(());
                })
                .unwrap();
            let mut task = Turn::new(folder.clone(), agent, data, data, token, log, record);
            if running {
                start_agent(&mut task, data);
            }
            let watch = crate::ask::desktop::watch(&folder, cancel).unwrap();
            // Start the slow write only after the watchdog has seen Stop.
            wait.recv_timeout(Duration::from_secs(10)).unwrap();
            // The agent has already had its two seconds to leave. The
            // watchdog in this test allows only 200 ms to begin cleanup.
            task.stopping = Some(Instant::now() - INTERRUPT);
            let code = task.finish(Over::new(Cause::Interrupted), watch);
            std::process::exit(code.into());
        }

        let data =
            std::env::temp_dir().join(format!("axio-result-{running}-{}", std::process::id()));
        let dir = data.join("runs/one");
        let mut folders = fs::DirBuilder::new();
        folders.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut folders, 0o700);
        folders.create(&dir).unwrap();
        let about = serde_json::json!({"format":2, "mode":"review", "prompt":"go",
            "message":uuid(), "agent":{"id":"codex", "kind":"codex", "name":"Example",
            "program":data.join("unused")}});
        fs::write(dir.join("about"), about.to_string()).unwrap();
        fs::write(dir.join("stop"), "").unwrap();
        let child = child.env(CHILD, &data).env("AXIO_DIR", &data).output();
        let record = fs::read_to_string(data.join("record"));
        fs::remove_dir_all(data).unwrap();
        let child = child.unwrap();
        assert_eq!(child.status.code(), Some(130), "{child:?}");
        let record = record.unwrap();
        let last: Value = serde_json::from_str(record.lines().last().unwrap()).unwrap();
        assert_eq!(last["type"], "result", "{record}");
        assert_eq!(last["outcome"], "interrupted");
        if running {
            assert!(
                record.contains("Example did not leave by itself"),
                "{record}"
            );
            assert_eq!(last["cleanup"], "complete");
        }
    }

    #[test]
    fn an_id_has_the_form_of_a_random_uuid_and_is_new_each_time() {
        let ids: std::collections::HashSet<String> = (0..1000).map(|_| super::uuid()).collect();
        assert_eq!(ids.len(), 1000);
        for id in ids {
            let parts: Vec<&str> = id.split('-').collect();
            let lengths: Vec<usize> = parts.iter().map(|part| part.len()).collect();
            assert_eq!(lengths, [8, 4, 4, 4, 12], "{id}");
            assert!(parts[2].starts_with('4') && parts[3].starts_with(['8', '9', 'a', 'b']));
        }
    }
}
