// Text and selections use UTF-8 byte offsets internally. Only platform text
// services and the saved cursor interface use UTF-16.
use crate::find::Options;
use icu_normalizer::ComposingNormalizer;
use std::collections::VecDeque;
use std::ops::Range;
use std::time::{Duration, Instant};
use unicode_segmentation::UnicodeSegmentation;

pub use crate::project::position::{lines, newline, utf8};

pub fn matches(text: &str, query: &str) -> Vec<Range<usize>> {
    filtered_matches(text, query, Options::default())
}

fn ascii_word(byte: u8) -> bool {
    byte == b'_' || byte.is_ascii_alphanumeric()
}

fn inside_word(text: &str, at: usize) -> bool {
    if at == 0 || at == text.len() {
        return false;
    }
    let bytes = text.as_bytes();
    if bytes[at - 1].is_ascii() && bytes[at].is_ascii() {
        return ascii_word(bytes[at - 1]) && ascii_word(bytes[at]);
    }
    let word = |g: &str| g.starts_with(|c: char| c == '_' || c.is_alphanumeric());
    text[..at].graphemes(true).next_back().is_some_and(word)
        && text[at..].graphemes(true).next().is_some_and(word)
}

// Keep a mapping back to whole graphemes so neither normalization nor a
// case change can split an emoji or a decomposed character during replacement.
pub(crate) fn filtered_matches(text: &str, query: &str, options: Options) -> Vec<Range<usize>> {
    if query.is_empty() {
        return vec![];
    }
    let scan = |source: &str, needle: &str, map: &[(usize, usize)]| {
        if map.is_empty() && !options.whole_word {
            return source
                .match_indices(needle)
                .map(|(i, s)| i..i + s.len())
                .collect();
        }
        let original = |i| {
            if map.is_empty() {
                Some(i)
            } else {
                map.binary_search_by_key(&i, |p| p.0).ok().map(|p| map[p].1)
            }
        };
        let mut at = 0;
        let mut hits = Vec::new();
        while let Some(pos) = source[at..].find(needle) {
            let start = at + pos;
            let end = start + needle.len();
            if let (Some(a), Some(b)) = (original(start), original(end))
                && (!options.whole_word || (!inside_word(text, a) && !inside_word(text, b)))
            {
                hits.push(a..b);
                at = end;
            } else {
                // A rejected match can contain the start of an eligible one.
                at = start + source[start..].chars().next().unwrap().len_utf8();
                // No interior of this identifier can begin a whole-word hit.
                if options.whole_word {
                    let bytes = source.as_bytes();
                    while at < bytes.len() && ascii_word(bytes[at - 1]) && ascii_word(bytes[at]) {
                        at += 1;
                    }
                }
            }
        }
        hits
    };
    if text.is_ascii() && query.is_ascii() {
        return if options.match_case {
            scan(text, query, &[])
        } else {
            scan(&text.to_ascii_lowercase(), &query.to_ascii_lowercase(), &[])
        };
    }
    let nfc = ComposingNormalizer::new_nfc();
    // Lowercase each scalar on both sides. Whole-string lowercasing can
    // turn a capital sigma into a final sigma depending on its neighbours.
    let fold = |s: &str| {
        if options.match_case {
            return nfc.normalize(s).into_owned();
        }
        let lower: String = s
            .chars()
            .flat_map(char::to_lowercase)
            .map(|c| if c == 'ς' { 'σ' } else { c })
            .collect();
        nfc.normalize(&lower).into_owned()
    };
    let needle = fold(query);
    let mut source = String::with_capacity(text.len());
    let mut map = Vec::new();
    for (i, g) in text.grapheme_indices(true) {
        map.push((source.len(), i));
        if options.match_case && g.is_ascii() {
            source.push_str(g);
        } else if g.is_ascii() {
            source.extend(g.chars().map(|c| c.to_ascii_lowercase()));
        } else {
            source.push_str(&fold(g));
        }
    }
    map.push((source.len(), text.len()));
    scan(&source, &needle, &map)
}

fn punctuation(g: &str) -> bool {
    g.starts_with(|c: char| c.is_ascii_punctuation() && c != '_')
}

fn token_len(text: &str, back: bool, code: bool) -> usize {
    let mut words = text.split_word_bounds();
    let Some(word) = (if back {
        words.next_back()
    } else {
        words.next()
    }) else {
        return 0;
    };
    let edge = if back {
        word.graphemes(true).next_back()
    } else {
        word.graphemes(true).next()
    };
    // Group adjacent operators, but stop inside a dotted identifier.
    let operator = edge.is_some_and(punctuation);
    if !code && !operator {
        return word.len();
    }
    let graphemes = if operator { text } else { word }.graphemes(true);
    let same = |g: &&str| punctuation(g) == operator;
    if back {
        graphemes.rev().take_while(same).map(str::len).sum()
    } else {
        graphemes.take_while(same).map(str::len).sum()
    }
}

