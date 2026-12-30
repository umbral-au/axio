//! One edit of logical source lines, independent of wrapping or text view.
use super::{LIMIT, Selection, position::lines};
use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Up,
    Down,
    Duplicate,
    Comment,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Target {
    pub project: usize,
    pub path: String,
    pub revision: u64,
    pub selection: Selection,
}

pub struct Edit {
    pub range: Range<usize>,
    pub value: String,
    pub after: Selection,
}

pub fn marker(path: &str) -> Option<&'static str> {
    match path.rsplit_once('.')?.1 {
        "rs" | "js" | "jsx" | "ts" | "tsx" | "m" | "mm" | "swift" | "c" | "h" | "cpp" | "hpp"
        | "cs" | "java" | "kt" | "go" => Some("//"),
        "py" | "rb" | "sh" | "bash" | "zsh" | "toml" | "yaml" | "yml" => Some("#"),
        "sql" | "lua" => Some("--"),
        _ => None,
    }
}

const POSITION: &str = "Finish editing and select complete characters.";
const SIZE: &str = "The edited file would exceed 1 MiB.";

pub fn plan(text: &str, path: &str, at: Selection, action: Action) -> Result<Edit, &'static str> {
    if text.len() as u64 > LIMIT {
        return Err("Reduce the file to 1 MiB before changing lines.");
    }
    let backward = at.anchor > at.caret;
    let selected = at.anchor.min(at.caret)..at.anchor.max(at.caret);
    #[cfg(axio_appkit)]
    let selected =
        super::position::utf8(text, selected.start)..super::position::utf8(text, selected.end);
    if Selection::from_bytes(text, selected.clone(), backward) != Some(at) {
        return Err(POSITION);
    }
    let (range, value, selection) = rewrite(text, path, selected, action)?;
    if (text.len() - range.len() + value.len()) as u64 > LIMIT {
        return Err(SIZE);
    }
    let before = Selection::from_bytes(text, range.clone(), false).ok_or(POSITION)?;
    let mut result = text.to_owned();
    result.replace_range(range, &value);
    // Moving or uncommenting a blank line can join a lone CR and a
    // separate LF. A newly formed CRLF would silently lose one row.
    if text.contains('\r') {
        let copied = if action == Action::Duplicate {
            value.matches("\r\n").count()
        } else {
            0
        };
        if result.matches("\r\n").count() != text.matches("\r\n").count() + copied {
            return Err("This edit would join two different line endings.");
        }
    }
    let after = Selection::from_bytes(&result, selection, backward).ok_or(POSITION)?;
    Ok(Edit {
        range: before.anchor..before.caret,
        value,
        after,
    })
}

type Rewrite = (Range<usize>, String, Range<usize>);

fn rewrite(
    text: &str,
    path: &str,
    selected: Range<usize>,
    action: Action,
) -> Result<Rewrite, &'static str> {
    let mut rows = lines(text).peekable();
    let mut prev = None;
    let mut last = rows.next().unwrap();
    while rows.peek().is_some_and(|r| r.start <= selected.start) {
        prev = Some(last);
        last = rows.next().unwrap();
    }
    let start = last.start;
    let above = prev.clone();
    // A selection ending at column one leaves that next line alone.
    while rows.peek().is_some_and(|r| r.start < selected.end) {
        prev = Some(last);
        last = rows.next().unwrap();
    }
    let next = rows.next();
    let end = next.as_ref().map_or(text.len(), |r| r.start);
    let body = &text[start..last.end];
    let block = &text[start..end];
    if action == Action::Comment {
        let prefix = marker(path).ok_or("Line comments are unavailable for this file type.")?;
        return comment(block, start, selected, prefix);
    }
    if start == text.len() {
        return Err("Choose a source line before the end of the file.");
    }
    let relative = selected.start - start..selected.end - start;
    if action == Action::Duplicate {
        let (value, dest) = if last.end == end {
            let sep = prev.map_or("\n", |r| &text[r.end..last.start]);
            (format!("{sep}{body}"), end + sep.len())
        } else {
            (block.to_owned(), end)
        };
        let after = dest + relative.start..dest + relative.end;
        return Ok((end..end, value, after));
    }

    // Swap adjacent groups. If the final line has no ending, transfer
    // the separator between the two groups to the new boundary.
    let (a, middle, b, stop) = if action == Action::Up {
        let row = above.ok_or("Already at the first line.")?;
        (row, start, start..last.end, end)
    } else {
        let row = next
            .filter(|r| r.start < text.len())
            .ok_or("Already at the last line.")?;
        (
            start..last.end,
            end,
            row,
            rows.next().map_or(text.len(), |r| r.start),
        )
    };
    let break_a = &text[a.end..middle];
    let break_b = &text[b.end..stop];
    let (first, second) = if break_b.is_empty() {
        (break_a, break_b)
    } else {
        (break_b, break_a)
    };
    let value = format!("{}{first}{}{second}", &text[b.clone()], &text[a.clone()]);
    let dest = if action == Action::Up {
        a.start
    } else {
        a.start + b.len() + first.len()
    };
    let after = dest + relative.start..(dest + relative.end).min(stop);
    Ok((a.start..stop, value, after))
}

