//! Only offsets and fingerprints survive a chat switch. A changed status or
//! tool row can move both the visible line and the words selected for Copy.
use crate::markdown::TABLE_SEPARATOR;
use crate::project::position::{line_start, lines, newline};
use sha2::{Digest, Sha256};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    ops::Range,
};
use unicode_segmentation::GraphemeCursor;

pub struct Reading {
    row: Mark,
    clipped: f64,
    selection: Option<Mark>,
    reversed: bool,
}

// Fingerprint of the unpadded row, column and byte within that cell.
type Cell = ([u8; 32], usize, usize);

struct Mark {
    line: usize,
    offset: usize,
    len: usize,
    sample: usize,
    hint: u64,
    digest: [u8; 32],
    cells: Option<(Cell, Cell, [u8; 32])>,
}

// A later row can widen any column. Include cell lengths so the
// boundaries matter even when two rows contain the same words.
fn table_row(row: &str) -> Option<([u8; 32], Vec<Range<usize>>)> {
    let separator = TABLE_SEPARATOR.trim_end();
    if !row.contains(separator) {
        return None;
    }
    let mut hash = Sha256::new();
    let mut cells = Vec::new();
    cells.push(0..0); // The top of a row can precede its first word.
    for cell in row.split(separator).map(|s| s.trim_matches(' ')) {
        let at = cell.as_ptr() as usize - row.as_ptr() as usize;
        cells.push(at..at + cell.len());
        hash.update(cell.len().to_le_bytes());
        hash.update(cell);
    }
    Some((hash.finalize().into(), cells))
}

// Endpoints identify their own rows. Require the complete rows in
// between to keep the same cells in the same order, too.
fn between(selected: &str) -> Option<[u8; 32]> {
    let Some((_, rest)) = selected.split_once(newline) else {
        return Some([0; 32]);
    };
    let mut hash = Sha256::new();
    if let Some((middle, _)) = rest.rsplit_once(newline) {
        for row in middle.split(newline) {
            if !row.is_empty() && row.chars().all(|c| matches!(c, '─' | '┼')) {
                hash.update([0; 32]); // The divider follows the header widths.
            } else {
                hash.update(table_row(row)?.0);
            }
        }
    }
    Some(hash.finalize().into())
}

// Screen candidate rows in constant time before comparing long spans.
fn hint(bytes: &[u8]) -> u64 {
    let mut h = DefaultHasher::new();
    bytes[..bytes.len().min(32)].hash(&mut h);
    h.finish()
}

impl Mark {
    fn new(text: &str, range: Range<usize>) -> Self {
        let line = line_start(&text[..range.start]);
        let tail = &text[line..];
        // For blank rows include the next line. A selection ends exactly at
        // its last character so streaming beyond it cannot invalidate Copy.
        let sample = if range.is_empty() {
            let prefix = &tail[..tail.floor_char_boundary(tail.len().min(64))];
            let rest = prefix.trim_start_matches(newline);
            let n = prefix.len() - rest.len() + rest.find(newline).unwrap_or(rest.len());
            n.max(range.end - line)
        } else {
            range.end - line
        };
        let cell = |line, at| {
            let tail = &text[line..];
            let row = &tail[..tail.find(newline).unwrap_or(tail.len())];
            let (key, cells) = table_row(row)?;
            let (i, cell) = cells
                .iter()
                .enumerate()
                .skip(usize::from(!range.is_empty()))
                .find(|(_, c)| c.start <= at - line && at - line <= c.end)?;
            Some((key, i, at - line - cell.start))
        };
        let cells = cell(line, range.start).and_then(|start| {
            if range.is_empty() {
                return Some((start, start, [0; 32]));
            }
            let end = cell(line_start(&text[..range.end]), range.end)?;
            Some((start, end, between(&text[range.clone()])?))
        });
        Self {
            cells,
            line,
            offset: range.start - line,
            len: range.len(),
            sample,
            hint: hint(&tail.as_bytes()[..sample]),
            digest: Sha256::digest(&tail.as_bytes()[..sample]).into(),
        }
    }

