//! One choice that lets the next launch open where this window stopped. Only
//! the list of open projects lives here. Drafts and layouts stay in the draft
//! store, under its own lease, limits and expiry.
use super::*;
use crate::agent::{Answer, LABELS};
use crate::project::Chat;
use crate::{Axio, Context, PromptButton, PromptLevel, Window, saved, work};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const FILE: Location = Location("desktop/recent", "projects.json");
const CAP: u64 = 512 * 1024;
const LIMIT: usize = 32;
const DAY: u64 = 24 * 3600;
// Long enough to be away for a weekend.
const SOON: u64 = 4 * DAY;
const WAIT: Duration = Duration::from_secs(10);
const STORAGE: &str = if cfg!(windows) {
    "encrypted for this Windows user"
} else {
    "as unencrypted text that only your account can open"
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Keep {
    Layout,
    Drafts,
    Nothing,
}

// More than a person looks over in the sidebar.
const CHATS: usize = 64;

/// A chat as the last window left it.
#[derive(Clone, PartialEq, Debug)]
pub struct Left {
    pub key: String,
    pub state: Option<&'static str>,
    pub unread: bool,
    time: u64,
}

impl Left {
    fn of(chat: &Chat, time: u64) -> Option<Self> {
        let id = chat.agent.session.as_ref().filter(|_| !chat.archived)?;
        let last = chat.agent.history.last();
        Some(Self {
            key: fingerprint(id.as_bytes()),
            state: last.filter(|_| !chat.agent.running()).map(Answer::label),
            unread: chat.unread,
            time,
        })
    }
    fn json(&self) -> Value {
        json!({"key":self.key,"state":self.state,"unread":self.unread,"time":self.time})
    }
    fn read(row: &Value) -> io::Result<Self> {
        Ok(Self {
            key: row["key"]
                .as_str()
                .filter(|key| session_key(key))
                .ok_or_else(reject)?
                .into(),
            // Another version may have a word that this one does not.
            state: LABELS.into_iter().find(|label| row["state"] == *label),
            unread: row["unread"].as_bool().ok_or_else(reject)?,
            time: row["time"].as_u64().ok_or_else(reject)?,
        })
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Row {
    pub path: PathBuf,
    chat: Option<String>,
    chats: Vec<Left>,
    keep: Keep,
    shown: bool,
    time: u64,
}

impl Row {
    fn json(&self) -> Value {
        let keep = match self.keep {
            Keep::Layout => "layout",
            Keep::Drafts => "drafts",
            Keep::Nothing => "nothing",
        };
        let chats: Vec<_> = self.chats.iter().map(Left::json).collect();
        json!({"path":self.path,"chat":self.chat,"chats":chats,"keep":keep,"shown":self.shown,"time":self.time})
    }
    fn read(row: &Value) -> io::Result<Self> {
        let path = PathBuf::from(row["path"].as_str().ok_or_else(reject)?);
        if !recent::eligible(&path) {
            return Err(reject());
        }
        // Older versions kept only the chat on screen.
        let chats = match &row["chats"] {
            Value::Null => Vec::new(),
            Value::Array(list) if list.len() <= CHATS => {
                list.iter().map(Left::read).collect::<io::Result<_>>()?
            }
            _ => return Err(reject()),
        };
        Ok(Self {
            path,
            chat: recent::chat(row)?,
            chats,
            keep: match row["keep"].as_str() {
                Some("layout") => Keep::Layout,
                Some("drafts") => Keep::Drafts,
                Some("nothing") => Keep::Nothing,
                _ => return Err(reject()),
            },
            shown: row["shown"].as_bool().ok_or_else(reject)?,
            time: row["time"].as_u64().ok_or_else(reject)?,
        })
    }
}

// The file's existence is the choice. Its lease lasts as long as the window,
// so a second copy of the app can neither open nor replace the list.
pub struct Place {
    store: Store,
    rows: Vec<Row>,
    // Set just before a launch opens projects and cleared by the next save.
    // Finding it set means that launch did not survive opening them.
    opening: bool,
    restoring: bool,
    failed: bool,
}

impl Place {
    fn lock(data: &Path) -> io::Result<Self> {
        let store = Store::acquire(data, None, FILE, data.join(FILE.0).join("open"))?;
        Ok(Self {
            store,
            rows: Vec::new(),
            opening: false,
            restoring: false,
            failed: false,
        })
    }

    pub(super) fn create(data: &Path) -> io::Result<Self> {
        let mut place = Self::lock(data)?;
        // Another window may have made the choice since this one opened.
        place.store.unchanged()?;
        place.write(Vec::new(), false)?;
        Ok(place)
    }

    pub(super) fn load(data: &Path, now: u64) -> io::Result<Option<Self>> {
        let dir = data.join(FILE.0).join("open");
        if !dir.join(FILE.1).try_exists()? {
            return Ok(None);
        }
        let mut place = Self::lock(data)?;
        let Some(doc) = place.store.document(CAP)? else {
            return Ok(None);
        };
        place.opening = doc["opening"].as_bool().ok_or_else(reject)?;
        let rows = doc["projects"]
            .as_array()
            .filter(|rows| rows.len() <= LIMIT)
            .ok_or_else(reject)?;
        for row in rows {
            let mut row = Row::read(row)?;
            if place.rows.iter().any(|r| r.path == row.path) {
                return Err(reject());
            }
            // The clock can move back. The next save would lose a row that is
            // left out here, so a later time counts as now.
            row.time = row.time.min(now);
            for chat in &mut row.chats {
                chat.time = chat.time.min(now);
            }
            row.chats.retain(|chat| now - chat.time < TTL);
            if now - row.time < TTL {
                place.rows.push(row);
            }
        }
        Ok(Some(place))
    }

    fn write(&mut self, rows: Vec<Row>, opening: bool) -> io::Result<()> {
        let list: Vec<_> = rows.iter().map(Row::json).collect();
        let doc = json!({"version":1,"project":self.store.id(),"opening":opening,"projects":list});
        self.store.version = self.store.replace(&doc, CAP)?;
        self.rows = rows;
        self.opening = opening;
        Ok(())
    }

    pub(super) fn save(&mut self, mut rows: Vec<Row>, opening: bool) -> io::Result<()> {
        for row in &mut rows {
            let Some(old) = self.rows.iter().find(|old| old.path == row.path) else {
                continue;
            };
            // An open project or chat counts from its last day of use.
            let used = |time: &mut u64, old: u64| {
                if time.saturating_sub(old) < DAY {
                    *time = old;
                }
            };
            used(&mut row.time, old.time);
            for chat in &mut row.chats {
                if let Some(old) = old.chats.iter().find(|old| old.key == chat.key) {
                    used(&mut chat.time, old.time);
                }
            }
        }
        if rows == self.rows && opening == self.opening {
            return Ok(());
        }
        self.write(rows, opening)
    }
}

// The open chats, and those from the last window that nobody opened since.
fn chats(p: &Project, now: u64) -> Vec<Left> {
    let open: Vec<_> = p
        .work
        .chats
        .iter()
        .filter_map(|c| Left::of(c, now))
        .collect();
    let mut all: Vec<_> = p.left.clone();
    all.retain(|left| !open.iter().any(|c| c.key == left.key));
    all.extend(open);
    all.drain(..all.len().saturating_sub(CHATS));
    all
}

/// Whether the next window opens no more projects than these.
pub(super) fn full(projects: &[Project]) -> bool {
    let kept = |p: &&Project| p.absent.is_some() || p.keep.is_some();
    projects.iter().filter(kept).count() >= LIMIT
}

pub(super) fn rows(projects: &[Project], index: usize, now: u64) -> Vec<Row> {
    let mut rows: Vec<_> = projects
        .iter()
        .enumerate()
        .filter_map(|(i, p)| match (&p.absent, p.keep) {
            (Some(row), _) => Some(Row {
                shown: row.shown && index == 0,
                ..row.clone()
            }),
            (None, Some(keep)) => Some(Row {
                path: p.root.clone(),
                chat: p.chat_key(),
                chats: chats(p, now),
                keep,
                shown: i == index,
                time: now,
            }),
            _ => None,
        })
        .collect();
    rows.truncate(LIMIT);
    rows
}

type Found = (crate::project::Files, Option<crate::group::Linked>);

// Runs on its own thread, because a dead network share can block a read for
// minutes. Reading the kept files here first means the window later finds
// them in the system's cache, or never opens a folder that is too slow.
pub(super) fn probe(data: &Path, root: &Path) -> io::Result<Found> {
    if root.canonicalize()? != root {
        return Err(reject());
    }
    let files = Project::list(root)?;
    let mut names = Vec::new();
    if Store::available(data, root)
        && let Ok(store) = Store::open(data, root, now())
    {
        names.extend(
            store
                .entries
                .keys()
                .filter_map(|k| k.strip_prefix("f:"))
                .map(str::to_owned),
        );
        names.extend(
            store
                .layout
                .iter()
                .flat_map(|(state, _)| state.names().cloned()),
        );
    }
    for name in names {
        let _ = project::regular(root, &name).and_then(|path| project::read_text(&path));
    }
    Ok((files, crate::group::Linked::read(root)))
}

// Copies of projects that aren't open have no path here, only a folder named
// by a hash. A copy that another window holds stays and is reported.
pub(super) fn erase_copies(data: &Path) -> io::Result<()> {
    let folder = data.join(DRAFT_FILE.0);
    let list = match fs::read_dir(&folder) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        list => list?,
    };
    let mut result = Ok(());
    for item in list {
        let item = item?;
        let dir = item.path();
        let kept = |name| dir.join(name).symlink_metadata().is_ok();
        if item.file_name().to_str().is_some_and(session_key)
            && (kept(DRAFT_FILE.1) || kept("pending"))
            && let Err(e) =
                Store::acquire(data, None, DRAFT_FILE, dir.clone()).and_then(|mut s| s.erase())
        {
            result = Err(e);
        }
    }
    result
}

impl Project {
    pub(super) fn keep_only(&mut self, keep: Keep) {
        self.keep = self.keep.map(|_| keep);
    }

    // Whether a copy could expire before the person comes back to it.
    pub fn expires_soon(&self) -> bool {
        let now = now();
        let soon = |time: u64| now.saturating_sub(time) >= TTL - SOON;
        let mut queues = self.work.chats.iter().map(|c| &c.follow_ups);
        let store = self.drafts.as_ref().and_then(|d| d.store.lock().ok());
        queues.any(|items| items.iter().any(|i| soon(i.queued)))
            || store.is_some_and(|s| s.entries.values().any(|(_, time)| soon(*time)))
    }

    pub(super) fn chat_key(&self) -> Option<String> {
        let session = self.chat().agent.session.as_ref();
        session.map(|id| fingerprint(id.as_bytes())).or_else(|| {
            self.returning
                .as_ref()
                .filter(|(chat, key)| *chat == self.selected && !key.is_empty())
                .map(|(_, key)| key.clone())
        })
    }
}

impl Project {
    /// The saved chat to load, from the draft kept with it or from the list.
    fn left_in(&mut self, row: Option<Row>) -> Option<String> {
        if let Some(row) = row.filter(|_| self.returning.is_none()) {
            // The selected chat had no draft. Others may have. A prompt
            // written here before the saved chat loads goes with it.
            self.selected = 0;
            self.returning = row.chat.map(|key| (0, key));
        }
        let (_, key) = self.returning.clone()?;
        Some(key).filter(|key| !key.is_empty())
    }
}

impl Place {
    /// Whether projects from the last launch are still being opened.
    pub fn reopening(&self) -> bool {
        self.restoring
    }
}

impl Axio {
    // Reserves a slot for each project so they keep their order however long
    // each folder takes. Returns whether to open them now.
    pub fn find_place(&mut self, cx: &mut Context<Self>) -> bool {
        let Ok(data) = data_dir() else { return false };
        match Place::load(&data, now()) {
            Ok(None) => return false,
            Err(_) => {
                self.place_unavailable = true;
                self.tell("Your projects stay with another Axio window, or their list can’t be read. See Settings.");
                return false;
            }
            Ok(Some(place)) => {
                self.projects.extend(place.rows.iter().map(|row| Project {
                    absent: Some(row.clone()),
                    ..Project::default()
                }));
                self.place = Some(place);
            }
        }
        self.watch_place(cx);
        let stopped = self.place.as_ref().is_some_and(|place| place.opening);
        if stopped {
            self.fail("Axio stopped while opening your projects. Choose Open again to retry.");
        }
        !stopped
    }

    /// Adds to the question about a new worktree that it would be left out of
    /// the next window.
    pub fn note_limit(&self, mut question: String) -> String {
        if self.place.is_some() && full(&self.projects) {
            question.push_str(&format!("\n\nAxio opens at most {LIMIT} projects and worktrees again after it closes, and that many are open. This one will not open again by itself. Close another one first to change that."));
        }
        question
    }

    pub fn absent_projects(&self) -> usize {
        let restoring = self.place.as_ref().is_none_or(|place| place.restoring);
        self.projects
            .iter()
            .filter(|p| p.absent.is_some() && !restoring)
            .count()
    }

    pub fn reopen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(data) = data_dir() else { return };
        if self.absent_projects() == 0 {
            return;
        }
        self.mark_opening();
        let mut left: Vec<_> = self
            .projects
            .iter()
            .enumerate()
            .filter_map(|(i, p)| Some((i, p.absent.clone()?)))
            .collect();
        left.sort_by_key(|(_, row)| !row.shown);
        self.place.as_mut().unwrap().restoring = true;
        let (send, answers) = mpsc::channel();
        for (i, row) in &left {
            let (send, data, path, i) = (send.clone(), data.clone(), row.path.clone(), *i);
            std::thread::spawn(move || {
                let _ = send.send((i, probe(&data, &path)));
            });
        }
        cx.spawn_in(window, async move |this, cx| {
            let started = Instant::now();
            let mut told = false;
            while !left.is_empty() && started.elapsed() < WAIT {
                if let Ok((i, answer)) = answers.try_recv() {
                    left.retain(|(slot, _)| *slot != i);
                    if let Ok(found) = answer
                        && this
                            .update_in(cx, |app, window, cx| app.fill(i, found, window, cx))
                            .is_err()
                    {
                        return;
                    }
                } else if !told && started.elapsed() > Duration::from_secs(1) {
                    told = true;
                    let _ = this.update(cx, |app, cx| {
                        app.tell("Waiting for a project folder to respond…");
                        cx.notify();
                    });
                }
                cx.background_executor()
                    .timer(Duration::from_millis(15))
                    .await;
            }
            let _ = this.update(cx, |app, cx| {
                if let Some(place) = &mut app.place {
                    place.restoring = false;
                }
                let skipped: Vec<_> = app
                    .projects
                    .iter()
                    .filter_map(|p| Some(p.absent.as_ref()?.path.display().to_string()))
                    .collect();
                if !skipped.is_empty() {
                    app.fail(format!(
                        "Skipped {}. The folder is missing, moved or not responding. Axio will try again next time it starts.",
                        skipped.join(", ")
                    ));
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn mark_opening(&mut self) {
        let rows = rows(&self.projects, self.index, now());
        if let Some(place) = &mut self.place {
            let _ = place.save(rows, true);
        }
    }

    // The choice may have changed, or the person may have opened this folder,
    // while a worker was reading it.
    fn fill(
        &mut self,
        slot: usize,
        (files, linked): Found,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(row) = self.projects[slot].absent.clone() else {
            return;
        };
        let mut p = Project::with_files(row.path, files);
        p.linked = linked;
        p.check_recovery();
        self.add_project(p, window, cx);
        // Never take the window from someone who has started something else.
        if row.shown
            && self.index == 0
            && !self.decision_pending(window)
            && !self.covered()
            && self.input.is_none()
            && self.find.surface.is_none()
            && self.editor.text().is_empty()
        {
            self.index = slot;
            if let Some(panes) = self.project().panes {
                self.apply_panes(panes);
            }
            self.display(window, cx);
        }
        cx.notify();
    }

    // Puts a newly opened project in the slot that waited for it, or a new one.
    pub fn add_project(
        &mut self,
        mut p: Project,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        p.chat_mut().agent.choice = self.last_choice.clone();
        let slot = self
            .projects
            .iter()
            .position(|other| other.absent.as_ref().is_some_and(|row| row.path == p.root))
            .unwrap_or(self.projects.len());
        let row = if slot == self.projects.len() {
            self.projects.push(p);
            None
        } else {
            let kept = std::mem::replace(&mut self.projects[slot], p);
            // Folders answer in any order. Their first chats keep the order
            // of the last window.
            self.projects[slot].chat_mut().added = kept.chat().added;
            kept.absent
        };
        if let Some(row) = &row {
            self.projects[slot].left.clone_from(&row.chats);
        }
        self.find_chats(slot, cx);
        if self.place.is_none() {
            self.place_turns(slot, window, cx);
            return slot;
        }
        self.keep_copies(
            slot,
            row.as_ref().map_or(Keep::Layout, |r| r.keep),
            window,
            cx,
        );
        self.place_turns(slot, window, cx);
        if let Some(key) = self.projects[slot].left_in(row) {
            self.resume_chat(slot, key, window, cx);
        }
        slot
    }

    // Lists the pinned chats and those the last window had open. Only a click
    // opens one.
    fn find_chats(&self, index: usize, cx: &mut Context<Self>) {
        let p = &self.projects[index];
        let (asked, root) = (p.wanted_chats(), p.root.clone());
        if asked.is_empty() {
            return;
        }
        let (keys, folder) = (asked.clone(), root.clone());
        let found = cx.background_executor().spawn(async move {
            let exe = work::executable().ok()?;
            saved::selected(&exe, &folder, &keys).ok()
        });
        cx.spawn(async move |this, cx| {
            let Some(found) = found.await else { return };
            let _ = this.update(cx, |app, cx| {
                let p = &mut app.projects[index];
                if p.root == root {
                    p.found_chats(&asked, found);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn keep_copies(&mut self, i: usize, keep: Keep, window: &mut Window, cx: &mut Context<Self>) {
        let panes = (keep == Keep::Layout).then(|| self.current_panes());
        let p = &mut self.projects[i];
        let name = p.root.display().to_string();
        let Some(data) = data_dir()
            .ok()
            .filter(|data| recent::eligible(&p.root) && apart(data, &p.root).is_ok())
        else {
            self.fail(format!("Axio can’t return to {name}. Its path is unsupported or it holds Axio’s data folder."));
            return;
        };
        p.keep = Some(keep);
        let watched = p.drafts.is_some();
        let result = match keep {
            Keep::Nothing => return,
            _ if watched => p.set_layout(panes),
            _ => p.enable_recovery(&data, true, panes),
        };
        if result.is_err() {
            self.fail(format!("Drafts in {name} are not being kept. Check for unsaved edits, another window or an unsafe recovery folder."));
        } else if !watched {
            if let Some(drafts) = &mut self.projects[i].drafts {
                drafts.shared = true;
            }
            self.watch_drafts(i, window, cx);
        }
    }

    pub(super) fn save_place(&mut self) {
        let rows = rows(&self.projects, self.index, now());
        let Some(place) = &mut self.place else { return };
        let failed = place.save(rows, false).is_err();
        if failed && !std::mem::replace(&mut place.failed, failed) {
            self.fail("Could not save which projects are open. Check the data folder.");
        } else {
            place.failed = failed;
        }
    }

    // Saves for the last time. The window clears its projects after this.
    pub fn close_place(&mut self) {
        self.save_place();
        self.place = None;
    }

    fn watch_place(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                let open = this.update(cx, |app, _| {
                    app.save_place();
                    app.place.is_some()
                });
                if !open.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    /// What closing says about keeping the work instead of losing it, while
    /// that is off and would help.
    pub fn keep_offer(&self) -> Option<String> {
        let data = data_dir().ok()?;
        let helps = self
            .projects
            .iter()
            .any(|p| p.unkept() && !p.root.as_os_str().is_empty());
        (helps && self.place.is_none() && !self.place_unavailable).then(|| {
            format!(
                "Keep and quit copies the drafts and edits in your projects first. Each time Axio starts, it then opens the same projects, chats and layout. The copies are stored {STORAGE}, in {}, for seven days. Likely secrets are skipped, but some can still be saved. You can turn this off in Settings.",
                data.display()
            )
        })
    }

    /// Turns on opening where this window stopped, then closes as usual. That
    /// asks again about anything without a copy.
    pub fn keep_and_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Ok(data) = data_dir() else { return false };
        if self.place.is_none() {
            self.start_place(&data, window, cx);
        }
        self.place.is_some() && self.may_close(window, cx)
    }

    pub fn keep_place(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.decision_pending(window) {
            return;
        }
        let Ok(data) = data_dir() else {
            self.fail("Axio needs an absolute data folder.");
            return;
        };
        let on = self.place.is_some();
        let unavailable = self.place_unavailable;
        let (title, detail, choices) = if on {
            (
                "Stop opening where you left off?",
                "Axio will open to the start screen and delete its list of open projects. Your open work stays in this window.\n\nAxio stops copying drafts and layouts, except in projects where you chose Draft Recovery yourself since they opened. The copies it has made expire after seven days.\n\nDelete copies also removes the drafts and layouts Axio has kept for every project, including any you turned on with Draft Recovery.".to_owned(),
                vec!["Turn off and delete copies", "Turn off, keep copies"],
            )
        } else if unavailable {
            (
                "Delete the list of open projects?",
                "Another Axio window is using the list, or it can’t be read. Close other windows first. Deleting it turns off opening where you left off. Drafts and layouts stay on disk.".to_owned(),
                vec!["Delete list"],
            )
        } else {
            (
                "Open where you left off?",
                format!(
                    "Each time Axio starts, it will open the same projects with the chat, tabs, layout and unsent drafts you had. It never sends a prompt or starts an agent or terminal.\n\n\
                     For every project you open, Axio will keep its folder path, open file names, pane sizes, which chats were open and how each ended, unsent prompts and unsaved edits. They are stored {STORAGE}, in {}.\n\n\
                     Each copy expires after seven days without a change and is deleted when Axio next opens that project. Likely secrets are skipped, but some can still be saved. Quitting won’t ask about work with a recent copy.\n\n\
                     Turn this off or delete the copies in Settings.",
                    data.display()
                ),
                vec!["Open where I left off"],
            )
        };
        let mut buttons = vec![PromptButton::cancel(if on || unavailable {
            "Cancel"
        } else {
            "Not now"
        })];
        buttons.extend(choices.into_iter().map(PromptButton::new));
        let answer = window.prompt(PromptLevel::Info, title, Some(&detail), &buttons, cx);
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let choice = answer.await.unwrap_or(0);
            let _ = this.update_in(cx, |app, window, cx| {
                app.confirming = false;
                if choice != 0 && app.place.is_some() == on {
                    app.capture();
                    if on {
                        app.leave_place(&data, choice == 1);
                    } else if unavailable {
                        app.delete_place(&data);
                    } else {
                        app.start_place(&data, window, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn start_place(&mut self, data: &Path, window: &mut Window, cx: &mut Context<Self>) {
        match Place::create(data) {
            Err(_) => {
                self.fail("Nothing was turned on. Check the data folder and any other window.");
                return;
            }
            Ok(place) => self.place = Some(place),
        }
        self.tell("Axio will open where you left off.");
        for i in 1..self.projects.len() {
            let p = &self.projects[i];
            if p.root.as_os_str().is_empty() {
                continue;
            }
            // Older copies join the project without moving the person's view.
            let (chat, active, dock) = (p.selected, p.active.clone(), p.dock);
            self.keep_copies(i, Keep::Layout, window, cx);
            let p = &mut self.projects[i];
            p.selected = chat;
            p.active = active.or(p.active.take());
            p.dock = dock.or(p.dock);
            p.returning = None;
        }
        self.save_place();
        self.watch_place(cx);
        self.display(window, cx);
    }

    fn leave_place(&mut self, data: &Path, delete: bool) {
        let place = self.place.as_mut().unwrap();
        if place.store.erase().is_err() {
            self.fail("Could not turn this off. Check the data folder.");
            return;
        }
        self.place = None;
        let mut result = Ok(());
        for p in &mut self.projects {
            p.keep = None;
            p.absent = None;
            p.returning = None;
            if p.root.as_os_str().is_empty() {
                continue;
            }
            result = result.and(if delete {
                p.forget(data)
            } else {
                p.stop_shared_copies(data)
            });
        }
        if delete {
            result = result.and(erase_copies(data));
        }
        if result.is_err() && !delete {
            self.fail("Turned off. Some of the latest changes could not be copied first. They are still open in this window.");
        } else if result.is_err() {
            self.fail("Turned off, but some copies could not be deleted. Close other Axio windows and use Draft Recovery in that project.");
        } else if delete {
            self.tell("Turned off. Copies deleted. Open work kept in this window.");
        } else {
            self.tell(
                "Turned off. Use Draft Recovery in a project to recover or delete its copies.",
            );
        }
    }

    fn delete_place(&mut self, data: &Path) {
        if Place::lock(data)
            .and_then(|mut place| place.store.erase())
            .is_err()
        {
            self.fail("The list is still in use or can’t be deleted. Close other Axio windows.");
            return;
        }
        self.place_unavailable = false;
        self.tell("List deleted.");
    }
}

#[cfg(test)]
mod tests;
