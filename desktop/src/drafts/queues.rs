// Queued follow-ups have their own consent, file and lease, so draft recovery
// never keeps them. Recovery only refills a queue and pauses it. Nothing here
// can load a message into the composer or send it.
use super::*;
use crate::project::{Chat, FollowUp, MAX_FOLLOW_UPS};
use crate::{Axio, Context, PromptButton, PromptLevel, Window};
#[cfg(test)]
mod tests;

const FILE: Location = Location("desktop/queues", "queues.json");
const SAVED: &str = "On";
const SKIPPED: &str = "Some not saved";
const FAILED: &str = "Not saving";
const STALE: &str = "Could not update the follow-up copies. Save important text separately.";

#[derive(Clone, PartialEq)]
pub(super) struct Row {
    // A fingerprint of the saved chat's ID. A chat without one is never
    // matched by position or title. Its queue opens in a separate chat.
    chat: Option<String>,
    items: Vec<FollowUp>,
}

pub struct Queues {
    store: Store,
    saved: Vec<Row>,
    // Recovered queues whose saved chat is not open in this window.
    waiting: Vec<Row>,
    skipped: usize,
    failed: bool,
    lease: Arc<()>,
}

fn expired(item: &FollowUp, now: u64) -> bool {
    now.saturating_sub(item.queued) >= TTL
}

fn read(doc: &Value, now: u64) -> io::Result<Vec<Row>> {
    let (mut rows, mut count, mut bytes) = (Vec::<Row>::new(), 0, 0);
    for row in doc["queues"].as_array().ok_or_else(reject)? {
        let chat = match &row["chat"] {
            Value::Null => None,
            Value::String(key)
                if key.len() == 64
                    && key.bytes().all(|b| b.is_ascii_hexdigit())
                    && rows.iter().all(|r| r.chat.as_ref() != Some(key)) =>
            {
                Some(key.clone())
            }
            _ => return Err(reject()),
        };
        let mut items = Vec::new();
        for item in row["items"].as_array().ok_or_else(reject)? {
            let text = item["text"].as_str().ok_or_else(reject)?;
            let queued = item["queued"].as_u64().ok_or_else(reject)?;
            count += 1;
            bytes += text.len();
            if text.trim().is_empty()
                || text.len() > 65536
                || queued > now
                || count > MAX_COUNT
                || bytes > MAX_BYTES
            {
                return Err(reject());
            }
            items.push(FollowUp::new(text, queued));
        }
        if items.is_empty() || items.len() > MAX_FOLLOW_UPS {
            return Err(reject());
        }
        rows.push(Row { chat, items });
    }
    Ok(rows)
}

fn write(store: &mut Store, rows: &[Row]) -> io::Result<()> {
    store.unchanged()?;
    if rows.is_empty() {
        store.remove(FILE.1)?;
        store.version = None;
        return Ok(());
    }
    let rows: Vec<_> = rows
        .iter()
        .map(|row| {
            let items: Vec<_> = row
                .items
                .iter()
                .map(|i| json!({"text":&*i.text,"queued":i.queued}))
                .collect();
            json!({"chat":row.chat,"items":items})
        })
        .collect();
    let doc = json!({"version":1,"project":store.id(),"queues":rows});
    store.version = store.replace(&doc, MAX_DISK)?;
    Ok(())
}

fn open(data: &Path, root: &Path, now: u64) -> io::Result<(Store, Vec<Row>)> {
    let mut store = Store::lock_at(data, root, FILE)?;
    let Some(doc) = store.document(MAX_DISK)? else {
        return Ok((store, Vec::new()));
    };
    let all = read(&doc, now)?;
    let mut rows = all.clone();
    for row in &mut rows {
        row.items.retain(|i| !i.private && !expired(i, now));
    }
    rows.retain(|row| !row.items.is_empty());
    if rows != all || rows.is_empty() {
        write(&mut store, &rows)?;
    }
    Ok((store, rows))
}

