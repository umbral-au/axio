// Local preferences only. Session logs and generated chat labels never enter this file.
use super::*;
use crate::project::Chat;
use crate::saved::Saved;

const LIMIT: u64 = 256 * 1024;

#[derive(Clone)]
struct Preference {
    pinned: bool,
    archived: bool,
    title: String,
    changed: u64,
}

impl Preference {
    fn read(row: &Value, updated: u64) -> io::Result<Self> {
        let title = row["title"].as_str().ok_or_else(reject)?;
        let changed = row["changed"].as_u64().ok_or_else(reject)?;
        if changed > updated || !valid_title(title) || row.as_object().is_none_or(|o| o.len() != 4)
        {
            return Err(reject());
        }
        Ok(Self {
            title: title.into(),
            pinned: row["pinned"].as_bool().ok_or_else(reject)?,
            archived: row["archived"].as_bool().ok_or_else(reject)?,
            changed,
        })
    }
}

fn valid_title(title: &str) -> bool {
    title == title.trim()
        && title.chars().count() <= 80
        && !title
            .chars()
            .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
        && !sensitive("", title)
}

type Preferences = BTreeMap<String, Preference>;
pub struct Organization {
    store: Store,
    rows: Preferences,
    updated: u64,
}

impl Organization {
    fn save(&mut self, rows: Preferences, updated: u64) -> io::Result<()> {
        if rows.len() > MAX_COUNT || updated < self.updated {
            return Err(reject());
        }
        let chats: serde_json::Map<_, _> = rows
            .iter()
            .map(|(key, row)| {
                (
                    key.clone(),
                    json!({
                        "pinned":row.pinned,"archived":row.archived,
                        "title":row.title,"changed":row.changed,
                    }),
                )
            })
            .collect();
        let doc = json!({"version":1,"project":self.store.id(),"updated":updated,"chats":chats});
        self.store.version = self.store.replace(&doc, LIMIT)?;
        self.rows = rows;
        self.updated = updated;
        Ok(())
    }

    pub(super) fn preflight(&self) -> io::Result<()> {
        self.store.unchanged()
    }
    pub(super) fn erase(&mut self) -> io::Result<()> {
        self.store.unchanged()?;
        self.store.erase()
    }

    fn open(data: &Path, root: &Path, time: u64) -> io::Result<Option<Self>> {
        let mut store = Store::lock_at(data, root, CHAT_FILE)?;
        let Some(doc) = store.document(LIMIT)? else {
            return Ok(None);
        };
        let updated = doc["updated"].as_u64().ok_or_else(reject)?;
        let all = doc["chats"].as_object().ok_or_else(reject)?;
        if updated > time || all.len() > MAX_COUNT || doc.as_object().is_none_or(|o| o.len() != 4) {
            return Err(reject());
        }
        let mut rows = Preferences::new();
        for (key, row) in all {
            if key.len() != 64
                || !key
                    .bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
            {
                return Err(reject());
            }
            rows.insert(key.clone(), Preference::read(row, updated)?);
        }
        Ok(Some(Self {
            store,
            rows,
            updated,
        }))
    }
}

fn collect(rows: &mut Preferences, chat: &Chat, time: u64) -> bool {
    let Some(id) = &chat.agent.session else {
        return false;
    };
    let key = fingerprint(id.as_bytes());
    let skipped = !valid_title(&chat.custom_title);
    let title = if skipped {
        String::new()
    } else {
        chat.custom_title.clone()
    };
    if !chat.pinned && !chat.archived && title.is_empty() {
        rows.remove(&key);
    } else {
        rows.insert(
            key,
            Preference {
                title,
                pinned: chat.pinned,
                archived: chat.archived,
                changed: time,
            },
        );
    }
    skipped
}

impl Project {
    pub(super) fn open_organization(&mut self, data: &Path, time: u64) -> io::Result<()> {
        if CHAT_FILE.available(data, &self.root) {
            self.organization = Organization::open(data, &self.root, time)?;
        }
        Ok(())
    }

    pub(super) fn inactive_organization(&self, data: &Path) -> io::Result<Option<Store>> {
        if self.organization.is_none() && CHAT_FILE.available(data, &self.root) {
            return Store::lock_at(data, &self.root, CHAT_FILE).map(Some);
        }
        Ok(None)
    }

    pub(crate) fn forget_organization(&mut self, data: &Path) -> io::Result<()> {
        if self.loading {
            return Err(reject());
        }
        if let Some(active) = &mut self.organization {
            active.erase()?;
        } else if let Some(mut store) = self.inactive_organization(data)? {
            store.erase()?;
        }
        self.organization = None;
        self.organization_unavailable = false;
        let left = &self.left;
        self.organized
            .retain(|row| left.iter().any(|l| l.is(&row.id)));
        Ok(())
    }

    /// Keeps the name, pin and archive choice of a chat, once it has a saved
    /// session. The first one makes the file. Returns whether a name was left
    /// out because it may hold a secret.
    pub fn remember_chat(&mut self, data: &Path, index: usize, time: u64) -> io::Result<bool> {
        let chat = &mut self.work.chats[index];
        chat.remember_pending = chat.agent.session.is_none();
        if chat.remember_pending {
            return Ok(false);
        }
        let mut rows = self
            .organization
            .as_ref()
            .map(|active| active.rows.clone())
            .unwrap_or_default();
        let skipped = collect(&mut rows, chat, time);
        if self.organization.is_none() {
            if rows.is_empty() && !self.organization_unavailable {
                return Ok(skipped);
            }
            let store = Store::lock_at(data, &self.root, CHAT_FILE)?;
            // Another window may have made it since this one opened.
            store.unchanged()?;
            self.organization = Some(Organization {
                store,
                rows: Preferences::new(),
                updated: time,
            });
        }
        let active = self.organization.as_mut().unwrap();
        if let Err(e) = active.save(rows, time) {
            // Without its file there is nothing to hold on to.
            if active.store.version.is_none() {
                self.organization = None;
            }
            return Err(e);
        }
        Ok(skipped)
    }

