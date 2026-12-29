pub mod queue;
mod terminals;
use super::*;
use crate::{
    pictures::Message,
    project::{Buffer, Chat},
    terminal::Terminal,
};
use std::{collections::BTreeMap, time::Duration};
pub(super) use terminals::terminal_label;

// Runs `start` while this process ignores SIGINT, as it does when a script
// starts the app as a background job. Tests that change it take turns.
#[cfg(all(unix, test))]
pub fn ignoring_interrupts<T>(start: impl FnOnce() -> T) -> T {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let previous = unsafe { libc::signal(libc::SIGINT, libc::SIG_IGN) };
    let result = start();
    unsafe { libc::signal(libc::SIGINT, previous) };
    result
}

#[derive(Clone, PartialEq)]
pub struct OutputTarget {
    project: usize,
    chat: usize,
    terminal: Option<u64>,
    snapshot: Option<gpui::FocusHandle>,
}

pub struct Work {
    pub chats: Vec<Chat>,
    pub terminals: terminals::Terminals,
    pub panel: bool,
    pub expanded: bool,
}
impl Default for Work {
    fn default() -> Self {
        Self {
            chats: vec![Chat::default()],
            terminals: Default::default(),
            panel: false,
            expanded: false,
        }
    }
}
pub(super) fn pending_edit(root: &Path, buffers: &BTreeMap<String, Buffer>, target: &Path) -> bool {
    let resolved = std::cell::OnceCell::new();
    buffers.iter().any(|(name, buffer)| {
        if !buffer.dirty() && buffer.conflict.is_none() {
            return false;
        }
        let path = root.join(name);
        path == target
            || resolved
                .get_or_init(|| target.canonicalize().ok())
                .as_ref()
                .is_some_and(|file| path.canonicalize().is_ok_and(|actual| &actual == file))
    })
}

impl Project {
    pub fn has_pending_edit(&self, target: &Path) -> bool {
        pending_edit(&self.root, &self.buffers, target)
    }

    // A review may modify this working tree. Keep it exclusive until its
    // child has exited, including the interval after Stop closes the pipe.
    pub fn allows_turn(&self, mode: agent::Mode) -> bool {
        self.allows_turn_in(self.selected, mode)
    }

    fn allows_turn_in(&self, chat: usize, mode: agent::Mode) -> bool {
        let chat = &self.work.chats[chat];
        let selected = &chat.agent;
        if self.git_writing
            || self.root.as_os_str().is_empty()
            || selected.running()
            || chat.archived
        {
            return false;
        }
        let mut running = self
            .work
            .chats
            .iter()
            .map(|c| &c.agent)
            .filter(|a| a.running());
        let Some(other) = running.next() else {
            return true;
        };
        mode == agent::Mode::ReadOnly
            && running.next().is_none()
            && !other.reviewing()
            && other.target().is_some()
            && (selected.session.is_none() || selected.session != other.session)
    }

    pub fn visible_turn(&self) -> Option<u64> {
        if self.chat().agent.running() {
            return self.chat().agent.target();
        }
        let mut active = self.work.chats.iter().filter(|c| c.agent.running());
        let target = active.next()?.agent.target();
        if active.next().is_some() {
            None
        } else {
            target
        }
    }
}

impl Chat {
    pub fn failed(&self) -> bool {
        !self.agent.running()
            && self
                .agent
                .history
                .last()
                .is_some_and(|answer| matches!(answer.label(), "Errors" | "Failed" | "Blocked"))
    }

    /// Archived chats wait for nothing, as in the sidebar's Activity counts.
    pub fn waiting(&self) -> attention::Waiting {
        if self.archived {
            return attention::Waiting::default();
        }
        attention::Waiting {
            review: self
                .agent
                .pending_review()
                .map(|(run, review)| (run, review.request)),
            unread: self.unread,
        }
    }
}

impl Work {
    pub fn active_count(&self) -> usize {
        self.chats.iter().filter(|c| c.agent.running()).count()
    }
    pub fn running(&self) -> bool {
        self.chats.iter().any(|c| c.agent.running())
    }
    pub fn busy(&self) -> bool {
        self.running() || self.terminals.running()
    }
}

/// Something that happened in a project after its Changes snapshot.
pub enum Activity<'a> {
    Saved,
    Wrote,
    Typed(&'a [u8]),
    TurnEnded,
}

/// Whether the activity could have changed files, so the snapshot is out of date.
pub fn outdates(activity: Activity) -> bool {
    match activity {
        Activity::Saved | Activity::Wrote | Activity::TurnEnded => true,
        // Return submits a line to the shell or the program reading it.
        Activity::Typed(keys) => keys.iter().any(|&b| b == b'\r' || b == b'\n'),
    }
}

/// Typed at the shell prompt for the user to read and run. It ends without
/// Return, so nothing runs until they press it. Startup files can put another
/// `axio` first on PATH or behind an alias, so this names the bundled one. The
/// terminal does not inherit a data folder that was chosen for the app.
#[cfg(unix)]
pub fn doctor(engine: &Path, data: Option<&Path>) -> Option<Vec<u8>> {
    let word = |path: &Path| {
        let path = path.to_str().filter(|p| !p.chars().any(char::is_control))?;
        let plain = |c: char| c.is_ascii_alphanumeric() || "/._-".contains(c);
        Some(if path.chars().all(plain) {
            path.to_owned()
        } else {
            format!("'{}'", path.replace('\'', r"'\''"))
        })
    };
    let engine = word(engine)?;
    Some(match data {
        Some(data) => format!("AXIO_DIR={} {engine} doctor", word(data)?).into_bytes(),
        None => format!("{engine} doctor").into_bytes(),
    })
}

/// The data folder chosen for this app instead of the usual one.
#[cfg(unix)]
pub fn own_data() -> Option<PathBuf> {
    let data = std::env::var_os("AXIO_DIR").filter(|data| !data.is_empty());
    data.map(PathBuf::from)
}

