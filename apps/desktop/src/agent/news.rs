//! What the engine says beside a turn's work: which files changed since Axio's
//! last edit, which instruction files it follows and what a summary did. A turn
//! only says what the one before it did not.
use super::*;

/// How many files a line names.
const NAMED: usize = 10;

/// A file as the engine names it, and what opens it, if something does.
#[derive(Debug, Hash)]
pub struct Named {
    pub name: String,
    pub file: Option<String>,
}

/// Something that shows between the steps, in the order it arrived.
#[derive(Hash)]
pub struct Note {
    // The last item before it.
    pub(super) after: u64,
    pub text: String,
    pub failed: bool,
}

// What the engine said last. It says all of it again in every turn.
#[derive(Clone, Default)]
struct Facts {
    // Each file, and whether it is gone. Then whether one of Axio's commands
    // may have changed it.
    changed: BTreeMap<(String, bool), bool>,
    // Each instruction file, and how much of it was used or why it was left out.
    instructions: Vec<(String, String)>,
}

/// What the next turn compares with. Only the newest turn holds it, and nothing
/// of it shows.
#[derive(Clone, Default)]
pub(super) struct Known {
    now: Facts,
    // What the turn before knew, until this one begins its first step.
    before: Option<Facts>,
}

/// What shows of it.
#[derive(Default, Hash)]
pub struct News {
    /// The files that no longer are as Axio left them.
    pub changed: Vec<Named>,
    /// How many more there are.
    pub more: usize,
    /// The instruction files, if they are not those of the turn before.
    pub follows: Option<Vec<Named>>,
    /// What is missing of them.
    pub missing: Vec<String>,
    pub notes: Vec<Note>,
}

fn names(v: &Value) -> impl Iterator<Item = &str> {
    v.as_array().into_iter().flatten().filter_map(Value::as_str)
}

fn named(root: &Path, name: &str, gone: bool) -> Named {
    // A link is cut at `#` and `?` and loses the spaces at its ends, so it could
    // open another file.
    let whole = |name: &str| name == name.trim() && !name.contains(['#', '?']);
    let file = match markdown::target(root, name) {
        markdown::Target::File(file) if !gone && whole(name) && whole(&file) => Some(file),
        _ => None,
    };
    Named {
        name: one_line(name, 200),
        file,
    }
}

impl Answer {
    /// Hands what is known to the next turn. A file that this turn wrote can
    /// change once more.
    pub(super) fn hand_on(&mut self) -> Known {
        let Known { mut now, before } = std::mem::take(&mut self.known);
        // It ended before the engine had said all of it.
        if let Some(before) = before {
            if now.changed.is_empty() {
                now.changed = before.changed;
            }
            if now.instructions.is_empty() {
                now.instructions = before.instructions;
            }
        }
        let wrote = |step: &&Step| step.name == "File change" && step.result == "Done";
        for step in self.tools.iter().filter(wrote) {
            now.changed.retain(|(name, _), _| {
                let written = step.target.trim_start_matches("./");
                name != written && step.file.as_ref() != Some(name)
            });
        }
        Known { now, before: None }
    }

    /// Reads an event that does not change what the turn is doing.
    pub(super) fn news(&mut self, v: &Value, kind: EventName) {
        match kind {
            EventName::ResumeFiles => {
                // A command changed these once. The engine does not say whether
                // somebody else did after that.
                let own: BTreeSet<_> = names(&v["command_paths"]).collect();
                let changed = names(&v["changed_outside"]).map(|name| (name, false));
                let removed = names(&v["removed_outside"]).map(|name| (name, true));
                let before = self.known.before.as_ref();
                let mut new = Vec::new();
                for (name, gone) in changed.chain(removed) {
                    let key = (name.to_owned(), gone);
                    let command = own.contains(name);
                    let known = before.and_then(|known| known.changed.get(&key));
                    if known.is_none_or(|&known| command && !known) {
                        new.push((name, gone));
                    }
                    self.known.now.changed.insert(key, command);
                }
                let named = |&(name, gone): &(&str, bool)| {
                    let mut file = named(&self.root, name, gone);
                    file.name += match (gone, own.contains(name)) {
                        (false, false) => "",
                        (true, false) => " (removed)",
                        (false, true) => " (perhaps by one of its commands)",
                        (true, true) => " (removed, perhaps by one of its commands)",
                    };
                    file
                };
                self.news.changed = new.iter().take(NAMED).map(named).collect();
                self.news.more = new.len().saturating_sub(NAMED);
            }
            EventName::Instructions => {
                let list = |key: &str| v[key].as_array().map_or(&[][..], Vec::as_slice);
                let name = |file: &Value| file["name"].as_str().unwrap_or_default().to_owned();
                let mut missing = Vec::new();
                let mut known = Vec::new();
                for file in list("files") {
                    let mut used = String::new();
                    if file["truncated"] == true {
                        missing.push(cut_short(file));
                        used = format!("{} of {}", file["bytes"], file["size"]);
                    }
                    known.push((name(file), used));
                }
                for file in list("skipped") {
                    missing.push(skipped(file));
                    let why = file["reason"].as_str().unwrap_or("unreadable");
                    known.push((name(file), why.into()));
                }
                let before = self.known.before.as_ref();
                if before.is_none_or(|before| before.instructions != known) {
                    let files = list("files").iter();
                    let files = files.map(|file| named(&self.root, &name(file), false));
                    self.news.follows = Some(files.collect());
                    self.news.missing = missing;
                }
                self.known.now.instructions = known;
            }
            EventName::StepStarted => {
                // Nothing comes when there are none.
                let before = self.known.before.take().unwrap_or_default();
                if !before.instructions.is_empty() && self.known.now.instructions.is_empty() {
                    self.news.follows = Some(Vec::new());
                }
            }
            EventName::CompactionCompleted => {
                let after = self.items.keys().next_back().copied().unwrap_or_default();
                if let Some((text, failed)) = summary(v) {
                    self.news.notes.push(Note {
                        after,
                        text,
                        failed,
                    });
                }
            }
            _ => {}
        }
    }
}

