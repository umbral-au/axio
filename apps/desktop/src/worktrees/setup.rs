//! What a new worktree gets: choosing it once for a project, and showing how
//! far it is while Axio does it. A prompt goes out only when all of it worked,
//! or when the user says so.
use super::launch::Waiting;
use super::removal;
use super::steps::Steps;
use crate::picker::{Entry, List, Picker, Place, ROW_LIMIT, Rows, list};
use crate::*;
use changes::worktrees::setup::{self, CANCELLED, Plan, Run};
use changes::worktrees::{made::Made, own_data, remove, trash::Trash, within};
use drafts::setup::{Choices, FILES, Setup, load, named, refused};
use drafts::unfinished;
use std::borrow::Cow;
use std::sync::Arc;
use std::time::Duration;

const NOTE: &str = "Every new worktree of this project gets these. Axio keeps the names and the command, not what the files hold.";
const NOTHING: &str = if cfg!(unix) {
    "Git ignores no single file here. Type the path of an ignored file, or a command such as npm install."
} else {
    "Git ignores no single file here. Type the path of an ignored file."
};
const UNREAD: &str = "Axio could not read what new worktrees of this project get. Close other Axio windows, or look at Set up new worktrees… in Commands.";
const UNSAVED: &str = "Could not save it. Check the data folder.";
const UNNOTED: &str = "Axio could not note that this set-up began. Check the data folder.";
const UNDECIDED: &str = "An earlier set-up waits for your decision. Open it from Commands and decide, and then try again.";
/// How many lines of the command's output are shown.
const LINES: usize = 8;
const POLL: Duration = Duration::from_millis(200);

/// One change to what the project's new worktrees get.
#[derive(Clone)]
pub enum Change {
    Copy(String),
    Skip(String),
    Run(String),
    RunNothing,
    Forget,
}

/// What the list of choices shows.
#[derive(Default)]
pub struct Chooser {
    main: PathBuf,
    chosen: Setup,
    /// The stored choices can't be read, so they can only be forgotten.
    damaged: bool,
    offered: Vec<String>,
}

/// Reads what the user chose, for the review. It changes nothing.
pub(super) fn plan(root: &Path) -> Result<Plan, &'static str> {
    // Without a data folder nothing can have been chosen.
    planned(drafts::data_dir().ok().as_deref(), root)
}

fn planned(data: Option<&Path>, root: &Path) -> Result<Plan, &'static str> {
    let main = setup::main_folder(root)?;
    let chosen = data.map_or(Ok(Setup::default()), |data| load(data, &main));
    setup::prepare(&main, &chosen.map_err(|_| UNREAD)?)
}

fn apply(data: &Path, main: &Path, change: Change) -> Result<Setup, String> {
    let mut choices = Choices::open(data, main).map_err(|_| UNREAD)?;
    let mut chosen = match change {
        Change::Forget => Setup::default(),
        _ => choices.read().map_err(|_| UNREAD)?,
    };
    match change {
        Change::Copy(name) => {
            if chosen.files.contains(&name) {
                return Ok(chosen);
            }
            if chosen.files.len() >= FILES {
                return Err(format!(
                    "A new worktree gets at most {FILES} files. Remove one first."
                ));
            }
            chosen.files.push(name.clone());
            let plan = setup::prepare(main, &chosen)?;
            if let Some((_, why)) = plan.left_out.iter().find(|(left, _)| *left == name) {
                return Err(format!("{name} was not added. {why}"));
            }
            chosen.files.sort();
        }
        Change::Skip(name) => chosen.files.retain(|kept| *kept != name),
        Change::Run(command) => chosen.command = command,
        Change::RunNothing => chosen.command.clear(),
        Change::Forget => {}
    }
    choices.write(&chosen).map_err(|_| UNSAVED)?;
    Ok(chosen)
}

impl List for Chooser {
    fn title(&self, _: &Axio) -> Cow<'static, str> {
        "Set up new worktrees".into()
    }

    fn field(&self) -> (i32, &'static str) {
        (34, "What new worktrees get")
    }

    fn count(&self, rows: &Rows, _: &Axio) -> Option<Cow<'static, str>> {
        rows.loading.is_some().then_some("Reading choices…".into())
    }

    fn nothing(&self, _: &Rows, app: &Axio) -> &'static str {
        if app.field.text().trim().is_empty() {
            NOTHING
        } else {
            "No ignored file with this name. Type its path in the main folder."
        }
    }

    fn returns(&self) -> Option<&'static str> {
        Some("↵  Choose")
    }

    fn fill(&self) -> Option<list::Fill> {
        Some(|app, _, _| {
            if let Some((chooser, rows)) = app.picker.as_mut().and_then(|p| p.shown_mut::<Self>()) {
                chooser.search(rows, &app.field.text());
            }
        })
    }

    fn add(&self, place: Place, to: gpui::Div, _: &Axio, _: &mut Context<Axio>) -> gpui::Div {
        to.when(place == Place::Note, |s| s.child(ui::muted(NOTE)))
    }
}