/// Gives a child the default SIGINT. An ignored signal stays ignored across
/// exec, and a script's background job starts the app that way. The engine
/// would then go on ignoring it, and Stop could not end a turn cleanly.
#[cfg(unix)]
pub fn default_interrupt(cmd: &mut std::process::Command) {
    use std::os::unix::process::CommandExt;
    // SAFETY: signal is async-signal-safe, as code between fork and exec must be.
    unsafe {
        cmd.pre_exec(|| {
            if libc::signal(libc::SIGINT, libc::SIG_DFL) == libc::SIG_ERR {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

/// Gives the engine a session of its own, so closing the app, or the terminal
/// that started it, does not end the turn.
#[cfg(unix)]
pub fn own_session(cmd: &mut std::process::Command) {
    use std::os::unix::process::CommandExt;
    // SAFETY: setsid is async-signal-safe.
    unsafe {
        cmd.pre_exec(|| match libc::setsid() {
            -1 => Err(std::io::Error::last_os_error()),
            _ => Ok(()),
        });
    }
}

/// A Windows process already outlives the one that started it, but it also
/// gets every handle that is marked for children. Unmark the app's own output,
/// or whoever reads it would wait until the turn ends.
#[cfg(windows)]
pub fn own_session(_cmd: &mut std::process::Command) {
    use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};
    use windows_sys::Win32::System::Console::{
        GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
    };
    for stream in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // SAFETY: this changes a flag of the app's own handle and is refused
        // if the app has no such stream.
        unsafe { SetHandleInformation(GetStdHandle(stream), HANDLE_FLAG_INHERIT, 0) };
    }
}

#[cfg(windows)]
pub fn default_interrupt(cmd: &mut std::process::Command) {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
}
pub fn scripted() -> bool {
    std::env::var_os("AXIO_DEV_SCRIPT").is_some_and(|p| !p.is_empty())
}

pub fn executable() -> std::io::Result<PathBuf> {
    let path = std::env::current_exe()?;
    #[cfg(not(target_os = "macos"))]
    {
        Ok(path.with_file_name(if cfg!(windows) { "axio.exe" } else { "axio" }))
    }
    #[cfg(target_os = "macos")]
    {
        let contents = path
            .parent()
            .and_then(Path::parent)
            .ok_or_else(|| std::io::Error::other("Missing application bundle"))?;
        Ok(contents.join("Helpers/axio"))
    }
}

/// `text` with each `axio auth` as a command to paste. An `axio` that a shell
/// finds by name may be missing or keep its keys in another folder.
pub fn runnable(text: &str) -> String {
    executable().map_or_else(|_| text.to_owned(), |engine| pasted(text, &engine))
}

fn pasted(text: &str, engine: &Path) -> String {
    let Some(engine) = engine.to_str() else {
        return text.to_owned();
    };
    // The terminal on Windows is cmd.exe, and no path there holds a quote.
    let engine = if cfg!(windows) {
        format!("\"{engine}\"")
    } else {
        format!("'{}'", engine.replace('\'', r"'\''"))
    };
    text.replace("axio auth", &format!("{engine} auth"))
}

impl Axio {
    pub fn work(&self) -> &Work {
        &self.project().work
    }
    pub fn work_mut(&mut self) -> &mut Work {
        &mut self.project_mut().work
    }
    /// Every chat, also those of turns whose project is not open.
    pub fn chats(&self) -> impl Iterator<Item = &Chat> {
        let open = self.projects.iter().flat_map(|p| &p.work.chats);
        open.chain(self.returned.iter().map(|r| &r.chat))
    }
    pub fn chats_mut(&mut self) -> impl Iterator<Item = &mut Chat> {
        let open = self.projects.iter_mut().flat_map(|p| &mut p.work.chats);
        open.chain(self.returned.iter_mut().map(|r| &mut r.chat))
    }
    pub fn focus_editor(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.editor.view.focus_handle(cx), cx);
        self.editor.focus_text();
    }
    /// Keeps the count in the window title current. A covered window may not
    /// draw, so the work loop calls this as well as each draw.
    pub fn show_waiting(&mut self, window: &Window, cx: &mut Context<Self>) {
        let count = self.chats().filter(|c| c.waiting().any()).count();
        if let Some(title) = self.badge.show(count) {
            // Setting a native title in the middle of a draw could re-enter it.
            cx.defer_in(window, move |_, window, _| window.set_window_title(&title));
        }
    }
    pub fn watch_work(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.watching {
            return;
        }
        self.watching = true;
        cx.spawn_in(window, async move |this, cx| {
            let mut delay = 16;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(delay))
                    .await;
                let Ok(next) = this.update_in(cx, |app, window, cx| {
                    let active = window.is_window_active();
                    let visible = active
                        && app.picker.is_none()
                        && !app.work().expanded
                        && (app.project().dock.is_none() || !app.compact(window));
                    let mut redraw = false;
                    let mut partner_changed = false;
                    let mut draining = false;
                    let mut unsaved = false;
                    let mut refresh = false;
                    let mut signal = false;
                    let mut replies = Vec::new();
                    for (i, p) in app.projects.iter_mut().enumerate() {
                        let mut ended = false;
                        let mut assigned = Vec::new();
                        let work = &mut p.work;
                        for (n, chat) in work.chats.iter_mut().enumerate() {
                            let running = chat.agent.running();
                            let before = chat.waiting();
                            #[cfg(axio_appkit)]
                            let waiting = chat.agent.pending_review().is_some();
                            let writes = chat.agent.writes();
                            let changed = chat.agent.pump();
                            if chat.agent.writes() != writes {
                                p.stale |= outdates(Activity::Wrote);
                                refresh |= i == app.index && p.dock == Some(Dock::Changes);
                            }
                            // Before anything counts or announces a review.
                            let approved = chat.agent.approve_unasked(|path| {
                                pending_edit(&p.root, &p.buffers, &p.root.join(path))
                            });
                            if changed || approved {
                                if chat.remember_pending && chat.agent.session.is_some() {
                                    assigned.push(n);
                                }
                                redraw = true;
                                #[cfg(axio_appkit)]
                                if !waiting && chat.agent.pending_review().is_some() {
                                    transcript::announce("An agent action needs review.");
                                }
                            }
                            if running && !chat.agent.running() {
                                ended = true;
                                chat.turn_ended();
                                replies.push((i, n, before));
                                p.stale |= outdates(Activity::TurnEnded);
                                #[cfg(axio_appkit)]
                                if let Some(answer) = chat.agent.history.last() {
                                    transcript::announce(
                                        format!(
                                            "{}: reply {}. {}",
                                            chat.label(),
                                            answer.status.to_lowercase(),
                                            answer.cause
                                        )
                                        .trim_end_matches(['.', ' ']),
                                    );
                                }
                            }
                            signal |= attention::needed(active, before, chat.waiting());
                        }
                        let update = work.terminals.pump();
                        draining |= update.active;
                        if i == app.index {
                            partner_changed = update.partner_changed && work.panel;
                            if update.redraw && work.panel {
                                app.grid_link = false;
                                redraw = true;
                            }
                            refresh |= update.refresh;
                        }
                        for n in assigned {
                            let kept = drafts::data_dir()
                                .and_then(|data| p.remember_chat(&data, n, drafts::now()));
                            unsaved |= !matches!(kept, Ok(false));
                        }
                        if ended {
                            refresh |= i == app.index;
                        }
                    }
                    for turn in &mut app.returned {
                        let before = turn.chat.waiting();
                        redraw |= turn.pump();
                        signal |= attention::needed(active, before, turn.chat.waiting());
                    }
                    redraw |= app
                        .asked
                        .as_mut()
                        .is_some_and(|asked| asked.ripens(std::time::Instant::now()));
                    app.read_earlier(window, cx);
                    // Output on the other side does not change the hovered location.
                    if partner_changed && app.output.is_none() && app.fits_terminal_pair(window, cx)
                    {
                        redraw = true;
                    }
                    let waits = app.send_due(window, cx);
                    for (i, n, before) in replies {
                        let away = !visible || (i, n) != (app.index, app.project().selected);
                        let chat = &mut app.projects[i].work.chats[n];
                        // If the queue goes on, the last reply is the news.
                        chat.unread = away && !chat.moves_on();
                        signal |= attention::needed(active, before, chat.waiting())
                            && chat
                                .agent
                                .history
                                .last()
                                .is_some_and(|answer| answer.status != "Stopped");
                    }
                    if signal && !app.quiet {
                        window.request_attention();
                    }
                    app.show_arrivals(redraw, window, cx);
                    let busy =
                        waits || app.expects_turns() || app.projects.iter().any(|p| p.work.busy());
                    app.show_waiting(window, cx);
                    if refresh {
                        app.refresh_visible(window, cx);
                    }
                    if unsaved {
                        app.fail("Some chat settings could not be saved. Check project settings.");
                    }
                    if redraw {
                        if let Some(picker) = &mut app.picker
                            && let Some(filter) = picker.activity
                            && filter != picker::Filter::All
                        {
                            picker.filter_activity(filter, &app.projects, &app.returned);
                        }
                        cx.notify();
                    }
                    app.watching = busy;
                    if !busy {
                        0
                    } else if redraw || draining {
                        16
                    } else {
                        delay.saturating_mul(2).min(80)
                    }
                }) else {
                    break;
                };
                if next == 0 {
                    break;
                }
                delay = next;
            }
        })
        .detach();
    }
    pub fn show_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.index == 0 {
            self.pick(true, window, cx);
            return;
        }
        if self.work().shell().is_none() && !self.launch_shell(false) {
            cx.notify();
            return;
        }
        self.work_mut().panel = true;
        window.focus(&self.terminal_focus, cx);
        self.watch_work(window, cx);
        cx.notify();
    }
    pub fn toggle_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.work().panel {
            self.work_mut().panel = false;
            self.work_mut().expanded = false;
            if self.project().dock.is_some() && self.compact(window) {
                self.focus_surface(window, cx);
            } else {
                self.focus_editor(window, cx);
            }
        } else {
            self.show_terminal(window, cx)
        }
    }
    pub fn send_keys(&mut self, input: &[u8], window: &mut Window, cx: &mut Context<Self>) {
        let submitted = outdates(Activity::Typed(input));
        self.project_mut().stale |= submitted;
        if let Some(shell) = self.work_mut().shell_mut() {
            if let Err(e) = shell.send(input) {
                self.fail(e.to_string())
            } else {
                shell.pump();
                if submitted && matches!(self.project().dock, Some(Dock::Files | Dock::Editor)) {
                    self.work_mut().terminals.submitted();
                }
                self.notice.settle();
            }
            window.focus(&self.terminal_focus, cx);
            cx.notify();
        }
    }
    // Opens the terminal with the setup check typed at an idle prompt.
    pub fn check_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.work().shell().is_some_and(|t| !t.running()) && !self.launch_shell(true) {
            return;
        }
        self.show_terminal(window, cx);
        match self.work().shell() {
            // ConPTY doesn't expose the foreground process group. Never type
            // into a program that could be reading a password.
            #[cfg(windows)]
            Some(_) => self.tell("At the shell prompt, type axio doctor to check your setup."),
            #[cfg(unix)]
            Some(shell) if shell.idle() => {
                let engine = executable().ok().filter(|p| p.is_file());
                match engine.and_then(|p| doctor(&p, own_data().as_deref())) {
                    Some(typed) => self.send_keys(&typed, window, cx),
                    None => self.fail("Could not find the bundled engine."),
                }
            }
            #[cfg(unix)]
            Some(_) => self.fail("The terminal is busy. Check setup again once it is free."),
            None => {}
        }
    }
    #[cfg(feature = "voice-local")]
    pub fn agent_draft_ready(&self) -> bool {
        self.index != 0
            && self.project().allows_turn(agent::Mode::ReadOnly)
            && !self.confirming
            && self.voice.active.is_none()
            && !self.recording
            && self.voice.hands_free.is_none()
            && !self.replies.busy()
            && !self.project().chat().note.trim().is_empty()
            && std::env::var_os("AXIO_VOICE_AGENT").as_deref() == Some(std::ffi::OsStr::new("1"))
    }

    pub fn next_activity(
        &mut self,
        filter: picker::Filter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let here = (self.index, self.project().selected);
        let target =
            self.projects
                .iter()
                .enumerate()
                .skip(1)
                .flat_map(|(i, p)| {
                    p.work.chats.iter().enumerate().filter_map(move |(n, c)| {
                        (!c.archived && filter.includes(c)).then_some((i, n))
                    })
                })
                .min_by_key(|&pos| (pos <= here, pos));
        let Some((i, n)) = target else {
            let away = self.returned.iter().find(|r| filter.includes(&r.chat));
            if let Some(turn) = away.map(|r| r.chat.agent.latest_id) {
                return self.open_returned(turn, window, cx);
            }
            self.tell(if filter == picker::Filter::Unread {
                "No unread replies."
            } else {
                "No agent is waiting for review."
            });
            return;
        };
        let agent = &mut self.projects[i].work.chats[n].agent;
        if filter == picker::Filter::Review
            && let Some((run, r)) = agent.pending_review()
        {
            agent.show_review(run, r.request, true);
        }
        self.act(Command::Chat(i, n), window, cx);
    }

    pub fn confirm_stop(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        if self.decision_pending(window) || self.project().chat().agent.target() != Some(id) {
            return;
        }
        let project = self.index;
        let chat = self.project().selected;
        let detail = format!(
            "Project {} · {}. The partial reply will remain here.",
            self.project().root.display(),
            self.project().chat().label()
        );
        let decision = window.prompt(
            PromptLevel::Warning,
            "Stop this turn?",
            Some(&detail),
            &[
                PromptButton::cancel("Cancel"),
                PromptButton::new("Stop turn"),
            ],
            cx,
        );
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let accepted = matches!(decision.await, Ok(1));
            let _ = this.update_in(cx, move |app, _, cx| {
                app.confirming = false;
                if accepted
                    && (app.index, app.project().selected) == (project, chat)
                    && let Some(late) = app.project_mut().chat_mut().stop_turn(id)
                {
                    app.tell(late);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn review_action(
        &mut self,
        id: u64,
        request: u64,
        allow: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.decision_pending(window) {
            return;
        }
        if !allow {
            self.project_mut()
                .chat_mut()
                .agent
                .decide(id, request, false);
            return;
        }
        if !self.has_read(id, request) {
            return;
        }
        let p = self.project();
        let Some((_, review)) = p.chat().agent.pending_review() else {
            return;
        };
        let root = p.root.display();
        let (title, detail, yes) = if let Some(missing) = review.missing() {
            (
                "Apply a change you can’t see in full?",
                format!(
                    "{missing} Axio applies the whole change, also what you have not seen.\n\n{root}\n\n{}",
                    review.path
                ),
                "Apply all of it",
            )
        } else if review.open && review.shell() {
            // Too long to show whole beside its button, or with letters that can
            // look like others. A command cannot be undone, so ask once more.
            (
                "Run this command once?",
                format!(
                    "Runs with your account permissions, including access beyond this folder. Output can go to the provider.\n\n{root}\n\n{}",
                    review.preview
                ),
                "Run once",
            )
        } else {
            self.approve(id, request, false);
            return;
        };
        self.ask_again(title, &detail, yes, window, cx, move |app, _, _| {
            app.approve(id, request, false);
        });
    }

    // A button belongs to one request. A click counts once that request has
    // been on screen in full.
    fn has_read(&self, id: u64, request: u64) -> bool {
        self.asked
            .as_ref()
            .is_some_and(|asked| asked.read(id, request, std::time::Instant::now()))
    }

    /// Asks whether the command that waits may run, now and whenever the agent
    /// wants the same one in this chat.
    pub fn allow_command(
        &mut self,
        id: u64,
        request: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.decision_pending(window) || !self.has_read(id, request) {
            return;
        }
        let p = self.project();
        let Some((_, review)) = p.chat().agent.pending_review().filter(|(_, r)| r.shell()) else {
            return;
        };
        let detail = format!("{ALLOWING}\n\n{}\n\n{}", p.root.display(), review.preview);
        let title = "Allow this command in this chat?";
        self.ask_again(title, &detail, "Allow", window, cx, move |app, _, _| {
            app.approve(id, request, true);
        });
    }

    /// Lets a held turn work without asking again, which also approves the
    /// question that waits.
    pub fn go_on(&mut self, turn: u64, window: &mut Window, cx: &mut Context<Self>) {
        if self.decision_pending(window) {
            return;
        }
        let go = move |app: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            if app.project_mut().chat_mut().agent.go_on(turn) {
                app.tell("This turn works without asking again.");
                app.watch_work(window, cx);
            }
        };
        let agent = &self.project().chat().agent;
        let waiting = agent
            .pending_review()
            .filter(|_| agent.held() == Some(turn));
        let part = waiting.and_then(|(_, r)| Some((r.missing()?, r.path.clone())));
        let Some((missing, path)) = part else {
            return go(self, window, cx);
        };
        let detail = format!(
            "A change waits that you can’t see in full. {missing} Axio applies all of it and does not ask again in this turn.\n\n{}\n\n{path}",
            self.project().root.display()
        );
        self.ask_again("Go on without asking?", &detail, "Go on", window, cx, go);
    }

    // Asks a second time and does `then` once the user says `yes`.
    fn ask_again(
        &mut self,
        title: &str,
        detail: &str,
        yes: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let decision = window.prompt(
            PromptLevel::Warning,
            title,
            Some(detail),
            &[PromptButton::cancel("Cancel"), PromptButton::new(yes)],
            cx,
        );
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let accepted = matches!(decision.await, Ok(1));
            let _ = this.update_in(cx, move |app, window, cx| {
                app.confirming = false;
                if accepted {
                    then(app, window, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn approve(&mut self, id: u64, request: u64, always: bool) {
        self.capture();
        let agent = &mut self.project_mut().chat_mut().agent;
        let open = agent.pending_review().is_some_and(|(_, r)| r.open);
        agent.show_review(id, request, true);
        if ready_action(self.project(), id, request).is_none() {
            let agent = &mut self.project_mut().chat_mut().agent;
            agent.show_review(id, request, open);
            self.fail("The request changed, or its file has unsaved edits. Nothing was approved.");
            return;
        }
        let agent = &mut self.project_mut().chat_mut().agent;
        let approved = if always {
            agent.allow_command(id, request)
        } else {
            agent.decide(id, request, true)
        };
        if approved {
            self.follow_reply();
            self.project_mut().stale = true;
        } else {
            self.fail("The request changed. Nothing was approved.");
        }
    }

    pub fn output_target(&self, cx: &App) -> OutputTarget {
        OutputTarget {
            project: self.index,
            chat: self.project().selected,
            terminal: self.work().terminals.current(),
            snapshot: self.output.as_ref().map(|view| view.view.focus_handle(cx)),
        }
    }

    fn finish_output_selection(&mut self) {
        self.close_find();
        // Revealing the editor or composer may resize the grid. Don't
        // report a successfully used selection as lost.
        self.work_mut().shell_mut().unwrap().selected.clear();
    }

    pub fn open_output(
        &mut self,
        location: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = if let Some(token) = location {
            Ok(token)
        } else if let Some(reader) = &self.output {
            reader
                .selection()
                .and_then(|range| reader.text().get(range).map(str::to_owned))
                .ok_or("Select a file location in the terminal snapshot first.")
        } else {
            let t = self.work_mut().shell_mut().unwrap();
            t.selected
                .excerpt(t.parser.screen_mut())
                .map(|(_, text)| text)
        };
        match text.and_then(|s| self.project_mut().open_diagnostic(&s)) {
            Err(message) => self.tell(message),
            Ok(at) => {
                self.finish_output_selection();
                self.display(window, cx);
                if self.document.restore_location(at) {
                    let path = self.project().active.as_deref().unwrap();
                    let note = if self.project().current().unwrap().dirty() {
                        " · unsaved edits may have moved this line"
                    } else {
                        ""
                    };
                    self.tell(format!(
                        "Opened {path}:{}:{}{note}",
                        self.document.line(),
                        self.document.column()
                    ));
                } else {
                    self.tell("This editor position is unavailable.");
                }
            }
        }
    }

    pub fn add_output(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let draft = self.project().chat().note.len();
        let block = if let Some(reader) = &self.output {
            reader
                .selection()
                .ok_or("Select text in the terminal snapshot first.")
                .and_then(|range| terminal::snapshot_draft(&reader.text(), range, draft))
        } else {
            let Some(t) = self.work_mut().shell_mut() else {
                return;
            };
            t.selected.draft(t.parser.screen_mut(), draft)
        };
        if self.append_to_draft(block, "Terminal selection added", window, cx) {
            self.finish_output_selection();
        }
    }

    pub fn add_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let p = self.project();
        if self.index == 0 || !p.editing() || p.review || self.confirming || self.work().expanded {
            self.tell("Open a project file to add a selection.");
            return;
        }
        let Some(range) = self.document.selection() else {
            self.tell("Select the text to include in your draft first.");
            return;
        };
        let path = p.active.as_deref().unwrap();
        let block = excerpt(path, &p.buffers[path].text, range, p.chat().note.len());
        self.append_to_draft(block, "Selection added", window, cx);
    }

    pub fn append_to_draft(
        &mut self,
        block: Result<String, &'static str>,
        message: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let text = match block {
            Err(message) => {
                self.fail(message);
                return false;
            }
            Ok(text) => text,
        };
        if !self.editor.append_context(&text) {
            self.fail("Finish editing the draft before adding a selection.");
            return false;
        }
        self.show_draft(window, cx);
        self.tell(format!("{message} to the draft. Check it before sending."));
        true
    }

    pub fn show_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.capture_prompt();
        self.work_mut().expanded = false;
        if self.compact(window) {
            self.project_mut().dock = None;
        }
        self.focus_editor(window, cx);
        #[cfg(axio_appkit)]
        {
            let this = cx.weak_entity();
            window.on_next_frame(move |window, cx| {
                let _ = this.update(cx, |app, cx| {
                    if app.editor.focused(window, cx) {
                        app.editor.focus_text();
                    }
                });
            });
        }
    }

    /// Says so if the chat on screen is only there until its saved one loads.
    pub fn still_loading(&mut self) -> bool {
        let p = self.project();
        let waits = p.awaiting == Some(p.selected);
        if waits {
            self.tell("Draft kept. The chat is still loading.");
        }
        waits
    }

    pub fn can_confirm(&mut self, window: &Window) -> bool {
        if self.index == 0 || self.work().expanded || self.decision_pending(window) {
            return false;
        }
        if self.still_loading() {
            return false;
        }
        if !self.project().allows_turn(agent::Mode::ReadOnly) {
            self.tell("Draft kept. Wait for the active turn or open Activity.");
            return false;
        }
        if let Err(wrong) = self.project().chat().message() {
            self.fail(wrong);
            return false;
        }
        true
    }

    // Only a scripted run has no plan.
    pub fn confirm_turn(
        &mut self,
        plan: Option<choice::Plan>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_confirm(window) {
            return;
        }
        let Ok(message) = self.project().chat().message() else {
            return;
        };
        let choice = self.project().chat().agent.choice.clone();
        let index = self.index;
        let selected = self.project().selected;
        let session = self.project().chat().agent.session.clone();
        let provider = plan.as_ref().map_or("", choice::Plan::provider).to_owned();
        let agreed = self.project().chat().agent.agreed(&provider);
        if let Some(mode) = agreed.filter(|&mode| self.project().allows_turn(mode)) {
            self.start_turn(mode, plan.as_ref(), message, window, cx);
            return;
        }
        let can_review = self.project().allows_turn(agent::Mode::Review);
        let (title, mut detail) = match &plan {
            None => (
                "Run the offline fixture?".to_owned(),
                "The local scripted provider will run through the bundled engine.".to_owned(),
            ),
            Some(plan) => (
                plan.title(),
                format!(
                    "{}\n\n{}",
                    plan.detail(),
                    consent_detail(&self.project().root)
                ),
            ),
        };
        let mut choices = vec![
            PromptButton::cancel("Cancel"),
            PromptButton::new("Read only"),
        ];
        if can_review {
            choices.push(PromptButton::new("Review actions"));
            choices.push(PromptButton::new("Work without asking"));
            detail.push_str(&format!("\n\n{REMEMBERED}"));
            if self.project().chat().agent.web_search() {
                detail.push_str(&format!("\n\n{UNSEARCHES}"));
            }
        } else {
            detail.push_str("\n\nAnother chat is running in this folder. Both turns must be read only. Each uses its own session.");
        }
        let decision = window.prompt(PromptLevel::Info, &title, Some(&detail), &choices, cx);
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let mode = match decision.await {
                Ok(1) => Some(agent::Mode::ReadOnly),
                Ok(2) if can_review => Some(agent::Mode::Review),
                Ok(3) if can_review => Some(agent::Mode::Alone),
                _ => None,
            };
            let _ = this.update_in(cx, move |app, window, cx| {
                app.confirming = false;
                let Some(mode) = mode else { return };
                if app.index != index
                    || app.project().selected != selected
                    || app.project().chat().agent.session != session
                    || !app.project().allows_turn(mode)
                {
                    return;
                }
                app.capture();
                if !app.project().chat().still_says(&message)
                    || app.project().chat().agent.choice != choice
                {
                    return;
                }
                // Read only was the one choice while another chat runs, so it
                // says nothing about the turns after this one.
                let mut unsearched = false;
                if can_review {
                    let agent = &mut app.project_mut().chat_mut().agent;
                    unsearched = agent.agree(mode);
                    agent.consent = Some(provider);
                }
                app.start_turn(mode, plan.as_ref(), message, window, cx);
                if unsearched && app.project().chat().agent.running() {
                    app.tell(UNSEARCHED);
                }
            });
        })
        .detach();
    }

    pub(super) fn start_turn(
        &mut self,
        mode: agent::Mode,
        plan: Option<&choice::Plan>,
        message: Message,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let selected = self.project().selected;
        match self.launch_turn(self.index, selected, mode, plan, message) {
            Ok(()) => {
                let chat = self.project_mut().chat_mut();
                chat.note.clear();
                chat.pictures = Default::default();
                chat.recalled = None;
                self.follow_reply();
                self.display_chat(window, cx);
                self.watch_work(window, cx);
            }
            Err(e) => {
                self.fail(format!("Could not start the bundled Axio engine. {e}"));
                cx.notify()
            }
        }
    }

    // Leaves the draft and the view alone, since the chat can be off screen.
    fn launch_turn(
        &mut self,
        project: usize,
        chat: usize,
        mode: agent::Mode,
        plan: Option<&choice::Plan>,
        message: Message,
    ) -> std::io::Result<()> {
        let path = executable()?;
        let project = &mut self.projects[project];
        let model = plan.map(choice::Plan::model);
        let mut cmd = agent::command(&path, &project.root, model, mode);
        if let Some(plan) = plan {
            cmd.args(["--reasoning", plan.reasoning()]);
        }
        // The engine passes this on to the commands it runs.
        #[cfg(unix)]
        if let Some(path) = crate::shell::path() {
            cmd.env("PATH", path);
        }
        let chat = &mut project.work.chats[chat];
        let agent = &mut chat.agent;
        #[cfg(feature = "voice-local")]
        let full = agent.history.len() == agent::HISTORY_LIMIT;
        let used = plan.map(choice::Plan::label).unwrap_or_default();
        agent.start(cmd, mode, used, message)?;
        #[cfg(feature = "voice-local")]
        if full {
            chat.dialogue.retire_agent_turn();
        }
        chat.turn_started();
        Ok(())
    }

    /// Changes what this chat's next turns may do. It sends nothing.
    pub fn choose_access(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.index == 0 || self.project().chat().agent.running() || self.decision_pending(window)
        {
            return;
        }
        let (index, selected) = (self.index, self.project().selected);
        let agent = &self.project().chat().agent;
        let now = agent
            .access
            .map_or("Asks when you send", agent::Mode::label);
        let allowed = agent.allowed().map_or(String::new(), |allowed| {
            format!(", {allowed}. Any choice here takes that back.")
        });
        let search = if agent.web_search() {
            format!("\n\n{UNSEARCHES}")
        } else {
            String::new()
        };
        let access = access(&self.project().root);
        let decision = window.prompt(
            PromptLevel::Info,
            "What may this chat do?",
            Some(&format!(
                "Now: {now}{allowed}\n\n{access}{search}\n\nThis sends nothing."
            )),
            &[
                PromptButton::cancel("Cancel"),
                PromptButton::new("Read only"),
                PromptButton::new("Review actions"),
                PromptButton::new("Work without asking"),
            ],
            cx,
        );
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let mode = match decision.await {
                Ok(1) => Some(agent::Mode::ReadOnly),
                Ok(2) => Some(agent::Mode::Review),
                Ok(3) => Some(agent::Mode::Alone),
                _ => None,
            };
            let _ = this.update_in(cx, move |app, window, cx| {
                app.confirming = false;
                let Some(mode) = mode else { return };
                if app.index != index || app.project().selected != selected {
                    return;
                }
                app.focus_editor(window, cx);
                let agent = &mut app.project_mut().chat_mut().agent;
                if agent.running() {
                    return;
                }
                let unsearched = agent.agree(mode);
                let mut said = format!("This chat: {}. Nothing sent.", mode.label());
                if unsearched {
                    said = format!("{said} {UNSEARCHED}");
                }
                app.tell(said);
                cx.notify();
            });
        })
        .detach();
    }

    /// Switches web search on for this chat, once the user knows what that
    /// means, or off. It sends nothing.
    pub fn choose_web_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.index == 0 || self.decision_pending(window) {
            return;
        }
        let agent = &mut self.project_mut().chat_mut().agent;
        if !agent.offers_web_search() {
            return;
        }
        if agent.web_search() {
            agent.set_web_search(false);
            self.tell("Web search is off for this chat. Nothing sent.");
            return cx.notify();
        }
        let detail = searching(agent.choice.model.as_deref());
        let (index, selected) = (self.index, self.project().selected);
        let decision = window.prompt(
            PromptLevel::Info,
            "Let this chat search the web?",
            Some(&detail),
            &[
                PromptButton::cancel("Cancel"),
                PromptButton::new("Switch on"),
            ],
            cx,
        );
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let on = matches!(decision.await, Ok(1));
            let _ = this.update_in(cx, move |app, window, cx| {
                app.confirming = false;
                if !on || app.index != index || app.project().selected != selected {
                    return;
                }
                app.focus_editor(window, cx);
                let agent = &mut app.project_mut().chat_mut().agent;
                if !agent.offers_web_search() {
                    return;
                }
                agent.set_web_search(true);
                app.tell("Web search is on for this chat. Nothing sent.");
                cx.notify();
            });
        })
        .detach();
    }
}

