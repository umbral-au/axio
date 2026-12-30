//! The window's side of pull requests: one form, one piece of work at a time
//! and one reader for all branches. Nothing asks GitHub before the first click
//! in a project.
use super::pace::{Pace, Read};
use super::question::{question, yes};
use super::{Done, Seen, carry_out, check_words, glance, look, plural, programs, read};
use super::{Glance, Looked, Place, Plan, Pull, State, Stop, Trouble, Words};
use crate::changes::own::own;
use crate::editor::Editor;
use crate::{Axio, Command, Dock, Project, changes, turns};
use gpui::{App, Context, Focusable, Window};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_secs(2);
// How long closing waits for a program to end, which takes less.
const LAST: Duration = Duration::from_millis(500);
const BUSY: &str = "Axio is still working on a pull request. Wait for it or stop it.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Asks GitHub and shows what a push or a new pull request would do.
    Look,
    /// The same, to a remote the person has named.
    Remote(String),
    Draft(bool),
    Send,
    Cancel,
    Stop,
    Read,
    /// Types the sign-in into a new terminal tab, for the person to run.
    SignIn,
    CopySignIn,
    Browse,
    BrowseCheck(usize),
}

/// What went wrong, beside the way out of it.
pub struct Note {
    pub text: String,
    /// The command that signs `gh` in, if that is what is missing.
    pub sign_in: Option<String>,
    /// The command can’t be typed into a terminal here, so the person has to.
    pub by_hand: bool,
    /// Without a usable `gh` there is nothing else to offer.
    pub unusable: bool,
}

impl From<&Trouble> for Note {
    fn from(trouble: &Trouble) -> Self {
        Self {
            text: trouble.say(),
            sign_in: trouble.sign_in(),
            // A terminal tab has neither the folder of gh nor its settings on
            // Windows.
            by_hand: cfg!(windows),
            unusable: matches!(trouble, Trouble::Missing | Trouble::SignedOut(_)),
        }
    }
}

impl From<&str> for Note {
    fn from(text: &str) -> Self {
        Self::from(&Trouble::from(text))
    }
}

/// What the window knows about the branch of one folder.
#[derive(Default)]
pub struct Row {
    place: Option<Place>,
    pull: Option<Pull>,
    glance: Glance,
    // The branch and commit in Changes when `glance` was taken.
    shown: (String, String),
    // The remote a person chose, and the branch they chose it for.
    remote: Option<(String, String)>,
    pub choices: Vec<String>,
    /// Why the last read failed, until one works.
    pub note: Option<Note>,
    // What a person typed before they closed the form.
    kept: Option<(String, Words)>,
}

impl Row {
    /// The pull request, unless the folder has moved to another branch.
    pub fn pull(&self, branch: &str) -> Option<&Pull> {
        self.pull.as_ref().filter(|_| self.glance.branch == branch)
    }

    /// Whether GitHub has said that this branch has none.
    pub fn without(&self, branch: &str) -> bool {
        self.place.is_some() && self.pull.is_none() && self.glance.branch == branch
    }

    /// What to offer next. None when GitHub has everything already.
    pub fn offer(&self, branch: &str) -> Option<String> {
        if self.note.as_ref().is_some_and(|note| note.unusable) {
            return None;
        }
        let Some(pull) = self.pull(branch) else {
            return Some(OPEN.into());
        };
        match self.glance.ahead {
            Some(0) if pull.state != State::Closed => None,
            Some(n) if pull.state.open() => Some(format!("Push {}…", plural(n, "commit"))),
            None if pull.state.open() => None,
            _ => Some(OPEN.into()),
        }
    }

    /// Whether GitHub has commits that this computer's branch lacks.
    pub fn behind(&self, branch: &str) -> bool {
        self.glance.ahead.is_none() && self.pull(branch).is_some_and(|p| p.state.open())
    }
}

pub const OPEN: &str = "Open pull request…";

pub struct Fields {
    pub title: Editor,
    pub text: Editor,
}

/// The review before anything leaves this computer.
pub struct Form {
    folder: PathBuf,
    pub plan: Plan,
    /// None when the commits join a pull request that is already open.
    pub fields: Option<Fields>,
    pub draft: bool,
    pub problem: Option<Note>,
    /// An attempt went wrong, so only a new look can offer it again.
    pub spent: bool,
    /// What the person has agreed to open and Axio could not. The commits are
    /// on GitHub since then.
    pub agreed: Option<Words>,
}

