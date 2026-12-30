//! A message belongs to one turn, even if another has the same words.
use super::*;

impl Other {
    pub(in crate::agent) fn cause(&self, status: &str, hint: Option<&'static str>) -> String {
        let mut words = self.reason(status, hint);
        if self.message == Some(Delivery::Unknown) {
            if !words.is_empty() {
                words.push(' ');
            }
            words.push_str("Axio can’t tell whether your message arrived.");
        }
        words
    }

    /// Why a turn that did not complete ended, and what to do next.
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
            return [&*failure.error, &failure.next].join(" ").trim().into();
        }
        let mut said = match failure.cause.as_str() {
            cause::NOT_INSTALLED => format!("{name} isn’t on this computer."),
            cause::TOO_OLD => format!("This version of {name} is too old for Axio."),
            cause::NOT_SIGNED_IN => format!("{name} isn’t signed in."),
            cause::START_TIMEOUT => format!("{name} didn’t start in time."),
            cause::SILENT | cause::CRASHED if self.message == Some(Delivery::NotArrived) => {
                if failure.error.is_empty() {
                    format!("{name} could not start.")
                } else {
                    failure.error.clone()
                }
            }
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
        // Said only with the proof for it.
        said.push_str(match self.message {
            Some(Delivery::NotArrived) => " Nothing was sent.",
            _ => "",
        });
        if !failure.next.is_empty() {
            said.push(' ');
            said.push_str(&failure.next);
        }
        said
    }
}
