//! Prepare the folder before starting the engine, or follow an existing turn.
use super::*;

/// Run the same engine in the same folder that listed the agents.
pub fn other_command(exe: &Path, root: &Path) -> Command {
    let mut cmd = Command::new(exe);
    cmd.current_dir(root).arg("agent");
    if let Some(path) = crate::agents::search_path() {
        cmd.env("PATH", path);
    }
    cmd
}

pub fn command(exe: &Path, root: &Path, model: Option<&str>, mode: Mode) -> Command {
    let mut cmd = Command::new(exe);
    cmd.current_dir(root)
        .args(["--print", "--json", "--strict"]);
    match mode {
        Mode::ReadOnly => cmd.args([
            "--deny",
            tool::SHELL,
            "--deny",
            tool::WRITE_FILE,
            "--deny",
            tool::EDIT_FILE,
        ]),
        Mode::Review | Mode::Alone => &mut cmd,
    };
    if let Some(model) = model {
        cmd.args(["--model", model]);
    }
    cmd
}

// What a turn's record says, from a thread that ends once the flag is set.
type Reading = (Receiver<run::Output>, Arc<AtomicBool>);
type Reader = std::thread::JoinHandle<()>;

fn reading(run: &run::Run, sent: Option<SystemTime>) -> io::Result<(Reading, Reader)> {
    let (tx, events) = mpsc::sync_channel(64);
    let over = Arc::new(AtomicBool::new(false));
    let (dir, ended) = (run.dir().to_owned(), over.clone());
    let lock = run::Lock::of(&dir, sent);
    let reader = std::thread::Builder::new()
        .name("axio-stream".into())
        .spawn(move || run::follow(lock, &dir, ended, &tx))?;
    Ok(((events, over), reader))
}

impl Prepared {
    pub fn discard(self) {
        let Self { cmd, mut run, .. } = self;
        // Windows can keep a folder while a file in it is open, and the command
        // holds two.
        drop(cmd);
        run.remove();
    }
    /// For a message that is still somewhere else.
    pub fn discarded(failed: NotStarted) -> io::Error {
        failed.1.discard();
        failed.0
    }
}

impl Agent {
    #[cfg(any(test, feature = "window-trial"))]
    pub fn start(
        &mut self,
        cmd: Command,
        mode: Mode,
        used: String,
        message: impl Into<Message>,
    ) -> io::Result<()> {
        let turn = self.prepare(cmd, mode, used, message)?;
        self.launch(turn).map_err(Prepared::discarded)
    }

    /// Starts a turn of another agent, whose own turn `cmd` runs.
    #[cfg(all(test, unix))]
    pub fn start_other(
        &mut self,
        cmd: Command,
        mode: Mode,
        agent: run::Who,
        message: impl Into<Message>,
    ) -> io::Result<()> {
        let turn = self.prepare_other(cmd, mode, agent, message.into())?;
        self.launch(turn).map_err(Prepared::discarded)
    }

    pub fn prepare_other(
        &self,
        cmd: Command,
        mode: Mode,
        agent: run::Who,
        message: Message,
    ) -> io::Result<Prepared> {
        let used = match &agent.model {
            Some(model) => format!("{} · {model}", agent.name),
            None => agent.name.clone(),
        };
        self.prepare_for(Some(agent), cmd, mode, used, message)
    }

    /// Makes the folder of a turn, message included, and starts nothing.
    /// `used` names the model and level it is sent with.
    pub fn prepare(
        &self,
        cmd: Command,
        mode: Mode,
        used: String,
        message: impl Into<Message>,
    ) -> io::Result<Prepared> {
        self.prepare_for(None, cmd, mode, used, message.into())
    }

    fn prepare_for(
        &self,
        agent: Option<run::Who>,
        mut cmd: Command,
        mode: Mode,
        used: String,
        Message { text, pictures }: Message,
    ) -> io::Result<Prepared> {
        if self.running() || text.trim().is_empty() || text.len() > 65536 || text.contains('\0') {
            return Err(io::Error::other(
                "Use a non-empty prompt up to 64 KiB and wait for the current turn.",
            ));
        }
        let about = run::About {
            mode,
            prompt: text,
            shown: pictures.iter().map(|p| (p.width, p.height)).collect(),
            project: cmd
                .get_current_dir()
                .map(Path::to_owned)
                .unwrap_or_default(),
            session: self.session.clone(),
            used,
            started: SystemTime::now(),
            web_search: self.web && mode != Mode::Alone && agent.is_none(),
            agent,
            known: true,
        };
        let (run, record, errors) = run::Run::create(&run::data(&cmd)?, &about, &pictures)?;
        cmd.args(["--desktop-run", run.id()]);
        // The folder of another agent's turn names the chat.
        if let Some(id) = self.session.as_ref().filter(|_| about.agent.is_none()) {
            cmd.args(["--session", id]);
        }
        crate::work::default_interrupt(&mut cmd);
        crate::work::own_session(&mut cmd);
        cmd.stdin(Stdio::null()).stdout(record).stderr(errors);
        Ok(Prepared {
            cmd,
            run,
            about,
            pictures,
        })
    }