pub(super) const PROVIDER: &str = "The provider may receive your prompt, its pictures, your conversation, project instructions and saved files, including hidden files such as .env. Usage may incur charges.\n\nAxio saves the session locally. Tool results go back to the provider.";
pub(super) const ACCESS: &str = "Read only blocks edits and commands. Review actions asks before each file change or shell command, unless you allowed that same command in this chat and web search is off. Work without asking lets the agent change files in this folder and run any command with your account, including ones that reach other folders or the network. Your deny rules still apply. Undo covers its file edits, not its commands.";
const NO_GIT: &str =
    "This folder isn't in Git, so there is no simple way back from what a command changes.";
const WITH_A_KEY: &str = "With an OpenAI or Anthropic API key, a message gets at most 5 searches, each about $0.01 plus tokens. What it finds can count as tokens at each step of that answer, but not in later messages.";
const WITH_A_PLAN: &str = "With a ChatGPT plan, searches use up the plan, and OpenAI doesn't say how much. They read OpenAI's saved copies of pages, which can be out of date. It only works with models that OpenAI's documentation lists for web search.\n\nA message on the plan gets at most 5 searches too, but only Axio counts them. Within one reply it can stop a sixth search only after it has started. The reply then ends unfinished.";

/// What switching web search on means with `model`, or with either kind of
/// model while the chat follows the CLI's settings.
fn searching(model: Option<&str>) -> String {
    let costs = match model.map(choice::on_plan) {
        Some(true) => WITH_A_PLAN.into(),
        Some(false) => WITH_A_KEY.into(),
        None => format!("{WITH_A_KEY}\n\n{WITH_A_PLAN}"),
    };
    format!(
        "The model decides when to search and writes the words itself. They go to your model's provider and its search. They can contain something from this chat or your project, and Axio shows them after each search.\n\n{costs}\n\nA web page can try to make the model do something. So a chat that works without asking cannot search the web, and while search is on Axio asks before every command, also one you allowed in this chat.\n\nIt stays on for this chat until you switch it off or close the project. This sends nothing."
    )
}
const UNSEARCHES: &str = "Web search is on for this chat. Work without asking switches it off.";
const UNSEARCHED: &str = "Web search is off now, because this chat works without asking.";
const ALLOWING: &str = "It runs now. From then on Axio runs exactly this command without asking when the agent wants it in this chat, until you close the project. It asks again while web search is on. The command can do something else once the files it uses have changed.\n\nIt runs with your account permissions, including access beyond this folder. Output can go to the provider. Your deny rules still apply.";
const REMEMBERED: &str = "Axio remembers this for this chat and new chats in this folder until you close the project. It asks again if you change provider.";