    fn in_table(&self, text: &str) -> Option<Range<usize>> {
        let (start, end, middle) = self.cells?;
        let find = |(key, index, offset): Cell| {
            let mut matches = lines(text).filter_map(|row| {
                let (hash, cells) = table_row(&text[row.clone()])?;
                (hash == key).then_some(row.start + cells.get(index)?.start + offset)
            });
            let at = matches.next()?;
            matches.next().is_none().then_some(at)
        };
        let at = find(start)?;
        let range = at..if start == end { at } else { find(end)? };
        (between(text.get(range.clone())?)? == middle).then_some(range)
    }

    fn locate(&self, text: &str) -> Option<Range<usize>> {
        let candidate = |i: usize| text.as_bytes().get(i..i + self.sample);
        let matches = |s: &[u8]| <[u8; 32]>::from(Sha256::digest(s)) == self.digest;
        let exact = |line| line + self.offset..line + self.offset + self.len;
        let range = if text
            .get(..self.line)
            .is_some_and(|s| s.is_empty() || s.ends_with(newline))
            && candidate(self.line).is_some_and(matches)
        {
            exact(self.line)
        } else if self.cells.is_some() {
            // The old spacing may still match a prefix in another table.
            self.in_table(text)?
        } else {
            // Bound work for large selections. Never guess between duplicates.
            if self.sample == 0 {
                return None;
            }
            let mut budget = 2 * text.len();
            let mut found = None;
            for line in lines(text) {
                let Some(span) = candidate(line.start) else {
                    break;
                };
                if hint(span) == self.hint {
                    budget = budget.checked_sub(self.sample)?;
                    if matches(span) && found.replace(line.start).is_some() {
                        return None;
                    }
                }
            }
            exact(found?)
        };
        for i in [range.start, range.end] {
            if !text.is_char_boundary(i)
                || GraphemeCursor::new(i, text.len(), true).is_boundary(text, 0) != Ok(true)
            {
                return None;
            }
        }
        Some(range)
    }
}