    /// Starts the engine. If that fails, nothing was sent, and the turn comes
    /// back with its folder, which still has the message.
    pub fn launch(&mut self, mut turn: Prepared) -> Result<(), NotStarted> {
        // An engine that has started may have sent the message. So all else
        // that can fail comes before it.
        let (reading, reader) = match reading(&turn.run, None) {
            Ok(both) => both,
            Err(e) => return Err(Box::new((e, turn))),
        };
        match turn.cmd.spawn() {
            Ok(child) => {
                self.follow(turn.run, Some(child), turn.about, Some(0), reading);
                if let Some(answer) = self.history.last_mut() {
                    answer.pictures = turn.pictures;
                    if self.choice.model.is_none() {
                        self.default = answer.model().map(str::to_owned);
                    }
                }
                Ok(())
            }
            Err(e) => {
                // It looks at the flag at least every 50 ms, and holds a file of
                // the folder until then.
                reading.1.store(true, Ordering::Release);
                let _ = reader.join();
                Err(Box::new((e, turn)))
            }
        }
    }

    /// Follows a turn that this app did not start, from its first event.
    /// Returns the turn's project and whether its chat has earlier messages.
    pub fn attach(&mut self, dir: &Path) -> io::Result<(PathBuf, bool)> {
        if self.running() {
            return Err(io::Error::other("Wait for the current turn."));
        }
        let (run, about, kept) = run::Run::attach(dir)?;
        if self.session.is_some() && self.session != about.session {
            return Err(io::Error::other("This turn belongs to another chat."));
        }
        if let Some(who) = &about.agent {
            let identity = serde_json::json!({"id":who.id, "name":who.name});
            self.choice.agent = Some(
                crate::agents::Other::read(&identity)
                    .ok_or_else(|| io::Error::other("The turn names an unknown agent."))?,
            );
        }
        let continues = about.session.is_some();
        if self.session.is_none() {
            self.session = about.session.clone().or_else(|| run.session());
        }
        let project = about.project.clone();
        // Before anything is read. The engine first, as it ends after its
        // last line.
        let ended = run::Lock::of(dir, Some(about.started)).state() == run::State::Ended;
        let record = run.recorded().unwrap_or_default();
        let reading = if about.known {
            reading(&run, Some(about.started))?.0
        } else {
            (mpsc::sync_channel(0).1, Arc::default())
        };
        self.follow(run, None, about, kept, reading);
        self.stood = Stood {
            record,
            ended,
            ..Default::default()
        };
        Ok((project, continues))
    }

    /// Takes over what `other` shows and follows. Both belong to one chat.
    pub fn adopt(&mut self, other: Self) {
        self.forget_turn_files();
        self.history.extend(other.history);
        if self.session.is_none() {
            self.session = other.session;
        }
        self.latest_id = other.latest_id;
        self.elapsed_seconds = other.elapsed_seconds;
        self.last_update = other.last_update;
        self.flight = other.flight;
        self.stood = other.stood;
    }

    fn follow(
        &mut self,
        run: run::Run,
        child: Option<Child>,
        about: run::About,
        kept: Option<u64>,
        (events, over): Reading,
    ) {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let age = about.started.elapsed().unwrap_or_default();
        let sent = child.is_none().then_some(about.started);
        // If nobody can tell, there is always more to read.
        let written = run.recorded().unwrap_or(u64::MAX);
        let folder = run.id().to_owned();
        let flight = Flight {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            started: Instant::now().checked_sub(age).unwrap_or_else(Instant::now),
            lock: run::Lock::of(run.dir(), sent),
            run,
            child,
            over,
            events,
            mode: about.mode,
            web: about.web_search,
            sent,
            kept,
            read: 0,
            written,
            goes_on: None,
            stopped: None,
            told: false,
            unclosed: false,
            unheard: None,
            grace: if about.agent.is_some() {
                OTHER_GRACE
            } else {
                STOP_GRACE
            },
            unsure: None,
            error: (!about.known).then_some(UNREADABLE),
            hint: None,
            diagnostic: String::new(),
            left: false,
        };
        self.forget_turn_files();
        let mut known = Default::default();
        if let Some(answer) = self.history.last_mut() {
            answer.pictures = Vec::new();
            known = answer.hand_on();
        }
        self.undelivered = false;
        self.latest_id = flight.id;
        self.elapsed_seconds = 0;
        self.last_update = 0;
        self.flight = Some(flight);
        self.stood = Stood::default();
        self.history.push(Answer {
            id: self.latest_id,
            run: folder,
            prompt: about.prompt,
            shown: about.shown,
            used: about.used,
            status: if about.known { "Starting" } else { UNREADABLE },
            root: about.project,
            read_only: about.mode == Mode::ReadOnly,
            other: about.agent.map(|agent| Other::new(&agent)),
            known,
            ..Default::default()
        });
        if self.history.len() > HISTORY_LIMIT {
            self.history.remove(0);
        }
    }
}

#[cfg(test)]
mod tests;