// Returns the rows to keep and how many open follow-ups they leave out.
fn collect(saved: &[Row], waiting: &[Row], chats: &[Chat], now: u64) -> (Vec<Row>, usize) {
    let mut rows = waiting.to_vec();
    for chat in chats.iter().filter(|c| !c.follow_ups.is_empty()) {
        let key = chat
            .agent
            .session
            .as_ref()
            .map(|id| fingerprint(id.as_bytes()))
            // Two queues never claim one chat.
            .filter(|key| rows.iter().all(|r| r.chat.as_ref() != Some(key)));
        rows.push(Row {
            chat: key,
            items: chat.follow_ups.iter().cloned().collect(),
        });
    }
    // Out of space, copies the user already has stay ahead of new ones.
    let fresh = |item: &FollowUp| {
        !saved
            .iter()
            .flat_map(|r| &r.items)
            .any(|old| old.queued == item.queued && old.text == item.text)
    };
    let mut order: Vec<_> = rows
        .iter()
        .enumerate()
        .flat_map(|(r, row)| {
            row.items
                .iter()
                .enumerate()
                .map(move |(i, item)| (r, i, item))
        })
        .map(|(r, i, item)| (fresh(item), item.queued, r, i))
        .collect();
    order.sort_unstable();
    let (mut count, mut bytes) = (0, 0);
    let mut skipped = std::collections::BTreeSet::new();
    for (_, _, r, i) in order {
        let item = &rows[r].items[i];
        if item.private
            || expired(item, now)
            || count == MAX_COUNT
            || bytes + item.text.len() > MAX_BYTES
        {
            skipped.insert((r, i));
        } else {
            count += 1;
            bytes += item.text.len();
        }
    }
    for (r, row) in rows.iter_mut().enumerate() {
        let mut i = 0..;
        row.items
            .retain(|_| !skipped.contains(&(r, i.next().unwrap())));
    }
    rows.retain(|row| !row.items.is_empty());
    (rows, skipped.len())
}

impl Queues {
    pub(super) fn contains(&self, item: &FollowUp) -> bool {
        self.saved.iter().any(|row| row.items.contains(item))
    }

    // Whether every message like `item` has a copy. The same text can wait in
    // two chats, and then nobody can tell whose copy one is.
    fn covers(&self, item: &FollowUp, chats: &[Chat]) -> bool {
        let like = |rows: &[Row]| {
            let items = rows.iter().flat_map(|row| &row.items);
            items.filter(|i| *i == item).count()
        };
        let open = chats.iter().flat_map(|chat| &chat.follow_ups);
        like(&self.saved) >= like(&self.waiting) + open.filter(|i| *i == item).count()
    }

    fn save(&mut self, chats: &mut [Chat], now: u64) -> io::Result<usize> {
        let result = self.update(chats, now);
        self.failed = result.is_err();
        self.skipped = *result.as_ref().unwrap_or(&self.skipped);
        result
    }

    fn update(&mut self, chats: &mut [Chat], now: u64) -> io::Result<usize> {
        // An unchanged queue must not claim a copy that is no longer there.
        self.store.unchanged()?;
        let open = chats.iter_mut().flat_map(|c| &mut c.follow_ups);
        for item in self
            .waiting
            .iter_mut()
            .flat_map(|r| &mut r.items)
            .chain(open)
        {
            // A clock that moved back would make the whole file unreadable.
            item.queued = item.queued.min(now);
        }
        for row in &mut self.waiting {
            row.items.retain(|i| !expired(i, now));
        }
        self.waiting.retain(|row| !row.items.is_empty());
        let (rows, skipped) = collect(&self.saved, &self.waiting, chats, now);
        if rows != self.saved {
            write(&mut self.store, &rows)?;
            self.saved = rows;
        }
        Ok(skipped)
    }
}

fn refill(chat: &mut Chat, items: Vec<FollowUp>) {
    if items.is_empty() {
        return;
    }
    // These can be days old, so they never go out by themselves.
    chat.flow = crate::work::queue::Flow::Held;
    for item in items.into_iter().rev() {
        chat.follow_ups.push_front(item);
    }
    // An open list names the rows from before.
    chat.queue_version = Arc::default();
}