fn comment(
    block: &str,
    start: usize,
    selected: Range<usize>,
    marker: &str,
) -> Result<Rewrite, &'static str> {
    let indent = |line: &str| line.len() - line.trim_start_matches([' ', '\t']).len();
    let mut common: Option<&str> = None;
    let mut remove = true;
    for r in lines(block) {
        let line = &block[r];
        let i = indent(line);
        let content = &line[i..];
        if content.is_empty() {
            continue;
        }
        // Keep documentation comments and interpreter directives intact.
        remove &= content.starts_with(marker)
            && !["///", "//!", "#!"].iter().any(|s| content.starts_with(s));
        common = Some(match common {
            None => &line[..i],
            Some(prefix) => {
                &prefix[..prefix
                    .bytes()
                    .zip(line[..i].bytes())
                    .take_while(|(a, b)| a == b)
                    .count()]
            }
        });
    }
    remove &= common.is_some();
    let mut value = String::new();
    let mut from = 0;
    let mut after = selected;
    for r in lines(block) {
        let line = &block[r.clone()];
        let i = indent(line);
        if i == line.len() && (common.is_some() || !block.is_empty() && r.start == block.len()) {
            continue;
        }
        let pos = r.start
            + if remove {
                i
            } else {
                common.map_or(i, str::len)
            };
        value.push_str(&block[from..pos]);
        let at = start + value.len();
        if remove {
            from = pos + marker.len();
            from += usize::from(block[from..].starts_with(' '));
        } else {
            from = pos;
            value.push_str(marker);
            value.push(' ');
        }
        for point in [&mut after.start, &mut after.end] {
            if *point >= at {
                *point = start + value.len() + (*point - at).saturating_sub(from - pos);
            }
        }
        if value.len() > LIMIT as usize {
            return Err(SIZE);
        }
    }
    value.push_str(&block[from..]);
    Ok((start..start + block.len(), value, after))
}

#[cfg(test)]
mod tests {
    use super::{Action::*, *};

    fn check(text: &str, span: Range<usize>, action: Action, result: &str, expected: Range<usize>) {
        let (range, value, moved) = rewrite(text, "a.rs", span.clone(), action).unwrap();
        let mut actual = text.to_owned();
        actual.replace_range(range.clone(), &value);
        assert_eq!(actual, result);
        assert_eq!(moved, expected);
        for backward in [false, true] {
            let at = Selection::from_bytes(text, span.clone(), backward).unwrap();
            let edit = plan(text, "a.rs", at, action).unwrap();
            let old = Selection::from_bytes(text, range.clone(), false).unwrap();
            assert_eq!(edit.range, old.anchor..old.caret);
            assert_eq!(edit.value, value);
            assert_eq!(
                edit.after,
                Selection::from_bytes(result, expected.clone(), backward).unwrap()
            );
        }
    }