#[derive(Default)]
struct History {
    undo: VecDeque<Change>,
    redo: Vec<Change>,
    bytes: usize,
    base: Option<String>,
}
impl History {
    fn set_base(&mut self, base: &str) {
        self.bytes -= self.base.as_ref().map_or(0, String::len);
        self.base = Some(base.to_owned());
        self.bytes += base.len();
        self.trim();
    }
    fn trim(&mut self) {
        while self.undo.len() > 512 || self.bytes > 8 * 1024 * 1024 {
            let oldest = self.undo.pop_front().unwrap_or_else(|| self.redo.remove(0));
            self.bytes -= oldest.size();
        }
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Run {
    Type,
    Backspace,
    Delete,
}
struct Change {
    selection: (usize, usize),
    at: usize,
    before: String,
    after: String,
    combined_base: Option<String>,
    after_selection: Option<crate::project::Selection>,
}
impl Change {
    fn size(&self) -> usize {
        self.before.len() + self.after.len() + self.combined_base.as_ref().map_or(0, String::len)
    }
}
struct Saved {
    key: String,
    stamp: String,
    history: History,
    scroll: usize,
    left: f32,
    unwrapped: bool,
    reveal: bool,
    top_row: Option<(usize, usize)>,
    selection: Option<(usize, usize)>,
}

#[derive(Default)]
pub struct Document {
    pub review_marks: Vec<u8>,
    pub text: String,
    pub mode: i32,
    pub name: &'static str,
    pub key: String,
    pub anchor: usize,
    pub caret: usize,
    pub stamp: u64,
    pub revision: u64,
    pub pending_base: Option<String>,
    pub marked: Option<Range<usize>>,
    pub prompts: Vec<String>,
    distance: usize,
    history: History,
    run: Option<(Run, Instant)>,
    recorded: bool,
    saved: VecDeque<Saved>,
    pub unwrapped: bool,
    pub left: f32,
    pub scroll: usize,
    pub reveal: bool,
    pub top_row: Option<(usize, usize)>,
}

impl Document {
    pub fn editable(&self) -> bool {
        !matches!(self.mode, 2 | 9 | 13)
    }
    pub fn field(&self) -> bool {
        matches!(self.mode,4..=8|10..=12|14..=30|32|34..=36)
    }
    pub fn range(&self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }
    pub fn cursor(&self) -> usize {
        self.text[..self.caret].encode_utf16().count()
    }
    pub fn end_run(&mut self) {
        self.run = None;
    }
    pub fn select(&mut self, a: usize, b: usize) {
        self.end_run();
        self.anchor = a;
        self.caret = b;
        self.stamp += 1;
        self.reveal = true;
        self.distance = 0;
    }
    pub fn forget(&mut self, key: &str) {
        if key == self.key {
            self.end_run();
            self.history = History::default();
        }
        self.saved.retain(|s| s.key != key);
    }
    // A moved file keeps its undo history, selection and scroll position.
    pub fn rename(&mut self, key: &str, next: &str) {
        if key == next {
            return;
        }
        self.saved.retain(|s| s.key != next);
        if self.key == next {
            self.key.clear();
        }
        let saved = self.saved.iter_mut().map(|s| &mut s.key);
        for name in saved.chain([&mut self.key]) {
            if *name == key {
                *name = next.into();
            }
        }
    }
    pub fn load(&mut self, key: &str, (mode, name): (i32, &'static str), text: &str, units: usize) {
        if !self.key.is_empty() {
            self.saved.push_back(Saved {
                key: std::mem::take(&mut self.key),
                stamp: crate::drafts::fingerprint(self.text.as_bytes()),
                history: std::mem::take(&mut self.history),
                scroll: self.scroll,
                left: self.left,
                unwrapped: self.unwrapped,
                reveal: self.reveal,
                top_row: self.top_row,
                selection: (self.mode == 1 && self.marked.is_none() && self.anchor != self.caret)
                    .then_some((self.anchor, self.caret)),
            });
        }
        self.key = key.into();
        self.review_marks.clear();
        self.mode = mode;
        self.name = name;
        self.left = 0.;
        self.text = text.into();
        self.history = History::default();
        self.pending_base = None;
        self.recorded = false;
        self.marked = None;
        self.prompts.clear();
        self.scroll = 0;
        self.top_row = None;
        self.revision += 1;
        let cursor = utf8(text, units);
        self.select(cursor, cursor);
        if let Some(idx) = self.saved.iter().position(|entry| entry.key == key) {
            let entry = self.saved.remove(idx).unwrap();
            if entry.stamp == crate::drafts::fingerprint(text.as_bytes()) {
                self.history = entry.history;
                if mode == 1
                    && let Some((anchor, caret)) = entry.selection
                {
                    self.select(anchor, caret);
                }
                if mode != 1 || entry.unwrapped == self.unwrapped {
                    self.scroll = entry.scroll;
                    self.left = entry.left;
                    self.reveal = entry.reveal;
                    self.top_row = entry.top_row;
                }
            }
        }
        while self.saved.len() > 64
            || self.saved.iter().map(|s| s.history.bytes).sum::<usize>() > 32 * 1024 * 1024
        {
            self.saved.pop_front();
        }
    }
    pub fn insert(&mut self, s: &str) {
        self.edit(self.range(), s, None);
    }
    pub fn complete_path(&mut self, revision: u64, before: &str, value: &str) -> bool {
        let selection = self.range();
        if self.mode != 3
            || self.marked.is_some()
            || self.revision != revision
            || before.len() > selection.start
            || !self.text.starts_with(before)
            || value.is_empty()
        {
            return false;
        }
        // Keep the original caret for Undo when replacing an @prefix.
        self.edit(before.len()..selection.end, value, None);
        self.revision != revision
    }
    pub fn edit_lines(&mut self, revision: u64, edit: crate::project::lines::Edit) -> bool {
        if self.mode != 1 || self.marked.is_some() || self.revision != revision {
            return false;
        }
        let at = edit.after;
        if self.text[edit.range.clone()] != edit.value {
            self.edit(edit.range, &edit.value, None);
            if self.revision == revision {
                return false;
            }
            if let Some(change) = self.history.undo.back_mut() {
                change.after_selection = Some(at);
            }
        }
        self.select(at.anchor, at.caret);
        true
    }
    // Only a combine step changes the version that Save may replace.
    pub fn combine(
        &mut self,
        text: &str,
        original: &str,
        disk: &str,
        at: crate::project::Selection,
    ) -> bool {
        if self.mode != 1
            || self.marked.is_some()
            || text.is_empty()
            || text == self.text
            || !text.is_char_boundary(at.anchor)
            || !text.is_char_boundary(at.caret)
            || text.contains('\0')
        {
            return false;
        }
        // The project caps each input at 256 KiB, well inside one history slot.
        self.edit(0..self.text.len(), text, None);
        self.select(at.anchor, at.caret);
        let h = &mut self.history;
        let change = h.undo.back_mut().unwrap();
        change.combined_base = Some(original.into());
        change.after_selection = Some(at);
        h.bytes += original.len();
        h.set_base(disk);
        true
    }
    pub fn mark_saved(&mut self) {
        if self.history.base.is_some() {
            self.history.set_base(&self.text);
        }
    }
    pub fn type_text(&mut self, s: &str, now: Instant) {
        let single = !s.contains(newline) && s != "\t" && s.graphemes(true).count() == 1;
        self.edit(self.range(), s, single.then_some((Run::Type, now)));
    }
    fn edit(&mut self, range: Range<usize>, s: &str, run: Option<(Run, Instant)>) {
        if !self.editable() || s.contains('\0') || self.field() && s.contains(newline) {
            return;
        }
        let mut change = Change {
            selection: (self.anchor, self.caret),
            at: range.start,
            before: self.text[range.clone()].to_owned(),
            after: s.into(),
            combined_base: None,
            after_selection: None,
        };
        // IMEs replace the same provisional span until they commit. Keep
        // the pre-composition text so Undo never restores preedit syllables.
        let h = &mut self.history;
        // An unchanged first preedit has no history entry of its own.
        if self.recorded
            && self.marked.as_ref() == Some(&range)
            && h.undo
                .back()
                .is_some_and(|last| last.at == range.start && last.after == change.before)
        {
            let last = h.undo.pop_back().unwrap();
            h.bytes -= last.size();
            change.before = last.before;
            change.selection = last.selection;
        }
        let join = self
            .run
            .zip(run)
            .is_some_and(|((kind, prev), (next, now))| {
                kind == next && now.duration_since(prev) < Duration::from_secs(1)
            });
        let end = range.start + s.len();
        self.text.replace_range(range, s);
        self.marked = None;
        self.revision += 1;
        self.select(end, end);
        self.recorded = change.before != change.after;
        if !self.recorded {
            return;
        }
        self.run = run;
        let h = &mut self.history;
        h.bytes -= h.redo.drain(..).map(|c| c.size()).sum::<usize>();
        h.bytes += change.size();
        match (join, run, h.undo.back_mut()) {
            (true, Some((Run::Type, _)), Some(last))
                if change.before.is_empty() && last.at + last.after.len() == change.at =>
            {
                last.after.push_str(s);
            }
            (true, Some((Run::Delete, _)), Some(last)) if last.at == change.at => {
                last.before.push_str(&change.before);
            }
            (true, Some((Run::Backspace, _)), Some(last))
                if change.at + change.before.len() == last.at =>
            {
                last.at = change.at;
                last.before.insert_str(0, &change.before);
            }
            _ => h.undo.push_back(change),
        }
        h.trim();
    }
    pub fn history(&mut self, redo: bool) {
        if !self.editable() || self.marked.is_some() {
            return;
        }
        self.end_run();
        let item = if redo {
            self.history.redo.pop()
        } else {
            self.history.undo.pop_back()
        };
        let Some(mut change) = item else { return };
        if let Some(base) = &mut change.combined_base {
            // Save can advance the disk version between Combine and Undo.
            std::mem::swap(base, self.history.base.as_mut().unwrap());
            self.pending_base.clone_from(&self.history.base);
        }
        let (from, to) = if redo {
            (&change.before, &change.after)
        } else {
            (&change.after, &change.before)
        };
        let end = change.at + to.len();
        self.text
            .replace_range(change.at..change.at + from.len(), to);
        self.revision += 1;
        if redo {
            if let Some(at) = change.after_selection {
                self.select(at.anchor, at.caret);
            } else {
                self.select(end, end);
            }
            self.history.undo.push_back(change);
        } else {
            self.select(change.selection.0, change.selection.1);
            self.history.redo.push(change);
        }
    }
    pub fn word_at(&self, i: usize) -> Range<usize> {
        let Some((start, word)) = self
            .text
            .split_word_bound_indices()
            .find(|(n, s)| *n + s.len() > i)
        else {
            return i..i;
        };
        if word.starts_with(newline) {
            return i..i;
        }
        // Unicode word boundaries can include a dot between two identifiers.
        let mut at = start;
        if self.mode == 1 {
            for (offset, g) in word.grapheme_indices(true).filter(|(_, g)| punctuation(g)) {
                let punct = start + offset;
                if i < punct {
                    return at..punct;
                }
                at = punct + g.len();
                if i < at {
                    return punct..at;
                }
            }
        }
        at..start + word.len()
    }
    pub fn step(&self, back: bool, word: bool) -> usize {
        if word {
            let text = if back {
                &self.text[..self.caret]
            } else {
                &self.text[self.caret..]
            };
            let blank = |c: char| c.is_whitespace() && !newline(c);
            let rest = if back {
                text.trim_end_matches(blank)
            } else {
                text.trim_start_matches(blank)
            };
            let mut n = text.len() - rest.len();
            let line_break = if back {
                rest.ends_with(newline)
            } else {
                rest.starts_with(newline)
            };
            if n == 0 || !line_break {
                n += token_len(rest, back, self.mode == 1);
            }
            return if back { self.caret - n } else { self.caret + n };
        }
        if back {
            self.text[..self.caret]
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(i, _)| i)
        } else {
            self.caret
                + self.text[self.caret..]
                    .graphemes(true)
                    .next()
                    .map_or(0, str::len)
        }
    }
    pub fn delete(&mut self, back: bool, word: bool) {
        if !self.range().is_empty() {
            self.insert("");
            return;
        }
        let at = self.step(back, word);
        if at == self.caret {
            return;
        }
        let range = at.min(self.caret)..at.max(self.caret);
        let single = !word && !self.text[range.clone()].contains(newline);
        let kind = if back { Run::Backspace } else { Run::Delete };
        self.edit(range, "", single.then(|| (kind, Instant::now())));
    }
    pub fn position(&self) -> (usize, usize) {
        let (index, line) = lines(&self.text)
            .enumerate()
            .take_while(|(_, r)| r.start <= self.caret)
            .last()
            .unwrap();
        (
            index + 1,
            1 + self.text[line.start..self.caret].graphemes(true).count(),
        )
    }
    pub fn jump(&mut self, line: usize) -> bool {
        self.jump_to(line, 1)
    }
    pub fn jump_to(&mut self, line: usize, column: usize) -> bool {
        let Some(target) = crate::project::position::offset(&self.text, line, column) else {
            return false;
        };
        self.select(target, target);
        true
    }
    pub fn find(&mut self, q: &str, step: i32, options: Options) -> (usize, usize) {
        let hits = filtered_matches(&self.text, q, options);
        if hits.is_empty() {
            return (0, 0);
        }
        let r = self.range();
        let i = match step {
            2 => {
                return (
                    hits.len(),
                    hits.iter().position(|h| *h == r).map_or(0, |i| i + 1),
                );
            }
            4 => hits.iter().position(|h| h.start >= r.start).unwrap_or(0),
            1 => hits.iter().position(|h| h.start >= r.end).unwrap_or(0),
            -1 => hits
                .iter()
                .rposition(|h| h.end <= r.start)
                .unwrap_or(hits.len() - 1),
            _ => 0,
        };
        self.select(hits[i].start, hits[i].end);
        (hits.len(), i + 1)
    }
    pub fn replace(&mut self, q: &str, value: &str, all: bool, options: Options) -> isize {
        if self.mode != 1 || self.marked.is_some() {
            return -1;
        }
        let mut hits = filtered_matches(&self.text, q, options);
        if hits.is_empty() {
            return 0;
        }
        if !all {
            let r = self.range();
            if !hits.contains(&r) {
                return 0;
            }
            hits = vec![r];
        }
        if self.text.len() - hits.iter().map(|r| r.len()).sum::<usize>()
            + value.len().saturating_mul(hits.len())
            > 1024 * 1024
        {
            return -2;
        }
        let first = hits[0].start;
        let mut at = first;
        let mut result = String::new();
        for hit in &hits {
            result.push_str(&self.text[at..hit.start]);
            result.push_str(value);
            at = hit.end;
        }
        self.edit(first..at, &result, None);
        hits.len() as isize
    }
    pub fn recall(&mut self, older: bool) -> bool {
        if self.mode != 3
            || self.marked.is_some()
            || self.distance == 0 && (!older || !self.text.is_empty())
        {
            return false;
        }
        let d = if older {
            self.distance + 1
        } else {
            self.distance - 1
        };
        if d > self.prompts.len() {
            return false;
        }
        let text = if d == 0 {
            String::new()
        } else {
            self.prompts[self.prompts.len() - d].clone()
        };
        self.edit(0..self.text.len(), &text, None);
        self.distance = d;
        true
    }
    pub fn newline(&mut self) {
        if self.field() {
            return;
        }
        if self.mode != 1 {
            self.insert("\n");
            return;
        }
        let before = &self.text[..self.range().start];
        let start = crate::project::position::line_start(before);
        let indent: String = before[start..]
            .chars()
            .take_while(|c| matches!(c, ' ' | '\t'))
            .collect();
        // Use this line's break, or the previous break on the final line.
        let eol = self.text[before.len()..]
            .find(newline)
            .and_then(|i| self.text[before.len() + i..].graphemes(true).next())
            .or_else(|| before[..start].graphemes(true).next_back())
            .unwrap_or("\n");
        self.insert(&format!("{eol}{indent}"));
    }
    pub fn indent(&mut self, out: bool) {
        if self.mode != 1 || self.marked.is_some() {
            return;
        }
        let r = self.range();
        let start = crate::project::position::line_start(&self.text[..r.start]);
        let mut unit = "    ";
        for row in lines(&self.text).take(200) {
            let line = &self.text[row];
            if line.starts_with('\t') {
                unit = "\t";
                break;
            }
            if line.starts_with("  ") && !line.starts_with("    ") {
                unit = "  ";
            }
        }
        if !out && r.is_empty() {
            let col = self.text[start..r.start].graphemes(true).count();
            self.insert(&unit[col % unit.len()..]);
            return;
        }
        let end = lines(&self.text[start..])
            .skip(1)
            .map(|row| start + row.start)
            .find(|&i| i >= r.end)
            .unwrap_or(self.text.len());
        let mut value = String::new();
        let block = &self.text[start..end];
        let mut from = 0;
        for row in lines(block).take_while(|row| row.start < block.len()) {
            value.push_str(&block[from..row.start]);
            from = row.end;
            let line = &block[row];
            if out {
                let n = if line.starts_with('\t') {
                    1
                } else {
                    line.bytes()
                        .take(unit.len())
                        .take_while(|c| *c == b' ')
                        .count()
                };
                value.push_str(&line[n..]);
            } else {
                value.push_str(unit);
                value.push_str(line);
            }
        }
        value.push_str(&block[from..]);
        let pos = r
            .start
            .saturating_sub((end - start).saturating_sub(value.len()))
            .max(start);
        if self.text[start..end] == value {
            return;
        }
        let (anchor, caret) = if r.is_empty() {
            (pos, pos)
        } else if self.anchor > self.caret {
            (start + value.len(), start)
        } else {
            (start, start + value.len())
        };
        self.edit_lines(
            self.revision,
            crate::project::lines::Edit {
                range: start..end,
                value,
                after: crate::project::Selection { anchor, caret },
            },
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_title_and_a_search_are_one_line_and_longer_texts_are_not() {
        let field = |mode| {
            let mut d = Document::default();
            d.load("a", mode, "", 0);
            d.field()
        };
        // The title of a pull request and both lists of a set-up.
        assert!(
            [
                (32, "Pull request title"),
                (34, "What new worktrees get"),
                (35, "Search choices for this set-up"),
                (36, "Your own words")
            ]
            .into_iter()
            .all(field)
        );
        // Dictation words is multiline on this surface.
        assert!(!field((31, "Dictation words")));
        // A draft, a file, a prompt and the text of a pull request.
        assert!(
            ![
                (0, "Draft"),
                (1, "File editor"),
                (3, "Agent prompt"),
                (33, "Pull request text")
            ]
            .into_iter()
            .any(field)
        );
    }

    #[test]
    fn unwrapped_tabs_remember_both_scroll_axes_only_for_unchanged_text() {
        let mut d = Document {
            unwrapped: true,
            ..Default::default()
        };
        let text = "let value = 1;\n".repeat(60);
        d.load("a", (1, "File editor"), &text, 4);
        d.left = 87.5;
        d.scroll = 311;
        d.reveal = false;
        d.load("b", (1, "File editor"), &text, 0);
        assert_eq!((d.left, d.scroll), (0., 0));
        d.load("a", (1, "File editor"), &text, 4);
        assert_eq!((d.left, d.scroll), (87.5, 311));
        assert!(!d.reveal);
        d.load("b", (1, "File editor"), &text, 0);
        d.load("a", (1, "File editor"), "short", 1);
        assert_eq!((d.left, d.scroll), (0., 0));
        assert!(d.reveal);
    }

    #[test]
    fn changing_wrap_in_another_tab_reveals_the_caret_on_return() {
        let mut d = Document::default();
        let line = "界".repeat(500);
        d.load("a", (1, "File editor"), &line, 400);
        d.scroll = 900;
        d.reveal = false;
        d.load("b", (1, "File editor"), "", 0);
        d.unwrapped = true;
        d.load("a", (1, "File editor"), &line, 400);
        assert_eq!(d.cursor(), 400);
        assert!(d.reveal, "the wrapped pixel offset is obsolete");
    }

    #[test]
    fn tab_switch_restores_only_a_selection_on_the_same_file_text() {
        let mut d = Document::default();
        d.load("a", (1, "File editor"), "🪸 tide", 0);
        d.select(5, 0);
        d.load("b", (1, "File editor"), "shore", 0);
        d.load("a", (1, "File editor"), "🪸 tide", 0);
        assert_eq!((d.anchor, d.caret), (5, 0));
        d.load("b", (1, "File editor"), "shore", 0);
        d.load("a", (1, "File editor"), "changed", 1);
        assert_eq!((d.anchor, d.caret), (1, 1));
        d.load("chat", (3, "Agent prompt"), "a draft", 0);
        d.select(5, 0);
        d.load("other", (3, "Agent prompt"), "", 0);
        d.load("chat", (3, "Agent prompt"), "a draft", 4);
        assert_eq!((d.anchor, d.caret), (4, 4));
    }

    #[test]
    fn typing_stops_at_pauses_selection_changes_and_atomic_edits() {
        let mut d = Document::default();
        d.load("draft", (3, "Agent prompt"), "first", 0);
        d.select(5, 0);
        let t = std::time::Instant::now();
        let later = t + std::time::Duration::from_secs(2);
        for c in ["é", "🌊", "!"] {
            d.type_text(c, t);
        }
        d.type_text("b", later);
        d.select(d.caret, d.caret);
        d.type_text("c", later);
        d.insert("d");
        d.type_text("e", later);
        for expected in ["é🌊!bcd", "é🌊!bc", "é🌊!b", "é🌊!", "first"] {
            d.history(false);
            assert_eq!(d.text, expected);
        }
        assert_eq!((d.anchor, d.caret), (5, 0));
        d.history(true);
        d.type_text("v", later);
        d.history(false);
        assert_eq!(d.text, "é🌊!");
        d.history(true);
        d.history(true);
        assert_eq!(d.text, "é🌊!v");
    }

    #[test]
    fn switching_buffers_and_composing_cannot_merge_unrelated_edits() {
        let mut d = Document::default();
        d.load("a", (3, "Agent prompt"), "", 0);
        let t = std::time::Instant::now();
        d.type_text("a", t);
        d.load("b", (1, "File editor"), "", 0);
        d.type_text("b", t);
        d.load("a", (3, "Agent prompt"), "a", 1);
        d.type_text("s", t);
        d.insert("k");
        d.marked = Some(2..3);
        d.select(2, 3);
        d.insert("木");
        d.type_text("!", t);
        for expected in ["as木", "as", "a", ""] {
            d.history(false);
            assert_eq!(d.text, expected);
        }
        assert_eq!(d.history.bytes, "as木!".len());
        d.type_text("v", t);
        assert_eq!(d.history.bytes, 1);
    }

    #[test]
    fn repeated_deletion_restores_the_whole_run_and_original_caret() {
        let mut d = Document::default();
        let text = "a🌊e\u{301}c";
        d.load("draft", (3, "Agent prompt"), text, 5);
        let cursor = d.caret;
        d.delete(true, false);
        d.delete(true, false);
        assert_eq!(d.text, "ac");
        d.history(false);
        assert_eq!(d.text, text);
        assert_eq!(d.range(), cursor..cursor);
        d.history(true);
        assert_eq!(d.text, "ac");
        d.history(false);
        d.select(1, 1);
        d.delete(false, false);
        d.delete(false, false);
        d.delete(true, false);
        assert_eq!(d.text, "c");
        d.history(false);
        assert_eq!(d.text, "ac");
        d.history(false);
        assert_eq!(d.text, text);
        assert_eq!(d.range(), 1..1);
    }

    #[test]
    fn undo_preserves_the_direction_of_a_replaced_selection_and_redo_survives_noop() {
        let mut d = Document::default();
        d.load("draft", (3, "Agent prompt"), "a line", 0);
        d.select(6, 2);
        d.insert("word");
        d.history(false);
        assert_eq!(d.text, "a line");
        assert_eq!((d.anchor, d.caret), (6, 2));
        d.insert("line");
        d.history(true);
        assert_eq!(d.text, "a word");
    }

    #[test]
    fn read_only_delete_cannot_change_the_selection() {
        let mut d = Document::default();
        d.load("review", (2, "Review edits"), "read", 2);
        d.delete(true, false);
        assert_eq!(d.range(), 2..2);
    }

    #[test]
    fn column_jumps_count_graphemes_and_keep_the_caret_on_bad_input() {
        let mut d = Document::default();
        d.load("file", (1, "File editor"), "🐚e\u{301}雪\r\n\r\nx\n", 0);
        assert!(d.jump_to(1, 3));
        assert_eq!(d.cursor(), 4);
        for (line, column) in [(1, 5), (1, 0), (0, 1), (2, 2), (5, 1), (1, usize::MAX)] {
            assert!(!d.jump_to(line, column));
            assert_eq!(d.cursor(), 4);
        }
        assert!(d.jump_to(1, 4));
        assert_eq!(d.cursor(), 5);
        assert!(d.jump_to(4, 1));
        assert_eq!(d.caret, d.text.len());
    }

    #[test]
    fn grapheme_edits_and_native_utf16_offsets_agree() {
        let mut d = Document::default();
        d.load("file", (1, "File editor"), "a🌊e\u{301}\r\nλ", 3);
        assert_eq!(d.range(), 1 + "🌊".len()..5);
        assert_eq!(d.position(), (1, 3));
        d.delete(true, false);
        assert_eq!(d.text, "ae\u{301}\r\nλ");
        d.history(false);
        assert_eq!(d.text, "a🌊e\u{301}\r\nλ");
        assert!(d.jump(2));
        assert_eq!(d.position(), (2, 1));
        assert!(!d.jump(3));
        d.delete(true, false);
        assert_eq!(d.text, "a🌊e\u{301}λ");
    }
    #[test]
    fn unchanged_first_preedit_cannot_absorb_the_previous_undo_step() {
        let mut d = Document::default();
        d.load("draft", (3, "Agent prompt"), "", 0);
        d.insert("k");
        d.select(0, 1);
        d.insert("k");
        d.marked = Some(0..1);
        d.select(0, 1);
        d.insert("木");
        d.history(false);
        assert_eq!(d.text, "k");
        d.history(false);
        assert_eq!(d.text, "");
    }

    #[test]
    fn an_ime_commit_replaces_selected_text_in_one_undo_step() {
        let mut d = Document::default();
        d.load("a", (1, "File editor"), "a tree", 0);
        d.select(2, 6);
        d.insert("k");
        for text in ["ki", "木"] {
            d.marked = Some(2..d.caret);
            d.select(2, d.caret);
            d.insert(text);
        }
        assert_eq!(d.text, "a 木");
        d.history(false);
        assert_eq!(d.text, "a tree");
        d.history(true);
        assert_eq!(d.text, "a 木");
    }

    #[test]
    fn word_delete_respects_unicode_and_a_selection_wins() {
        let mut d = Document::default();
        d.load("a", (1, "File editor"), "first café last", 10);
        d.delete(true, true);
        assert_eq!(d.text, "first  last");
        d.history(false);
        d.select(0, 0);
        d.delete(false, true);
        assert_eq!(d.text, " café last");
        d.select(1, 3);
        d.delete(true, true);
        assert_eq!(d.text, " fé last");
    }

    #[test]
    fn prompt_word_motion_keeps_contractions_and_groups_punctuation() {
        let mut d = Document::default();
        d.load("chat", (3, "Agent prompt"), "don't wait...", 13);
        d.delete(true, true);
        assert_eq!(d.text, "don't wait");
        d.delete(true, true);
        assert_eq!(d.text, "don't ");
        d.delete(true, true);
        assert_eq!(d.text, "");
        d.load("next", (3, "Agent prompt"), "?! 🇦🇺\nnext", 0);
        d.delete(false, true);
        assert_eq!(d.text, " 🇦🇺\nnext");
        d.delete(false, true);
        assert_eq!(d.text, "\nnext");
    }

    #[test]
    fn word_edits_stop_at_code_punctuation_and_line_breaks() {
        for (before, after, back, expected) in [
            ("call();\n}\n\n    ", "", true, "call();\n}\n\n"),
            ("self.raw.borrow", "", true, "self.raw."),
            ("{\n  (", "", true, "{\n  "),
            ("a", "\nbeta", false, "abeta"),
            ("a", "  \r\nbeta", false, "a\r\nbeta"),
            ("a\r\n", "beta", true, "abeta"),
            ("", "field_name::next", false, "::next"),
            ("member.", "e\u{301}lan()", false, "member.()"),
            ("let ", "🧑‍💻.foo", false, "let .foo"),
            ("name::", "item", true, "nameitem"),
            ("one\u{2028}  ", "two", true, "one\u{2028}two"),
        ] {
            let mut d = Document::default();
            let value = format!("{before}{after}");
            d.load(
                "a",
                (1, "File editor"),
                &value,
                before.encode_utf16().count(),
            );
            d.delete(back, true);
            assert_eq!(d.text, expected, "editing {value:?}");
            d.history(false);
            assert_eq!(d.text, value);
            assert_eq!(d.caret, before.len());
        }
    }

    #[test]
    fn line_edit_refusal_does_not_change_the_previous_redo_selection() {
        let mut d = Document::default();
        d.load("a", (1, "File editor"), "one", 0);
        d.insert("x");
        let revision = d.revision;
        assert!(!d.edit_lines(
            revision,
            crate::project::lines::Edit {
                range: 0..1,
                value: "\0".into(),
                after: crate::project::Selection {
                    anchor: 0,
                    caret: 0
                },
            }
        ));
        assert_eq!(d.revision, revision);
        assert_eq!(d.range(), 1..1);
        d.history(false);
        d.history(true);
        assert_eq!(d.range(), 1..1);
    }

    #[test]
    fn line_edits_guard_composition_keep_reverse_selections_and_leave_the_save_base_alone() {
        use crate::project::{
            Selection,
            lines::{Action, plan},
        };
        let mut d = Document::default();
        d.load("a", (1, "File editor"), "one\ntwo\nthree", 0);
        let before = Selection {
            anchor: 6,
            caret: 4,
        };
        assert!(d.combine(
            "one\ntwo\nTHREE",
            "one\ntwo\nthree",
            "one\ntwo\nThree",
            before
        ));
        let edit = || plan("one\ntwo\nTHREE", "a.rs", before, Action::Down).unwrap();
        let revision = d.revision;
        d.marked = Some(4..6);
        assert!(!d.edit_lines(revision, edit()));
        assert_eq!(d.marked, Some(4..6));
        d.marked = None;
        assert!(!d.edit_lines(revision - 1, edit()));
        assert!(d.edit_lines(revision, edit()));
        assert_eq!(d.text, "one\nTHREE\ntwo");
        assert_eq!((d.anchor, d.caret), (12, 10));
        d.history(false);
        assert_eq!((d.anchor, d.caret), (6, 4));
        d.history(true);
        assert_eq!((d.anchor, d.caret), (12, 10));
        d.history(false);
        assert!(d.pending_base.is_none());
        d.history(false);
        assert_eq!(d.pending_base.as_deref(), Some("one\ntwo\nthree"));
        assert_eq!(d.text, "one\ntwo\nthree");
    }

    #[test]
    fn line_edit_indent_keeps_logical_rows_and_replays_the_selection() {
        for sep in ["\r", "\r\n", "\n", "\u{85}", "\u{2028}", "\u{2029}"] {
            let mut d = Document::default();
            let before = format!("one{sep}  two{sep}three");
            d.load("a", (1, "File editor"), &before, 0);
            let end = before.find("three").unwrap();
            d.select(end, 1);
            d.indent(false);
            assert_eq!(d.text, format!("  one{sep}    two{sep}three"));
            assert_eq!((d.anchor, d.caret), (end + 4, 0));
            d.history(false);
            assert_eq!((d.anchor, d.caret), (end, 1));
            d.history(true);
            assert_eq!((d.anchor, d.caret), (end + 4, 0));
            d.indent(true);
            assert_eq!(d.text, before);
            d.select(end - sep.len(), end - sep.len());
            d.newline();
            assert_eq!(d.text, format!("one{sep}  two{sep}  {sep}three"));
        }
    }

    #[test]
    fn line_edit_newline_uses_the_nearest_ending() {
        let mut d = Document::default();
        d.load("a", (1, "File editor"), "a\r\nb\nc", 0);
        d.select(4, 4);
        d.newline();
        assert_eq!(d.text, "a\r\nb\n\nc");
        d.select(7, 7);
        d.newline();
        assert_eq!(d.text, "a\r\nb\n\nc\n");
    }

    #[test]
    fn read_only_and_per_buffer_history() {
        let mut d = Document::default();
        d.load("a", (3, "Agent prompt"), "", 0);
        d.insert("first");
        d.load("b", (1, "File editor"), "one\n  two\nthree", 0);
        d.select(0, 10);
        d.indent(false);
        assert_eq!(d.text, "  one\n    two\nthree");
        d.indent(true);
        assert_eq!(d.text, "one\n  two\nthree");
        d.history(false);
        assert_eq!(d.text, "  one\n    two\nthree");
        for mode in [
            (2, "Review edits"),
            (9, "Terminal output"),
            (13, "Conversation"),
        ] {
            d.load("", mode, "read", 0);
            d.select(0, 4);
            d.insert("bad");
            d.history(false);
            assert_eq!(d.text, "read");
        }
        d.load("a", (3, "Agent prompt"), "first", 5);
        d.history(false);
        assert_eq!(d.text, "");
        d.history(true);
        assert_eq!(d.text, "first");
        d.load("a", (3, "Agent prompt"), "outside", 0);
        d.history(false);
        assert_eq!(d.text, "outside");
    }
    #[test]
    fn a_renamed_buffer_keeps_its_own_history_and_drops_the_old_one() {
        let mut d = Document::default();
        d.load("b", (1, "File editor"), "stale", 0);
        d.insert("!");
        d.load("a", (1, "File editor"), "", 0);
        d.insert("first");
        d.rename("a", "b");
        d.load("other", (1, "File editor"), "x", 0);
        d.load("b", (1, "File editor"), "first", 5);
        d.history(false);
        assert_eq!(d.text, "");
        d.history(true);
        d.load("other", (1, "File editor"), "x", 0);
        d.rename("b", "c");
        d.load("b", (1, "File editor"), "first", 0);
        d.history(false);
        assert_eq!(d.text, "first");
        d.load("c", (1, "File editor"), "first", 0);
        d.history(false);
        assert_eq!(d.text, "");
    }
    #[test]
    fn greek_sigma_matches_all_cases_and_replaces_only_whole_graphemes() {
        let text = "ΟΔΟΣ οδος οδοσ Οδός";
        let mut d = Document::default();
        d.load("greek", (1, "File editor"), text, 0);
        for query in ["ΟΔΟΣ", "οδος", "οδοσ", "ΟδΟς"] {
            assert_eq!(d.find(query, 0, Default::default()), (3, 1));
            assert_eq!(&d.text[d.range()], "ΟΔΟΣ");
        }
        assert_eq!(d.replace("ΟΔΟΣ", "road", true, Default::default()), 3);
        assert_eq!(d.text, "road road road Οδός");
        d.history(false);
        assert_eq!(d.text, text);
    }

    #[test]
    fn precise_find_handles_overlaps_and_unicode_edges_without_replacing_near_misses() {
        let both = Options {
            match_case: true,
            whole_word: true,
        };
        let mut d = Document::default();
        d.load(
            "a",
            (1, "File editor"),
            "Cafe\u{301} cafe\u{301} café CAFÉ ☀️café 𠮷café café𝑥",
            0,
        );
        assert_eq!(d.find("café", 0, both), (3, 1));
        assert_eq!(&d.text[d.range()], "cafe\u{301}");
        d.select(0, "Cafe\u{301}".len());
        assert_eq!(d.replace("café", "tea", false, both), 0);
        assert_eq!(d.replace("café", "tea", true, both), 3);
        assert_eq!(d.text, "Cafe\u{301} tea tea CAFÉ ☀️tea 𠮷café café𝑥");
        d.load("b", (1, "File editor"), "ba.a.a i++ ++j", 0);
        assert_eq!(d.find("a.a", 0, both), (1, 1));
        assert_eq!(d.range(), 3..6);
        assert_eq!(d.find("++", 0, both), (2, 1));
        d.load("c", (1, "File editor"), "a aa aa", 0);
        let fill = "x".repeat(600000);
        assert_eq!(d.replace("a", &fill, true, Default::default()), -2);
        assert_eq!(d.replace("a", &fill, true, both), 1);
        let flags = matches("🇧🇦🇦🇦", "🇦🇦");
        assert_eq!(flags.len(), 1);
        assert_eq!(flags[0], 8..16);
    }

    #[test]
    fn replace_one_requires_the_selected_match() {
        let mut d = Document::default();
        let text = "sea one\nsea two\nsea three";
        d.load("a", (1, "File editor"), text, 0);
        for (start, end) in [(7, 7), (4, 7), (0, 2), (text.len(), text.len())] {
            d.select(start, end);
            assert_eq!(d.replace("sea", "bay", false, Default::default()), 0);
            assert_eq!(d.text, text);
            assert_eq!(d.range(), start..end);
        }
        d.select(11, 8);
        assert_eq!(d.replace("sea", "bay", false, Default::default()), 1);
        assert_eq!(d.text, "sea one\nbay two\nsea three");
        d.history(false);
        assert_eq!(d.text, text);
    }
    #[test]
    fn canonical_search_replace_navigation_and_recall() {
        let mut d = Document::default();
        d.load("a", (1, "File editor"), "Café 🍃 CAFE\u{301} café", 0);
        assert_eq!(d.find("café", 0, Default::default()), (3, 1));
        assert_eq!(d.find("café", -1, Default::default()), (3, 3));
        assert_eq!(d.find("café", 1, Default::default()), (3, 1));
        assert_eq!(d.replace("café", "🌊", true, Default::default()), 3);
        assert_eq!(d.text, "🌊 🍃 🌊 🌊");
        d.history(false);
        assert_eq!(d.text, "Café 🍃 CAFE\u{301} café");
        d.load("draft", (3, "Agent prompt"), "", 0);
        d.prompts = vec!["a".into(), "b".into()];
        assert!(d.recall(true));
        assert_eq!(d.text, "b");
        assert!(d.recall(false));
        assert_eq!(d.text, "");
        d.insert("mine");
        assert!(!d.recall(true));
    }
}