impl Known {
    /// The turn begins, and so far the engine has said nothing in it.
    pub(super) fn begin(&mut self) {
        self.before = Some(std::mem::take(&mut self.now));
    }
}

fn cut_short(file: &Value) -> String {
    let name = one_line(file["name"].as_str().unwrap_or_default(), 200);
    let size = |key: &str| file[key].as_u64().map(grouped);
    match (size("bytes"), size("size")) {
        (Some(used), Some(all)) => {
            format!("{name} is too long. Axio uses only its first {used} of {all} bytes.")
        }
        _ => format!("{name} is too long, so Axio does not use its end."),
    }
}

fn skipped(file: &Value) -> String {
    let name = one_line(file["name"].as_str().unwrap_or_default(), 200);
    let why = match file["reason"].as_str() {
        Some("link") if file["source"] == "personal" => {
            "its link leads to no file that Axio can reach in your home folder"
        }
        Some("link") => "its link leads to no file that Axio can reach in its folder",
        Some("total") => "it would exceed the limit for all instruction files",
        Some("text") => "it is not UTF-8 text",
        _ => "it could not be read",
    };
    format!("Axio does not use {name}: {why}.")
}

// What a summary of earlier messages did, and whether that is a problem.
fn summary(v: &Value) -> Option<(String, bool)> {
    let count = |key: &str| v[key].as_u64().map(grouped);
    let overflow = v["trigger"] == "overflow";
    let full = "The chat is still above the size at which Axio summarizes.";
    let ends = "The request is too long for the model, so the turn ends.";
    let mut parts: Vec<String> = Vec::new();
    let mut failed = false;
    match v["outcome"].as_str()? {
        status::COMPACTED => {
            parts.push(match (count("before"), count("after")) {
                (Some(before), Some(after)) => {
                    format!("Summarized earlier messages: ~{before} → ~{after} tokens.")
                }
                _ => "Summarized earlier messages.".into(),
            });
            if v["over"] == true {
                parts.push(full.into());
            }
        }
        status::UNCHANGED => {
            let why = if v["reason"] == cause::LARGER {
                "a summary would not be shorter"
            } else {
                "nothing before the latest work could go"
            };
            parts.push(format!("Did not summarize earlier messages: {why}."));
            if overflow {
                parts.push(ends.into());
            } else if v["over"] == true {
                parts.push(full.into());
            }
        }
        status::FAILED => {
            failed = true;
            parts.push("Could not summarize earlier messages.".into());
            let error = v["error"].as_str().unwrap_or_default();
            let home = std::env::home_dir();
            parts.push(one_line(&redact(error, home.as_deref()), 300));
            if !error.starts_with(UNRECORDED) {
                parts.push(if overflow {
                    ends.into()
                } else {
                    "The request goes ahead with all of them.".into()
                });
            }
        }
        status::INTERRUPTED => parts.push("Stopped summarizing earlier messages.".into()),
        _ => return None,
    }
    parts.retain(|part| !part.is_empty());
    Some((parts.join(" "), failed))
}

/// What the whole chat cost so far, once that is more than the turn did.
pub(super) fn whole(v: &Value) -> Option<String> {
    let chat = &v["session_cost"];
    if chat["source"] != "estimate" {
        return None;
    }
    let chat = money(&chat["usd"])?;
    let turn = money(&v["cost"]["usd"]);
    (turn.as_ref() != Some(&chat)).then(|| format!("{chat} for the whole chat"))
}

#[cfg(test)]
mod tests;
