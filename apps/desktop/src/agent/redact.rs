//! What Desktop shows of text that a command or the engine wrote. The text
//! may hold secrets, so whatever cannot be told from one is hidden. All of it
//! is judged first and shortened afterwards, so no cut hides what a line is.
//!
//! The engine's judgement of a word and of a private key is shared. It lets
//! all other long values pass. Desktop does not, and makes exceptions only
//! for what a person needs to find the cause: a path, a commit, a test's name
//! and a line that only divides.
use crate::{drafts, markdown};
use std::{ops::Range, path::Path};

#[path = "../../../apps/cli/src/redact/token.rs"]
pub(super) mod token;

#[cfg(test)]
mod tests;

const MARK: &str = "[redacted]";
// A name with one of these before `=` or `:` marks the rest of the line.
const NAMES: [&str; 11] = [
    "key",
    "token",
    "secret",
    "passw",
    "passphrase",
    "pwd",
    "auth",
    "credential",
    "cookie",
    "signature",
    "private",
];
// Files whose name may hold one of `NAMES` with a line number after it.
// Settings files are not among them, since those hold values.
const SOURCES: [&str; 22] = [
    "rs", "py", "js", "mjs", "cjs", "ts", "tsx", "jsx", "go", "c", "h", "cc", "cpp", "hpp", "m",
    "java", "kt", "swift", "rb", "php", "cs", "sh",
];

/// The lines and bytes at the start and at the end of a shortened text.
struct Bound {
    lines: (usize, usize),
    bytes: (usize, usize),
}
// Errors usually stand at the end, so more of it shows.
const SHOWN: Bound = Bound {
    lines: (8, 16),
    bytes: (700, 1300),
};
// The engine keeps up to 1,000 lines and 32 KiB of each of the two streams.
const KEPT: Bound = Bound {
    lines: (1000, 1000),
    bytes: (32 * 1024, 32 * 1024),
};

/// Bound diagnostic output, strip controls and mask likely secrets.
/// An unlabelled value can still show. Never use this to preview a command
/// for approval, since that needs the exact original text.
pub fn redact(text: &str, home: Option<&Path>) -> String {
    let most = SHOWN.bytes.0 + SHOWN.bytes.1;
    let mut out = String::new();
    let masked = mask(text, home);
    for (lines, line) in masked.lines().filter(|l| !l.is_empty()).enumerate() {
        if lines == SHOWN.lines.0 + SHOWN.lines.1 || out.len() + line.len() > most {
            let room = most.saturating_sub(out.len());
            if lines < SHOWN.lines.0 + SHOWN.lines.1 {
                out.push_str(&line[..boundary(line, room)]);
            }
            out.push('…');
            break;
        }
        out.push_str(line);
        out.push('\n');
    }
    out.trim_end_matches('\n').to_owned()
}

/// A command's whole output with likely secrets masked, as far as it is kept.
pub fn output(text: &str, home: Option<&Path>) -> String {
    let mut out = mask(text, home);
    if let Some(gap) = gap(&out, &KEPT) {
        let mark = format!("[{}]", left_out(&out, &gap));
        out = around(&out, &gap, &mark).concat();
    }
    out
}

/// The part of an output that is left out until the user asks for all of it.
pub fn excerpt(output: &str) -> Option<Range<usize>> {
    gap(output, &SHOWN)
}

/// The text before and after a gap, with `mark` on a line of its own.
pub fn around<'a>(text: &'a str, gap: &Range<usize>, mark: &'a str) -> [&'a str; 5] {
    let head = &text[..gap.start];
    let above = if head.ends_with('\n') { "" } else { "\n" };
    [head, above, mark, "\n", &text[gap.end..]]
}

/// Says what a gap leaves out.
pub fn left_out(text: &str, gap: &Range<usize>) -> String {
    let lines = text[gap.clone()].lines().count();
    let whole = text[..gap.start].ends_with('\n') && text[..gap.end].ends_with('\n');
    match (lines, whole) {
        (1, true) => "1 line left out".into(),
        (1, false) => "Part of a long line left out".into(),
        (_, true) => format!("{lines} lines left out"),
        (_, false) => format!("{lines} lines left out or cut short"),
    }
}