impl Reading {
    pub fn new(text: &str, at: usize, clipped: f64, anchor: usize, caret: usize) -> Self {
        Self {
            row: Mark::new(text, at..at),
            clipped,
            selection: (anchor != caret)
                .then(|| Mark::new(text, anchor.min(caret)..anchor.max(caret))),
            reversed: anchor > caret,
        }
    }
    pub fn row(&self, text: &str) -> Option<(usize, f64)> {
        self.row.locate(text).map(|r| (r.start, self.clipped))
    }
    pub fn selection(&self, text: &str) -> Option<(usize, usize)> {
        let r = self.selection.as_ref()?.locate(text)?;
        Some(if self.reversed {
            (r.end, r.start)
        } else {
            (r.start, r.end)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_keeps_the_second_row_when_the_fifth_row_widens_a_column() {
        let table =
            "| Bay | Pier |\n|---|---|\n| A | one |\n| B | two |\n| C | three |\n| D | four |";
        let first = crate::markdown::parse(table)[0].text();
        let next = crate::markdown::parse(&format!("{table}\n| North Point | five |"))[0].text();
        let at = first.find("two").unwrap();
        let place = Reading::new(&first, first.find("B ").unwrap(), 3., at, at + 3);
        let new_at = next.find("two").unwrap();
        assert_eq!(
            (place.row(&next), place.selection(&next)),
            (
                Some((next.find("B ").unwrap(), 3.)),
                Some((new_at, new_at + 3))
            )
        );
        let duplicate = format!("{next}\n{}", next.lines().nth(3).unwrap());
        assert_eq!(place.row(&duplicate), None);
        assert_eq!(place.selection(&duplicate), None);
        assert_eq!(place.selection(&next.replace("two", "too")), None);
        for end in ["two", "three"] {
            let start = first.find("B ").unwrap();
            let finish = first.find(end).unwrap() + end.len();
            let place = Reading::new(&first, start, 0., finish, start);
            assert_eq!(
                place.selection(&next),
                Some((
                    next.find(end).unwrap() + end.len(),
                    next.find("B ").unwrap()
                ))
            );
            assert_eq!(place.selection(&next.replace("two", "too")), None);
            if end == "three" {
                assert_eq!(
                    place.selection(&next.replace("two", "two\nunrelated")),
                    None
                );
            }
        }
    }

    #[test]
    fn a_wider_column_cannot_move_a_selection_to_a_similar_table() {
        let first = "| Breakwater Bay | North |\n|---|---|\n| B | Breakwater Bay |\n| North | |";
        let second = "| Breakwater Bay | |\n|---|---|\n| Breakwater Bay | Breakwater Bay |";
        let render = |last: &str| {
            let tables = crate::markdown::parse(&format!("{first}\n\n{second}{last}"));
            let above = tables[0].text();
            let below = tables[1].text();
            let at = above.len() + 2;
            let end = at + below.find('\n').unwrap();
            (format!("{above}\n\n{below}"), at, end)
        };
        let (text, at, end) = render("");
        let place = Reading::new(&text, at, 2., at, end);
        let (next, start, finish) =
            render("\n| a longer cell with words | a longer cell with words |");
        assert_eq!(
            (place.row(&next), place.selection(&next)),
            (Some((start, 2.)), Some((start, finish)))
        );
    }

    #[test]
    fn a_selection_can_span_several_unchanged_rows() {
        let first = "B │ two\nC │ three\nD │ four\nE │ five";
        let next = "B    │ two\nC    │ three\nD    │ four\nE    │ five";
        let place = Reading::new(first, 0, 0., first.find("two").unwrap(), first.len());
        assert_eq!(
            place.selection(next),
            Some((next.find("two").unwrap(), next.len()))
        );
        assert_eq!(place.selection(&next.replace("three", "six")), None);
        assert_eq!(place.selection(&next.replace("D    │ four\n", "")), None);
        let first = format!("A │ No\n──┼───\n{first}");
        let next = format!("A    │ No\n─────┼───\n{next}");
        let place = Reading::new(&first, 0, 0., 0, first.len());
        assert_eq!(place.selection(&next), Some((0, next.len())));
        assert_eq!(place.selection(&next.replace("─────┼───\n", "")), None);
    }

    #[test]
    fn a_selection_of_the_first_cell_starts_after_its_new_padding() {
        let first = "B │ two";
        let next = "   B │ two";
        let place = Reading::new(first, 0, 0., 0, first.len());
        assert_eq!(place.row(next), Some((0, 0.)));
        assert_eq!(place.selection(next), Some((3, next.len())));
        let first = "B │ two\nC │ three\nD │ four";
        let place = Reading::new(first, 0, 0., 0, first.len());
        assert_eq!(place.selection("   B │ two\n   D │ four"), None);
    }

    #[test]
    fn a_line_break_before_a_long_selection_moves_with_the_reply() {
        let text = format!("Working\n\nStart 🪸\n{}End\n", "word\n".repeat(200));
        let end = text.len() - 1;
        let place = Reading::new(&text, 8, 3., end, 9);
        let next = text.replacen("Working", "Done", 1);
        assert_eq!(place.row(&next), Some((5, 3.)));
        assert_eq!(place.selection(&next), Some((end - 3, 6)));
    }

    #[test]
    fn a_shifted_duplicate_or_changed_grapheme_is_not_selected() {
        let place = Reading::new("first\nword", 6, 0., 6, 10);
        assert_eq!(place.selection("new\nword\nword"), None);
        assert_eq!(place.selection("first\nword\u{301}"), None);
        assert_eq!(place.selection("first\n🦀"), None);
    }

    #[test]
    fn a_changed_suffix_outside_the_selection_does_not_break_copy() {
        let place = Reading::new("first\nword above", 6, 0., 6, 10);
        assert_eq!(place.selection("first\nword below"), Some((6, 10)));
    }
}
