//! Text of an agent, made fit to show.

/// The longest title or target, in characters.
pub const TITLE_LIMIT: usize = 200;

/// The longest output of a step, in bytes.
pub const OUTPUT_LIMIT: usize = 64 * 1024;

/// The most places outside the folder that a step or a request names.
pub const PLACE_LIMIT: usize = 8;

/// Text that an agent or one of its tools wrote. It has no control
/// characters, but it may hold a secret. The caller passes it through
/// Axio's filter before it is stored or shown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Raw(String);

impl Raw {
    /// For the filter.
    pub fn unfiltered(&self) -> &str {
        &self.0
    }

    /// Several lines, without what does not show.
    pub fn text(text: &str) -> Self {
        Self(clean(text))
    }

    /// The first line that says something, cut to [`TITLE_LIMIT`].
    pub fn line(text: &str) -> Self {
        let text = clean(text);
        let line = text.lines().map(str::trim).find(|line| !line.is_empty());
        Self(cut(line.unwrap_or_default().replace('\t', " ")))
    }

    /// Keep both quotes and only whole words. Cutting a credential in
    /// half can make it unrecognisable to the caller's filter.
    pub(crate) fn quoted(label: &str, words: &str) -> Option<Self> {
        let text = clean(words);
        let line = text.lines().map(str::trim).find(|line| !line.is_empty())?;
        let mut line = line.replace('\t', " ");
        let room = TITLE_LIMIT - label.chars().count() - 3;
        if let Some((at, _)) = line.char_indices().nth(room) {
            let end = line[..at].rfind(char::is_whitespace).unwrap_or(0);
            line.truncate(end);
            line.push('…');
        }
        Some(Self(format!("{label} “{line}”")))
    }

    /// Text that someone agrees to: whole, with a code such as `\u{200b}`
    /// for each character that would not show, and for each blank that only
    /// looks like the ordinary one. Line breaks stay. Backslashes that stand
    /// before a code, or before what only looks like one, are written twice.
    /// So two texts are never the same here, and a text without either is as
    /// it was.
    pub fn exact(text: &str) -> Self {
        Self(exact(text))
    }

    /// Text that someone agrees to, of parts that were each written out by
    /// [`exact`], [`exact_line`] or [`exact_file`].
    pub(crate) fn written_out(parts: String) -> Self {
        Self(parts)
    }

    /// The start and the end of an output, together at most [`OUTPUT_LIMIT`]
    /// bytes, and how many were left out between them. Only whole lines are
    /// kept, because part of one can hold a secret without the name that
    /// gives it away.
    pub fn output(text: &str) -> (Self, usize) {
        let text = clean(text);
        if text.len() <= OUTPUT_LIMIT {
            return (Self(text), 0);
        }
        // Errors usually stand at the end, so more of it is kept.
        let first = text.floor_char_boundary(OUTPUT_LIMIT / 4);
        let first = text[..first].rfind('\n').map_or(0, |at| at + 1);
        let last = text.ceil_char_boundary(text.len() - (OUTPUT_LIMIT - OUTPUT_LIMIT / 4 - 8));
        let last = text[last..]
            .find('\n')
            .map_or(text.len(), |at| last + at + 1);
        let kept = format!("{}…\n{}", &text[..first], &text[last..]);
        (Self(kept), last - first)
    }
}

/// See [`Raw::exact`].
pub(crate) fn exact(text: &str) -> String {
    write_out(text, |letter, _| letter == '\n')
}

/// The same for a path or a name, which is one line: a break has a code too.
pub(crate) fn exact_line(text: &str) -> String {
    write_out(text, |_, _| false)
}

/// The same for what is in a file, or for a list of its changes. The tabs
/// that a line begins with stay. They can look like blanks, so a yes to such
/// a text is never one to remember.
pub(crate) fn exact_file(text: &str) -> String {
    write_out(text, |letter, begins| {
        letter == '\n' || letter == '\t' && begins
    })
}

/// Writes a code for all that does not show as what it is, unless it stays.
/// That is asked with whether only blanks and marks of a change came before
/// it in its line.
fn write_out(text: &str, stays: impl Fn(char, bool) -> bool) -> String {
    let mut written = String::with_capacity(text.len());
    let (mut backslashes, mut begins) = (0, true);
    for (at, letter) in text.char_indices() {
        let blank = letter != ' ' && letter.is_whitespace() || letter == '\u{2800}';
        let coded = (blank || hidden(letter)) && !stays(letter, begins);
        if coded || text[at..].starts_with("u{") {
            written.extend(std::iter::repeat_n('\\', backslashes));
        }
        backslashes = match letter {
            '\\' => backslashes + 1,
            _ => 0,
        };
        begins = letter == '\n' || begins && matches!(letter, '\t' | ' ' | '+' | '-');
        if coded {
            written.extend(letter.escape_unicode());
        } else {
            written.push(letter);
        }
    }
    written
}