fn gap(text: &str, most: &Bound) -> Option<Range<usize>> {
    if text.lines().count() <= most.lines.0 + most.lines.1
        && text.len() <= most.bytes.0 + most.bytes.1
    {
        return None;
    }
    let mut start = 0;
    for line in text.split_inclusive('\n').take(most.lines.0) {
        if start + line.len() > most.bytes.0 {
            break;
        }
        start += line.len();
    }
    if start == 0 {
        start = boundary(text, most.bytes.0);
    }
    let mut end = text.len();
    for line in text.split_inclusive('\n').rev().take(most.lines.1) {
        if text.len() - end + line.len() > most.bytes.1 {
            break;
        }
        end -= line.len();
    }
    if end == text.len() {
        end = text.len() - most.bytes.1.min(text.len());
        while !text.is_char_boundary(end) {
            end += 1;
        }
    }
    (start < end).then_some(start..end)
}

// The last place up to `at` that does not split a character.
fn boundary(text: &str, at: usize) -> usize {
    (0..=at.min(text.len()))
        .rev()
        .find(|at| text.is_char_boundary(*at))
        .unwrap_or(0)
}

fn mask(text: &str, home: Option<&Path>) -> String {
    let home = home
        .and_then(Path::to_str)
        .filter(|h| h.len() > 1)
        .map(|h| h.trim_end_matches('/'));
    let text = token::private_keys(&markdown::clean(&markdown::without_sequences(text)));
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        out.push_str(mask_line(&spaces(&without_home(line, home))).trim_end());
        out.push('\n');
    }
    out.trim_matches('\n').to_owned()
}

fn without_home(line: &str, home: Option<&str>) -> String {
    let mut line = line.to_owned();
    if let Some(home) = home {
        let mut from = 0;
        while let Some(at) = line[from..].find(home).map(|at| at + from) {
            let end = at + home.len();
            if line[end..].starts_with(|c: char| c.is_alphanumeric() || "._-".contains(c)) {
                from = end;
            } else {
                line.replace_range(at..end, "~");
                from = at + 1;
            }
        }
    }
    for base in ["/Users/", "/home/", r"\Users\"] {
        while let Some(at) = line.find(base) {
            let rest = &line[at + base.len()..];
            let end = if base.starts_with('\\') {
                rest.find(['\\', '/', '"', '\'', ')'])
            } else {
                rest.find(['/', ' ', '"', '\'', ')'])
            }
            .unwrap_or(rest.len());
            line.replace_range(at..at + base.len() + end, "~");
        }
    }
    line
}

// Tabs as spaces, so a marker on the next line points at the same column.
fn spaces(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut column = 0;
    for c in line.chars() {
        let width = if c == '\t' { 8 - column % 8 } else { 1 };
        if c == '\t' {
            out.extend(std::iter::repeat_n(' ', width));
        } else {
            out.push(c);
        }
        column += width;
    }
    out
}

fn mask_line(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut previous = String::new();
    let mut excepted = false;
    let mut rest = line;
    while !rest.is_empty() {
        let blank = rest.len() - rest.trim_start().len();
        out.push_str(&rest[..blank]);
        rest = &rest[blank..];
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let (word, after) = rest.split_at(end);
        rest = after;
        if let Some(shown) = before_secret(&previous, word, rest.trim_start(), &mut excepted) {
            // The value may run on, as in `Authorization: Bearer …`.
            out.push_str(&shown);
            out.push_str(MARK);
            break;
        }
        let commit = previous == "commit"
            && word.len() == 40
            && word.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        if matches!(previous.as_str(), "bearer" | "basic")
            || word.replace("node_modules/@", "").contains('@')
        {
            out.push_str(MARK);
        } else if commit {
            out.push_str(word);
        } else {
            out.push_str(&tokens(word));
        }
        previous = word.to_ascii_lowercase();
    }
    out
}

// What still shows of a word if the rest of its line has to go, because the
// word names a secret or is one itself. `excepted` tells whether the line
// already held a name that only looked like that of a secret.
fn before_secret(previous: &str, word: &str, next: &str, excepted: &mut bool) -> Option<String> {
    if option(previous, word) {
        return Some(String::new());
    }
    let space = |end: usize| if end == word.len() { " " } else { "" };
    let up_to = |name: Range<usize>, end: usize| {
        let (before, name) = (tokens(&word[..name.start]), &word[name.start..end]);
        format!("{before}{name}{}", space(end))
    };
    // A named value, as in `token=…`, `"api_key": …` or `?key=…`.
    let mut from = 0;
    for (at, sign) in word.match_indices(['=', ':']) {
        let name = name(&word[..at])..at;
        if at < from || !secretive(&word[name.clone()], sign) {
            continue;
        }
        let Some(end) = harmless(word, name.start, at) else {
            return Some(up_to(name, at + 1));
        };
        (*excepted, from) = (true, end);
        if quotes(&word[end..], next) {
            return Some(format!("{}:{}", tokens(&word[..end]), space(end + 1)));
        }
    }
    // One with a space before its sign. Signs alone only divide.
    let last = name(word)..word.len();
    if next.starts_with(['=', ':'])
        && next.contains(|c: char| !matches!(c, '=' | ':' | ' '))
        && secretive(&word[last.clone()], &next[..1])
    {
        return Some(up_to(last, word.len()));
    }
    // After an exception a name needs no sign.
    let name = named(&word[from..]).filter(|_| *excepted)?;
    let name = from + name.start..from + name.end;
    let ends = name.end == word.len() && next.is_empty();
    (!ends).then(|| up_to(name.clone(), name.end))
}