impl Chooser {
    fn search(&self, rows: &mut Rows, query: &str) {
        let query = query.trim();
        if rows.loading.is_some() || rows.query.as_deref() == Some(query) {
            return;
        }
        rows.query = Some(query.to_owned());
        rows.entries.clear();
        let mut add = |label: String, hint: &str, change: Change| {
            rows.entries.push(Entry::new(
                label,
                hint,
                Command::Worktrees(crate::worktrees::Command::ChangeSetUp(change)),
            ));
        };
        if self.damaged {
            add(
                "Forget what was chosen before".into(),
                "It can’t be read",
                Change::Forget,
            );
        } else {
            let search = query.to_lowercase();
            let found = |text: &str| text.to_lowercase().contains(&search);
            let Setup { files, command } = &self.chosen;
            if !command.is_empty() && found(command) {
                add(
                    format!("Don’t run {command}"),
                    "Runs now",
                    Change::RunNothing,
                );
            }
            for name in files.iter().filter(|name| found(name)) {
                let change = Change::Skip(name.clone());
                add(format!("Don’t copy {name}"), "Copied now", change);
            }
            let more = self.offered.iter().filter(|name| !files.contains(name));
            for name in more.filter(|name| found(name)) {
                let change = Change::Copy(name.clone());
                add(format!("Copy {name}"), "Ignored by Git", change);
            }
            let listed = files.iter().chain(&self.offered).any(|n| n == query);
            if !listed && named(query) && self.main.join(query).is_file() {
                add(format!("Copy {query}"), "", Change::Copy(query.to_owned()));
            }
            if cfg!(unix) && !listed && !query.is_empty() && query != command {
                add(
                    format!("Run {query} in each new worktree"),
                    if command.is_empty() {
                        "Command"
                    } else {
                        "Replaces the command"
                    },
                    Change::Run(query.to_owned()),
                );
            }
        }
        rows.selected = 0;
        rows.total = rows.entries.len();
        rows.entries.truncate(ROW_LIMIT);
        rows.matches = (0..rows.entries.len()).collect();
        rows.scroll.scroll_to_item(0);
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Step {
    Copy,
    Run,
}

enum State {
    Doing,
    Failed(String),
    /// All is there, but the prompt could not go out by itself.
    Ready,
}

/// What the user can do about a set-up.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Act {
    Hide,
    Cancel,
    Again,
    Start,
    Leave,
}

/// Carries out one step in the worktree that the user agreed to.
fn carry(
    step: Step,
    plan: &Plan,
    made: Arc<Made>,
    run: &Run,
    data: &Path,
) -> (Result<(), String>, Arc<Made>) {
    // The user may have decided on this step days later.
    if let Err(why) = made.unchanged() {
        return (Err(why.into()), made);
    }
    if unfinished::note(data, &plan.from, &made.folder, true).is_err() {
        return (Err(UNNOTED.into()), made);
    }
    let (done, made) = match step {
        // What Axio copies is no change behind the user's back, even if only
        // some of it arrives.
        Step::Copy => {
            let copied = setup::copy(plan, &made.folder, run);
            (
                copied,
                Arc::new(made.copied(|to, name| plan.arrived(to, name))),
            )
        }
        Step::Run => {
            let folder = made.open().map_err(str::to_owned);
            (folder.and_then(|there| run.command(plan, &there)), made)
        }
    };
    if done.is_ok() && (step == Step::Run || plan.command.is_empty()) {
        // One that stays only says too much.
        let _ = unfinished::note(data, &plan.from, &made.folder, false);
    }
    (done, made)
}

/// Whoever decided to go on with a worktree as it is knows about its set-up.
pub(super) fn settle(folder: PathBuf, cx: &gpui::App) {
    let settle = async move {
        if let (Ok(data), Ok(main)) = (drafts::data_dir(), setup::main_folder(&folder)) {
            let _ = unfinished::note(&data, &main, &folder, false);
        }
    };
    cx.background_executor().spawn(settle).detach();
}

/// Why a new worktree can't get `plan` now. A set-up that waits for the user
/// must not be forgotten for the next one.
pub(super) fn undecided(before: Option<&SetUp>, plan: &Plan) -> Option<&'static str> {
    (before.is_some() && !plan.is_empty()).then_some(UNDECIDED)
}

/// The newest set-up of this window.
pub struct SetUp {
    made: Arc<Made>,
    plan: Arc<Plan>,
    run: Arc<Run>,
    step: Step,
    state: State,
    output: String,
    /// Axio looks at the worktree once more and starts the agent. This ends
    /// when the engine says that the turn began.
    starting: bool,
    // The prompt that goes out afterwards.
    waiting: Option<Arc<Waiting>>,
}

impl SetUp {
    /// `plan` has something to do.
    pub(super) fn new(made: Made, plan: Plan, waiting: Option<Waiting>) -> Self {
        Self {
            made: Arc::new(made),
            step: if plan.files.is_empty() {
                Step::Run
            } else {
                Step::Copy
            },
            plan: Arc::new(plan),
            run: Arc::default(),
            state: State::Doing,
            output: String::new(),
            starting: false,
            waiting: waiting.map(Arc::new),
        }
    }

    fn name(&self) -> &str {
        &self.made.row.branch
    }

    pub fn running(&self) -> bool {
        matches!(self.state, State::Doing) || self.starting
    }

    pub fn title(&self) -> String {
        if self.running() {
            format!("Setting up {}", self.name())
        } else {
            format!("Set-up of {}", self.name())
        }
    }

    /// The last lines of the command.
    pub fn output(&self) -> &str {
        &self.output
    }

    pub fn problem(&self) -> Option<&str> {
        match &self.state {
            State::Failed(why) => Some(why),
            _ => None,
        }
    }