    #[test]
    fn line_edits_keep_endings_and_clamp_the_last_selection() {
        check("a\nb", 0..2, Down, "b\na", 2..3);
        check("a\nb", 2..2, Up, "b\na", 0..0);
        check("a\r\nb\nc", 3..3, Up, "b\na\r\nc", 0..0);
        check("x\r\na\nb", 3..6, Up, "a\nb\r\nx", 0..3);
        check("a\r\nb", 3..3, Duplicate, "a\r\nb\r\nb", 6..6);
        check("a\nb\nc\n", 0..2, Duplicate, "a\na\nb\nc\n", 2..4);
        check("🦀\r\ne\u{301}雪", 4..4, Down, "e\u{301}雪\r\n🦀", 12..12);
        check("🌊", 4..4, Duplicate, "🌊\n🌊", 9..9);
        for sep in ["\r", "\r\n", "\n", "\u{85}", "\u{2028}", "\u{2029}"] {
            let input = format!("a{sep}b{sep}c{sep}");
            let stop = 2 * sep.len() + 2;
            check(
                &input,
                0..stop,
                Down,
                &format!("c{sep}a{sep}b{sep}"),
                stop / 2..input.len(),
            );
        }
    }

    #[test]
    fn line_edits_refuse_partial_characters_unknown_comments_and_oversized_edits() {
        let zero = Selection {
            anchor: 0,
            caret: 0,
        };
        for (text, action) in [("a\nb", Up), ("a\n", Down), ("", Duplicate), ("x", Comment)] {
            assert!(plan(text, "a.json", zero, action).is_err());
        }
        for action in [Up, Down, Duplicate] {
            assert!(rewrite("a\nb\n", "a.rs", 4..4, action).is_err());
        }
        let partial = Selection {
            anchor: 1,
            caret: 1,
        };
        assert!(plan("e\u{301}", "a.py", partial, Duplicate).is_err());
        assert!(plan("🌊", "a.py", partial, Duplicate).is_err());
        let large = "i".repeat(LIMIT as usize);
        assert!(plan(&large, "a.py", zero, Duplicate).is_err());
        assert!(plan(&large, "a.py", zero, Comment).is_err());
    }

    #[test]
    fn line_edit_never_coalesces_two_distinct_line_endings() {
        // Moving an empty LF line next to a CR would silently remove one line.
        let text = "a\rb\n\nc";
        let at = Selection::from_bytes(text, 4..4, false).unwrap();
        assert!(plan(text, "a.rs", at, Up).is_err());
        let other = Selection::from_bytes(text, 2..3, false).unwrap();
        assert!(plan(text, "a.rs", other, Down).is_err());
    }

    #[test]
    fn line_edit_toggles_comments_without_eating_code_or_indentation() {
        for (file, source, commented) in [
            ("t.rs", "  a\n\n    b\n", "  // a\n\n  //   b\n"),
            ("t.rs", "\ta\n    b\n", "// \ta\n//     b\n"),
            ("t.ts", "// a\nb\n", "// // a\n// b\n"),
            ("t.rs", "/// doc\n//! title", "// /// doc\n// //! title"),
            ("t.py", "#!/bin/python", "# #!/bin/python"),
            ("t.py", "  🌊\r  b", "  # 🌊\r  # b"),
            ("t.sql", "select *", "-- select *"),
            ("t.rs", "\n\n", "// \n// \n"),
        ] {
            let mut text = source.to_string();
            let mut span = 0..text.len();
            for want in [commented, source] {
                let (range, value, selection) = rewrite(&text, file, span, Comment).unwrap();
                text.replace_range(range, &value);
                assert_eq!(text, want);
                span = selection;
            }
        }
        check("  //a\n  // b", 4..5, Comment, "  a\n  // b", 2..3);
        check("  ", 2..2, Comment, "  // ", 5..5);
        check("x\n", 2..2, Comment, "x\n// ", 5..5);
    }
}
