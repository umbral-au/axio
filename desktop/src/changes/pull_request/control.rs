//! The window's side of pull requests: one look at a time, and
//! only after a click.
use super::{Looked, Pull, Stop, Tools, Trouble, look};
use crate::{Axio, Command, Dock, Project};
use gpui::{App, Context, Window};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

// How long closing waits for a program to end, which takes less.
const LAST: Duration = Duration::from_millis(500);
const BUSY: &str = "Axio is still asking about a pull request. Wait for it or stop it.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Asks GitHub for the pull request of this branch.
    Look,
    /// The same, at a remote the person has named.
    Remote(String),
    Stop,
    /// Types the sign-in into a new terminal tab, for the person to run.
    SignIn,
    CopySignIn,
    Browse,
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
    // The branch that GitHub was asked about.
    branch: Option<String>,
    pull: Option<Pull>,
    // The remote a person chose, and the branch they chose it for.
    remote: Option<(String, String)>,
    pub choices: Vec<String>,
    /// Why the last look failed, until one works.
    pub note: Option<Note>,
}

impl Row {
    /// The pull request, unless the folder has moved to another branch.
    pub fn pull(&self, branch: &str) -> Option<&Pull> {
        self.pull.as_ref().filter(|_| self.knows(branch))
    }

    /// Whether GitHub has said that this branch has none.
    pub fn without(&self, branch: &str) -> bool {
        self.knows(branch) && self.pull.is_none()
    }

    fn knows(&self, branch: &str) -> bool {
        self.branch.as_deref() == Some(branch)
    }

    /// What to offer next. Without a usable `gh` there is only the way to one.
    pub fn offer(&self, branch: &str) -> Option<&'static str> {
        let unusable = self.note.as_ref().is_some_and(|note| note.unusable);
        (!unusable).then_some(if self.knows(branch) {
            "Look again"
        } else {
            SHOW
        })
    }
}

pub const SHOW: &str = "Show pull request";

pub struct Work {
    folder: PathBuf,
    pub says: String,
    pub stop: Stop,
}

#[derive(Default)]
pub struct Pulls {
    rows: BTreeMap<PathBuf, Row>,
    work: Option<Work>,
    // Rises with every look and with everything that makes an answer worthless.
    // An answer to an earlier count is dropped.
    count: u64,
}

impl Pulls {
    pub fn row(&self, folder: &Path) -> Option<&Row> {
        self.rows.get(folder)
    }
    pub fn work(&self, folder: &Path) -> Option<&Work> {
        self.work.as_ref().filter(|work| work.folder == folder)
    }