impl Form {
    fn words(&self) -> Option<Words> {
        let fields = self.fields.as_ref()?;
        Some(Words {
            title: fields.title.text().trim().to_owned(),
            text: fields.text.text(),
            draft: self.draft,
        })
    }
}

pub struct Work {
    folder: PathBuf,
    pub says: String,
    pub stop: Stop,
}

#[derive(Default)]
pub struct Pulls {
    pace: Pace,
    rows: BTreeMap<PathBuf, Row>,
    form: Option<Form>,
    work: Option<Work>,
    // The read that nobody clicked for, while it runs.
    reader: Option<(PathBuf, Stop)>,
    // Rises with everything that asks GitHub and with everything that makes an
    // answer worthless. An answer to an earlier count is dropped.
    count: u64,
    glancing: bool,
    watching: bool,
}

impl Pulls {
    pub fn row(&self, folder: &Path) -> Option<&Row> {
        self.rows.get(folder)
    }
    pub fn form(&self, folder: &Path) -> Option<&Form> {
        self.form.as_ref().filter(|form| form.folder == folder)
    }
    pub fn work(&self, folder: &Path) -> Option<&Work> {
        self.work.as_ref().filter(|work| work.folder == folder)
    }
    pub fn editors(&self) -> impl Iterator<Item = &Editor> {
        let fields = self.form.iter().filter_map(|form| form.fields.as_ref());
        fields.flat_map(|fields| [&fields.title, &fields.text])
    }

    // Closes the form without losing what a person typed there.
    fn put_away(&mut self) {
        if let Some(form) = self.form.take()
            && let Some(words) = form.words()
            && words != *form.plan.words()
        {
            let row = self.rows.entry(form.folder).or_default();
            row.kept = Some((form.plan.branch().to_owned(), words));
        }
    }

    // A person's own action knows more than a read that began before it.
    fn begin(&mut self, folder: &Path, says: &str) -> (u64, Stop) {
        if let Some((_, reader)) = self.reader.take() {
            reader.now();
        }
        self.count += 1;
        let stop = Stop::default();
        self.work = Some(Work {
            folder: folder.to_owned(),
            says: says.into(),
            stop: stop.clone(),
        });
        (self.count, stop)
    }

    /// Whether the answer to this action still counts.
    fn ends(&mut self, count: u64) -> bool {
        let counts = self.count == count;
        self.work.take_if(|_| counts);
        counts
    }

    fn next(&mut self, now: Instant, front: bool) -> Option<(PathBuf, u64, Stop)> {
        if self.work.is_some() {
            return None;
        }
        let folder = self.pace.next(now, front)?;
        let stop = Stop::default();
        self.count += 1;
        self.reader = Some((folder.clone(), stop.clone()));
        Some((folder, self.count, stop))
    }

    fn seen(
        &mut self,
        folder: &Path,
        count: u64,
        result: Result<Option<Seen>, Trouble>,
        now: Instant,
    ) {
        self.pace.over();
        if self.count != count {
            return;
        }
        self.reader = None;
        let Some(row) = self.rows.get_mut(folder) else {
            return;
        };
        match result {
            Ok(Some(seen)) => {
                let same = row.pull == seen.pull && row.glance == seen.glance;
                (row.pull, row.glance) = (seen.pull, seen.glance);
                row.note = None;
                let read = if same { Read::Same } else { Read::Changed };
                self.pace.done(folder, now, read);
            }
            Err(trouble) => {
                let news = self.pace.done(folder, now, outcome(&trouble));
                let mut note = Note::from(&trouble);
                // Being signed out is news even after another failure.
                if news || note.unusable && row.note.as_ref().is_none_or(|n| !n.unusable) {
                    note.text = format!("Axio couldn’t read the pull request. {}", note.text);
                    row.note = Some(note);
                }
            }
            // The branch goes somewhere else now, which takes a new click.
            Ok(None) => {
                *row = Row {
                    remote: row.remote.take(),
                    kept: row.kept.take(),
                    ..Row::default()
                };
                self.pace.done(folder, now, Read::Same);
                self.pace.keep(|other| other != folder);
            }
        }
    }

    /// Lets go of what belongs to projects that are no longer open.
    pub fn keep(&mut self, open: impl Fn(&Path) -> bool) {
        self.pace.keep(&open);
        self.rows.retain(|folder, _| open(folder));
        self.form.take_if(|form| !open(&form.folder));
        let work = self.work.take_if(|work| !open(&work.folder));
        let reader = self.reader.take_if(|(folder, _)| !open(folder));
        for stop in [work.map(|w| w.stop), reader.map(|(_, stop)| stop)]
            .into_iter()
            .flatten()
        {
            stop.now();
            self.count += 1;
        }
    }

