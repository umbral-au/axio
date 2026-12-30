//! The rows of a patch with their line numbers on both sides.

pub const PREVIEW_LINES: usize = 400;
pub const PREVIEW_WIDTH: usize = 1000;

// The rows are from Axio's own unified diff. A hunk header resets both
// counters. A line of content always carries its own leading marker.
pub struct Row<'a> {
    pub old: Option<usize>,
    pub new: Option<usize>,
    pub text: &'a str,
}

pub fn numbered(patch: &str) -> impl Iterator<Item = Row<'_>> {
    resumed(patch, Numbers::default())
}

pub(super) fn resumed(patch: &str, mut numbers: Numbers) -> impl Iterator<Item = Row<'_>> {
    patch.lines().map(move |text| numbers.row(text))
}

// The next line number on each side, or zero before the first hunk.
#[derive(Clone, Copy, Default)]
pub(super) struct Numbers {
    old: usize,
    new: usize,
}

impl Numbers {
    pub(super) fn row<'a>(&mut self, text: &'a str) -> Row<'a> {
        let take = |counter: &mut usize| {
            let value = *counter;
            *counter += 1;
            (value != 0).then_some(value)
        };
        let (old, new) = match text.as_bytes().first() {
            Some(b'@') => {
                let start = |part: &str| part.get(1..)?.split_once(',')?.0.parse::<usize>().ok();
                let mut fields = text.split_ascii_whitespace().skip(1);
                self.old = fields.next().and_then(start).unwrap_or(0);
                self.new = fields.next().and_then(start).unwrap_or(0);
                (None, None)
            }
            Some(b'+') => (None, take(&mut self.new)),
            Some(b'-') => (take(&mut self.old), None),
            Some(b' ') => (take(&mut self.old), take(&mut self.new)),
            _ => (None, None),
        };
        Row { old, new, text }
    }
}

#[derive(Clone)]
pub struct Location {
    pub path: String,
    pub stamp: String,
    pub line: usize,
}

impl super::Change {
    pub fn location(&self, line: usize) -> Option<Location> {
        Some(Location {
            path: self.path.clone(),
            stamp: self.stamp.clone()?,
            line,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::diff;
    use super::*;

    #[test]
    fn patch_rows_count_insertions_deletions_and_hunk_boundaries() {
        let original = (1..=22).map(|line| format!("{line}\n")).collect::<String>();
        let edited = original
            .replacen("2\n", "new\n@@ +not a header\n", 1)
            .replace("21\n22\n", "last");
        let (_, _, patch) = diff(&original, &edited);
        let rows = numbered(&patch)
            .map(|r| (r.old, r.new, r.text))
            .collect::<Vec<_>>();
        assert_eq!(rows.iter().filter(|r| r.2.starts_with("@@")).count(), 2);
        assert!(rows.contains(&(Some(2), None, "-2")));
        assert!(rows.contains(&(None, Some(2), "+new")));
        assert!(rows.contains(&(None, Some(3), "+@@ +not a header")));
        assert!(rows.contains(&(Some(3), Some(4), " 3")));
        assert!(rows.contains(&(Some(20), Some(21), " 20")));
        assert!(rows.contains(&(None, Some(22), "+last")));
        assert_eq!(
            rows.last(),
            Some(&(None, None, "\\ No newline at end of file"))
        );
        let (_, _, removed) = diff("first\nsecond\n", "");
        assert!(numbered(&removed).all(|r| r.new.is_none()));
    }
}
