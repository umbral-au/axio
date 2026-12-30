//! The list of open projects, and which chats were open in them. Its file exists only after a choice.
use super::*;
use crate::agent::{Answer, LABELS};
use crate::project::Chat;

const FILE: Location = Location("desktop/recent", "projects.json");

pub(crate) const CAP: u64 = 512 * 1024;

pub(crate) const LIMIT: usize = 32;

pub(crate) const DAY: u64 = 24 * 3600;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Keep {
    Layout,
    Drafts,
    Nothing,
}

// More than a person looks over in the sidebar.
pub(crate) const CHATS: usize = 64;

/// A chat as the last window left it.
#[derive(Clone, PartialEq, Debug)]
pub struct Left {
    pub key: String,
    pub state: Option<&'static str>,
    pub unread: bool,
    pub(crate) time: u64,
}

impl Left {
    pub(crate) fn of(chat: &Chat, time: u64) -> Option<Self> {
        let id = chat.agent.session.as_ref().filter(|_| !chat.archived)?;
        let last = chat.agent.history.last();
        Some(Self {
            key: fingerprint(id.as_bytes()),
            state: last.filter(|_| !chat.agent.running()).map(Answer::label),
            unread: chat.unread,
            time,
        })
    }
    pub(crate) fn json(&self) -> Value {
        json!({"key":self.key,"state":self.state,"unread":self.unread,"time":self.time})
    }
    pub(crate) fn read(row: &Value) -> io::Result<Self> {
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
    pub(crate) chat: Option<String>,
    pub(crate) chats: Vec<Left>,
    pub(crate) keep: Keep,
    pub(crate) shown: bool,
    pub(crate) time: u64,
}

impl Row {
    pub(crate) fn json(&self) -> Value {
        let keep = match self.keep {
            Keep::Layout => "layout",
            Keep::Drafts => "drafts",
            Keep::Nothing => "nothing",
        };
        let chats: Vec<_> = self.chats.iter().map(Left::json).collect();
        json!({"path":self.path,"chat":self.chat,"chats":chats,"keep":keep,"shown":self.shown,"time":self.time})
    }
    pub(crate) fn read(row: &Value) -> io::Result<Self> {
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
    pub(crate) store: Store,
    pub(crate) rows: Vec<Row>,
    // Set just before a launch opens projects and cleared by the next save.
    // Finding it set means that launch did not survive opening them.
    pub(crate) opening: bool,
    pub(crate) restoring: bool,
    pub(crate) failed: bool,
}

impl Place {
    pub(crate) fn lock(data: &Path) -> io::Result<Self> {
        let store = Store::acquire(data, None, FILE, data.join(FILE.0).join("open"))?;
        Ok(Self {
            store,
            rows: Vec::new(),
            opening: false,
            restoring: false,
            failed: false,
        })
    }

    pub(crate) fn create(data: &Path) -> io::Result<Self> {
        let mut place = Self::lock(data)?;
        // Another window may have made the choice since this one opened.
        place.store.unchanged()?;
        place.write(Vec::new(), false)?;
        Ok(place)
    }

    pub(crate) fn load(data: &Path, now: u64) -> io::Result<Option<Self>> {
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

    pub(crate) fn save(&mut self, mut rows: Vec<Row>, opening: bool) -> io::Result<()> {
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