    /// Ends every program that still runs, since nobody waits for it now.
    pub fn stop(&mut self) {
        let work = self.work.take().map(|work| work.stop);
        let reader = self.reader.take().map(|(_, stop)| stop);
        self.count += 1;
        for stop in [work, reader].into_iter().flatten() {
            stop.now();
            stop.wait(LAST);
        }
    }
}

impl Drop for Pulls {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The one question before anything leaves this computer.
fn ask_to_push(plan: &Plan, w: &mut Window, cx: &mut App) -> impl Future<Output = bool> + use<> {
    let (title, detail) = question(plan);
    let yes = vec![(yes(plan), ())];
    let answer = crate::decision::ask(&title, &detail, yes, w, cx);
    async move { answer.await.is_some() }
}

fn outcome(trouble: &Trouble) -> Read {
    match trouble {
        Trouble::Limited => Read::Limited,
        Trouble::Stopped | Trouble::Which(_) => Read::Same,
        _ => Read::Failed,
    }
}

/// The branch that Changes shows, if this folder is in Git.
pub fn branch(project: &Project) -> Option<&str> {
    let snapshot = project.changes.snapshot.as_ref()?.as_ref().ok()?;
    let commit = matches!(
        project.changes.reference.as_deref(),
        Some(crate::changes::Reference::Commit(_))
    );
    (!commit && !snapshot.branch.is_empty()).then_some(snapshot.branch.as_str())
}

impl Axio {
    pub fn pull_request(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        if self.index == 0 {
            self.tell("Open a Git project to use pull requests.");
            return;
        }
        let folder = self.project().root.clone();
        match action {
            Action::Look => self.look_at_github(w, cx),
            Action::Remote(name) => {
                let branch = branch(self.project()).map(str::to_owned);
                let row = self.pulls.rows.entry(folder).or_default();
                row.remote = branch.map(|branch| (branch, name));
                self.look_at_github(w, cx);
            }
            Action::Draft(draft) => {
                if let Some(form) = &mut self.pulls.form {
                    form.draft = draft;
                }
            }
            Action::Send => self.send_pull_request(w, cx),
            Action::Cancel => {
                self.pulls.put_away();
                self.focus_surface(w, cx);
            }
            Action::Stop => {
                if let Some(work) = &mut self.pulls.work {
                    work.stop.now();
                    work.says = "Stopping…".into();
                }
            }
            // Without a first look there is nothing to read again.
            Action::Read if !self.pulls.pace.follows(&folder) => self.look_at_github(w, cx),
            Action::Read => {
                if let Some(left) = self.pulls.pace.paused(Instant::now()) {
                    self.tell(paused(left));
                    return;
                }
                self.pulls.pace.ask(&folder);
                self.tick_pulls(true, w, cx);
            }
            Action::SignIn => self.sign_in_to_github(&folder, w, cx),
            Action::CopySignIn => {
                if let Some(command) = self
                    .pull_note(&folder)
                    .and_then(|note| note.sign_in.clone())
                {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(command));
                    self.tell("Sign-in command copied");
                }
            }
            Action::Browse | Action::BrowseCheck(_) => {
                let pull = self.pulls.row(&folder).and_then(|row| row.pull.as_ref());
                let address = pull.and_then(|pull| match action {
                    Action::BrowseCheck(n) => pull.checks.broken.get(n)?.address.clone(),
                    _ => pull.address.clone(),
                });
                if let Some(address) = address {
                    self.browse(&address, cx);
                }
            }
        }
    }

    fn browse(&mut self, address: &str, cx: &mut App) {
        // A trial must not open anything outside its own window.
        if cfg!(feature = "navigation-trial") {
            self.tell(format!("Trial address: {address}"));
        } else {
            cx.open_url(address);
        }
    }

    fn pull_note(&mut self, folder: &Path) -> Option<&mut Note> {
        let pulls = &mut self.pulls;
        let form = pulls.form.as_mut().filter(|form| form.folder == folder);
        match form {
            Some(form) => form.problem.as_mut(),
            None => pulls.rows.get_mut(folder)?.note.as_mut(),
        }
    }