pub(super) fn sendable(prompt: &str) -> Result<(), &'static str> {
    if prompt.trim().is_empty() {
        Err("Write a prompt first.")
    } else if prompt.len() > 65536 {
        Err("This prompt is over 64 KiB. Shorten it, or save the text in a file and name that.")
    } else if prompt.contains('\0') {
        Err("This prompt has a character that cannot be sent. Remove it, or type the text again.")
    } else {
        Ok(())
    }
}

fn excerpt(
    path: &str,
    source: &str,
    range: std::ops::Range<usize>,
    draft: usize,
) -> Result<String, &'static str> {
    let text = source
        .get(range.clone())
        .filter(|s| !s.is_empty())
        .ok_or("Select some text first.")?;
    let line = source[..range.start]
        .replace("\r\n", "\n")
        .matches(['\n', '\r'])
        .count()
        + 1;
    context_block(path, text, &format!(":{line}"), "", draft)
}

pub(super) fn context_block(
    path: &str,
    text: &str,
    suffix: &str,
    language: &str,
    draft: usize,
) -> Result<String, &'static str> {
    if text.len() > 65536 {
        return Err("Select a smaller excerpt to fit the 64 KiB prompt limit.");
    }
    let normalized = text.replace('\r', "\n");
    // A selection can start in the middle of a literal. Never infer Rust
    // syntax from a fragment or relax prompt screening for a file type.
    if drafts::sensitive_path(&path.replace('\\', "/"))
        || drafts::sensitive("prompt", text)
        || path.chars().any(char::is_control)
        || markdown::clean(path) != path
        || markdown::clean(&normalized) != normalized
    {
        return Err(
            "The selection may contain credentials or hidden characters. Review it before copying manually.",
        );
    }
    let ticks = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat((ticks + 1).max(3));
    let gap = if draft == 0 { "" } else { "\n\n" };
    let end = if text.ends_with('\n') { "" } else { "\n" };
    let chunk = format!("{gap}{path}{suffix}\n{fence}{language}\n{text}{end}{fence}\n");
    if draft + chunk.len() > 65536 {
        return Err("Select a smaller excerpt to fit the 64 KiB prompt limit.");
    }
    Ok(chunk)
}