    /// Drops the choices for chats that the engine no longer has, a week after
    /// they were made. `asked` are the keys it was asked for.
    pub fn found_chats(&mut self, asked: &[String], found: Vec<Saved>, time: u64) {
        let known: std::collections::HashSet<_> = found
            .iter()
            .map(|row| fingerprint(row.id.as_bytes()))
            .collect();
        self.left
            .retain(|left| known.contains(&left.key) || !asked.contains(&left.key));
        self.organized = found;
        let Some(active) = &mut self.organization else {
            return;
        };
        let mut rows = active.rows.clone();
        rows.retain(|key, row| {
            known.contains(key) || !asked.contains(key) || time.saturating_sub(row.changed) < TTL
        });
        if rows.len() != active.rows.len() {
            // Tried again the next time the chats are listed.
            let _ = active.save(rows, time.max(active.updated));
        }
    }

    fn preference(&self, id: &str) -> Option<&Preference> {
        self.organization
            .as_ref()?
            .rows
            .get(&fingerprint(id.as_bytes()))
    }

    pub fn organized_keys(&self) -> Vec<String> {
        self.organization
            .iter()
            .flat_map(|org| org.rows.keys().cloned())
            .collect()
    }

    /// Keys of the chats to find when a project opens: those the last window
    /// had open, then the pinned ones, then the rest with a choice of theirs.
    pub fn wanted_chats(&self) -> Vec<String> {
        let mut keys: Vec<_> = self.left.iter().map(|left| left.key.clone()).collect();
        if let Some(org) = &self.organization {
            let mut rows: Vec<_> = org.rows.iter().collect();
            rows.sort_by_key(|(_, row)| !row.pinned);
            keys.extend(rows.into_iter().map(|(key, _)| key.clone()));
        }
        let mut seen = std::collections::HashSet::new();
        keys.retain(|key| seen.insert(key.clone()));
        keys.truncate(MAX_COUNT);
        keys
    }

    /// The chat as the last window left it, if it has not been opened here.
    pub fn left_open(&self, id: &str) -> Option<&Left> {
        self.left.iter().find(|left| left.is(id))
    }

    /// The pinned chats and those the last window had open.
    pub fn kept_chats(&self) -> Vec<&Saved> {
        self.saved_from(None, "", false)
    }

    pub fn apply_organization(&self, chat: &mut Chat, id: &str) {
        if let Some(row) = self.preference(id) {
            chat.archived = row.archived;
            chat.pinned = row.pinned;
            chat.custom_title.clone_from(&row.title);
        }
    }

    pub fn has_archives(&self) -> bool {
        self.organization
            .as_ref()
            .is_some_and(|org| org.rows.values().any(|r| r.archived))
    }

    pub fn is_pinned(&self, id: &str) -> bool {
        self.preference(id).is_some_and(|r| r.pinned)
    }

    pub fn saved_label<'a>(&'a self, row: &'a Saved) -> &'a str {
        self.preference(&row.id)
            .map(|r| r.title.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&row.title)
    }
    pub fn saved_rows(&self, query: &str) -> Vec<&Saved> {
        self.visible_saved(query, false)
    }

    pub fn visible_saved(&self, query: &str, archived: bool) -> Vec<&Saved> {
        let page = self.saved_page(query).or(self.catalog.as_ref());
        self.saved_from(page, query, archived)
    }

    fn saved_from<'a>(
        &'a self,
        page: Option<&'a crate::saved::Page>,
        query: &str,
        archived: bool,
    ) -> Vec<&'a Saved> {
        let searched = self.saved_page(query);
        let page = page.into_iter().flat_map(|p| &p.rows);
        // The one that is loading takes the place of the chat on screen.
        let loading = self.returning.as_ref().map(|(_, key)| key);
        let mut seen = self
            .work
            .chats
            .iter()
            .filter_map(|c| c.agent.session.as_deref())
            .collect::<std::collections::HashSet<_>>();
        let mut pinned = Vec::new();
        let mut rest = Vec::new();
        // A prompt search can include a row whose local name doesn't match.
        // Prefer the page's fresher result over the extra cross-page lookup.
        for (row, on_page) in page
            .map(|r| (r, true))
            .chain(self.organized.iter().map(|r| (r, false)))
        {
            if !seen.insert(&row.id) {
                continue;
            }
            let pref = self.preference(&row.id);
            if archived != pref.is_some_and(|r| r.archived) {
                continue;
            }
            let pin = pref.is_some_and(|r| r.pinned);
            let left = self.left_open(&row.id);
            if left.is_some_and(|left| Some(&left.key) == loading) {
                continue;
            }
            let name = pref.map(|r| r.title.as_str()).filter(|s| !s.is_empty());
            let label = name.unwrap_or(&row.title);
            if !on_page
                && !pin
                && !archived
                && left.is_none()
                && (query.is_empty() || name.is_none())
            {
                continue;
            }
            if !(query.is_empty()
                || (on_page && searched.is_some())
                || label.to_lowercase().contains(query))
            {
                continue;
            }
            if pin {
                pinned.push(row);
            } else {
                rest.push(row);
            }
        }
        pinned.extend(rest);
        pinned
    }
}
