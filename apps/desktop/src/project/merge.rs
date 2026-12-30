//! A manual, three-way edit. The display diff can guess an alignment,
//! but a replacement must keep a line of separation on the original.
use super::{Selection, position, review_lines};
use std::collections::HashMap;
use std::ops::Range;

struct Edit<'a> {
    lines: Range<usize>,
    replacement: &'a [&'a str],
}

// Split at exact lines unique in both files. If two such lines swap
// order, we cannot tell which one moved.
fn edits<'a>(base: &[&str], next: &'a [&'a str]) -> Vec<Edit<'a>> {
    let mut places = HashMap::<&str, [(usize, usize); 2]>::new();
    for (side, text) in [base, next].into_iter().enumerate() {
        for (i, line) in text.iter().enumerate() {
            let slot = &mut places.entry(line).or_default()[side];
            *slot = (slot.0 + 1, i);
        }
    }
    let mut anchors = Vec::new();
    let mut high = 0;
    for (i, line) in base.iter().enumerate() {
        let [(old, _), (new, j)] = places[line];
        if old != 1 || new != 1 {
            continue;
        }
        // Discard both ends of each crossing, including crossings with
        // a line already discarded. Treat the moved block as one edit.
        while anchors.last().is_some_and(|&(_, at)| at > j) {
            anchors.pop();
        }
        if j >= high {
            anchors.push((i, j));
            high = j + 1;
        }
    }
    anchors.push((base.len(), next.len()));
    let mut edits = Vec::new();
    let (mut a, mut b) = (0, 0);
    for (i, j) in anchors {
        let original = &base[a..i];
        let changed = &next[b..j];
        if original != changed {
            // Count both ends independently. If deleting a repeated line
            // could match either end, keep the entire run in this edit.
            let n = original.len().min(changed.len());
            let head = original
                .iter()
                .zip(changed)
                .take_while(|(l, r)| l == r)
                .count();
            let tail = original
                .iter()
                .rev()
                .zip(changed.iter().rev())
                .take_while(|(l, r)| l == r)
                .count();
            let (start, end) = (head.min(n - tail), tail.min(n - head));
            edits.push(Edit {
                lines: a + start..i - end,
                replacement: &next[b + start..j - end],
            });
        }
        (a, b) = (i + 1, j + 1);
    }
    edits
}

pub fn combine_at(
    base: &str,
    draft: &str,
    disk: &str,
    at: Selection,
) -> Option<(String, Selection)> {
    if base == draft
        || base == disk
        || draft == disk
        || [base, draft, disk]
            .into_iter()
            .any(|s| s.len() > 256 * 1024)
    {
        return None;
    }
    let original = review_lines(base);
    let local = review_lines(draft);
    let external = review_lines(disk);
    let mut changes = edits(&original, &local)
        .into_iter()
        .map(|e| (e, false))
        .chain(edits(&original, &external).into_iter().map(|e| (e, true)))
        .collect::<Vec<_>>();
    changes.sort_unstable_by_key(|(e, _)| e.lines.start);
    let byte_offset = |n| {
        if cfg!(axio_appkit) {
            position::utf8(draft, n)
        } else {
            n
        }
    };
    let selected = byte_offset(at.anchor.min(at.caret))..byte_offset(at.anchor.max(at.caret));
    let mut mapped = selected.clone();
    let mut result = String::new();
    let (mut line, mut from) = (0, 0);
    for (index, (edit, on_disk)) in changes.into_iter().enumerate() {
        if index != 0 && line >= edit.lines.start {
            return None;
        }
        let bytes = |lines: &[&str]| lines.iter().map(|s| s.len()).sum::<usize>();
        let start = from + bytes(&original[line..edit.lines.start]);
        let end = start
            + bytes(if on_disk {
                &original[edit.lines.clone()]
            } else {
                edit.replacement
            });
        result.push_str(&draft[from..start]);
        let pos = result.len();
        for s in edit.replacement {
            result.push_str(s);
        }
        if on_disk {
            if selected.start >= end {
                let next = result.len() + selected.start - end;
                mapped = next..next + selected.len();
            } else if selected.end > start {
                // A selection crossing a replacement must not silently
                // start selecting different text from the external edit.
                mapped = pos..pos;
            }
        }
        from = end;
        line = edit.lines.end;
    }
    result.push_str(&draft[from..]);
    let selection = Selection::from_bytes(&result, mapped, at.anchor > at.caret)?;
    (!result.is_empty()).then_some((result, selection))
}

#[cfg(test)]
mod tests {
    use crate::project::combine;

    fn both(base: &str, left: &str, right: &str, expected: Option<&str>) {
        for (draft, disk) in [(left, right), (right, left)] {
            assert_eq!(combine(base, draft, disk).as_deref(), expected);
        }
    }

    #[test]
    fn combine_alternating_edits_without_normalizing_endings() {
        both(
            "one\r\nsea\u{2028}two\n🌴\rthree\nend\nfour",
            "ONE\r\nsea\u{2028}two\n🌴\rTHREE\nend\nfour",
            "one\r\nsea\u{2028}TWO\n🌴\rthree\nend\nFOUR",
            Some("ONE\r\nsea\u{2028}TWO\n🌴\rTHREE\nend\nFOUR"),
        );
        both(
            "a\ncut\nb\nc\nd\ne\n",
            "first\na\ncut\nb\nC\nd\ne\n",
            "a\nb\nc\nd\ne\nlast",
            Some("first\na\nb\nC\nd\ne\nlast"),
        );
    }

    #[test]
    fn combine_refuses_to_guess_which_repeated_line_was_deleted_or_inserted() {
        both("a\nx\nx\nx\nz", "a\nx\nx\nz", "a\ny\nx\nx\nz", None);
        both("a\nx\nx\nx\nz", "a\nx\nx\nx\nx\nz", "a\ny\nx\nx\nz", None);
    }

    #[test]
    fn combine_keeps_a_reordered_block_together_and_accepts_distant_changes() {
        let base = "one\ntwo\nthree\nfour\nfive\nsix";
        let draft = "three\ntwo\none\nfour\nfive\nsix";
        both(
            base,
            draft,
            "one\ntwo\nthree\nfour\nFIVE\nsix",
            Some("three\ntwo\none\nfour\nFIVE\nsix"),
        );
        both(base, draft, "one\nTWO\nthree\nfour\nfive\nsix", None);
    }

    #[test]
    fn combine_edits_reconstruct_every_short_version_with_repeats_and_moves() {
        let mut versions = vec![vec![]];
        for n in 0..4 {
            for i in 0..versions.len() {
                if versions[i].len() != n {
                    continue;
                }
                for line in ["a\n", "}\n", "\n"] {
                    let mut next = versions[i].clone();
                    next.push(line);
                    versions.push(next);
                }
            }
        }
        assert_eq!(versions.len(), 121);
        for base in &versions {
            for value in &versions {
                let mut result = base.clone();
                for e in super::edits(base, value).into_iter().rev() {
                    result.splice(e.lines, e.replacement.iter().copied());
                }
                assert_eq!(&result, value);
            }
        }
    }

    #[test]
    fn combine_maps_a_backward_selection_and_clears_one_spanning_a_change() {
        use super::{Selection, combine_at};
        let draft = "one\ntwo\n🌙 coast\nfour\nFIVE";
        let base = "one\ntwo\n🌙 coast\nfour\nfive";
        let disk = "one\ninsert\ntwo\n🌙 coast\nfour\nfive";
        let at = |text: &str, range| Selection::from_bytes(text, range, true).unwrap();
        let (merged, mapped) = combine_at(base, draft, disk, at(draft, 8..12)).unwrap();
        assert_eq!(mapped, at(&merged, 15..19));
        let (merged, cleared) = combine_at(base, draft, disk, at(draft, 0..12)).unwrap();
        assert_eq!(cleared, at(&merged, 4..4));
    }

    #[test]
    fn combine_rejects_the_whole_result_if_one_pair_collides() {
        let base = "a\nb\nc\nd\ne\nf\ng";
        let draft = "A\nb\nc\nd\nE\nf\ng";
        for disk in [
            "a\nb\nC\nd\nother\nf\ng",
            "a\nb\nC\nd\ninsert\ne\nf\ng",
            "a\nb\nC\nd\ne\nF\ng",
        ] {
            both(base, draft, disk, None);
        }
        both(base, draft, &"x".repeat(256 * 1024 + 1), None);
        both(
            base,
            &format!("top\n{base}"),
            &format!("first\n{base}"),
            None,
        );
        both(base, &format!("top\n{base}"), "A\nb\nc\nd\ne\nf\ng", None);
    }
}