// A run id is unique across all windows and projects, even after a chat is removed.
pub(super) fn ready_action(p: &Project, id: u64, request: u64) -> Option<&agent::Review> {
    let (run, r) = p.chat().agent.pending_review()?;
    if !r.open || run != id || r.request != request {
        return None;
    }
    if !r.shell() && p.has_pending_edit(&p.root.join(&r.path)) {
        return None;
    }
    Some(r)
}

fn consent_detail(root: &std::path::Path) -> String {
    format!(
        "Project on this device\n{}\n\n{PROVIDER}\n\n{}",
        root.display(),
        access(root)
    )
}

// What the agent may do in a folder, and what is missing there.
fn access(root: &std::path::Path) -> String {
    if crate::project::in_git(root) {
        ACCESS.into()
    } else {
        format!("{ACCESS}\n\n{NO_GIT}")
    }
}

#[cfg(unix)]
#[test]
fn the_setup_check_is_typed_but_never_submitted() {
    let typed = doctor(Path::new("/opt/Axio.app/axio"), None).unwrap();
    assert_eq!(typed, b"/opt/Axio.app/axio doctor");
    assert!(!outdates(Activity::Typed(&typed)));
    let quoted = doctor(Path::new("/a friend's/$x/axio"), None).unwrap();
    assert_eq!(quoted, br"'/a friend'\''s/$x/axio' doctor");
    let own = doctor(Path::new("/opt/axio"), Some(Path::new("/data/Axio Two"))).unwrap();
    assert_eq!(own, b"AXIO_DIR='/data/Axio Two' /opt/axio doctor");
    for hidden in ["/a\nb/axio", "/a\x1bb/axio"] {
        assert!(doctor(Path::new(hidden), None).is_none(), "{hidden:?}");
        assert!(doctor(Path::new("/opt/axio"), Some(Path::new(hidden))).is_none());
    }
}

