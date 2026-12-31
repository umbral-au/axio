//! Breaks lines at words, where the transcript would break them anywhere.

use axio_term::width;

/// `text` with each line wider than `cols` broken at its spaces. What
/// follows keeps the line's own indent and `hang` spaces more. A word that
/// is wider than a row stays whole, so a path can still be copied.
pub(super) fn words(text: &str, cols: usize, hang: usize) -> String {
    let mut rows = Vec::new();
    for line in text.lines() {
        let indent = line.len() - line.trim_start().len();
        let mut row = String::new();
        for word in line.split_inclusive(' ') {
            if width(&row) + width(word.trim_end()) > cols && !row.trim().is_empty() {
                rows.push(row.trim_end().to_owned());
                row = " ".repeat(indent + hang);
            }
            row.push_str(word);
        }
        rows.push(row.trim_end().to_owned());
    }
    rows.join("\n")
}

#[cfg(test)]
mod tests {
    use super::words;

    #[test]
    fn lines_break_at_words_and_keep_their_indent() {
        assert_eq!(words("one two three", 7, 0), "one two\nthree");
        assert_eq!(words("  one two three", 9, 0), "  one two\n  three");
        assert_eq!(words("/a  one two", 7, 2), "/a  one\n  two");
        // Lines that fit stay as they are, with their columns.
        assert_eq!(words("a    b\n\nc", 6, 2), "a    b\n\nc");
        // A word that no row can hold is left for the terminal to break.
        assert_eq!(
            words("see /a/long/path now", 6, 0),
            "see\n/a/long/path\nnow"
        );
        // Width counts, not bytes: each of these takes two cells.
        assert_eq!(words("雪雪 雪雪", 5, 0), "雪雪\n雪雪");
    }
}