    fn doing(&self) -> &'static str {
        match &self.state {
            State::Doing if self.run.cancelled() => "Stopping…",
            State::Doing => "Now…",
            State::Failed(why) if why == CANCELLED => "Cancelled",
            State::Failed(_) => "Failed",
            State::Ready => "Done",
        }
    }

    fn what(&self, step: Step) -> String {
        match (step, self.plan.files.len()) {
            (Step::Copy, 1) => "Copy 1 ignored file".into(),
            (Step::Copy, n) => format!("Copy {n} ignored files"),
            (Step::Run, _) => format!("Run {}", self.plan.command),
        }
    }

    /// Each step with a word for how far it is.
    pub fn steps(&self) -> Vec<(String, &'static str)> {
        let mut steps = vec![("Create branch and folder".to_owned(), "Done")];
        for step in [Step::Copy, Step::Run] {
            let wanted = match step {
                Step::Copy => !self.plan.files.is_empty(),
                Step::Run => !self.plan.command.is_empty(),
            };
            if wanted {
                let word = match step.cmp(&self.step) {
                    std::cmp::Ordering::Less => "Done",
                    std::cmp::Ordering::Equal => self.doing(),
                    std::cmp::Ordering::Greater => "Waiting",
                };
                steps.push((self.what(step), word));
            }
        }
        if self.waiting.is_some() {
            let word = if self.starting { "Now…" } else { "Waiting" };
            steps.push(("Start the agent".into(), word));
        }
        steps
    }

    /// The step under way, for the foot of the window and a screen reader.
    fn progress(&self) -> String {
        let steps = self.steps();
        let what = self.what(self.step);
        let at = steps.iter().position(|(text, _)| *text == what);
        let at = at.map_or(1, |i| i + 1);
        format!("{}, step {at} of {}. {what}…", self.title(), steps.len())
    }

    /// The first one never changes anything, since the list can change right
    /// under a key press.
    fn actions(&self) -> Vec<(&'static str, &'static str, Act)> {
        let mut actions = vec![match self.running() {
            true => ("Go on working", "The set-up continues", Act::Hide),
            false => ("Decide later", "Stays in Commands", Act::Hide),
        }];
        match self.state {
            _ if self.starting => {}
            State::Doing if self.run.cancelled() => {}
            State::Doing => actions.push(("Cancel the set-up", "The worktree stays", Act::Cancel)),
            _ => {
                if self.problem().is_some() {
                    actions.push(("Try again", "From this step on", Act::Again));
                }
                if self.waiting.is_some() {
                    let label = match self.state {
                        State::Ready => "Start the agent now",
                        _ => "Start the agent anyway",
                    };
                    actions.push((label, "Sends your prompt", Act::Start));
                }
                actions.push(("Leave it as it is", "The worktree stays", Act::Leave));
            }
        }
        actions
    }

    pub(crate) fn command(&self) -> Entry {
        Entry::new(
            format!("{}…", self.title()),
            self.doing(),
            Command::Worktrees(crate::worktrees::Command::ShowSetUp),
        )
    }

    fn panel(&self) -> Rows {
        let actions = self.actions().into_iter();
        let mut rows = Rows::default();
        rows.entries = actions
            .map(|(label, hint, act)| {
                Entry::new(
                    label.into(),
                    hint,
                    Command::Worktrees(crate::worktrees::Command::SetUpAct(act)),
                )
            })
            .collect();
        rows
    }

    /// Where it stands, once it is over without having worked.
    fn stopped(&self, why: &str) -> String {
        let agent = match self.waiting {
            Some(_) => " The agent hasn’t started.",
            None => "",
        };
        let name = self.name();
        if why == CANCELLED {
            format!(
                "Cancelled. The worktree on {name} stays, because it may be in use, something was written there or it could not go to the Trash.{agent}"
            )
        } else {
            format!("The set-up stopped. {why} The worktree on {name} stays.{agent}")
        }
    }
}