#[test]
fn only_a_save_a_submitted_command_or_a_finished_turn_outdates_changes() {
    assert!(outdates(Activity::Saved));
    assert!(outdates(Activity::Wrote));
    assert!(outdates(Activity::TurnEnded));
    for line in [&b"\r"[..], b"make\r", b"\n", b"\x1b[200~a\nb\x1b[201~"] {
        assert!(outdates(Activity::Typed(line)), "{line:?}");
    }
    for keys in [&b"l"[..], b"ls -la", &[3], &[4], b"\x1b[A", b"\t", b"\x7f"] {
        assert!(!outdates(Activity::Typed(keys)), "{keys:?}");
    }
}

#[test]
fn consent_distinguishes_checkouts_and_explains_hidden_file_access() {
    let one = consent_detail(std::path::Path::new("/work/one/example"));
    let two = consent_detail(std::path::Path::new("/work/two/example"));
    assert_ne!(one, two);
    assert!(one.contains("/work/one/example"));
    assert!(one.contains("hidden files"));
    assert!(one.contains("provider"));
    assert!(one.contains(NO_GIT));
}

#[test]
fn a_folder_in_git_or_below_one_has_a_way_back() {
    let base = crate::project::fixture();
    let inside = base.join("crates/tide");
    std::fs::create_dir_all(&inside).unwrap();
    assert!(consent_detail(&inside).contains(NO_GIT));
    std::fs::create_dir(base.join(".git")).unwrap();
    for folder in [&*base, &inside] {
        assert_eq!(access(folder), ACCESS);
    }
}

