// What a turn's folder says about its turn.
use super::super::Mode;
use crate::{disk, pictures::Picture};
use axio_protocol::folder::{self, ABOUT_LIMIT, AGENT_FORMAT, FORMAT};
use serde_json::{Value, json};
use std::{
    io::{self, Read},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

// The longest name of an agent that is shown, in characters.
pub const NAME: usize = 60;

/// What the folder says about its turn.
pub struct About {
    pub mode: Mode,
    pub prompt: String,
    /// The sizes of its pictures.
    pub shown: Vec<(u32, u32)>,
    pub project: PathBuf,
    /// The chat it continues. The record names the chat of a first turn.
    pub session: Option<String>,
    /// The model and level it was sent with.
    pub used: String,
    pub started: SystemTime,
    /// Whether the user switched web search on for the chat.
    pub web_search: bool,
    /// The other agent that runs it, unless it is a turn of Axio's own.
    pub agent: Option<Who>,
    /// Whether this version knows how to read and answer the turn. One that
    /// it does not know can only be named and stopped.
    pub known: bool,
}

/// Another agent and how to run it. The engine's `runs` module says what
/// each field is for.
#[derive(Clone, Debug, PartialEq)]
pub struct Who {
    /// The message, under the id that it keeps wherever it waits.
    pub message: String,
    pub id: String,
    pub kind: String,
    pub name: String,
    pub program: PathBuf,
    pub command: Vec<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub anew: bool,
}

impl Who {
    pub(super) fn write(&self) -> Value {
        let mut agent = json!({
            "id": self.id,
            "kind": self.kind,
            "name": self.name,
            "program": self.program.to_string_lossy(),
        });
        if !self.command.is_empty() {
            agent["command"] = json!(self.command);
        }
        for (key, chosen) in [("model", &self.model), ("effort", &self.effort)] {
            if let Some(chosen) = chosen {
                agent[key] = json!(chosen);
            }
        }
        if self.anew {
            agent["anew"] = true.into();
        }
        agent
    }

    // The engine checks the rest before it starts anything. Here it matters
    // that the name can be shown.
    fn read(about: &Value) -> Option<Self> {
        let agent = &about["agent"];
        let text = |key: &str| agent[key].as_str().map(str::to_owned);
        let name = super::super::one_line(agent["name"].as_str()?, NAME);
        Some(Self {
            message: about["message"].as_str()?.into(),
            id: text("id").filter(|id| !id.is_empty())?,
            kind: text("kind")?,
            name: Some(name).filter(|name| !name.is_empty())?,
            program: text("program")?.into(),
            command: match &agent["command"] {
                Value::Array(parts) => parts
                    .iter()
                    .map(|part| part.as_str().map(str::to_owned))
                    .collect::<Option<_>>()?,
                _ => Vec::new(),
            },
            model: text("model"),
            effort: text("effort"),
            anew: agent["anew"] == true,
        })
    }
}

impl About {
    pub(super) fn write(&self, pictures: &[Picture]) -> Value {
        let started = self.started.duration_since(UNIX_EPOCH).unwrap_or_default();
        let mut about = json!({
            "format": FORMAT,
            "mode": match self.mode {
                Mode::ReadOnly => folder::READ,
                Mode::Review => folder::REVIEW,
                Mode::Alone => folder::ALONE,
            },
            "prompt": self.prompt,
            "pictures": pictures.iter().map(|p| json!({
                "sha256": p.digest,
                "width": p.width,
                "height": p.height,
            })).collect::<Vec<_>>(),
            "web_search": self.web_search,
            "project": self.project.to_string_lossy(),
            "session": self.session,
            "used": self.used,
            "started": started.as_millis() as u64,
        });
        if let (Some(agent), Some(fields)) = (&self.agent, about.as_object_mut()) {
            fields.remove("web_search");
            fields.insert("format".into(), AGENT_FORMAT.into());
            fields.insert("message".into(), agent.message.clone().into());
            fields.insert("agent".into(), agent.write());
        }
        about
    }

    pub(super) fn read(bytes: &[u8]) -> io::Result<Self> {
        let damaged = || io::Error::other("This turn's folder is damaged, so Axio cannot show it.");
        let v: Value = serde_json::from_slice(bytes).map_err(|_| damaged())?;
        let text = |key: &str| v[key].as_str().map(str::to_owned);
        let agent = Who::read(&v).filter(|_| v["format"] == AGENT_FORMAT);
        // Nothing has a name yet that a reader would have to know.
        let needs = match &v["needs"] {
            Value::Null => false,
            Value::Array(needs) => !needs.is_empty(),
            _ => true,
        };
        let known = !needs && (v["format"] == FORMAT || agent.is_some());
        Ok(Self {
            mode: match v["mode"].as_str() {
                Some(folder::READ) => Mode::ReadOnly,
                Some(folder::REVIEW) => Mode::Review,
                Some(folder::ALONE) => Mode::Alone,
                _ if known => return Err(damaged()),
                _ => Mode::Review,
            },
            prompt: match text("prompt") {
                None if known => return Err(damaged()),
                prompt => prompt.unwrap_or_default(),
            },
            shown: v["pictures"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| {
                    let side = |key: &str| u32::try_from(p[key].as_u64()?).ok();
                    Some((side("width")?, side("height")?))
                })
                .collect(),
            web_search: v["web_search"] == true,
            project: text("project").ok_or_else(damaged)?.into(),
            session: text("session"),
            used: text("used").unwrap_or_default(),
            started: UNIX_EPOCH + Duration::from_millis(v["started"].as_u64().unwrap_or_default()),
            agent,
            known,
        })
    }
}

pub(super) fn about(dir: &Path) -> io::Result<About> {
    let mut bytes = Vec::new();
    disk::read(&dir.join(folder::ABOUT))?
        .take(ABOUT_LIMIT)
        .read_to_end(&mut bytes)?;
    About::read(&bytes)
}
