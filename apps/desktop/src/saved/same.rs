//! Which end of a saved page the turns of another agent below it show.

use super::Part;
use crate::agent::{Answer, Piece, Said, Step};
use crate::markdown;
use axio_protocol::item;

/// Where the turns `below` begin in `parts`, if the page ends with exactly
/// what they show. Another window can go on with the same question, so a
/// question alone proves nothing. In doubt the page stays whole: something
/// that stands twice is better than something that is missing.
pub fn repeated(parts: &[Part], below: &[Answer]) -> Option<usize> {
    if !below.iter().all(Answer::recorded) {
        return None;
    }
    (0..parts.len()).find(|&at| same(&parts[at..], below))
}

fn same(parts: &[Part], below: &[Answer]) -> bool {
    let mut left = Left { parts, reply: "" };
    below.iter().all(|turn| {
        left.asks(&turn.saved_message())
            && turn.pieces().into_iter().all(|piece| match piece {
                Piece::Text(text) => left.says(&markdown::clean(text)),
                Piece::Steps(steps) => turn.tools[steps]
                    .iter()
                    .all(|step| row(step).is_some_and(|row| left.says(&row))),
                // The saved chat has no answer to a question.
                Piece::Word(word) if word.answers.is_some() => true,
                Piece::Word(word) => left.asks(&word.saved()),
                Piece::Unlisted(_) => false,
            })
            // Only Axio's own turns leave a mark when they stop, so one that
            // follows another agent's turn is not from it.
            && (turn.other.is_some() || left.stops() == (turn.status == "Stopped"))
    }) && left.reply.is_empty()
        && left.parts.is_empty()
}

/// What of the page has not been compared yet.
struct Left<'a> {
    parts: &'a [Part],
    // The rest of a reply that was begun.
    reply: &'a str,
}

impl<'a> Left<'a> {
    // Takes the next part if it is the one that is looked for.
    fn next(&mut self, part: impl Fn(&'a Part) -> Option<&'a str>) -> Option<&'a str> {
        let (first, rest) = self.parts.split_first()?;
        let text = part(first).filter(|_| self.reply.is_empty())?;
        self.parts = rest;
        Some(text)
    }

    // The same text as one that can be missing can also be an earlier one.
    fn asks(&mut self, said: &Said) -> bool {
        let found = self.next(|part| match part {
            Part::Question(text) if *text == said.text => Some(text),
            _ => None,
        });
        found.is_some() != said.maybe
    }

    fn stops(&mut self) -> bool {
        self.next(|part| matches!(part, Part::Interrupted).then_some(""))
            .is_some()
    }

    // The export puts an empty line between the messages and steps of a reply,
    // and leaves out the empty lines around the whole of it.
    fn says(&mut self, text: &str) -> bool {
        let text = text.trim_end();
        let begun = !self.reply.is_empty();
        let rest = if begun {
            self.reply.strip_prefix("\n\n")
        } else {
            self.next(|part| match part {
                Part::Reply(text) => Some(text),
                _ => None,
            })
        };
        let text = if begun {
            text
        } else {
            text.trim_start_matches('\n')
        };
        let rest = rest.and_then(|rest| rest.strip_prefix(text));
        let Some(rest) = rest.filter(|rest| rest.is_empty() || rest.starts_with("\n\n")) else {
            return false;
        };
        self.reply = rest;
        !text.is_empty()
    }
}

// The export's line for a step of another agent. There is none for a step
// that this window does not know in full, since a text that was cut can hide a
// difference.
fn row(step: &Step) -> Option<String> {
    let kind = match step.name {
        "Read file" => item::READ,
        "Search files" => item::SEARCH,
        "File change" => item::EDIT,
        "Command" => item::RUN,
        "Web page" => item::WEB,
        "" => item::OTHER,
        _ => return None,
    };
    let ended = match step.result {
        "Done" => "done",
        "Failed" => "failed",
        "Stopped" => "interrupted, may have partly run",
        "Declined" | "Skipped" => "not run",
        _ => return None,
    };
    let about = if step.target.is_empty() {
        &step.title
    } else {
        &step.target
    };
    (!about.ends_with('…')).then(|| format!("- `{kind}` `{about}` · {ended}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_of_the_export_counts_only_for_the_very_step_it_is_about() {
        let step = |name, target: &str, result| Step {
            name,
            title: "Look around".into(),
            target: target.into(),
            result,
            ..Default::default()
        };
        for (row, name, target, result, same) in [
            ("- `read` `a.md` · done", "Read file", "a.md", "Done", true),
            (
                "- `edit` `a.md` · not run",
                "File change",
                "a.md",
                "Declined",
                true,
            ),
            (
                "- `run` `echo a · b` · failed",
                "Command",
                "echo a · b",
                "Failed",
                true,
            ),
            ("- `other` `Look around` · done", "", "", "Done", true),
            ("- `read` `a.md` · done", "Read file", "b.md", "Done", false),
            (
                "- `read` `a.md` · done",
                "Read file",
                "a.md",
                "Failed",
                false,
            ),
            (
                "- `read` `a.md` · done",
                "Read file",
                "a.md",
                "Outcome unknown",
                false,
            ),
            ("- `edit` `a.md` · done", "Read file", "a.md", "Done", false),
            (
                "- `run` `date` · done",
                "Command",
                "echo in date",
                "Done",
                false,
            ),
            (
                "- `read` `red  day.txt` · done",
                "Read file",
                "red day.txt",
                "Done",
                false,
            ),
            (
                "- `run` `make low` · done",
                "Command",
                "make…",
                "Done",
                false,
            ),
            ("- `run` `make…` · done", "Command", "make…", "Done", false),
            ("- `run` `make …` · done", "Command", "make", "Done", false),
            ("- `run` · done", "Command", "make", "Done", false),
            ("run make done", "Command", "make", "Done", false),
        ] {
            let made = super::row(&step(name, target, result));
            assert_eq!(made.as_deref() == Some(row), same, "{row}");
        }
    }

    #[test]
    fn a_page_is_compared_to_the_last_space() {
        let turn = |text: &str| {
            let mut turn = crate::agent::tests::recorded("  look");
            turn.text = text.into();
            turn
        };
        for (question, reply, text, same) in [
            ("  look", "Low.", "Low.", true),
            ("look", "Low.", "Low.", false),
            ("  look", "    Low.", "    Low.", true),
            ("  look", "    Low.", "Low.", false),
            ("  look", "Low.", "    Low.", false),
            ("  look", "Low.\n\nHigh.", "Low.", false),
            ("  look", "Low.\nHigh.", "Low.", false),
            ("  look", "Low.", "Low.\n\nHigh.", false),
            ("  look", "Low.", "\nLow.\n", true),
        ] {
            let page = [Part::Question(question.into()), Part::Reply(reply.into())];
            let found = repeated(&page, &[turn(text)]);
            assert_eq!(found, same.then_some(0), "{question:?} {reply:?} {text:?}");
        }
        // An own turn that stopped has a mark, and one that did not has none.
        let mut turn = turn("Low.");
        let page = |stops: bool| {
            let mut page = vec![Part::Question("  look".into()), Part::Reply("Low.".into())];
            page.extend(stops.then_some(Part::Interrupted));
            page
        };
        for status in ["Complete", "Stopped"] {
            turn.status = status;
            for stops in [false, true] {
                let found = repeated(&page(stops), std::slice::from_ref(&turn)).is_some();
                assert_eq!(found, stops == (status == "Stopped"), "{status}");
            }
        }
    }
}