#[test]
fn the_question_about_web_search_says_what_this_kind_of_model_costs() {
    let (key, plan) = (
        searching(Some("openai:gpt-tide")),
        searching(Some("chatgpt:gpt-tide")),
    );
    assert!(key.contains("$0.01") && !key.contains("ChatGPT"), "{key}");
    assert!(plan.contains("use up the plan") && !plan.contains("$0.01"));
    assert!(plan.contains("only after it has started"), "{plan}");
    let either = searching(None);
    assert!(either.contains(WITH_A_KEY) && either.contains(WITH_A_PLAN));
}

#[cfg(feature = "voice-local")]
#[test]
fn status_counts_only_this_window_and_reports_the_selected_turn() {
    let mut projects = [Project::default(), Project::default()];
    assert_eq!(
        workspace_status(&projects, 1),
        "Window · 0 running · This chat · idle"
    );
    let mut answer = agent::Answer::default();
    answer.status = "Stopped";
    projects[1].chat_mut().agent.history.push(answer);
    assert_eq!(
        workspace_status(&projects, 1),
        "Window · 0 running · This chat · Stopped"
    );
    projects[1].new_chat();
    assert_eq!(
        workspace_status(&projects, 1),
        "Window · 0 running · This chat · idle"
    );
}

#[cfg(feature = "voice-local")]
pub fn workspace_status(projects: &[Project], selected: usize) -> String {
    let running: usize = projects.iter().map(|p| p.work.active_count()).sum();
    let agent = &projects[selected].chat().agent;
    let state = if agent.running() && agent.target().is_none() {
        "Stopping"
    } else {
        agent.history.last().map_or("idle", |a| a.status)
    };
    format!("Window · {running} running · This chat · {state}")
}

