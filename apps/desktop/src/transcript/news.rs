//! What the engine says beside a turn's work, as quiet lines.
use super::{Block, Kind, Run, label, markdown};
use crate::agent::{Named, News, Note};

/// The lines above the turn's first words. They come before any of those, so
/// they move none.
pub fn above(out: &mut Vec<Block>, news: &News) {
    if !news.changed.is_empty() {
        let more = match news.more {
            0 => ".".into(),
            n => format!(" and {n} more."),
        };
        out.push(files(
            "Changed since Axio’s last edit: ",
            &news.changed,
            &more,
        ));
    }
    match news.follows.as_deref() {
        Some([]) if news.missing.is_empty() => {
            let gone = "Axio no longer finds instruction files to follow.";
            out.push(label(gone, markdown::MUTED));
        }
        Some(named) if !named.is_empty() => {
            out.push(files("Following the instructions in ", named, "."));
        }
        _ => {}
    }
    for text in &news.missing {
        out.push(label(text.clone(), markdown::WARNING));
    }
}

pub fn note(note: &Note) -> Block {
    let style = if note.failed {
        markdown::WARNING
    } else {
        markdown::MUTED
    };
    label(note.text.clone(), style)
}

fn files(before: &str, named: &[Named], after: &str) -> Block {
    let mut runs = vec![Run::new(before, markdown::MUTED)];
    for (n, file) in named.iter().enumerate() {
        if n > 0 {
            runs.push(Run::new(", ", markdown::MUTED));
        }
        runs.push(Run {
            text: file.name.clone(),
            style: markdown::CODE,
            // The leading `./` keeps a file name from reading as an action.
            href: file.file.as_ref().map(|file| format!("./{file}")),
        });
    }
    runs.push(Run::new(after, markdown::MUTED));
    Block::new(Kind::Label, runs)
}