pub(super) fn owns(chat: &Chat, key: &str) -> bool {
    chat.agent
        .session
        .as_ref()
        .is_some_and(|id| fingerprint(id.as_bytes()) == key)
}

impl Project {
    // Prunes expired copies and reports the rest. It never restores one.
    pub(super) fn check_queues(&mut self, data: &Path, now: u64) {
        self.queues_found = FILE.available(data, &self.root)
            && (open(data, &self.root, now).is_err() || FILE.available(data, &self.root));
    }

    // Returns the follow-ups put in a queue and those waiting for their chat.
    pub(crate) fn enable_queues(
        &mut self,
        data: &Path,
        recover: bool,
        now: u64,
    ) -> io::Result<(usize, usize)> {
        if self.queues.is_some() {
            return Err(reject());
        }
        let (store, rows) = open(data, &self.root, now)?;
        if !recover && !rows.is_empty() {
            // Another window can save copies after this folder was opened.
            self.queues_found = true;
            return Err(reject());
        }
        let owner = |row: &Row| {
            let key = row.chat.as_ref()?;
            self.work.chats.iter().position(|c| owns(c, key))
        };
        let owners: Vec<_> = rows.iter().map(owner).collect();
        // Check every destination before changing one.
        if rows.iter().zip(&owners).any(|(row, owner)| {
            owner.is_some_and(|i| {
                self.work.chats[i].follow_ups.len() + row.items.len() > MAX_FOLLOW_UPS
            })
        }) {
            return Err(reject());
        }
        let saved = rows.clone();
        let mut waiting = Vec::new();
        let mut restored = 0;
        for (row, owner) in rows.into_iter().zip(owners) {
            if owner.is_none() && row.chat.is_some() {
                waiting.push(row);
                continue;
            }
            restored += row.items.len();
            match owner {
                Some(i) => refill(&mut self.work.chats[i], row.items),
                None => self.separate(row.items),
            }
        }
        let held = waiting.iter().map(|r| r.items.len()).sum();
        self.queues_found = false;
        self.queues = Some(Queues {
            store,
            saved,
            waiting,
            skipped: 0,
            failed: false,
            lease: Arc::default(),
        });
        Ok((restored, held))
    }

    // Leaves the selected chat and its composer alone.
    fn separate(&mut self, items: Vec<FollowUp>) {
        let mut chat = Chat {
            title: "Recovered follow-ups".into(),
            ..Default::default()
        };
        chat.agent.choice = self.chat().agent.choice.clone();
        refill(&mut chat, items);
        self.work.chats.push(chat);
    }

    // Opens queues whose saved chat may be gone, so their text stays reachable.
    pub(super) fn separate_queues(&mut self, now: u64) -> usize {
        let Some(active) = &mut self.queues else {
            return 0;
        };
        let mut opened = 0;
        for mut row in std::mem::take(&mut active.waiting) {
            row.items.retain(|i| !expired(i, now));
            if !row.items.is_empty() {
                opened += row.items.len();
                self.separate(row.items);
            }
        }
        opened
    }

    // For the saved chat being opened, after the user chose to recover.
    pub fn attach_queue(&mut self, chat: &mut Chat, key: &str, now: u64) {
        let Some(active) = &mut self.queues else {
            return;
        };
        if let Some(i) = active
            .waiting
            .iter()
            .position(|r| r.chat.as_deref() == Some(key))
        {
            let mut items = active.waiting.remove(i).items;
            items.retain(|i| !expired(i, now));
            refill(chat, items);
        }
    }

    // Returns how many open follow-ups have no copy.
    pub fn save_queues(&mut self, now: u64) -> io::Result<usize> {
        match &mut self.queues {
            Some(active) => active.save(&mut self.work.chats, now),
            None => Ok(0),
        }
    }

