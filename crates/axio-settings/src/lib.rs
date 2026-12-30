//! The settings a command runs with, and the trust a project folder needs
//! before all its settings apply. Until then its ask and deny rules apply,
//! since they can only narrow, unless the user declined the folder. `axio
//! ask` never asks: it lists the settings that wait. The interactive
//! session asks once per folder, and again when what the project's settings
//! files would apply changes.
//!
//! What a provider, a session or a turn needs never comes in here, and neither
//! does a question on a screen.

use std::path::Path;

use axio_io::storage;
use axio_providers::provider;
use axio_runtime::places::{self, Places};
use axio_runtime::{background, files, outputs, reasoning, shell, tasks};

use crate::settings::{Entry, Found, Layer, Scope, Settings, Trust};

pub mod instructions;
pub mod launcher;
pub mod settings;
pub mod text;

/// Names the model over the settings files and below the flag. A working
/// name.
pub const MODEL_VARIABLE: &str = "AXIO_MODEL";

/// Where the project folder stands, read only when it has settings of its
/// own.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Standing {
    /// No decision is recorded.
    Undecided,
    /// The decision was made for other project settings.
    Changed,
    /// The decision was recorded without the settings it covered.
    Unknown,
    Trusted,
    Declined,
    /// No decision can be used; a notice says why.
    Unusable,
}

impl Standing {
    /// How much of the project's files applies.
    pub fn scope(self) -> Scope {
        match self {
            Standing::Trusted => Scope::All,
            Standing::Declined => Scope::Nothing,
            Standing::Undecided | Standing::Changed | Standing::Unknown | Standing::Unusable => {
                Scope::Narrowing
            }
        }
    }
}

/// The settings files for the working directory, and its folder's trust.
pub struct Loaded {
    pub found: Found,
    /// Where decisions are kept, when there is a data folder.
    pub trust: Option<Trust>,
    pub standing: Standing,
    /// The digest of the project settings, which a decision records.
    pub digest: String,
    /// One line for each problem with the files or the trust record.
    pub notices: Vec<String>,
    /// Values from the environment and flags.
    more: Vec<Entry>,
}

/// Reads the settings for `workspace`, a canonical path, below `flags`
/// from the command line.
pub fn load(workspace: &Path, places: &Places, flags: Vec<Entry>) -> Loaded {
    let found = Found::find(workspace, places);
    let mut notices = found.notices();
    let trust = places.data.as_deref().map(Trust::new);
    let digest = found.digest();
    let mut standing = Standing::Undecided;
    if let Some(folder) = &found.folder
        && found.waiting().next().is_some()
    {
        standing = match &trust {
            // Without a home folder, the home folder could pass for a
            // project, so no decision is used.
            _ if places.home.is_none() => {
                let home = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
                notices.push(format!(
                    "{home} is not set, so Axio cannot tell a project from your home folder. No \
                     folder's settings are trusted until it is set."
                ));
                Standing::Unusable
            }
            None => Standing::Undecided,
            Some(trust) => match trust.get(folder) {
                Ok(None) => Standing::Undecided,
                Ok(Some(recorded)) => match recorded.digest {
                    None => Standing::Unknown,
                    Some(made) if made != digest => Standing::Changed,
                    Some(_) if recorded.trusted => Standing::Trusted,
                    Some(_) => Standing::Declined,
                },
                Err(error) => {
                    notices.push(format!(
                        "Could not use the trust decisions: {error}. This folder counts as \
                         untrusted."
                    ));
                    Standing::Unusable
                }
            },
        };
    }
    // The model variable is the environment's only setting so far.
    let mut more: Vec<Entry> = std::env::var_os(MODEL_VARIABLE)
        .filter(|model| !model.is_empty())
        .map(|model| Entry::model(model.to_str().unwrap_or(""), Layer::Environment))
        .into_iter()
        .collect();
    more.extend(flags);
    Loaded {
        found,
        trust,
        standing,
        digest,
        notices,
        more,
    }
}

impl Loaded {
    pub fn trusted(&self) -> bool {
        self.standing == Standing::Trusted
    }

    /// The settings that apply, the project's as far as its standing lets
    /// them.
    pub fn settings(&self) -> Settings {
        self.found
            .settings(self.standing.scope(), self.more.iter().cloned())
    }

    /// The project settings that do not apply as things stand.
    pub fn unapplied(&self) -> impl Iterator<Item = &Entry> {
        let scope = self.standing.scope();
        self.found
            .waiting()
            .filter(move |entry| !scope.covers(entry))
    }

    /// Whether any project setting applies without the folder being
    /// trusted.
    pub fn narrows(&self) -> bool {
        let scope = self.standing.scope();
        !self.trusted() && self.found.waiting().any(|entry| scope.covers(entry))
    }

    /// Whether the folder has settings that wait for an answer: a first
    /// one, or one for settings that changed.
    pub fn undecided(&self) -> bool {
        matches!(
            self.standing,
            Standing::Undecided | Standing::Changed | Standing::Unknown
        ) && self.found.waiting().next().is_some()
    }

    /// One line naming the files whose rules apply although the folder is
    /// not trusted, when nothing in them waits for an answer.
    pub fn only_rules(&self) -> Option<String> {
        if !self.narrows() || self.unapplied().next().is_some() {
            return None;
        }
        let mut files: Vec<&str> = self
            .found
            .waiting()
            .filter_map(|entry| entry.file.as_deref())
            .collect();
        files.dedup();
        let review = crate::launcher::hint("Run axio here to review them and decide");
        Some(format!(
            "Only the ask and deny rules in {} apply, because this folder is not trusted yet. \
             {review}.",
            files.join(" and ")
        ))
    }

    /// One line naming the project settings that are not applied and why,
    /// when there are any.
    pub fn untrusted(&self) -> Option<String> {
        let mut files: Vec<(&str, Vec<&str>)> = Vec::new();
        for entry in self.unapplied() {
            let file = entry.file.as_deref().unwrap_or("");
            match files.iter_mut().find(|(name, _)| *name == file) {
                Some((_, keys)) if keys.contains(&entry.key) => {}
                Some((_, keys)) => keys.push(entry.key),
                None => files.push((file, vec![entry.key])),
            }
        }
        if files.is_empty() {
            return None;
        }
        let listed: Vec<String> = files
            .iter()
            .map(|(file, keys)| format!("{} from {file}", keys.join(", ")))
            .collect();
        let review = crate::launcher::hint("Run axio here to review them and decide");
        let why = match self.standing {
            Standing::Declined => "you chose not to trust this folder".into(),
            Standing::Changed => format!("they changed since you last decided. {review}"),
            Standing::Unknown => format!(
                "your decision for this folder did not record which settings it covered. \
                 {review}"
            ),
            Standing::Unusable => "no trust decision can be used here".into(),
            Standing::Undecided | Standing::Trusted => {
                format!("this folder is not trusted yet. {review}")
            }
        };
        Some(format!(
            "Not applied: {}, because {why}.",
            listed.join("; ")
        ))
    }
}