    // Always a new tab, where no other program can take the words for an
    // answer. The person presses Return.
    fn sign_in_to_github(&mut self, folder: &Path, w: &mut Window, cx: &mut Context<Self>) {
        let Some(command) = self.pull_note(folder).and_then(|note| note.sign_in.clone()) else {
            return;
        };
        let typed = self.launch_shell(false)
            && self
                .work_mut()
                .shell_mut()
                .is_some_and(|shell| shell.send(command.as_bytes()).is_ok());
        if typed {
            self.show_terminal(w, cx);
            self.tell("Press Return in the terminal to sign in, then come back to Changes.");
        } else if let Some(note) = self.pull_note(folder) {
            note.by_hand = true;
        }
    }

    fn look_at_github(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.decision_pending(w) {
            return;
        }
        if self.pulls.work.is_some() {
            self.tell(BUSY);
            return;
        }
        if let Some(left) = self.pulls.pace.paused(Instant::now()) {
            self.tell(paused(left));
            return;
        }
        if self.project().dock != Some(Dock::Changes) {
            self.act(Command::Changes(changes::Command::Toggle), w, cx);
        }
        self.pulls.put_away();
        let folder = self.project().root.clone();
        let row = self.pulls.rows.entry(folder.clone()).or_default();
        row.choices.clear();
        row.note = None;
        let chosen = row.remote.clone();
        let says = "Asking GitHub about this branch…";
        let (count, stop) = self.pulls.begin(&folder, says);
        let root = folder.clone();
        let task = cx.background_executor().spawn(async move {
            look(
                &programs::current(),
                &root,
                chosen.as_ref(),
                &stop,
                &crate::drafts::data_root,
            )
        });
        let typed = self.typed();
        cx.spawn_in(w, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |app, w, cx| {
                app.keep_pulls();
                if app.pulls.ends(count) {
                    app.looked(folder, result, w, cx);
                    app.focus_form(typed, w, cx);
                }
            });
        })
        .detach();
    }

    fn typed(&self) -> (u64, u64) {
        (self.editor.revision(), self.document.revision())
    }

    // Who has gone on typing elsewhere keeps the keyboard there.
    fn focus_form(&mut self, typed: (u64, u64), w: &mut Window, cx: &mut Context<Self>) {
        let p = self.project();
        let Some(form) = self.pulls.form(&p.root) else {
            return;
        };
        if p.dock != Some(Dock::Changes)
            || typed != self.typed()
            || self.terminal_focus.is_focused(w)
            || self.covered()
            || self.decision_pending(w)
        {
            return;
        }
        let Some(fields) = &form.fields else {
            w.focus(&self.dock_focus, cx);
            // Nothing to fill in, so the question comes at once.
            self.send_pull_request(w, cx);
            return;
        };
        w.focus(&fields.title.view.focus_handle(cx), cx);
        // The native field attaches on the next frame.
        let this = cx.weak_entity();
        w.on_next_frame(move |w, cx| {
            let _ = this.update(cx, |app, cx| {
                let title = app.pulls.editors().next();
                if let Some(title) = title.filter(|title| title.focused(w, cx)) {
                    title.focus_text();
                }
            });
        });
    }

    fn looked(
        &mut self,
        folder: PathBuf,
        result: Result<Looked, Trouble>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.notify();
        let now = Instant::now();
        let here = self.project().root == folder;
        let looked = match result {
            Ok(looked) => looked,
            Err(trouble) => {
                self.pulls.pace.done(&folder, now, outcome(&trouble));
                match trouble {
                    Trouble::Which(names) => {
                        self.pulls.rows.entry(folder).or_default().choices = names;
                    }
                    Trouble::Stopped => self.tell(trouble.say()),
                    // Its way out is in the row, and stays there. So does
                    // what belongs to a project that is not on screen.
                    trouble if !here || Note::from(&trouble).unusable => {
                        #[cfg(axio_appkit)]
                        crate::transcript::announce(&trouble.say());
                        self.pulls.rows.entry(folder).or_default().note = Some((&trouble).into());
                    }
                    trouble => self.fail(trouble.say()),
                }
                return;
            }
        };
        self.pulls.pace.follow(&folder, now);
        self.pulls.pace.done(&folder, now, Read::Changed);
        self.watch_pulls(w, cx);
        let row = self.pulls.rows.entry(folder.clone()).or_default();
        row.place = Some(looked.place);
        row.pull = looked.pull;
        row.glance = looked.glance;
        row.note = None;
        match looked.plan {
            Ok(plan) => self.show_form(folder, plan, w, cx),
            Err(trouble) if here => self.tell(trouble.say()),
            Err(trouble) => row.note = Some((&trouble).into()),
        }
    }

    fn show_form(&mut self, folder: PathBuf, plan: Plan, w: &mut Window, cx: &mut Context<Self>) {
        let kept = self.pulls.rows.get_mut(&folder).and_then(|row| {
            let (branch, words) = row.kept.take()?;
            (branch == plan.branch()).then_some(words)
        });
        let words = kept.unwrap_or_else(|| plan.words().clone());
        let fields = plan.pull().is_none().then(|| {
            let make = |text: &str, field, w: &mut Window, cx: &mut Context<Self>| {
                let editor = Editor::new(w, cx);
                #[cfg(axio_appkit)]
                {
                    Self::reserve(crate::areas::Text::Other, &editor.view);
                    editor.view.reserve_action::<crate::CancelField>();
                    editor.set_scale(self.text_size.factor());
                }
                editor.set(text, field, text.encode_utf16().count(), "", cx);
                editor
            };
            Fields {
                title: make(&words.title, (32, "Pull request title"), w, cx),
                text: make(&words.text, (33, "Pull request text"), w, cx),
            }
        });
        self.pulls.form = Some(Form {
            folder,
            plan,
            fields,
            draft: words.draft,
            problem: None,
            spent: false,
            agreed: None,
        });
    }

    /// Send and Escape belong to the form while the keyboard is in it.
    pub fn pull_key(&self, cmd: Command, w: &Window, cx: &App) -> Command {
        if self.covered()
            || self.input.is_some()
            || self.project().dock != Some(Dock::Changes)
            || self.pulls.form(&self.project().root).is_none()
            || !self.dock_focus.contains_focused(w, cx)
        {
            return cmd;
        }
        match cmd {
            Command::Turns(turns::Command::Ask) => {
                Command::Changes(changes::Command::PullRequest(Action::Send))
            }
            Command::CancelField => Command::Changes(changes::Command::PullRequest(Action::Cancel)),
            cmd => cmd,
        }
    }

    fn send_pull_request(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.decision_pending(w) {
            return;
        }
        let writing = self.project().changes.git_writing;
        let folder = self.project().root.clone();
        let working = self.pulls.work.is_some();
        let form = self.pulls.form.as_mut();
        let Some(form) = form.filter(|form| form.folder == folder && !form.spent) else {
            return;
        };
        let words = form.words();
        form.problem = if working {
            Some(BUSY.into())
        } else if writing {
            Some("Wait until Git has finished.".into())
        } else {
            let check = words.as_ref().map_or(Ok(()), check_words);
            check.err().map(Into::into)
        };
        if form.problem.is_some() {
            return;
        }
        // Trying the very same once more needs no second answer.
        if form.agreed.is_some() && form.agreed == words {
            self.carry_out_plan(folder, words, w, cx);
            return;
        }
        let plan = form.plan.clone();
        let agreed = ask_to_push(&plan, w, cx);
        self.confirming = true;
        cx.spawn_in(w, async move |this, cx| {
            let yes = agreed.await;
            let _ = this.update_in(cx, |app, w, cx| {
                app.confirming = false;
                cx.notify();
                let form = app.pulls.form(&folder);
                let same = form.is_some_and(|form| form.plan == plan && form.words() == words);
                if !same || app.project().root != folder || app.decision_pending(w) {
                    return;
                }
                if yes && !app.project().changes.git_writing && app.pulls.work.is_none() {
                    app.carry_out_plan(folder, words, w, cx);
                } else if words.is_none() {
                    // There was nothing but the question.
                    app.pull_request(Action::Cancel, w, cx);
                }
            });
        })
        .detach();
    }

    fn carry_out_plan(
        &mut self,
        folder: PathBuf,
        words: Option<Words>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(form) = self.pulls.form(&folder) else {
            return;
        };
        let plan = form.plan.clone();
        let says = match &words {
            Some(_) => "Opening the pull request…",
            None => "Pushing…",
        };
        let (count, stop) = self.pulls.begin(&folder, says);
        // Closing the window waits, and so do commits and new turns.
        self.project_mut().changes.git_writing = true;
        let root = folder.clone();
        let asked = words.clone();
        let task = cx.background_executor().spawn(async move {
            let done = carry_out(&programs::current(), &plan, asked.as_ref(), &stop, &own)?;
            let known = match &done {
                Done::All { pull, .. } => Some(pull.head.as_str()),
                Done::Pushed { .. } => None,
            };
            let glance = glance(&root, known).unwrap_or_default();
            Ok((done, glance))
        });
        cx.spawn_in(w, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |app, w, cx| {
                cx.notify();
                if let Some(p) = app.projects.iter_mut().find(|p| p.root == folder) {
                    p.changes.git_writing = false;
                }
                app.keep_pulls();
                if !app.pulls.ends(count) {
                    return;
                }
                let here = app.project().root == folder;
                let now = Instant::now();
                match result {
                    Ok((Done::All { pull, say }, glance)) => {
                        app.pulls.pace.done(&folder, now, Read::Changed);
                        let row = app.pulls.rows.entry(folder.clone()).or_default();
                        row.pull = Some(*pull);
                        row.kept = None;
                        row.glance = glance;
                        row.note = None;
                        if app.pulls.form(&folder).is_some() {
                            let inside = app.dock_focus.contains_focused(w, cx);
                            app.pulls.form = None;
                            if here && inside {
                                app.focus_surface(w, cx);
                            }
                        }
                        app.tell(say);
                    }
                    Ok((Done::Pushed { say, why }, glance)) => {
                        app.pulls.pace.done(&folder, now, outcome(&why));
                        app.pulls.pace.ask(&folder);
                        app.pulls.rows.entry(folder.clone()).or_default().glance = glance;
                        let mut note = Note::from(&why);
                        note.text = say;
                        if let Some(form) = app.pulls_failed(&folder, note) {
                            form.plan.pushed();
                            form.agreed = words;
                        }
                    }
                    Err(trouble) => {
                        app.pulls.pace.done(&folder, now, outcome(&trouble));
                        app.pulls.pace.ask(&folder);
                        if let Some(form) = app.pulls_failed(&folder, (&trouble).into()) {
                            form.spent = true;
                        }
                    }
                }
            });
        })
        .detach();
    }

    // The form shows it if it is still there. If not, it is said as usual.
    fn pulls_failed(&mut self, folder: &Path, note: Note) -> Option<&mut Form> {
        if self.pulls.form(folder).is_none() {
            self.fail(note.text);
            return None;
        }
        #[cfg(axio_appkit)]
        crate::transcript::announce(&note.text);
        let form = self.pulls.form.as_mut()?;
        form.problem = Some(note);
        Some(form)
    }

    fn watch_pulls(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.pulls.watching, true) {
            return;
        }
        cx.spawn_in(w, async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let more = this.update_in(cx, |app, w, cx| {
                    app.tick_pulls(w.is_window_active(), w, cx);
                    app.pulls.watching = !app.pulls.pace.idle();
                    app.pulls.watching
                });
                if !matches!(more, Ok(true)) {
                    return;
                }
            }
        })
        .detach();
    }

    fn tick_pulls(&mut self, front: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.keep_pulls();
        if self.pulls.work.is_some() {
            return;
        }
        self.glance_again(w, cx);
        let Some((folder, count, stop)) = self.pulls.next(Instant::now(), front) else {
            return;
        };
        let row = self.pulls.rows.get(&folder);
        let known = row.and_then(|row| Some((row.place.clone()?, row)));
        let Some((place, row)) = known else {
            self.pulls.seen(&folder, count, Ok(None), Instant::now());
            return;
        };
        let chosen = row.remote.clone();
        let last = row.pull.clone().map(|p| (row.glance.branch.clone(), p));
        let root = folder.clone();
        let task = cx.background_executor().spawn(async move {
            let last = last.as_ref().map(|(branch, pull)| (branch.as_str(), pull));
            let tools = programs::current();
            read(&tools, &root, &place, chosen.as_ref(), last, &stop)
        });
        cx.spawn_in(w, async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |app, cx| {
                cx.notify();
                app.keep_pulls();
                app.pulls.seen(&folder, count, result, Instant::now());
            });
        })
        .detach();
    }

    /// Lets go of what belongs to projects that are no longer open.
    pub fn keep_pulls(&mut self) {
        let projects = &self.projects;
        self.pulls
            .keep(|folder| projects.iter().any(|p| p.root == folder));
    }

    // Compares the commit in Changes with the last look at this computer's
    // branch, so that a new commit shows before the next read of GitHub.
    fn glance_again(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let p = &self.projects[self.index];
        let (Some(branch), None) = (branch(p), &p.changes.reference) else {
            return;
        };
        let base = match &p.changes.snapshot {
            Some(Ok(snapshot)) => snapshot.base.clone(),
            _ => return,
        };
        let shown = (branch.to_owned(), base);
        let folder = p.root.clone();
        let Some(row) = self.pulls.rows.get_mut(&folder) else {
            return;
        };
        if self.pulls.glancing || row.place.is_none() || row.shown == shown {
            return;
        }
        row.shown = shown;
        let known = row.pull.as_ref().map(|pull| pull.head.clone());
        self.pulls.glancing = true;
        let root = folder.clone();
        let task = cx
            .background_executor()
            .spawn(async move { (glance(&root, known.as_deref()), known) });
        cx.spawn_in(w, async move |this, cx| {
            let (found, known) = task.await;
            let _ = this.update(cx, |app, cx| {
                app.pulls.glancing = false;
                let Some(row) = app.pulls.rows.get_mut(&folder) else {
                    return;
                };
                if row.pull.as_ref().map(|pull| &pull.head) != known.as_ref() {
                    // GitHub answered meanwhile, so compare with that.
                    row.shown = Default::default();
                } else if let Some(found) = found
                    && row.glance != found
                {
                    row.pull.take_if(|_| row.glance.branch != found.branch);
                    row.glance = found;
                    app.pulls.pace.hurry(&folder, Instant::now());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The same actions as in Changes, for the command list.
    pub fn pull_commands(&self) -> Vec<(String, &'static str, Command)> {
        let p = self.project();
        let Some(branch) = branch(p) else {
            return Vec::new();
        };
        let mut list = Vec::new();
        let mut add = |label: String, hint, action| {
            list.push((
                label,
                hint,
                Command::Changes(changes::Command::PullRequest(action)),
            ));
        };
        if self.pulls.work(&p.root).is_some() {
            add("Stop pull request work".into(), "", Action::Stop);
            return list;
        }
        let Some(row) = self.pulls.row(&p.root) else {
            add(OPEN.into(), "Review first", Action::Look);
            return list;
        };
        if let Some(offer) = row.offer(branch) {
            add(offer, "Review first", Action::Look);
        }
        if row.pull(branch).is_some_and(|pull| pull.address.is_some()) {
            add("Open pull request in browser".into(), "", Action::Browse);
        }
        if self.pulls.pace.follows(&p.root) {
            add("Read pull request again".into(), "GitHub", Action::Read);
        }
        list
    }
}

fn paused(left: Duration) -> String {
    let minutes = left.as_secs().div_ceil(60) as usize;
    format!(
        "GitHub asks for a pause. Try again in {}.",
        plural(minutes, "minute")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::changes::pull_request::{State, sample};

    fn row(state: State, ahead: Option<usize>) -> Row {
        Row {
            pull: Some(Pull { state, ..sample() }),
            glance: Glance {
                branch: "tide-fix".into(),
                head: "b".repeat(40),
                ahead,
            },
            ..Row::default()
        }
    }

    #[test]
    fn a_row_offers_only_what_is_left_to_do() {
        for (state, ahead, expected) in [
            (State::Open, Some(0), None),
            (State::Open, Some(1), Some("Push 1 commit…")),
            (State::Draft, Some(3), Some("Push 3 commits…")),
            (State::Open, None, None),
            (State::Merged, Some(0), None),
            (State::Merged, Some(2), Some(OPEN)),
            (State::Closed, Some(0), Some(OPEN)),
            (State::Closed, None, Some(OPEN)),
        ] {
            let row = row(state, ahead);
            assert_eq!(
                row.offer("tide-fix").as_deref(),
                expected,
                "{state:?} {ahead:?}"
            );
            assert_eq!(row.behind("tide-fix"), state.open() && ahead.is_none());
            // Another branch in the same folder has nothing to do with it.
            assert!(row.pull("other").is_none());
            assert_eq!(row.offer("other").as_deref(), Some(OPEN));
        }
    }

    #[test]
    fn without_a_usable_gh_only_the_way_to_one_is_offered() {
        let mut row = Row {
            note: Some((&Trouble::SignedOut("github.example".into())).into()),
            ..Row::default()
        };
        assert_eq!(row.offer("tide-fix"), None);
        let note = row.note.take().unwrap();
        let command = "gh auth login --hostname github.example";
        assert_eq!(note.sign_in.as_deref(), Some(command));
        assert_eq!(note.by_hand, cfg!(windows));
        row.note = Some((&Trouble::Missing).into());
        assert_eq!(row.offer("tide-fix"), None);
        assert_eq!(row.note.unwrap().sign_in, None);
        row = Row {
            note: Some("GitHub didn’t do that.".into()),
            ..Row::default()
        };
        assert_eq!(row.offer("tide-fix").as_deref(), Some(OPEN));
    }

    fn tide() -> &'static Path {
        Path::new("tide")
    }

    // Follows one folder, whose turn has come.
    fn pulls(now: Instant) -> (Pulls, Instant) {
        let mut pulls = Pulls::default();
        pulls.rows.insert(tide().into(), Row::default());
        pulls.pace.follow(tide(), now);
        (pulls, now + super::super::pace::STEP)
    }

    fn found(number: u64) -> Result<Option<Seen>, Trouble> {
        let glance = Glance {
            branch: "tide-fix".into(),
            ..Glance::default()
        };
        let pull = Some(Pull { number, ..sample() });
        Ok(Some(Seen { pull, glance }))
    }

    fn number(pulls: &Pulls) -> Option<u64> {
        Some(pulls.row(tide())?.pull.as_ref()?.number)
    }

    #[test]
    fn a_read_from_before_an_action_never_replaces_what_the_action_found() {
        let (mut pulls, now) = pulls(Instant::now());
        let (_, old, reader) = pulls.next(now, true).unwrap();
        let (count, _) = pulls.begin(tide(), "Pushing…");
        assert!(reader.asked(), "nobody needs its answer");
        assert!(pulls.next(now, true).is_none(), "one at a time");
        assert!(pulls.ends(count) && pulls.work(tide()).is_none());
        pulls.pace.done(tide(), now, Read::Changed);
        pulls.rows.get_mut(tide()).unwrap().pull = Some(sample());

        // The old read is still on its way, so there is no second one.
        pulls.pace.ask(tide());
        assert!(pulls.next(now, true).is_none());
        pulls.seen(tide(), old, found(3), now);
        assert_eq!(number(&pulls), Some(12));
        pulls.pace.ask(tide());
        let (_, count, _) = pulls.next(now, true).unwrap();
        pulls.seen(tide(), count, found(13), now);
        assert_eq!(number(&pulls), Some(13));
    }

    #[test]
    fn a_closed_project_ends_its_work_and_never_comes_back() {
        for closed in [true, false] {
            let (mut pulls, now) = pulls(Instant::now());
            let (count, stop) = pulls.begin(tide(), "Asking…");
            pulls.keep(|folder| !closed || folder != tide());
            assert_eq!(stop.asked(), closed);
            // Opening the same folder again doesn’t revive the answer.
            pulls.keep(|_| true);
            assert_eq!(pulls.ends(count), !closed);
            assert_eq!(pulls.row(tide()).is_none(), closed);

            let (mut pulls, now) = self::pulls(now);
            let (_, count, stop) = pulls.next(now, true).unwrap();
            pulls.keep(|folder| !closed || folder != tide());
            assert_eq!(stop.asked(), closed);
            pulls.seen(tide(), count, found(3), now);
            assert_eq!(number(&pulls), (!closed).then_some(3));
        }
    }

    #[test]
    fn closing_axio_waits_until_its_programs_have_ended() {
        let (mut pulls, now) = pulls(Instant::now());
        let (_, _, reader) = pulls.next(now, true).unwrap();
        let ended = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let tell = ended.clone();
        let work = std::thread::spawn(move || {
            while !reader.asked() {
                std::thread::sleep(Duration::from_millis(2));
            }
            std::thread::sleep(Duration::from_millis(50));
            tell.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        drop(pulls);
        assert!(ended.load(std::sync::atomic::Ordering::SeqCst));
        work.join().unwrap();
    }

    #[test]
    fn a_branch_that_goes_elsewhere_keeps_only_what_a_person_did() {
        let (mut pulls, now) = pulls(Instant::now());
        let words = Words {
            title: "Follow the tide".into(),
            text: String::new(),
            draft: true,
        };
        let row = pulls.rows.get_mut(tide()).unwrap();
        row.pull = Some(sample());
        row.kept = Some(("tide-fix".into(), words));
        let (_, count, _) = pulls.next(now, true).unwrap();
        pulls.seen(tide(), count, Ok(None), now);
        let row = pulls.row(tide()).unwrap();
        assert!(row.pull.is_none() && row.note.is_none() && row.kept.is_some());
        assert!(pulls.pace.idle(), "only a click asks again");
    }

    #[test]
    fn a_pause_is_named_in_whole_minutes() {
        let said = |seconds| paused(Duration::from_secs(seconds));
        assert_eq!(said(30), "GitHub asks for a pause. Try again in 1 minute.");
        assert!(said(61).ends_with("in 2 minutes."));
    }
}
