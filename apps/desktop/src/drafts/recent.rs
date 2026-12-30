//! Explicit project shortcuts. Listing names never probes the saved paths.
use super::*;

const FILE: Location = Location("desktop/recent", "projects.json");
const CAP: u64 = 256 * 1024;
const LIMIT: usize = 8;

#[derive(Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: PathBuf,
    pub chat: Option<String>,
    time: u64,
}

#[cfg(test)]
impl Entry {
    pub fn sample() -> Self {
        Self {
            path: "tide".into(),
            chat: None,
            time: 0,
        }
    }
}

pub(super) fn eligible(path: &Path) -> bool {
    path.is_absolute()
        && path.file_name().is_some()
        && path.to_str().is_some_and(|s| {
            s.len() <= 4096 && !s.chars().any(char::is_control) && crate::markdown::clean(s) == s
        })
        && !path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
}

pub(super) fn chat(row: &Value) -> io::Result<Option<String>> {
    match &row["chat"] {
        Value::Null => Ok(None),
        Value::String(id) if session_key(id) => Ok(Some(id.clone())),
        _ => Err(reject()),
    }
}

fn update(
    data: &Path,
    change: Option<(&Path, bool, Option<String>)>,
    // Returns whether it changed the entry.
    edit: impl Fn(&mut Entry) -> bool,
    now: u64,
) -> io::Result<Vec<Entry>> {
    let dir = data.join(FILE.0).join("index");
    let adding = change
        .as_ref()
        .filter(|(_, add, _)| *add)
        .map(|(p, _, _)| *p);
    if let Some(root) = adding {
        if !eligible(root) || root.canonicalize()? != root || !root.is_dir() {
            return Err(reject());
        }
    } else if !dir.join(FILE.1).try_exists()? {
        return Ok(Vec::new());
    }
    let mut store = Store::acquire(data, adding, FILE, dir)?;
    let mut entries = Vec::new();
    let mut changed = false;
    if let Some(doc) = store.document(CAP)? {
        let rows = doc["entries"]
            .as_array()
            .filter(|v| v.len() <= LIMIT)
            .ok_or_else(reject)?;
        for row in rows {
            let path = PathBuf::from(row["path"].as_str().ok_or_else(reject)?);
            let time = row["time"].as_u64().ok_or_else(reject)?;
            let chat = chat(row)?;
            if !eligible(&path) || entries.iter().any(|e: &Entry| e.path == path) {
                return Err(reject());
            }
            if time > now || now - time >= TTL {
                changed = true;
                continue;
            }
            let mut entry = Entry { path, chat, time };
            changed |= edit(&mut entry);
            entries.push(entry);
        }
    }
    if let Some((path, add, chat)) = change {
        let count = entries.len();
        entries.retain(|e| e.path != path);
        changed |= add || count != entries.len();
        if add {
            entries.insert(
                0,
                Entry {
                    path: path.to_owned(),
                    time: now,
                    chat,
                },
            );
            entries.truncate(LIMIT);
        }
    }
    if changed {
        if entries.is_empty() {
            store.erase()?;
        } else {
            let rows: Vec<_> = entries
                .iter()
                .map(|e| json!({"path":e.path,"time":e.time,"chat":e.chat}))
                .collect();
            store.replace(
                &json!({"project":store.id(),"version":1,"entries":rows}),
                CAP,
            )?;
        }
    }
    Ok(entries)
}

pub fn load(data: &Path, now: u64) -> io::Result<Vec<Entry>> {
    update(data, None, |_| false, now)
}

pub fn remember(
    data: &Path,
    path: &Path,
    session: Option<&str>,
    now: u64,
) -> io::Result<Vec<Entry>> {
    update(
        data,
        Some((path, true, session.map(|id| fingerprint(id.as_bytes())))),
        |_| false,
        now,
    )
}