    fn begin(&mut self, folder: &Path, says: &str) -> (u64, Stop) {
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

    /// Lets go of what belongs to projects that are no longer open.
    pub fn keep(&mut self, open: impl Fn(&Path) -> bool) {
        self.rows.retain(|folder, _| open(folder));
        if let Some(work) = self.work.take_if(|work| !open(&work.folder)) {
            work.stop.now();
            self.count += 1;
        }
    }

    /// Ends the program that still runs, since nobody waits for it now.
    pub fn stop(&mut self) {
        self.count += 1;
        if let Some(work) = self.work.take() {
            work.stop.now();
            work.stop.wait(LAST);
        }
    }
}

impl Drop for Pulls {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The branch that Changes shows, if this folder is in Git.
pub fn branch(project: &Project) -> Option<&str> {
    let snapshot = project.snapshot.as_ref()?.as_ref().ok()?;
    let commit = matches!(
        project.reference.as_deref(),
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
            Action::Stop => {
                if let Some(work) = &mut self.pulls.work {
                    work.stop.now();
                    work.says = "Stopping…".into();
                }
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
            Action::Browse => {
                let pull = self.pulls.row(&folder).and_then(|row| row.pull.as_ref());
                if let Some(address) = pull.and_then(|pull| pull.address.clone()) {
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
        self.pulls.rows.get_mut(folder)?.note.as_mut()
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
        if self.project().dock != Some(Dock::Changes) {
            self.act(Command::Changes, w, cx);
        }
        let folder = self.project().root.clone();
        let row = self.pulls.rows.entry(folder.clone()).or_default();
        row.choices.clear();
        row.note = None;
        let chosen = row.remote.clone();
        let says = "Asking GitHub about this branch…";
        let (count, stop) = self.pulls.begin(&folder, says);
        let root = folder.clone();
        let task = cx
            .background_executor()
            .spawn(async move { look(&Tools::current(), &root, chosen.as_ref(), &stop) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |app, cx| {
                app.keep_pulls();
                if app.pulls.ends(count) {
                    app.looked(folder, result, cx);
                }
            });
        })
        .detach();
    }

    fn looked(&mut self, folder: PathBuf, result: Result<Looked, Trouble>, cx: &mut Context<Self>) {
        cx.notify();
        let here = self.project().root == folder;
        let looked = match result {
            Ok(looked) => looked,
            Err(trouble) => {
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
        let row = self.pulls.rows.entry(folder).or_default();
        row.branch = Some(looked.branch);
        row.pull = looked.pull;
        row.note = None;
    }

    /// Lets go of what belongs to projects that are no longer open.
    pub fn keep_pulls(&mut self) {
        let projects = &self.projects;
        self.pulls
            .keep(|folder| projects.iter().any(|p| p.root == folder));
    }

    /// The same actions as in Changes, for the command list.
    pub fn pull_commands(&self) -> Vec<(String, &'static str, Command)> {
        let p = self.project();
        let Some(branch) = branch(p) else {
            return Vec::new();
        };
        let mut list = Vec::new();
        let mut add = |label: &str, hint, action| {
            list.push((label.into(), hint, Command::PullRequest(action)));
        };
        if self.pulls.work(&p.root).is_some() {
            add("Stop pull request work", "", Action::Stop);
            return list;
        }
        let Some(row) = self.pulls.row(&p.root) else {
            add(SHOW, "GitHub", Action::Look);
            return list;
        };
        match row.offer(branch) {
            Some(SHOW) => add(SHOW, "GitHub", Action::Look),
            Some(_) => add("Look for the pull request again", "GitHub", Action::Look),
            None => {}
        }
        if row.pull(branch).is_some_and(|pull| pull.address.is_some()) {
            add("Open pull request in browser", "", Action::Browse);
        }
        list
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::changes::pull_request::sample;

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
        assert_eq!(row.offer("tide-fix"), Some(SHOW));
    }

    fn tide() -> &'static Path {
        Path::new("tide")
    }

    #[test]
    fn what_github_said_belongs_to_one_branch() {
        let row = Row {
            branch: Some("tide-fix".into()),
            pull: Some(sample()),
            ..Row::default()
        };
        assert_eq!(row.pull("tide-fix").unwrap().number, 12);
        assert_eq!(row.offer("tide-fix"), Some("Look again"));
        assert!(row.pull("other").is_none() && !row.without("other"));
        assert_eq!(row.offer("other"), Some(SHOW));
        let row = Row { pull: None, ..row };
        assert!(row.without("tide-fix"));
    }

    #[test]
    fn a_closed_project_ends_its_look_and_never_comes_back() {
        for closed in [true, false] {
            let mut pulls = Pulls::default();
            pulls.rows.insert(tide().into(), Row::default());
            let (count, stop) = pulls.begin(tide(), "Asking…");
            pulls.keep(|folder| !closed || folder != tide());
            assert_eq!(stop.asked(), closed);
            // Opening the same folder again doesn’t revive the answer.
            pulls.keep(|_| true);
            assert_eq!(pulls.ends(count), !closed);
            assert_eq!(pulls.row(tide()).is_none(), closed);
        }
    }

    #[test]
    fn closing_axio_waits_until_its_programs_have_ended() {
        let mut pulls = Pulls::default();
        let (_, stop) = pulls.begin(tide(), "Asking…");
        let ended = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let tell = ended.clone();
        let work = std::thread::spawn(move || {
            while !stop.asked() {
                std::thread::sleep(Duration::from_millis(2));
            }
            std::thread::sleep(Duration::from_millis(50));
            tell.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        drop(pulls);
        assert!(ended.load(std::sync::atomic::Ordering::SeqCst));
        work.join().unwrap();
    }
}