    /// Saves the queues and tells whether the copy has the next message of
    /// chat `n`, if it is one that Axio copies.
    pub fn next_is_copied(&mut self, n: usize) -> bool {
        let saved = self.save_queues(now());
        match (&self.queues, self.work.chats[n].follow_ups.front()) {
            (Some(queues), Some(item)) => {
                item.private || saved.is_ok() && queues.covers(item, &self.work.chats)
            }
            _ => true,
        }
    }

    /// How many follow-ups of a chat the user has not chosen to recover.
    pub(super) fn unrecovered(&self, data: &Path, key: &str, now: u64) -> io::Result<usize> {
        if self.queues.is_some() || !FILE.available(data, &self.root) {
            return Ok(0);
        }
        let (_, rows) = open(data, &self.root, now)?;
        let mut own = rows.iter().filter(|row| row.chat.as_deref() == Some(key));
        Ok(own.next().map_or(0, |row| row.items.len()))
    }

    /// Forgets the follow-ups of a chat that is no longer in the window.
    /// Returns those that the user has not chosen to recover.
    pub(super) fn drop_queue(
        &mut self,
        data: &Path,
        key: &str,
        now: u64,
    ) -> io::Result<Option<Row>> {
        if self.queues.is_some() {
            return self.save_queues(now).map(|_| None);
        }
        if !FILE.available(data, &self.root) {
            return Ok(None);
        }
        let (mut store, mut rows) = open(data, &self.root, now)?;
        let at = rows.iter().position(|row| row.chat.as_deref() == Some(key));
        let own = at.map(|at| rows.remove(at));
        if own.is_some() {
            write(&mut store, &rows)?;
        }
        self.queues_found = !rows.is_empty();
        Ok(own)
    }

    pub(super) fn return_queue(&mut self, data: &Path, row: Row, now: u64) -> io::Result<()> {
        let (mut store, mut rows) = open(data, &self.root, now)?;
        rows.push(row);
        write(&mut store, &rows)?;
        self.queues_found = true;
        Ok(())
    }

    pub fn remove_follow_up(&mut self, item: &project::Queued) -> Result<(), &'static str> {
        if !self.chat().contains_queued(item) {
            return Err("The queue changed. Review it again.");
        }
        self.take_queued(self.selected, item.index).map(drop)
    }

    // Removes the recovery copy first. After a crash, a message that was sent
    // must not come back.
    pub fn take_queued(&mut self, chat: usize, at: usize) -> Result<FollowUp, &'static str> {
        let taken = self.work.chats[chat].follow_ups.remove(at).unwrap();
        let saved = self.save_queues(now());
        let chat = &mut self.work.chats[chat];
        if saved.is_err() {
            chat.follow_ups.insert(at, taken);
            return Err("Follow-up kept. Could not update the queue recovery copy.");
        }
        chat.queue_version = Arc::default();
        Ok(taken)
    }

    // Call before discarding chats. Later saves are refused, so an emptied
    // window cannot delete the copies.
    pub fn close_queues(&mut self, now: u64) -> io::Result<usize> {
        let result = self.save_queues(now);
        if let Some(active) = &mut self.queues {
            active.store.closed = true;
        }
        result
    }

    // Finds out whether deletion can succeed before anything is deleted.
    pub(super) fn preflight_queues(&self, data: &Path) -> io::Result<Option<Store>> {
        if let Some(active) = &self.queues {
            active.store.preflight_erase()?;
        } else if FILE.available(data, &self.root) {
            let store = Store::lock_at(data, &self.root, FILE)?;
            store.preflight_erase()?;
            return Ok(Some(store));
        }
        Ok(None)
    }

    pub(super) fn erase_queues(&mut self, inactive: Option<Store>) -> io::Result<()> {
        if let Some(active) = &mut self.queues {
            active.store.erase()?;
        } else if let Some(mut store) = inactive {
            store.erase()?;
        }
        self.queues = None;
        self.queues_found = false;
        Ok(())
    }

    pub(super) fn forget_queues(&mut self, data: &Path) -> io::Result<()> {
        let inactive = self.preflight_queues(data)?;
        self.erase_queues(inactive)
    }

    pub fn loses_follow_ups(&self) -> bool {
        self.work.chats.iter().any(|c| !c.follow_ups.is_empty())
            && self
                .queues
                .as_ref()
                .is_none_or(|q| q.failed || q.skipped > 0)
    }

    pub fn waiting_follow_ups(&self, chat: Option<&str>) -> usize {
        let Some(active) = &self.queues else { return 0 };
        if active.waiting.is_empty() {
            return 0;
        }
        active
            .waiting
            .iter()
            .filter(|row| chat.is_none() || row.chat.as_deref() == chat)
            .map(|row| row.items.len())
            .sum()
    }

    pub fn queue_summary(&self) -> String {
        let state = self.queue_recovery();
        match self.waiting_follow_ups(None) {
            0 => state.into(),
            n => format!("{state} · {n} waiting"),
        }
    }

    pub fn queue_recovery(&self) -> &'static str {
        match &self.queues {
            Some(q) if q.failed => FAILED,
            Some(q) if q.skipped > 0 => SKIPPED,
            Some(_) => SAVED,
            None if self.queues_found => "Copies found",
            None => "Off",
        }
    }
}