// Whether a word is the value of an option that names a secret, or a user with
// a password, as in `curl -u user:…`.
fn option(previous: &str, word: &str) -> bool {
    fn bare(word: &str) -> &str {
        word.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-')
    }
    let user = |option: &str| matches!(option, "-u" | "--user" | "--proxy-user");
    let before = bare(previous);
    if before.starts_with('-') && !before.contains(['=', ':']) {
        // Usage lines say `--token <TOKEN>`.
        let usage = word.strip_prefix('<').and_then(|w| w.split_once('>'));
        let usage = usage.is_some_and(|(w, _)| w.bytes().all(|b| b.is_ascii_uppercase()));
        if secretive(before, "=") || before.ends_with("pass") {
            return !usage;
        }
        if user(before) && word.contains(':') {
            return true;
        }
    }
    let word = bare(word).to_ascii_lowercase();
    let (option, value) = match word.split_once('=') {
        Some((option, value)) => (option, value),
        None => word.split_at_checked(2).unwrap_or((&word, "")),
    };
    user(option) && value.contains(':')
}

// Where the name at the end of `text` starts. It may stand in brackets, as in
// `config["password"]`.
fn name(text: &str) -> usize {
    text.char_indices()
        .rev()
        .take_while(|(_, c)| named_with(*c) || "[]".contains(*c))
        .last()
        .map_or(text.len(), |(at, _)| at)
}

fn named_with(c: char) -> bool {
    c.is_alphanumeric() || "_-.\"'".contains(c)
}

// The first name in `text` that may be that of a secret.
fn named(text: &str) -> Option<Range<usize>> {
    let mut start = 0;
    for part in text.split(|c| !named_with(c)) {
        let name = start..start + part.len();
        if secretive(part, ":") {
            return Some(name);
        }
        start = name.end + text[name.end..].chars().next().map_or(0, char::len_utf8);
    }
    None
}

// Whether `name` may be that of a secret, with `sign` after it. A test runner
// prints `PASS:` too.
fn secretive(name: &str, sign: &str) -> bool {
    let small = name.to_ascii_lowercase();
    let quoted = |c| matches!(c, '"' | '\'');
    if small.trim_matches(quoted) == "pass" {
        return sign == "=";
    }
    let word = |at: usize| {
        let (before, rest) = name.split_at(at);
        let (pass, after) = rest.split_at(4);
        let starts = |c: char| !c.is_alphanumeric() || c.is_lowercase() && pass.starts_with('P');
        let ends = |c: char| !c.is_alphabetic() || c.is_uppercase() && pass != "PASS";
        before.chars().next_back().is_none_or(starts) && after.chars().next().is_none_or(ends)
    };
    NAMES.iter().any(|s| small.contains(s)) || small.match_indices("pass").any(|(at, _)| word(at))
}

// Where a name that ends at `at` and only looks like that of a secret ends with
// what belongs to it: the exception that tells which name is missing, or a
// source file with a line number, as in `src/token.rs:12`.
fn harmless(word: &str, start: usize, at: usize) -> Option<usize> {
    let name = &word[start..at];
    if name == "KeyError" && at + 1 == word.len() {
        return Some(word.len());
    }
    let source = word[..start].ends_with('/')
        && !word.contains("://")
        && name
            .rsplit_once('.')
            .is_some_and(|(_, end)| SOURCES.contains(&end));
    let number = |at: usize, most: usize| {
        let after = word[at..].strip_prefix(':')?;
        let digits = after.bytes().take_while(u8::is_ascii_digit).count();
        let alone = !after[digits..].starts_with(|c: char| !matches!(c, ':' | ')' | ','));
        ((1..=most).contains(&digits) && alone).then_some(at + 1 + digits)
    };
    let line = number(at, 6).filter(|_| source)?;
    // A longer column could be a code that stands on that line.
    Some(number(line, 4).unwrap_or(line))
}

