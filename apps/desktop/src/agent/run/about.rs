// What a turn's folder says about its turn.
use super::super::Mode;
use crate::{disk, pictures::Picture};
use serde_json::{Value, json};
use std::{
    io::{self, Read},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const FORMAT: u64 = 1;
// Room for the longest prompt with every byte escaped.
const ABOUT_LIMIT: u64 = 1024 * 1024;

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
    /// Whether this version knows how to read and answer the turn. One that
    /// it does not know can only be named and stopped.
    pub known: bool,
}

impl About {
    pub(super) fn write(&self, pictures: &[Picture]) -> Value {
        let started = self.started.duration_since(UNIX_EPOCH).unwrap_or_default();
        json!({
            "format": FORMAT,
            "mode": match self.mode {
                Mode::ReadOnly => "read",
                Mode::Review => "review",
                Mode::Alone => "alone",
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
        })
    }

    fn read(bytes: &[u8]) -> io::Result<Self> {
        let damaged = || io::Error::other("This turn's folder is damaged, so Axio cannot show it.");
        let v: Value = serde_json::from_slice(bytes).map_err(|_| damaged())?;
        let text = |key: &str| v[key].as_str().map(str::to_owned);
        let known = v["format"] == FORMAT;
        Ok(Self {
            mode: match v["mode"].as_str() {
                Some("read") => Mode::ReadOnly,
                Some("review") => Mode::Review,
                Some("alone") => Mode::Alone,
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
            known,
        })
    }
}

pub(super) fn about(dir: &Path) -> io::Result<About> {
    let mut bytes = Vec::new();
    disk::read(&dir.join("about"))?
        .take(ABOUT_LIMIT)
        .read_to_end(&mut bytes)?;
    About::read(&bytes)
}
