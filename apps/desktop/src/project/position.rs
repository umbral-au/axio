//! Cursor and visible row positions shared by the two file editors.
use std::ops::Range;
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

// The saved cursor and this in-memory anchor use UTF-16 on both platforms.
pub struct Viewport {
    pub at: usize,
    pub clipped: f64,
    pub left: f64,
}

pub fn utf8(text: &str, units: usize) -> usize {
    let mut n = 0;
    for (i, c) in text.char_indices() {
        n += c.len_utf16();
        if n > units {
            return i;
        }
    }
    text.len()
}

pub fn newline(c: char) -> bool {
    matches!(c, '\r' | '\n' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

pub fn lines(text: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    let mut start = 0;
    let mut iter = text.char_indices().peekable();
    std::iter::from_fn(move || {
        if start > text.len() {
            return None;
        }
        let from = start;
        for (i, c) in iter.by_ref() {
            if newline(c) {
                start = i + c.len_utf8();
                if c == '\r' && text[start..].starts_with('\n') {
                    iter.next();
                    start += 1;
                }
                return Some(from..i);
            }
        }
        start = text.len() + 1;
        Some(from..text.len())
    })
}

/// Convert a one-based editor position to a byte offset, including the
/// insertion point after the final grapheme on the line.
pub fn offset(text: &str, line: usize, column: usize) -> Option<usize> {
    let range = lines(text).nth(line.checked_sub(1)?)?;
    let offset = text[range.clone()]
        .grapheme_indices(true)
        .map(|(at, _)| at)
        .chain([range.len()])
        .nth(column.checked_sub(1)?)?;
    Some(range.start + offset)
}

pub fn line_start(head: &str) -> usize {
    head.rmatch_indices(newline)
        .next()
        .map_or(0, |(i, c)| i + c.len())
}

// A shifted suffix starting at a repeated line (often a closing brace)
// can belong to another function. Match a complete, unique first line.
pub fn unique_line(text: &str, start: usize) -> bool {
    let Some(head) = text.get(..start) else {
        return false;
    };
    if !head.is_empty() && !head.ends_with(newline) {
        return false;
    }
    let tail = &text[start..];
    let line = &tail[..tail.find(newline).unwrap_or(tail.len())];
    !line.is_empty() && !lines(text).any(|r| r.start != start && &text[r] == line)
}

// Prefer the same unchanged text. If the edit spans the cursor, use its
// logical line and grapheme column, clamped to the new file.
pub fn relocate(before: &str, after: &str, units: usize) -> usize {
    let at = utf8(before, units);
    let head = &before[..at];
    let start = line_start(head);
    let tail = &before[start..];
    let target = if !tail.is_empty()
        && after.ends_with(tail)
        && !after.starts_with(before)
        && unique_line(after, after.len() - tail.len())
    {
        Some(after.len() - tail.len() + (at - start))
    } else if after.starts_with(head) {
        Some(at)
    } else {
        None
    };
    if let Some(i) = target
        && GraphemeCursor::new(i, after.len(), true).is_boundary(after, 0) == Ok(true)
    {
        return after[..i].encode_utf16().count();
    }
    let (index, line) = lines(before)
        .enumerate()
        .take_while(|(_, r)| r.start <= at)
        .last()
        .unwrap();
    let column = before[line.start..at.min(line.end)].graphemes(true).count();
    let Some(next) = lines(after).nth(index) else {
        return after.encode_utf16().count();
    };
    let offset = after[next.clone()]
        .grapheme_indices(true)
        .nth(column)
        .map_or(next.len(), |(i, _)| i);
    after[..next.start + offset].encode_utf16().count()
}