fn count(n: usize) -> String {
    format!("{n} follow-up{}", if n == 1 { "" } else { "s" })
}

#[derive(Clone, Copy)]
enum Choice {
    Cancel,
    Enable,
    Separate,
    Forget,
}

impl Axio {
    // Saves at once. After a crash, a loaded follow-up must not come back and
    // a new one must not be missing.
    pub fn tell_queue(&mut self, done: &str) {
        let p = self.project_mut();
        let on = p.queues.is_some();
        match p.save_queues(now()) {
            Err(_) => self.fail(format!("{done} {STALE}")),
            Ok(0) if on => self.tell(format!("{done} Recovery copy updated.")),
            Ok(0) => self.tell(done),
            Ok(n) => self.tell(format!("{done} {} not saved for recovery.", count(n))),
        }
    }

    pub fn manage_queues(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.decision_pending(window) {
            return;
        }
        if self.index == 0 {
            self.fail("Open a project first.");
            return;
        }
        let i = self.index;
        let p = self.project();
        let root = p.root.clone();
        let found = p.queues_found;
        let waiting = |p: &Project| p.queues.as_ref().map(|_| p.waiting_follow_ups(None));
        let held = waiting(p);
        let storage = if cfg!(windows) {
            "encrypted for this Windows user"
        } else {
            "as unencrypted text"
        };
        let consent = format!(
            "Store this project’s queued follow-ups {storage} in Axio’s data folder. \
             This is separate from draft recovery and applies to this window. \
             Each copy expires seven days after you queue it. Expired copies are removed \
             while this is on or when you next open the project. \
             Large or sensitive follow-ups may be skipped. Some secrets can still be saved.\n\n\
             Loading or sending a follow-up removes its copy. A queue with recovered \
             follow-ups stays paused until you start it. Other queued follow-ups still send \
             in order after a turn finishes."
        );
        let (title, detail, choices) = match held {
            Some(n) => {
                let mut choices = vec![
                    (Choice::Cancel, "Cancel"),
                    (Choice::Forget, "Turn off and delete"),
                ];
                let mut detail =
                    "Turning this off deletes the saved copies. Follow-ups in open chats stay in this window."
                        .to_owned();
                if n > 0 {
                    choices.push((Choice::Separate, "Open in new chats"));
                    detail.push_str(&format!(
                        "\n\nWaiting for a saved chat to open: {}. Turning this off deletes that text too. \
                         Open it in new chats if a saved chat is gone.",
                        count(n)
                    ));
                }
                ("Manage follow-up recovery", detail, choices)
            }
            None if found => (
                "Recover queued follow-ups?",
                format!(
                    "Each queue returns to its own saved chat when that chat is open. \
                     Queues from unsaved chats open in new chats. Your current drafts stay as they are.\n\n{consent}"
                ),
                vec![
                    (Choice::Cancel, "Cancel"),
                    (Choice::Enable, "Recover follow-ups"),
                    (Choice::Forget, "Delete copies"),
                ],
            ),
            None => (
                "Keep queued follow-ups on this device?",
                consent,
                vec![
                    (Choice::Cancel, "Cancel"),
                    (Choice::Enable, "Keep follow-ups"),
                ],
            ),
        };
        let message = format!("{}\n\n{detail}", root.display());
        let buttons: Vec<_> = choices
            .iter()
            .map(|(choice, label)| match choice {
                Choice::Cancel => PromptButton::cancel(*label),
                _ => PromptButton::new(*label),
            })
            .collect();
        let decision = window.prompt(PromptLevel::Warning, title, Some(&message), &buttons, cx);
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let picked = decision.await.unwrap_or(0);
            let _ = this.update_in(cx, move |app, window, cx| {
                app.confirming = false;
                let p = app.project();
                if app.index != i || p.root != root || p.queues_found != found || waiting(p) != held
                {
                    return;
                }
                let choice = choices.get(picked).map_or(Choice::Cancel, |c| c.0);
                app.apply_queue_choice(choice, window, cx);
                window.set_window_edited(app.projects.iter().any(Project::dirty));
                cx.notify();
            });
        })
        .detach();
    }

    fn apply_queue_choice(&mut self, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(data) = data_dir() else {
            self.fail("Axio needs an absolute data folder for recovery.");
            return;
        };
        match choice {
            Choice::Cancel => {}
            Choice::Separate => {
                let n = self.project_mut().separate_queues(now());
                self.tell_queue(&format!("Opened {} in new chats.", count(n)));
            }
            Choice::Forget => match self.project_mut().forget_queues(&data) {
                Ok(()) => self.tell("Follow-up recovery off. Copies deleted. Open queues kept."),
                Err(_) => self.fail(
                    "Could not delete follow-up copies. Check the folder and any other open window.",
                ),
            },
            Choice::Enable => {
                let recover = self.project().queues_found;
                match self.project_mut().enable_queues(&data, recover, now()) {
                    Err(_) => self.fail(
                        "Follow-up recovery is unchanged. Check for another window, a full queue or an unsafe data folder.",
                    ),
                    Ok((restored, waiting)) => {
                        let mut done = if restored + waiting == 0 {
                            "Keeping queued follow-ups for this project.".to_owned()
                        } else {
                            format!("Recovered {}. Nothing sent.", count(restored))
                        };
                        if waiting > 0 {
                            done.push_str(&format!(
                                " Load saved chats to find {} waiting.",
                                count(waiting)
                            ));
                        }
                        self.tell_queue(&done);
                        self.watch_queues(window, cx);
                    }
                }
            }
        }
    }

    // Queue commands save at once. This covers what changes without one: a new
    // chat receiving its ID, and copies reaching their expiry.
    fn watch_queues(&self, window: &mut Window, cx: &mut Context<Self>) {
        let i = self.index;
        let Some(active) = &self.project().queues else {
            return;
        };
        let lease = Arc::downgrade(&active.lease);
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(2))
                    .await;
                let live = this.update_in(cx, |app, _, cx| {
                    let p = &mut app.projects[i];
                    if lease.strong_count() == 0 || p.queues.as_ref().is_none_or(|q| q.store.closed)
                    {
                        return false;
                    }
                    let before = p.queue_recovery();
                    let waiting = p.waiting_follow_ups(None);
                    let _ = p.save_queues(now());
                    let state = p.queue_recovery();
                    if state != before || p.waiting_follow_ups(None) != waiting {
                        cx.notify();
                    }
                    if state != before {
                        if state == FAILED {
                            app.fail(STALE);
                        } else if state == SKIPPED && i == app.index {
                            app.tell("Some queued follow-ups no longer have a recovery copy.");
                        }
                    }
                    true
                });
                if !matches!(live, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }
}
