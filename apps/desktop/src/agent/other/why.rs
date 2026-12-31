//! Why a turn of another agent did not complete, and what to do next.

use super::*;

const PARTLY: &str = "The last step may have partly run, so check Changes.";
const OUTLIVES: &str = "A command of this agent may still be running.";
const MIDDLE: &str = " ended in the middle of the turn.";
const UNKNOWN: &str = " Axio can’t tell whether your message arrived.";

impl Answer {
    /// What still needs saying beside the message itself.
    pub fn delivery_label(&self) -> Option<Delivery> {
        match self.other.as_ref()?.message {
            Some(Delivery::NotArrived) => Some(Delivery::NotArrived),
            Some(Delivery::Unknown) if self.cause.is_empty() => Some(Delivery::Unknown),
            // Stop can leave no receipt, even with a warning about a command.
            None if self.status == "Stopped" && self.session.is_some() => Some(Delivery::Unknown),
            _ => None,
        }
    }

    /// Adds what may go on after a turn's process that ended without a report.
    /// What outlives that one ends only the agent and what is in its group. An
    /// agent can give a command a group of its own, except on Windows, where
    /// the system ends them all.
    pub(in crate::agent) fn unreported(&mut self) {
        let Some(other) = &self.other else {
            return;
        };
        let may_run = cfg!(unix) && other.begun && !other.unsent();
        // With no explanation the transcript labels the message itself.
        let uncertain = other.message == Some(Delivery::Unknown);
        if !may_run && (!uncertain || self.cause.is_empty()) {
            return;
        }
        let mut said = self.cause.to_string();
        if uncertain {
            if said.is_empty() {
                said.push_str(UNKNOWN);
            }
            said.push_str(" It wasn’t sent again.");
        }
        if may_run {
            said.push(' ');
            said.push_str(OUTLIVES);
        }
        self.cause = said.trim_start().to_owned().into();
    }
}

impl Other {
    // When the last limit starts over that can be used up, if the agent said
    // that of each. The time of another one would be wrong.
    fn resets(&self) -> Option<u64> {
        let full = |limit: &&Limit| limit.used.is_none_or(|used| used >= 100);
        let resets = self.limits.iter().filter(full).map(|limit| limit.resets);
        resets.collect::<Option<Vec<_>>>()?.into_iter().max()
    }

    // Whether nothing got to the agent, which is certain. If it did not get
    // the message, a later word may still have arrived. Answers to its
    // questions count here too. The turn's process goes only by the message
    // and later words.
    pub(in crate::agent) fn unsent(&self) -> bool {
        let not = |state| state == Delivery::NotArrived;
        self.message.is_some_and(not) && self.words.iter().all(|word| not(word.state))
    }

    /// Why a turn that did not complete ended, and what to do next.
    pub(in crate::agent) fn cause(&self, status: &str, hint: Option<&'static str>) -> String {
        let mut said = self.reason(status, hint);
        let next = self.failure.as_ref().map_or("", |failure| &failure.next);
        if self.message == Some(Delivery::Unknown) && (!said.is_empty() || !next.is_empty()) {
            said.push_str(UNKNOWN);
        }
        if !next.is_empty() {
            said.push(' ');
            said.push_str(next);
        }
        said.trim_start().into()
    }

    fn reason(&self, status: &str, hint: Option<&'static str>) -> String {
        let name = &self.name;
        let Some(failure) = &self.failure else {
            return match status {
                UNSURE => {
                    "Something may still run, so check the project before you send another message."
                        .into()
                }
                "Could not start" => hint.map_or_else(
                    || format!("Axio could not start {name}, so nothing was sent."),
                    Into::into,
                ),
                "Incomplete reply" | "Engine failed" => {
                    let words = format!("Axio lost touch with {name} in the middle of its work.");
                    format!("{words} {PARTLY}")
                }
                _ => super::cause(status, None, hint).into(),
            };
        };
        // The turn's process ended it for a reason of its own, and says which.
        if matches!(status, "Stopped" | UNSURE) {
            return failure.error.clone();
        }
        let mut said = match failure.cause.as_str() {
            cause::NOT_INSTALLED => format!("{name} isn’t on this computer."),
            cause::TOO_OLD => format!("This version of {name} is too old for Axio."),
            cause::NOT_SIGNED_IN => format!("{name} isn’t signed in."),
            cause::START_TIMEOUT => format!("{name} didn’t start in time."),
            // It never had the message, so no step of it can have run.
            cause::SILENT | cause::CRASHED if self.unsent() => match &*failure.error {
                // An older record puts every crash in the middle of the turn.
                error if error.is_empty() || error.ends_with(MIDDLE) => {
                    format!("{name} ended before it got your message.")
                }
                error => error.into(),
            },
            cause::SILENT | cause::CRASHED => {
                format!("{name} ended in the middle of its work. {PARTLY}")
            }
            cause::PROTOCOL => {
                format!("{name} sent something Axio couldn’t read, so Axio stopped it.")
            }
            cause::LIMIT => {
                let when = match self.resets() {
                    Some(at) => clock(at).map(|at| format!(" It starts over {at}.")),
                    None => Some(" The agent doesn’t say when it starts over.".into()),
                };
                let when = when.unwrap_or_default();
                format!("Your {name} limit is used up.{when}")
            }
            cause::CONVERSATION_LOST => {
                format!("{name} no longer has this conversation. The text here is still saved.")
            }
            cause::CANNOT_READ_ONLY => format!("{name} can’t promise Read only."),
            cause::FOLDER_BUSY => "Another turn is at work in this folder.".into(),
            cause::TOO_LARGE => format!("This message is too large for {name}."),
            cause::PROGRAM_CHANGED => {
                format!("The program that runs as {name} is not the one you allowed.")
            }
            _ if failure.error.is_empty() => format!("{name} gave up without a reason."),
            _ => format!("{name} could not finish: {}", failure.error),
        };
        if self.unsent() {
            said.push_str(" Nothing was sent.");
        }
        said
    }
}

/// The time of day where the user is, with the day unless that is today.
#[cfg(unix)]
fn clock(seconds: u64) -> Option<String> {
    let local = |seconds: u64| {
        let at = libc::time_t::try_from(seconds).ok()?;
        let mut parts = std::mem::MaybeUninit::<libc::tm>::uninit();
        // SAFETY: both pointers are valid, and `localtime_r` fills `parts`
        // whole unless it returns null.
        unsafe {
            (!libc::localtime_r(&at, parts.as_mut_ptr()).is_null()).then(|| parts.assume_init())
        }
    };
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    let (at, now) = (local(seconds)?, local(now.ok()?.as_secs())?);
    let time = format!("at {:02}:{:02}", at.tm_hour, at.tm_min);
    if (at.tm_year, at.tm_yday) == (now.tm_year, now.tm_yday) {
        return Some(time);
    }
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let month = MONTHS.get(usize::try_from(at.tm_mon).ok()?)?;
    Some(format!("on {} {month} {time}", at.tm_mday))
}
#[cfg(not(unix))]
fn clock(_: u64) -> Option<String> {
    None
}
