use std::time::Duration;

use super::*;

/// A hunk of `changed` replaced lines from `start`, with three lines of
/// context on each side.
fn hunk(start: usize, changed: usize) -> String {
    let old = (start - 3..start).chain(start + changed..start + changed + 3);
    let mut text = format!(
        "@@ -{},{} +{},{} @@\n",
        start - 3,
        changed + 6,
        start - 3,
        changed + 6
    );
    for (index, line) in old.enumerate() {
        if index == 3 {
            for n in start..start + changed {
                text.push_str(&format!("-line {n}\n"));
            }
            for n in start..start + changed {
                text.push_str(&format!("+LINE {n}\n"));
            }
        }
        text.push_str(&format!(" line {line}\n"));
    }
    text
}

#[test]
fn applied_diffs_over_twenty_lines_fold_after_their_first_hunk() {
    let head = "--- a/big.txt\n+++ b/big.txt\n";
    // Short diffs show whole, however many hunks they have.
    let short = format!("{head}{}{}", hunk(4, 1), hunk(40, 1));
    let shown = applied(&short);
    assert_eq!(shown.lines().count(), 16, "{shown}");
    assert!(!shown.contains("more lines"), "{shown}");

    // A longer one shows its first hunk, then how much the details hold.
    let long = format!("{head}{}{}", hunk(4, 1), hunk(40, 8));
    let shown = applied(&long);
    let lines: Vec<&str> = shown.lines().collect();
    assert_eq!(lines.len(), 9, "{shown}");
    assert_eq!(lines[0], "   1   line 1");
    assert_eq!(lines[3], "   4 - line 4");
    assert_eq!(lines[7], "   7   line 7");
    assert_eq!(lines[8], "… 22 more lines · Ctrl+O shows the whole diff");
    assert!(!shown.contains("LINE 40"), "{shown}");

    // A first hunk that is long on its own still stops at 20 rows.
    let huge = format!("{head}{}", hunk(4, 20));
    let shown = applied(&huge);
    let lines: Vec<&str> = shown.lines().collect();
    assert_eq!(lines.len(), 21, "{shown}");
    assert_eq!(lines[20], "… 26 more lines · Ctrl+O shows the whole diff");
}

#[test]
fn a_long_path_keeps_its_end() {
    assert_eq!(shorten("in /a/b", 20), "in /a/b");
    // Exactly the width: `in `, the ellipsis and the last 12 columns.
    assert_eq!(
        shorten("in /srv/build/projects/work", 16),
        "in …rojects/work"
    );
}

#[test]
fn a_running_row_counts_whole_seconds_then_minutes() {
    let row = |secs| running_for("Running cargo test", Duration::from_secs(secs));
    assert_eq!(row(0), "Running cargo test");
    assert_eq!(row(1), "Running cargo test · 1 s");
    assert_eq!(row(59), "Running cargo test · 59 s");
    assert_eq!(row(60), "Running cargo test · 1 min");
    assert_eq!(row(75), "Running cargo test · 1 min 15 s");
    assert_eq!(
        running_for("Running a", Duration::from_millis(1_999)),
        "Running a · 1 s"
    );
}