impl Axio {
    pub(super) fn setup_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(back) = self.leave_list(window, cx) else {
            return;
        };
        let root = self.project().root.clone();
        let token = Arc::new(());
        let owner = Arc::downgrade(&token);
        let read = cx.background_executor().spawn(async move {
            let main = setup::main_folder(&root)?;
            let (offered, more) = setup::offered(&main)?;
            let chosen = drafts::data_dir().and_then(|data| load(&data, &main));
            let chooser = Chooser {
                main,
                offered,
                damaged: chosen.is_err(),
                chosen: chosen.unwrap_or_default(),
            };
            Ok::<_, &'static str>((chooser, more))
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = read.await;
            let _ = this.update_in(cx, |app, w, cx| {
                if owner.upgrade().is_none() {
                    return;
                }
                match result {
                    Ok((chooser, more)) => {
                        if let Some((shown, rows)) =
                            app.picker.as_mut().and_then(|p| p.shown_mut::<Chooser>())
                        {
                            *shown = chooser;
                            rows.partial = more;
                            app.refresh_choices();
                        }
                    }
                    Err(message) => {
                        app.dismiss_picker(w, cx);
                        app.fail(message);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        let mut rows = Rows::default();
        rows.loading = Some(token);
        self.show_rows(Chooser::default(), rows, "", back, window, cx);
    }

    fn refresh_choices(&mut self) {
        if let Some((chooser, rows)) = self.picker.as_mut().and_then(|p| p.shown_mut::<Chooser>()) {
            rows.loading = None;
            rows.query = None;
            chooser.search(rows, &self.field.text());
        }
    }

    pub fn change_set_up(&mut self, change: Change, window: &mut Window, cx: &mut Context<Self>) {
        if let Change::Run(command) = &change
            && let Some(why) = refused(command)
        {
            return self.fail(why);
        }
        let Some((chooser, rows)) = self.picker.as_mut().and_then(|p| p.shown_mut::<Chooser>())
        else {
            return;
        };
        if rows.loading.is_some() {
            return;
        }
        let main = chooser.main.clone();
        let token = Arc::new(());
        let owner = Arc::downgrade(&token);
        rows.loading = Some(token);
        let done = match &change {
            Change::Copy(name) => format!("New worktrees get a copy of {name}."),
            Change::Skip(name) => format!("New worktrees no longer get {name}."),
            Change::Run(command) => format!("New worktrees run {command}."),
            Change::RunNothing => "New worktrees no longer run a command.".into(),
            Change::Forget => "Forgotten. New worktrees get no files and no command.".into(),
        };
        let write = cx.background_executor().spawn(async move {
            let data = drafts::data_dir().map_err(|_| UNSAVED)?;
            apply(&data, &main, change).map(|chosen| (main, chosen))
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = write.await;
            let _ = this.update_in(cx, |app, _, cx| {
                let open = owner.upgrade().is_some();
                match result {
                    Ok((main, chosen)) => {
                        app.tell(done);
                        app.settings_set_up(&main, &chosen);
                        if open
                            && let Some((chooser, _)) =
                                app.picker.as_mut().and_then(|p| p.shown_mut::<Chooser>())
                        {
                            chooser.chosen = chosen;
                            chooser.damaged = false;
                            app.field.set("", chooser.field(), 0, "", cx);
                            app.field.focus_text();
                        }
                    }
                    Err(message) => app.fail(message),
                }
                if open {
                    app.refresh_choices();
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Prepares a worktree that was just made. `show` opens the list of steps.
    pub(super) fn begin_set_up(
        &mut self,
        set_up: SetUp,
        show: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.setting_up = Some(set_up);
        self.run_step(window, cx);
        if show {
            self.show_set_up(window, cx);
        }
    }

    pub fn show_set_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.confirming {
            return;
        }
        if self.setting_up.is_some()
            && let Some(restore) = self.finish_picker()
        {
            window.focus(&restore, cx);
        }
        if let Some(set_up) = &self.setting_up {
            let mut panel = Picker::with(Steps, set_up.panel());
            panel.search("");
            self.show_choice(panel, "", Steps.field(), window, cx);
        }
        cx.notify();
    }

    fn refresh_set_up(&mut self) {
        let Some(set_up) = &self.setting_up else {
            return;
        };
        if let Some(picker) = &mut self.picker
            && let Some((_, rows)) = picker.shown_mut::<Steps>()
        {
            *rows = set_up.panel();
            picker.search(&self.field.text());
        }
    }

    // A thread of its own, since a command can take minutes.
    fn run_step(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(set_up) = &self.setting_up else {
            return;
        };
        let progress = set_up.progress();
        let (plan, run) = (set_up.plan.clone(), set_up.run.clone());
        let (made, step) = (set_up.made.clone(), set_up.step);
        self.tell(progress);
        let mine = run.clone();
        let work = std::thread::Builder::new()
            .name("worktree-set-up".into())
            .spawn(move || match drafts::data_dir() {
                Ok(data) => carry(step, &plan, made, &run, &data),
                Err(_) => (Err(UNNOTED.into()), made),
            });
        cx.spawn_in(window, async move |this, cx| {
            let (result, made) = match work {
                Err(_) => (Err("Axio could not start it.".to_owned()), None),
                Ok(work) => {
                    while !work.is_finished() {
                        cx.background_executor().timer(POLL).await;
                        if !show_output(&this, &mine, cx).await {
                            // The window is gone, and with it the reason to go on.
                            mine.cancel();
                            return;
                        }
                    }
                    match work.join() {
                        Ok((result, made)) => (result, Some(made)),
                        Err(_) => (Err("Axio could not finish it.".to_owned()), None),
                    }
                }
            };
            show_output(&this, &mine, cx).await;
            let _ = this.update_in(cx, |app, w, cx| {
                let current = app.setting_up.as_mut();
                if let Some(set_up) = current.filter(|s| s.running() && Arc::ptr_eq(&s.run, &mine))
                {
                    if let Some(made) = made {
                        set_up.made = made;
                    }
                    app.end_step(result, w, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn end_step(
        &mut self,
        result: Result<(), String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(set_up) = &mut self.setting_up else {
            return;
        };
        // It can end by itself in the moment in which it is cancelled.
        let result = match set_up.run.cancelled() {
            true => Err(CANCELLED.to_owned()),
            false => result,
        };
        match result {
            Ok(()) if set_up.step == Step::Copy && !set_up.plan.command.is_empty() => {
                set_up.step = Step::Run;
                self.refresh_set_up();
                self.run_step(window, cx);
            }
            Ok(()) => self.finish_set_up(window, cx),
            Err(why) if why == CANCELLED => self.take_back(window, cx),
            Err(why) => self.stop_set_up(why),
        }
    }

    fn stop_set_up(&mut self, why: String) {
        let Some(set_up) = &mut self.setting_up else {
            return;
        };
        let mut text = set_up.stopped(&why);
        let cancelled = why == CANCELLED;
        set_up.state = State::Failed(why);
        if !self
            .picker
            .as_ref()
            .is_some_and(|p| p.shown::<Steps>().is_some())
        {
            let title = set_up.title();
            text.push_str(&format!(" Choose {title}… in Commands to go on."));
        }
        if cancelled {
            self.tell(text);
        } else {
            self.fail(text);
        }
        self.refresh_set_up();
    }

    /// After a cancel the folder goes again, but only if nothing was written
    /// into it and nothing in this window uses it.
    fn take_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(set_up) = &self.setting_up else {
            return;
        };
        let made = set_up.made.clone();
        let mut open = self.projects.iter();
        if open.any(|p| !p.root.as_os_str().is_empty() && within(&p.root, &made.folder))
            || !removal::uses(&self.projects, &self.returned, &made.folder).is_empty()
        {
            self.stop_set_up(CANCELLED.into());
            return;
        }
        // Holds off quitting while Git writes. The set-up still counts as
        // running, so nothing else can start in the folder.
        self.creating_worktree = true;
        cx.spawn_in(window, async move |this, cx| {
            let undo = async move {
                let trash = Trash::of_the_user();
                remove::undo(&made, &own_data, &|folder, which| trash.take(folder, which))
            };
            let done = cx.background_executor().spawn(undo).await;
            let _ = this.update_in(cx, |app, w, cx| {
                app.creating_worktree = false;
                cx.notify();
                let Some(done) = done else {
                    app.stop_set_up(CANCELLED.into());
                    return;
                };
                let Some(set_up) = app.setting_up.take() else {
                    return;
                };
                if app
                    .picker
                    .as_ref()
                    .is_some_and(|p| p.shown::<Steps>().is_some())
                {
                    app.dismiss_picker(w, cx);
                }
                let still = set_up.waiting.as_ref().map(|waiting| app.still(waiting));
                let what = match done {
                    Ok(()) => "Nothing was written, so the folder is in the Trash.".into(),
                    Err(why) => why,
                };
                let text = format!(
                    "Cancelled. {what} The branch {} stays. {}",
                    set_up.name(),
                    still.unwrap_or_default()
                );
                app.tell(text.trim_end());
            });
        })
        .detach();
    }

    fn finish_set_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .picker
            .as_ref()
            .is_some_and(|p| p.shown::<Steps>().is_some())
        {
            self.dismiss_picker(window, cx);
        }
        let Some(set_up) = &mut self.setting_up else {
            return;
        };
        set_up.state = State::Ready;
        let name = set_up.name().to_owned();
        if set_up.waiting.is_none() {
            self.setting_up = None;
            self.tell(format!("The worktree on {name} is ready."));
            return;
        }
        self.send_waiting(window, cx);
    }

    /// Looks at the worktree once more and then sends the prompt that waited.
    fn send_waiting(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(set_up) = &mut self.setting_up else {
            return;
        };
        let Some(waiting) = set_up.waiting.clone() else {
            return;
        };
        set_up.starting = true;
        let (made, mine) = (set_up.made.clone(), set_up.run.clone());
        let look = cx
            .background_executor()
            .spawn(async move { made.unchanged() });
        cx.spawn_in(window, async move |this, cx| {
            let same = look.await;
            let _ = this.update_in(cx, |app, w, cx| {
                let current = app.setting_up.as_mut();
                if let Some(set_up) = current.filter(|s| Arc::ptr_eq(&s.run, &mine)) {
                    set_up.starting = false;
                    app.start_set_up(waiting, same, w, cx);
                    app.refresh_set_up();
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Goes on as if the folder had just been looked at, so that a trial can
    /// change it in between.
    #[cfg(feature = "window-trial")]
    pub fn start_looked_at(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let waiting = self.setting_up.as_ref().unwrap().waiting.clone().unwrap();
        self.start_set_up(waiting, Ok(()), window, cx);
    }

    /// The set-up is over only once the agent runs, or the prompt is gone.
    fn start_set_up(
        &mut self,
        waiting: Arc<Waiting>,
        same: Result<(), &'static str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(set_up) = &self.setting_up else {
            return;
        };
        let (name, title) = (set_up.name().to_owned(), set_up.title());
        let (made, ready) = (set_up.made.clone(), matches!(set_up.state, State::Ready));
        let still = self.still(&waiting);
        if let Err(why) = same {
            self.fail(format!(
                "{why} {still} To use the folder on {name} as it is now, open it with Switch worktree and send your prompt there."
            ));
        } else if self.waits_here(&waiting, window) {
            match self.start_waiting(&waiting, &made, window, cx) {
                Ok(turn) => self.await_turn(waiting, turn, window, cx),
                Err(why) => self.fail(format!("{why} Choose {title}… in Commands to try again.")),
            }
        } else if ready && self.home(&waiting).is_some() {
            // It must not pull the user away from something else.
            self.tell(format!(
                "The worktree on {name} is ready, but the agent hasn’t started, because you went on elsewhere. Choose {title}… in Commands to start it."
            ));
        } else if ready {
            self.setting_up = None;
            self.tell(format!(
                "The worktree on {name} is ready. {still} Use Switch worktree to open {name}."
            ));
        } else {
            self.tell(still);
        }
    }

    /// Waits for the engine to say that the turn began. It can still fail, and
    /// the prompt must not be gone then.
    fn await_turn(
        &mut self,
        waiting: Arc<Waiting>,
        turn: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(set_up) = &mut self.setting_up else {
            return;
        };
        set_up.starting = true;
        let mine = set_up.run.clone();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(POLL).await;
                let waits = this.update_in(cx, |app, w, cx| {
                    let current = app.setting_up.as_ref();
                    if !current.is_some_and(|s| Arc::ptr_eq(&s.run, &mine)) {
                        return false;
                    }
                    let began = app.began(turn);
                    if let Some(began) = began {
                        app.end_waiting(&waiting, began, w, cx);
                    }
                    began.is_none()
                });
                if !waits.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    /// Whether a turn began, wherever its chat is now. `None` means not yet.
    fn began(&self, turn: u64) -> Option<bool> {
        let here = self.projects.iter().flat_map(|p| &p.work.chats);
        let mut all = here.chain(self.returned.iter().map(|away| &away.chat));
        let chat = all.find(|chat| chat.agent.latest_id == turn);
        chat.map_or(Some(false), |chat| chat.agent.began())
    }

    fn end_waiting(
        &mut self,
        waiting: &Waiting,
        began: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.notify();
        if began {
            self.setting_up = None;
            if self
                .picker
                .as_ref()
                .is_some_and(|p| p.shown::<Steps>().is_some())
            {
                self.dismiss_picker(window, cx);
            }
            self.sent(waiting, cx);
            return;
        }
        let Some(set_up) = &mut self.setting_up else {
            return;
        };
        set_up.starting = false;
        let (name, title) = (set_up.name().to_owned(), set_up.title());
        let still = self.still(waiting);
        self.fail(format!(
            "The agent did not start on {name}. {still} Choose {title}… in Commands to try again."
        ));
        self.refresh_set_up();
    }

    pub fn set_up_act(&mut self, act: Act, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let busy = self.worktree_busy();
        let Some(set_up) = &mut self.setting_up else {
            return;
        };
        // The list can be older than what it speaks about.
        if !set_up.actions().iter().any(|(_, _, a)| *a == act) || self.confirming {
            return;
        }
        if matches!(act, Act::Again | Act::Start)
            && let Some(why) = busy
        {
            self.tell(why);
            return;
        }
        match act {
            Act::Hide => self.dismiss_picker(window, cx),
            Act::Cancel => {
                set_up.run.cancel();
                self.refresh_set_up();
            }
            Act::Again => {
                if let Some(set_up) = &mut self.setting_up {
                    set_up.run = Arc::default();
                    set_up.state = State::Doing;
                    set_up.output.clear();
                }
                self.notice.problem = None;
                self.refresh_set_up();
                self.run_step(window, cx);
            }
            Act::Start => {
                let Some(waiting) = set_up.waiting.clone() else {
                    return;
                };
                settle(set_up.made.folder.clone(), cx);
                self.dismiss_picker(window, cx);
                if let Some((project, chat)) = self.home(&waiting)
                    && (project, chat) != (self.index, self.project().selected)
                {
                    self.act(
                        Command::Chats(chats::Command::Show(project, chat)),
                        window,
                        cx,
                    );
                }
                self.notice.problem = None;
                self.send_waiting(window, cx);
            }
            Act::Leave => {
                let text = format!("The worktree on {} stays as it is.", set_up.name());
                settle(set_up.made.folder.clone(), cx);
                self.setting_up = None;
                self.dismiss_picker(window, cx);
                self.tell(text);
            }
        }
    }

    /// Whether this window's own set-up is in the folder and not decided yet.
    pub(super) fn sets_up(&self, folder: &Path) -> bool {
        let made = self.setting_up.as_ref().map(|s| &s.made);
        made.is_some_and(|made| within(&made.folder, folder))
    }

    /// Drops what can't go on after its folder is gone.
    pub(super) fn forget_set_up(&mut self, folder: &Path) {
        self.setting_up
            .take_if(|s| !s.running() && within(&s.made.folder, folder));
    }
}

/// Shows the newest lines of the command. Returns whether the window is there.
async fn show_output(
    this: &gpui::WeakEntity<Axio>,
    run: &Arc<Run>,
    cx: &mut gpui::AsyncWindowContext,
) -> bool {
    let read = run.clone();
    let lines = cx
        .background_executor()
        .spawn(async move { read.last_lines(LINES) })
        .await;
    this.update(cx, |app, cx| {
        if let Some(set_up) = &mut app.setting_up
            && Arc::ptr_eq(&set_up.run, run)
            && set_up.output != lines
        {
            set_up.output = lines;
            cx.notify();
        }
    })
    .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use changes::worktrees::task;

    fn chosen(files: &[&str], command: &str) -> Setup {
        Setup {
            files: files.iter().map(|name| (*name).to_owned()).collect(),
            command: command.into(),
        }
    }

    /// A project that ignores two of its files, and its main folder.
    fn project() -> (task::fixture::Fixture, PathBuf) {
        let repo = task::fixture::fixture();
        let main = repo
            .0
            .join("two words")
            .join("main")
            .canonicalize()
            .unwrap();
        std::fs::write(main.join(".git/info/exclude"), "*.local\n").unwrap();
        for name in [".env.local", "notes.local"] {
            std::fs::write(main.join(name), "KEY=tide").unwrap();
        }
        (repo, main)
    }

    fn list(chooser: Chooser) -> Picker {
        let mut rows = Rows::default();
        chooser.search(&mut rows, "");
        Picker::with(chooser, rows)
    }

    fn search(picker: &mut Picker, text: &str) {
        let (chooser, rows) = picker.shown_mut::<Chooser>().unwrap();
        chooser.search(rows, text);
    }

    fn labels(picker: &Picker) -> Vec<&str> {
        let entries = picker.matches.iter().map(|&i| &picker.entries[i]);
        entries.map(|e| e.label.as_str()).collect()
    }

    #[test]
    fn each_row_says_what_return_does_to_new_worktrees() {
        let (_repo, main) = project();
        let mut picker = list(Chooser {
            main,
            chosen: chosen(&[".env.local"], "npm ci"),
            damaged: false,
            offered: vec![".env.local".into(), "notes.local".into()],
        });
        let all = [
            "Don’t run npm ci",
            "Don’t copy .env.local",
            "Copy notes.local",
        ];
        assert_eq!(labels(&picker), all);
        assert!(matches!(
            picker.choice(),
            Some(Command::Worktrees(crate::worktrees::Command::ChangeSetUp(
                Change::RunNothing
            )))
        ));
        search(&mut picker, "notes");
        let run = |command: &str| format!("Run {command} in each new worktree");
        let mut wanted = vec!["Copy notes.local".to_owned()];
        wanted.extend(cfg!(unix).then(|| run("notes")));
        assert_eq!(labels(&picker), wanted);
        // What is typed in full is not offered a second time.
        search(&mut picker, ".env.local");
        assert_eq!(labels(&picker), ["Don’t copy .env.local"]);
        search(&mut picker, "npm ci");
        assert_eq!(labels(&picker), ["Don’t run npm ci"]);
        search(&mut picker, "npm install");
        let wanted: Vec<_> = cfg!(unix).then(|| run("npm install")).into_iter().collect();
        assert_eq!(labels(&picker), wanted);
    }

    #[test]
    fn a_typed_path_is_offered_only_if_the_file_is_in_the_project() {
        let (repo, main) = project();
        std::fs::write(repo.0.join("outside.local"), "tide").unwrap();
        std::fs::create_dir(main.join("built")).unwrap();
        std::fs::write(main.join("built/deep.local"), "tide").unwrap();
        let mut picker = list(Chooser {
            main,
            ..Chooser::default()
        });
        search(&mut picker, "built/deep.local");
        assert_eq!(labels(&picker)[0], "Copy built/deep.local");
        for name in ["../../outside.local", "/etc/hosts", "built", "gone.local"] {
            search(&mut picker, name);
            assert!(
                !labels(&picker).iter().any(|l| l.starts_with("Copy")),
                "{name}"
            );
        }
    }

    #[test]
    fn choices_are_kept_for_every_worktree_of_the_project() {
        let ((repo, main), data) = (project(), project::fixture());
        let change = |change| apply(&data, &main, change);
        assert_eq!(planned(Some(&data), &main).unwrap().review(), None);
        change(Change::Copy("notes.local".into())).unwrap();
        change(Change::Copy(".env.local".into())).unwrap();
        let now = change(Change::Run("npm ci".into())).unwrap();
        assert_eq!(now, chosen(&[".env.local", "notes.local"], "npm ci"));
        assert_eq!(load(&data, &main).unwrap(), now);
        // Another worktree of the project gets the same from the main folder.
        let made = task::create(&task::prepare(&main, "tide", "").unwrap()).unwrap();
        let made = made.folder;
        assert!(!made.join(".env.local").exists());
        assert_eq!(planned(Some(&data), &made), planned(Some(&data), &main));
        let plan = planned(Some(&data), &made).unwrap();
        assert_eq!(plan.files.len(), 2);
        assert!(plan.left_out.is_empty() && plan.command == "npm ci");
        change(Change::Skip(".env.local".into())).unwrap();
        change(Change::RunNothing).unwrap();
        assert_eq!(load(&data, &main).unwrap(), chosen(&["notes.local"], ""));
        change(Change::Forget).unwrap();
        assert!(planned(Some(&data), &main).unwrap().is_empty());
        drop(repo);
    }

    #[test]
    fn two_windows_never_lose_a_choice_of_each_other() {
        let ((_repo, main), data) = (project(), project::fixture());
        let all: Vec<_> = (0..8).map(|n| format!("{n}.local")).collect();
        for name in &all {
            std::fs::write(main.join(name), "KEY=tide").unwrap();
        }
        let (data, main) = (&*data, &main);
        std::thread::scope(|scope| {
            for names in all.chunks(4) {
                scope.spawn(move || {
                    for name in names {
                        apply(data, main, Change::Copy(name.clone())).unwrap();
                    }
                });
            }
        });
        assert_eq!(load(data, main).unwrap().files, all);
    }

    #[test]
    fn a_file_that_git_tracks_or_lacks_is_not_kept() {
        let ((_repo, main), data) = (project(), project::fixture());
        let tracked = std::fs::read_dir(&main).unwrap();
        let tracked = tracked
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .find(|name| !name.starts_with(".git") && !name.ends_with(".local"))
            .unwrap();
        for name in [&tracked, "gone.local"] {
            let why = apply(&data, &main, Change::Copy(name.into())).unwrap_err();
            assert!(why.starts_with(&format!("{name} was not added.")), "{why}");
        }
        assert!(load(&data, &main).unwrap().is_empty());
        let full: Vec<_> = (0..FILES).map(|n| format!("{n}.local")).collect();
        let full = Setup {
            files: full,
            command: String::new(),
        };
        let choices = Choices::open(&data, &main).unwrap();
        choices.write(&full).unwrap();
        let why = apply(&data, &main, Change::Copy("notes.local".into())).unwrap_err();
        assert!(why.contains("at most 64"), "{why}");
        assert_eq!(load(&data, &main).unwrap(), full);
    }

    #[test]
    fn unreadable_choices_stop_a_new_worktree_until_they_are_forgotten() {
        let ((_repo, main), data) = (project(), project::fixture());
        apply(&data, &main, Change::Run("npm ci".into())).unwrap();
        let folder = std::fs::read_dir(data.join("desktop/worktrees")).unwrap();
        let folder = folder.last().unwrap().unwrap().path();
        std::fs::write(folder.join("setup.json"), "{}").unwrap();
        assert_eq!(planned(Some(&data), &main), Err(UNREAD));
        let change = Change::Copy("notes.local".into());
        assert_eq!(apply(&data, &main, change), Err(UNREAD.into()));
        let picker = list(Chooser {
            main: main.clone(),
            damaged: true,
            offered: vec!["notes.local".into()],
            ..Chooser::default()
        });
        assert_eq!(labels(&picker), ["Forget what was chosen before"]);
        apply(&data, &main, Change::Forget).unwrap();
        assert!(planned(Some(&data), &main).unwrap().is_empty());
    }

    fn set_up(files: &[&str], command: &str) -> SetUp {
        let (_repo, main) = project();
        let plan = setup::prepare(&main, &chosen(files, command)).unwrap();
        let made = task::create(&task::prepare(&main, "tide", "").unwrap()).unwrap();
        SetUp::new(made, plan, None)
    }

    fn acts(set_up: &SetUp) -> Vec<Act> {
        set_up
            .actions()
            .into_iter()
            .map(|(_, _, act)| act)
            .collect()
    }

    #[test]
    fn the_steps_say_how_far_a_set_up_is() {
        let words = |s: &SetUp| {
            s.steps()
                .into_iter()
                .map(|(_, word)| word)
                .collect::<Vec<_>>()
        };
        let mut both = set_up(&[".env.local", "notes.local"], "npm ci");
        let texts: Vec<_> = both.steps().into_iter().map(|(text, _)| text).collect();
        assert_eq!(
            texts,
            [
                "Create branch and folder",
                "Copy 2 ignored files",
                "Run npm ci"
            ]
        );
        assert_eq!(words(&both), ["Done", "Now…", "Waiting"]);
        assert_eq!(
            both.progress(),
            "Setting up tide, step 2 of 3. Copy 2 ignored files…"
        );
        both.step = Step::Run;
        assert_eq!(words(&both), ["Done", "Done", "Now…"]);
        both.run.cancel();
        assert_eq!(words(&both), ["Done", "Done", "Stopping…"]);
        both.state = State::Failed(CANCELLED.into());
        assert_eq!(words(&both), ["Done", "Done", "Cancelled"]);
        both.state = State::Failed("The command ended with exit code 1.".into());
        assert_eq!(words(&both), ["Done", "Done", "Failed"]);
        assert_eq!(both.title(), "Set-up of tide");
        let one = set_up(&[".env.local"], "");
        assert_eq!(one.steps().len(), 2);
        let run = set_up(&[], "npm ci");
        assert_eq!(run.progress(), "Setting up tide, step 2 of 2. Run npm ci…");
    }

    // The rows change when a step ends, perhaps right under a key press.
    #[test]
    fn the_first_action_never_changes_anything() {
        let mut one = set_up(&[], "npm ci");
        assert_eq!(acts(&one), [Act::Hide, Act::Cancel]);
        one.run.cancel();
        assert_eq!(acts(&one), [Act::Hide]);
        one.state = State::Failed(CANCELLED.into());
        // No prompt waits for this one, so there is none to send.
        assert_eq!(acts(&one), [Act::Hide, Act::Again, Act::Leave]);
        one.state = State::Ready;
        assert_eq!(acts(&one), [Act::Hide, Act::Leave]);
        let mut panel = Picker::with(Steps, one.panel());
        panel.search("");
        assert!(matches!(
            panel.choice(),
            Some(Command::Worktrees(crate::worktrees::Command::SetUpAct(
                Act::Hide
            )))
        ));
    }

    /// What a restart in the middle would find.
    #[test]
    fn a_set_up_that_was_begun_is_noted_until_it_worked() {
        let ((_repo, main), data) = (project(), project::fixture());
        let made = task::create(&task::prepare(&main, "tide", "").unwrap()).unwrap();
        let made = Arc::new(made);
        let noted = || !unfinished::among(&data, &main, &[&made.folder]).is_empty();
        let go = |step, plan: &Plan| carry(step, plan, made.clone(), &Run::default(), &data).0;
        let both = setup::prepare(&main, &chosen(&["notes.local"], "exit 3")).unwrap();
        std::fs::write(main.join("notes.local"), "changed").unwrap();
        go(Step::Copy, &both).unwrap_err();
        assert!(noted(), "before the first copy");
        std::fs::write(main.join("notes.local"), "KEY=tide").unwrap();
        for step in [Step::Copy, Step::Run] {
            assert_eq!(go(step, &both).is_ok(), step == Step::Copy);
            assert!(noted());
        }
        let copies = setup::prepare(&main, &chosen(&["notes.local"], "")).unwrap();
        go(Step::Copy, &copies).unwrap();
        assert!(!noted());
        // Nothing starts that a restart would not know about.
        std::fs::remove_file(made.folder.join("notes.local")).unwrap();
        let (kept, none) = (data.join("desktop"), data.join("moved"));
        std::fs::rename(&kept, none).unwrap();
        std::fs::write(kept, "").unwrap();
        assert_eq!(go(Step::Copy, &copies), Err(UNNOTED.into()));
        assert!(!made.folder.join("notes.local").exists());
    }

    #[test]
    fn no_step_goes_on_in_a_worktree_that_changed_meanwhile() {
        let ((_repo, main), data) = (project(), project::fixture());
        std::fs::create_dir(main.join(".axio")).unwrap();
        std::fs::write(main.join(".axio/local-settings.json"), "{}").unwrap();
        std::fs::write(main.join(".git/info/exclude"), "local*\n*.local\n").unwrap();
        let files = [".axio/local-settings.json", "notes.local"];
        let plan = setup::prepare(&main, &chosen(&files, "echo ran > ran")).unwrap();
        assert_eq!(plan.files.len(), 2, "{:?}", plan.left_out);
        let make =
            |name: &str| Arc::new(task::create(&task::prepare(&main, name, "").unwrap()).unwrap());
        // What Axio copies there itself changes nothing about the answer.
        let (copied, made) = carry(Step::Copy, &plan, make("tide"), &Run::default(), &data);
        assert_eq!(copied, Ok(()));
        assert_eq!(made.unchanged(), Ok(()));
        std::fs::write(made.folder.join("notes.local"), "mine").unwrap();
        let (copied, made) = carry(Step::Copy, &plan, made, &Run::default(), &data);
        assert!(copied.unwrap_err().contains("notes.local"));
        assert_eq!(made.unchanged(), Ok(()));
        // Something else is another matter.
        std::fs::write(made.folder.join(".axio/local-settings.json"), "{ }").unwrap();
        let other = make("other");
        let away = other.folder.with_file_name("away");
        std::fs::rename(&other.folder, &away).unwrap();
        std::fs::create_dir(&other.folder).unwrap();
        for made in [made, other] {
            let folder = made.folder.clone();
            for step in [Step::Copy, Step::Run] {
                let before = std::fs::read_dir(&folder).unwrap().count();
                let (done, _) = carry(step, &plan, made.clone(), &Run::default(), &data);
                assert!(done.is_err());
                assert_eq!(std::fs::read_dir(&folder).unwrap().count(), before);
            }
        }
    }

    #[test]
    fn a_new_set_up_waits_until_the_one_before_is_decided() {
        let (_repo, main) = project();
        let plan = |command| setup::prepare(&main, &chosen(&[], command)).unwrap();
        let mut one = set_up(&[], "npm ci");
        assert_eq!(undecided(None, &plan("npm ci")), None);
        for state in [State::Failed(CANCELLED.into()), State::Ready] {
            one.state = state;
            assert_eq!(undecided(Some(&one), &plan("npm ci")), Some(UNDECIDED));
            // Without anything to set up it stays as it is.
            assert_eq!(undecided(Some(&one), &plan("")), None);
        }
    }

    #[test]
    fn nothing_else_goes_on_while_the_agent_is_about_to_start() {
        let mut one = set_up(&[], "npm ci");
        one.state = State::Ready;
        one.starting = true;
        assert!(one.running());
        assert_eq!(acts(&one), [Act::Hide]);
        one.starting = false;
        assert!(!one.running());
        assert_eq!(acts(&one), [Act::Hide, Act::Leave]);
    }

    #[test]
    fn a_stop_says_that_the_worktree_stays() {
        let one = set_up(&[], "npm ci");
        assert_eq!(
            one.stopped(CANCELLED),
            "Cancelled. The worktree on tide stays, because it may be in use, something was written there or it could not go to the Trash."
        );
        assert_eq!(
            one.stopped("The command ended with exit code 1."),
            "The set-up stopped. The command ended with exit code 1. The worktree on tide stays."
        );
    }
}