/// A line of at most [`TITLE_LIMIT`] characters, which says if it was cut.
fn cut(line: String) -> String {
    match line.char_indices().nth(TITLE_LIMIT) {
        Some(_) => line.chars().take(TITLE_LIMIT - 1).chain(['…']).collect(),
        None => line,
    }
}

/// Text without control sequences, controls and what else does not show.
/// Line ends and tabs stay.
pub(crate) fn clean(text: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        match letter {
            '\u{1b}' => skip_sequence(&mut letters),
            '\r' if letters.peek() == Some(&'\n') => {}
            '\r' => clean.push('\n'),
            '\n' | '\t' => clean.push(letter),
            _ if hidden(letter) => {}
            _ => clean.push(letter),
        }
    }
    clean
}

/// Passes over the rest of a terminal's control sequence.
fn skip_sequence(letters: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    match letters.peek() {
        Some('[') => {
            letters.next();
            letters.find(|letter| !('\u{20}'..='\u{3f}').contains(letter));
        }
        // A title or a link, up to a bell or a string end.
        Some(']') => {
            while let Some(letter) = letters.next() {
                if letter == '\u{7}' || letter == '\u{1b}' && letters.next_if_eq(&'\\').is_some() {
                    break;
                }
            }
        }
        _ => {}
    }
}

/// The characters that Axio's own review of a change refuses to pass over.
/// A test holds the two lists together.
pub(crate) fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{ad}' | '\u{34f}' | '\u{600}'..='\u{605}' | '\u{61c}' | '\u{6dd}'
            | '\u{70f}' | '\u{890}'..='\u{891}' | '\u{8e2}' | '\u{115f}'..='\u{1160}'
            | '\u{17b4}'..='\u{17b5}' | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}'
            | '\u{110bd}' | '\u{110cd}' | '\u{13430}'..='\u{1343f}'
            | '\u{1bca0}'..='\u{1bca3}' | '\u{1d173}'..='\u{1d17a}'
            | '\u{e0000}'..='\u{e0fff}')
}

/// What stands between the words of a command, beside spaces.
const APART: &str = ";|&<>(){}=,";

/// Whether a path leads out of a folder, judged by the text of both.
pub(crate) fn outside(folder: &str, path: &str) -> bool {
    use std::path::{Component, Path, PathBuf};
    let resolved = |path: PathBuf| {
        let mut resolved = PathBuf::new();
        for part in path.components() {
            match part {
                Component::CurDir => {}
                Component::ParentDir => {
                    resolved.pop();
                }
                part => resolved.push(part),
            }
        }
        resolved
    };
    // The agent's shell or tool may take it for the person's own folder.
    path.starts_with('~')
        || !resolved(Path::new(folder).join(path)).starts_with(resolved(folder.into()))
}

/// The places outside a folder among some paths, for a person to read. Two
/// that differ are both told, also where a cut takes away the difference.
pub(crate) fn places<P: AsRef<str>>(folder: &str, paths: impl IntoIterator<Item = P>) -> Vec<Raw> {
    let mut places = Vec::new();
    for path in paths {
        let path = path.as_ref();
        let place = exact_line(path);
        if places.len() < PLACE_LIMIT && outside(folder, path) && !places.contains(&place) {
            places.push(place);
        }
    }
    places.into_iter().map(|place| Raw(cut(place))).collect()
}

/// What can be a path in the text of a command. One that is made up as it
/// runs, such as by a variable, is not among them.
pub(crate) fn paths(command: &str) -> Vec<String> {
    let words = command.replace(['\'', '"'], "");
    let words = words.split(|it: char| it.is_whitespace() || APART.contains(it));
    let mut paths = Vec::new();
    for word in words {
        let word = word.strip_prefix("file://").unwrap_or(word);
        if word.contains("://") {
            continue;
        }
        for part in word.split([':', '@']) {
            // A path can stand right behind an option of one letter.
            let path = match part.strip_prefix('-') {
                Some(option) if option.starts_with('-') => None,
                Some(option) => option.get(1..),
                None => Some(part),
            };
            let path = path.filter(|it| !it.is_empty() && *it != "/dev/null");
            paths.extend(path.map(str::to_string));
        }
    }
    paths
}

/// Whether a command shows by its text that it names nothing outside of a
/// folder. What can stand for a path without showing it, such as a
/// variable, is a no.
pub(crate) fn stays_inside(folder: &str, command: &str) -> bool {
    // Quotes join what they stand between.
    let words = command.replace(['\'', '"'], "");
    let apart = |it: char| it.is_whitespace() || APART.contains(it) || [':', '@'].contains(&it);
    let mut words = words.split(apart);
    !command.contains(['$', '`', '\\'])
        && words.all(|word| match word {
            "/dev/null" => true,
            // A path can stand right behind an option.
            option if option.starts_with('-') => {
                !option.contains(['/', '~']) && !option.contains("..")
            }
            path => !outside(folder, path),
        })
}