// Whether a place in a file is followed by the text that stands there, as
// search results have it, and not by what a tool says about it.
fn quotes(after: &str, next: &str) -> bool {
    let Some(text) = after.strip_prefix(':') else {
        return false;
    };
    let text = if text.is_empty() { next } else { text };
    let said = text.strip_prefix("fatal ").unwrap_or(text);
    let end = said.find(|c: char| !c.is_ascii_alphabetic());
    let (word, after) = said.split_at(end.unwrap_or(said.len()));
    let tool =
        matches!(word, "error" | "warning" | "note" | "help") && after.starts_with([':', '[']);
    let raised = (word.ends_with("Error") || word.ends_with("Exception"))
        && (after.is_empty() || after.starts_with(':'));
    !(text.is_empty() || tool || raised)
}

fn keyish(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '/' | '=')
}

// Replaces each run of key-like characters that may be a key.
fn tokens(word: &str) -> String {
    let mut out = String::with_capacity(word.len());
    let mut at = 0;
    while at < word.len() {
        let rest = &word[at..];
        let end = at + rest.find(|c| !keyish(c)).unwrap_or(rest.len());
        let run = &word[at..end];
        if suspect(run) && !path(word, at..end) && !identifier(&word[..at], run) {
            out.push_str(MARK);
        } else {
            out.push_str(run);
        }
        let next = word[end..].chars().next().map_or(0, char::len_utf8);
        out.push_str(&word[end..end + next]);
        at = end + next;
    }
    out
}

// A long run that mixes letters and digits, a run long enough to be a key
// without digits, or one that holds what the engine takes for a token.
fn suspect(run: &str) -> bool {
    let digits = run.contains(|c: char| c.is_ascii_digit());
    let letters = run.contains(|c: char| c.is_ascii_alphabetic());
    run.len() >= 32 && (digits || letters) || run.len() >= 20 && digits && letters || token(run)
}

fn token(run: &str) -> bool {
    run.split(['+', '/', '=']).any(token::secret)
}

// Whether a run is a path. A slash says little, since base64 has them too. So
// it must also start like a path or end like a file, and consist of words. An
// address keeps its secrets in such words, so it never counts.
fn path(word: &str, run: Range<usize>) -> bool {
    let part = |c: char| keyish(c) || c == '.';
    let text = &word[run.clone()];
    let before = word[..run.start].trim_end_matches(part).len();
    let after = &word[run.end..];
    let whole = &word[before..word.len() - after.trim_start_matches(part).len()];
    let rooted = ["/", "./", "../"].iter().any(|s| whole.starts_with(s));
    let file = whole.rsplit_once('.').is_some_and(|(_, end)| {
        end.len() <= 10
            && end.starts_with(|c: char| c.is_ascii_alphabetic())
            && end.bytes().all(|b| b.is_ascii_alphanumeric())
    });
    text.contains('/')
        && !text.contains(['+', '='])
        && !word.contains("://")
        && (rooted || file)
        && !token(text)
        && drafts::readable(text)
        && spelled(text)
}

// Whether nearly all of a path is spelled in words: three letters or more, in
// small letters after the first, and not without vowels for long. Chance
// spells a few words into a key that slashes cut into short parts, but hardly
// ever all of it.
fn spelled(text: &str) -> bool {
    let (mut all, mut other) = (0, 0);
    for part in text.split(|c: char| !c.is_ascii_alphanumeric()) {
        let inner = part.get(1..).unwrap_or_default();
        if part.contains(|c: char| c.is_ascii_digit())
            && inner.contains(|c: char| c.is_ascii_uppercase())
        {
            return false;
        }
        all += part.len();
        let mut rest = part;
        while !rest.is_empty() {
            let small = rest[1..].bytes().take_while(u8::is_ascii_lowercase).count();
            let (word, after) = rest.split_at(1 + small);
            let consonants = word.split(|c: char| "aeiouyAEIOUY".contains(c));
            let known = small >= 2
                && word.starts_with(|c: char| c.is_ascii_alphabetic())
                && consonants.map(str::len).max() <= Some(4);
            other += if known { 0 } else { word.len() };
            rest = after;
        }
    }
    other <= 6 && other * 5 <= all
}

// Whether a run is a name of joined words in a module, such as a test's.
fn identifier(before: &str, run: &str) -> bool {
    before.ends_with("::")
        && run
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        && !token(run)
        && drafts::readable(run)
}