#[test]
#[cfg(unix)]
fn a_command_to_paste_reaches_the_engine_through_any_folder_name() {
    use std::os::unix::fs::PermissionsExt;
    let root = std::env::temp_dir().join(format!("axio-paste-{}", std::process::id()));
    for name in ["Axio Alpha.app", "it's $HOME `id` \"5\" !!"] {
        let engine = root.join(name).join("axio");
        std::fs::create_dir_all(engine.parent().unwrap()).unwrap();
        std::fs::write(&engine, "#!/bin/sh\necho \"ran $*\"\n").unwrap();
        std::fs::set_permissions(&engine, std::fs::Permissions::from_mode(0o700)).unwrap();
        let command = pasted("axio auth login chatgpt", &engine);
        let out = std::process::Command::new("/bin/sh")
            .args(["-c", &command])
            .output()
            .unwrap();
        assert_eq!(out.stdout, b"ran auth login chatgpt\n", "{command}");
    }
    std::fs::remove_dir_all(root).unwrap();
    assert_eq!(
        pasted("Run axio doctor.", Path::new("/x/axio")),
        "Run axio doctor."
    );
}

#[test]
fn excerpt_is_literal_bounded_and_only_contains_the_selected_text() {
    let src = "private\r\n🌊\n~~~\nmore";
    assert_eq!(
        excerpt("tide.rs", src, 9..13, 3).unwrap(),
        "\n\ntide.rs:2\n```\n🌊\n```\n"
    );
    assert_eq!(
        excerpt("a.md", "```", 0..3, 0).unwrap(),
        "a.md:1\n````\n```\n````\n"
    );
    assert!(excerpt("a.txt", src, 10..13, 0).is_err());
    assert!(excerpt("a.txt", src, 0..0, 0).is_err());
    assert!(excerpt("a.txt", src, 9..13, 65530).is_err());
    assert!(excerpt("secrets.json", src, 9..13, 0).is_err());
    assert!(excerpt("a.txt", "password=private", 0..16, 0).is_err());
    let suspicious = "let password = private;";
    assert!(excerpt("a.rs", suspicious, 0..suspicious.len(), 0).is_err());
}