/// Lets go of a chat that is being deleted, and keeps its project's shortcut.
/// Returns whether one led to the chat.
pub(super) fn leave_chat(data: &Path, key: &str, now: u64) -> io::Result<bool> {
    let left = std::cell::Cell::new(false);
    let leave = |entry: &mut Entry| {
        let own = entry.chat.take_if(|chat| chat == key).is_some();
        left.set(left.get() || own);
        own
    };
    update(data, None, leave, now).map(|_| left.get())
}

/// Leads the project's shortcut to a chat again that was not deleted.
pub(super) fn return_to(data: &Path, root: &Path, key: &str, now: u64) -> io::Result<()> {
    let lead = |entry: &mut Entry| {
        let own = entry.path == root && entry.chat.is_none();
        if own {
            entry.chat = Some(key.to_owned());
        }
        own
    };
    update(data, None, lead, now).map(drop)
}

pub fn forget(data: &Path, path: &Path, now: u64) -> io::Result<Vec<Entry>> {
    update(data, Some((path, false, None)), |_| false, now)
}

use crate::{Axio, Context, PromptButton, PromptLevel, Window, saved, work};

// Only the explicitly chosen shortcuts may be probed. Visit the newest
// project last so the workspace opens on it.
pub(super) fn ready(chosen: &[Entry], current: &[Entry]) -> Vec<Entry> {
    chosen
        .iter()
        .rev()
        .filter(|e| {
            current.contains(e)
                && e.path
                    .canonicalize()
                    .is_ok_and(|p| p == e.path && p.is_dir())
        })
        .cloned()
        .collect()
}

