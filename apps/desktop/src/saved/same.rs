//! Which end of a saved page the turns below it show already.

use super::Part;
use crate::agent::{Answer, Piece, Said, Step};
use crate::markdown;
use axio_protocol::{item, tool};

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
                Piece::Text(text) => left.says(text),
                Piece::Steps(steps) => turn.tools[steps].iter().all(|step| left.did(step)),
                // The saved chat has no answer to a question.
                Piece::Word(word) if word.answers.is_some() => true,
                Piece::Word(word) => left.asks(&word.saved()),
                Piece::Unlisted(_) => false,
            })
            && !(left.stops() && turn.complete())
    }) && left.reply.trim().is_empty()
        && left.parts.is_empty()
}

/// What of the page has not been compared yet.
struct Left<'a> {
    parts: &'a [Part],
    // The rest of a reply that was begun.
    reply: &'a str,
}

impl<'a> Left<'a> {
    fn next(&mut self, part: impl Fn(&'a Part) -> Option<&'a str>) -> Option<&'a str> {
        if !self.reply.trim().is_empty() {
            return None;
        }
        let (first, rest) = self.parts.split_first()?;
        let text = part(first)?;
        self.parts = rest;
        Some(text)
    }

    // The same text as one that can be missing can also be an earlier one.
    fn asks(&mut self, said: &Said) -> bool {
        let found = self.next(|part| match part {
            Part::Question(text) if text.trim() == said.text.trim() => Some(text),
            _ => None,
        });
        found.is_some() != said.maybe
    }

    fn stops(&mut self) -> bool {
        self.next(|part| matches!(part, Part::Interrupted).then_some(""))
            .is_some()
    }

    fn reply(&mut self) -> &'a str {
        if let Some(text) = self.next(|part| match part {
            Part::Reply(text) => Some(text),
            _ => None,
        }) {
            self.reply = text;
        }
        self.reply.trim_start()
    }

    fn says(&mut self, text: &str) -> bool {
        let text = markdown::clean(text);
        let rest = self.reply().strip_prefix(text.trim());
        let Some(rest) = rest.filter(|rest| rest.is_empty() || rest.starts_with('\n')) else {
            return false;
        };
        self.reply = rest;
        true
    }

    fn did(&mut self, step: &Step) -> bool {
        let reply = self.reply();
        let (row, rest) = reply.split_once('\n').unwrap_or((reply, ""));
        self.reply = rest;
        is_row_of(row, step)
    }
}

// Whether the export's line for a step says what `step` shows.
fn is_row_of(row: &str, step: &Step) -> bool {
    let Some((what, outcome)) = row
        .strip_prefix("- `")
        .and_then(|row| row.rsplit_once(" · "))
    else {
        return false;
    };
    let (name, about) = what.split_once('`').unwrap_or((what, ""));
    let named = match name {
        tool::READ_FILE | item::READ => "Read file",
        tool::EDIT_FILE | tool::WRITE_FILE | item::EDIT => "File change",
        tool::SHELL | item::RUN => "Command",
        tool::FIND_FILES => "Find files",
        tool::SEARCH_FILES | item::SEARCH => "Search files",
        "web search" => "Web search",
        item::WEB => "Web page",
        item::OTHER => "",
        _ => return false,
    };
    let ended = match step.result {
        "Done" => "done",
        "Failed" => "failed",
        "Stopped" => "interrupted, may have partly run",
        "Declined" | "Blocked" | "Skipped" | "Not run" => "not run",
        _ => return false,
    };
    let pages = match step.pages.len() {
        1 => "1 page".to_owned(),
        n => format!("{n} pages"),
    };
    let ended = outcome == ended || named == "Web search" && outcome == pages;
    named == step.name && ended && is_about(about, step)
}

// Both sides cut a long text, each at its own length, and say so.
fn is_about(about: &str, step: &Step) -> bool {
    let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let about = words(about.trim().trim_matches('`'));
    let shown = if step.target.is_empty() {
        &step.title
    } else {
        &step.target
    };
    let shown = words(shown.trim_matches('`'));
    if about == shown || shown.ends_with(&format!(" in {about}")) && !about.is_empty() {
        return true;
    }
    let within = |text: &str, start: &str| {
        let start = start.trim_end();
        !start.is_empty() && text.starts_with(start)
    };
    match (about.strip_suffix('…'), shown.strip_suffix('…')) {
        (None, None) => false,
        // What was cut is longer than what was not.
        (Some(start), None) => within(&shown, start) && shown != start.trim_end(),
        (None, Some(start)) => within(&about, start) && about != start.trim_end(),
        (Some(one), Some(other)) => within(one, other) || within(other, one),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_of_the_export_counts_only_for_the_step_it_is_about() {
        let step = |name, target: &str, result| Step {
            name,
            target: target.into(),
            result,
            ..Default::default()
        };
        let long = "make tide ".repeat(12);
        let (cut, shown) = (&long[..100], &long[..80]);
        for (row, name, target, result, same) in [
            (
                "- `read_file` `a.md` · done",
                "Read file",
                "a.md",
                "Done",
                true,
            ),
            (
                "- `read_file` `a.md` · done",
                "Read file",
                "b.md",
                "Done",
                false,
            ),
            (
                "- `read_file` `a.md` · done",
                "Read file",
                "a.md",
                "Failed",
                false,
            ),
            (
                "- `edit_file` `a.md` · done",
                "Read file",
                "a.md",
                "Done",
                false,
            ),
            (
                "- `write_file` `a.md` · not run",
                "File change",
                "a.md",
                "Declined",
                true,
            ),
            (
                "- `find_files` `src` · done",
                "Find files",
                "*.rs in src",
                "Done",
                true,
            ),
            (
                "- `find_files` `rc` · done",
                "Find files",
                "*.rs in src",
                "Done",
                false,
            ),
            (
                "- `shell` `echo a · b` · failed",
                "Command",
                "echo a · b",
                "Failed",
                true,
            ),
            (
                "- `shell` ``echo `a` b`` · done",
                "Command",
                "echo `a` b",
                "Done",
                true,
            ),
            (
                "- `shell` `make` · done",
                "Command",
                "make …",
                "Done",
                false,
            ),
            (
                "- `shell` `make …` · done",
                "Command",
                "make",
                "Done",
                false,
            ),
            (
                "- `shell` `make …` · done",
                "Command",
                "male",
                "Done",
                false,
            ),
            ("- `shell` ` …` · done", "Command", "make", "Done", false),
            (
                "- `web search` `tide` · 0 pages",
                "Web search",
                "tide",
                "Done",
                true,
            ),
            (
                "- `web search` `tide` · 2 pages",
                "Web search",
                "tide",
                "Done",
                false,
            ),
            (
                "- `update_tasks` · done",
                "Tool requested",
                "",
                "Done",
                false,
            ),
            ("- `shell` · done", "Command", "make", "Done", false),
            ("make · done", "Command", "make", "Done", false),
        ] {
            assert_eq!(is_row_of(row, &step(name, target, result)), same, "{row}");
        }
        let row = format!("- `shell` `{cut} …` · done");
        assert!(is_row_of(
            &row,
            &step("Command", &format!("{shown}…"), "Done")
        ));
        assert!(!is_row_of(&row, &step("Command", "make tide", "Done")));
    }
}