impl Axio {
    pub fn resume_all(&mut self, chosen: Vec<Entry>, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(current) = data_dir().and_then(|data| load(&data, now())) else {
            self.fail("Could not read Recent Projects.");
            return;
        };
        let valid = ready(&chosen, &current);
        let mut count = 0;
        for entry in valid {
            let path = entry.path.clone();
            self.resume_project(entry, window, cx);
            count += usize::from(self.project().root == path);
        }
        if count < chosen.len() {
            self.fail(format!(
                "Opened {count} of {} projects. A shortcut expired or a folder is unavailable.",
                chosen.len()
            ));
        } else {
            self.tell(format!("Resumed {count} projects"));
        }
    }
    pub fn remember_project(&mut self, owner: usize, window: &mut Window, cx: &mut Context<Self>) {
        if owner == 0 || self.index != owner || self.decision_pending(window) {
            return;
        }
        let p = self.project();
        let root = p.root.clone();
        let selected = p.selected;
        let session = p.chat().agent.session.clone();
        let mut detail = format!(
            "{}\n\nKeep this folder path on this device for seven days. Resume restores existing drafts and layout. Recover queued follow-ups separately. No task starts automatically. Forget removes only the shortcut.",
            root.display()
        );
        if session.is_some() {
            detail.push_str(" The shortcut will also identify this saved chat.");
        }
        #[cfg(unix)]
        detail.push_str(" The owner-only file is unencrypted.");
        let answer = window.prompt(
            PromptLevel::Info,
            "Remember this project?",
            Some(&detail),
            &[
                PromptButton::cancel("Cancel"),
                PromptButton::new("Remember"),
            ],
            cx,
        );
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let allow = matches!(answer.await, Ok(1));
            let _ = this.update_in(cx, move |app, _, cx| {
                app.confirming = false;
                if !allow
                    || app.index != owner
                    || app.project().root != root
                    || app.project().selected != selected
                    || app.project().chat().agent.session != session
                {
                    return;
                }
                match data_dir().and_then(|d| remember(&d, &root, session.as_deref(), now())) {
                    Ok(rows) => {
                        app.recent = rows;
                        app.tell("Project added to Recent Projects.");
                    }
                    Err(_) => {
                        app.fail("Could not remember this project. Check the local data folder.")
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn forget_recent(&mut self, entry: Entry) {
        match data_dir().and_then(|d| forget(&d, &entry.path, now())) {
            Ok(rows) => {
                self.recent = rows;
                self.tell("Removed the shortcut. Drafts and chats are unchanged.");
            }
            Err(_) => self.fail("Could not remove the project shortcut."),
        }
    }

    pub fn resume_project(&mut self, entry: Entry, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(data) = data_dir() else {
            self.fail("Could not open Recent Projects.");
            return;
        };
        let Ok(rows) = load(&data, now()) else {
            self.fail("Could not read Recent Projects.");
            return;
        };
        self.recent = rows;
        if !self.recent.contains(&entry)
            || !entry.path.canonicalize().is_ok_and(|p| p == entry.path)
        {
            self.fail("This shortcut expired or the folder moved. Open the project again.");
            return;
        }
        self.archived = false;
        self.input = None;
        if let Some(i) = self.projects.iter().position(|p| p.root == entry.path) {
            self.index = i;
            self.display(window, cx);
            return;
        }
        if !self.open(&entry.path, window, cx) {
            return;
        }
        self.display(window, cx);
        if self.project().recoverable {
            // Preserve the existing scope. Drafts-only users never opt into
            // recording file names and layout by resuming a shortcut.
            let Ok(store) = Store::open(&data, &entry.path, now()) else {
                self.fail("Project opened. Recovery copies are unavailable in this window.");
                return;
            };
            let layout = store.layout.is_some();
            drop(store);
            self.begin_recovery(&data, true, layout, window, cx);
        }
        if let Some(key) = entry.chat.filter(|_| !self.project().loading) {
            self.resume_chat(self.index, key, window, cx);
        }
    }

    pub(super) fn resume_chat(
        &mut self,
        index: usize,
        key: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let p = &mut self.projects[index];
        let selected = p.selected;
        if let Some(chat) = p.work.chats.iter().position(|c| queues::owns(c, &key)) {
            // A turn went on in it, or ended, while Axio was closed.
            p.return_to(chat);
            if self.index == index {
                self.fill_chat(cx);
            }
            return;
        }
        // Only a draft kept with this chat may return to it.
        let returning = Some((selected, key.clone()));
        let own = p.returning == returning;
        p.returning = returning;
        p.awaiting = own.then_some(selected);
        let root = p.root.clone();
        p.loading = true;
        let fetch = cx.background_executor().spawn(async move {
            let exe = work::executable().ok()?;
            let row = saved::selected(&exe, &root, &[key]).ok()?.pop()?;
            if row.state != "ready" {
                return None;
            }
            let page = saved::transcript_selected(&exe, &root, &row.id, None).ok()?;
            Some((row, page))
        });
        cx.spawn_in(window, async move |this, cx| {
            let reply = fetch.await;
            let _ = this.update_in(cx, move |app, window, cx| {
                let visible = app.index == index;
                let can_switch = !visible
                    || (!app.decision_pending(window)
                        && !app.covered()
                        && app.input.is_none()
                        && !app.archived
                        && app.find.surface.is_none()
                        && (own || app.editor.text().is_empty()));
                if visible && own {
                    app.capture_prompt();
                }
                let p = &mut app.projects[index];
                p.loading = false;
                p.awaiting = None;
                p.returning.take_if(|_| reply.is_some() || !own);
                cx.notify();
                let Some((row, page)) = reply else {
                    if app.index == index {
                        app.tell("Project opened. The remembered chat is unavailable.");
                    }
                    return;
                };
                let count = p.work.chats.len();
                let chat = p.restore(row, page.parts);
                if chat != count {
                    return;
                }
                p.work.chats[chat].saved_cursor = Some(page.cursor);
                p.work.chats[chat].saved_recall = page.recall;
                if can_switch
                    && p.selected == selected
                    && !p.work.chats[chat].archived
                    && (own || !p.chat().has_draft())
                    && p.chat().follow_ups.is_empty()
                    && !p.chat().has_messages()
                    && p.chat().agent.session.is_none()
                    && !p.work.busy()
                    && !p.work.panel
                {
                    let collapsed = p.collapsed;
                    if !p.move_draft(chat) {
                        p.choose_chat(chat);
                    }
                    p.collapsed = collapsed;
                    // A background project shares neither the editor nor its focus.
                    if visible {
                        app.fill_chat(cx);
                    }
                }
            });
        })
        .detach();
    }
}
