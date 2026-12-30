//! Finds the lines that two texts share, so that a change shows only what
//! differs. One search runs from both ends at once and splits where the two
//! meet, which gives the fewest changed lines in little memory. Texts that
//! differ too much for that are split at lines that occur once in each, or
//! else as far as the search came. The result is then longer, never wrong.
//!
//! The limits count steps, not time: a file that is compared again before it
//! is staged must give the same patch.
use std::collections::HashMap;
use std::ops::Range;

/// Changed lines that one search looks past from each end.
const REACH: usize = 2048;
/// Steps that a comparison spends on the shortest result.
const WORK: usize = 1 << 25;
/// Steps in one search, so that several fit into a comparison.
const SEARCH: usize = WORK / 4;
/// The reach once the steps are used up, which keeps the rest linear.
const NARROW: usize = 16;
/// Unchanged lines that a patch keeps around a change.
const CONTEXT: usize = 3;

type Part = (Range<usize>, Range<usize>);

/// Every line of both texts in order, marked ' ', '-' or '+'.
pub(crate) fn line_edits<'a>(a: &[&'a str], b: &[&'a str]) -> Vec<(u8, &'a str)> {
    compare(a, b).0
}

fn compare<'a>(a: &[&'a str], b: &[&'a str]) -> (Vec<(u8, &'a str)>, usize) {
    // Numbers compare faster than text.
    let mut numbers = HashMap::new();
    let mut number = |line: &&'a str| {
        let next = numbers.len();
        *numbers.entry(*line).or_insert(next)
    };
    let a_ids: Vec<usize> = a.iter().map(&mut number).collect();
    let b_ids: Vec<usize> = b.iter().map(&mut number).collect();
    let count = numbers.len();
    drop(numbers);

    // A line that only one text has is changed, wherever it is.
    let common = |ids: &[usize], other: &[usize]| {
        let mut found = vec![false; count];
        other.iter().for_each(|&id| found[id] = true);
        let at = (0..ids.len()).filter(|&n| found[ids[n]]);
        at.collect::<Vec<_>>()
    };
    let (a_at, b_at) = (common(&a_ids, &b_ids), common(&b_ids, &a_ids));
    let mut search = Search {
        a: a_at.iter().map(|&n| a_ids[n]).collect(),
        b: b_at.iter().map(|&n| b_ids[n]).collect(),
        a_same: vec![false; a_at.len()],
        b_same: vec![false; b_at.len()],
        front: Reached::default(),
        back: Reached::default(),
        once: vec![Once::default(); count],
        steps: 0,
    };
    search.run();
    let mut gone = vec![true; a.len()];
    let mut new = vec![true; b.len()];
    a_at.iter()
        .zip(&search.a_same)
        .for_each(|(&n, same)| gone[n] = !same);
    b_at.iter()
        .zip(&search.b_same)
        .for_each(|(&n, same)| new[n] = !same);
    (rows(a, b, gone, new), search.steps)
}

fn rows<'a>(
    a: &[&'a str],
    b: &[&'a str],
    mut gone: Vec<bool>,
    mut new: Vec<bool>,
) -> Vec<(u8, &'a str)> {
    let mut rows = Vec::with_capacity(a.len().max(b.len()));
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        match (gone.get(i) == Some(&true), new.get(j) == Some(&true)) {
            (false, false) => {
                rows.push((b' ', a[i]));
                (i, j) = (i + 1, j + 1);
            }
            (true, false) => {
                let end = settle(a, &mut gone, &mut i, &new, &mut j, &mut rows);
                rows.extend(a[i..end].iter().map(|line| (b'-', *line)));
                i = end;
            }
            (false, true) => {
                let end = settle(b, &mut new, &mut j, &gone, &mut i, &mut rows);
                rows.extend(b[j..end].iter().map(|line| (b'+', *line)));
                j = end;
            }
            (true, true) => {
                while gone.get(i) == Some(&true) {
                    rows.push((b'-', a[i]));
                    i += 1;
                }
                while new.get(j) == Some(&true) {
                    rows.push((b'+', b[j]));
                    j += 1;
                }
            }
        }
    }
    rows
}

// The same change can often be shown a line further down, when the line after
// it equals its first one. Going as far as possible joins parts that the
// search left in pieces. Returns the end of the changed lines at `at`.
fn settle<'a>(
    text: &[&'a str],
    changed: &mut [bool],
    at: &mut usize,
    others: &[bool],
    other: &mut usize,
    rows: &mut Vec<(u8, &'a str)>,
) -> usize {
    let mut end = *at;
    loop {
        while changed.get(end) == Some(&true) {
            end += 1;
        }
        if end == text.len() || others[*other] || text[*at] != text[end] {
            return end;
        }
        rows.push((b' ', text[*at]));
        changed[end] = true;
        *at += 1;
        *other += 1;
    }
}

#[derive(Clone, Copy, Default)]
struct Once {
    a: u32,
    b: u32,
    at: usize,
}

const NOWHERE: isize = isize::MIN / 4;

// How far into `a` a search came on each diagonal, with one more line of `b`
// skipped on each lower one. Holds every diagonal from -rounds to rounds.
#[derive(Default)]
struct Reached {
    at: Vec<isize>,
    rounds: isize,
}
impl Reached {
    fn start(&mut self) {
        self.at.resize(2 * REACH + 3, NOWHERE);
        self.rounds = 0;
        for (diagonal, to) in [(-1, NOWHERE), (0, 0), (1, NOWHERE)] {
            self.set(diagonal, to);
        }
    }
    fn get(&self, diagonal: isize) -> isize {
        self.at[(diagonal + REACH as isize + 1) as usize]
    }
    fn set(&mut self, diagonal: isize, to: isize) {
        self.at[(diagonal + REACH as isize + 1) as usize] = to;
    }

    // Looks past one more changed line. Returns where it meets the search from
    // the other end, whose diagonals count from the opposite corner.
    fn advance(
        &mut self,
        other: &Self,
        (n, m): (isize, isize),
        same: impl Fn(usize, usize) -> bool,
        steps: &mut usize,
        limit: usize,
    ) -> Option<(usize, usize)> {
        self.rounds += 1;
        let d = self.rounds;
        self.set(-d - 1, NOWHERE);
        self.set(d + 1, NOWHERE);
        for k in (-d..=d).step_by(2) {
            let (right, down) = (self.get(k - 1) + 1, self.get(k + 1));
            let mut x = if right <= n { right } else { NOWHERE };
            if down > x && down - k <= m {
                x = down;
            }
            if x < 0 {
                self.set(k, NOWHERE);
                continue;
            }
            let from = x;
            while x < n && x - k < m && same(x as usize, (x - k) as usize) {
                x += 1;
            }
            self.set(k, x);
            *steps += (x - from) as usize + 1;
            let facing = n - m - k;
            if facing.abs() <= other.rounds && x + other.get(facing) >= n {
                return Some((x as usize, (x - k) as usize));
            }
            if *steps >= limit {
                break;
            }
        }
        None
    }

    fn furthest(&self) -> (usize, usize) {
        let all = (-self.rounds..=self.rounds).map(|k| (self.get(k), self.get(k) - k));
        let (x, y) = all.max_by_key(|(x, y)| x + y).unwrap_or_default();
        (x as usize, y as usize)
    }
}

struct Search {
    a: Vec<usize>,
    b: Vec<usize>,
    a_same: Vec<bool>,
    b_same: Vec<bool>,
    front: Reached,
    back: Reached,
    once: Vec<Once>,
    steps: usize,
}

impl Search {
    fn run(&mut self) {
        // A list instead of recursion, since a text can split very often.
        let mut open = vec![(0..self.a.len(), 0..self.b.len())];
        while let Some((mut x, mut y)) = open.pop() {
            while !x.is_empty() && !y.is_empty() && self.a[x.start] == self.b[y.start] {
                self.keep(x.start, y.start);
                (x.start, y.start) = (x.start + 1, y.start + 1);
            }
            while !x.is_empty() && !y.is_empty() && self.a[x.end - 1] == self.b[y.end - 1] {
                (x.end, y.end) = (x.end - 1, y.end - 1);
                self.keep(x.end, y.end);
            }
            if x.is_empty() || y.is_empty() {
                continue;
            }
            let (met, (i, j)) = self.middle(&x, &y);
            if !met && self.steps < WORK && self.landmarks(&x, &y, &mut open) {
                continue;
            }
            let (i, j) = (x.start + i, y.start + j);
            // Both parts are smaller than this one, so the search ends.
            if (i, j) != (x.start, y.start) && (i, j) != (x.end, y.end) {
                open.push((x.start..i, y.start..j));
                open.push((i..x.end, j..y.end));
            }
        }
    }

    fn keep(&mut self, i: usize, j: usize) {
        self.a_same[i] = true;
        self.b_same[j] = true;
    }

    // A place on a shortest way through both parts, or else the place that is
    // furthest from one end.
    fn middle(&mut self, x: &Range<usize>, y: &Range<usize>) -> (bool, (usize, usize)) {
        let (a, b) = (&self.a[x.clone()], &self.b[y.clone()]);
        let (n, m) = (a.len(), b.len());
        let size = (n as isize, m as isize);
        let (reach, limit) = if self.steps < WORK {
            (REACH, self.steps + SEARCH)
        } else {
            (NARROW, usize::MAX)
        };
        let Self {
            front, back, steps, ..
        } = self;
        front.start();
        back.start();
        for _ in 0..reach {
            let same = |i, j| a[i] == b[j];
            if let Some(at) = front.advance(back, size, same, steps, limit) {
                return (true, at);
            }
            let same = |i, j| a[n - 1 - i] == b[m - 1 - j];
            if let Some((i, j)) = back.advance(front, size, same, steps, limit) {
                return (true, (n - i, m - j));
            }
            if *steps >= limit {
                break;
            }
        }
        let (front, back) = (front.furthest(), back.furthest());
        if front.0 + front.1 >= back.0 + back.1 {
            (false, front)
        } else {
            (false, (n - back.0, m - back.1))
        }
    }

    // Splits at the lines that both parts have exactly once, as far as these
    // are in the same order. They are what a reader would line up first.
    fn landmarks(&mut self, x: &Range<usize>, y: &Range<usize>, open: &mut Vec<Part>) -> bool {
        self.steps += 4 * (x.len() + y.len());
        for &id in &self.a[x.clone()] {
            self.once[id].a += 1;
        }
        for j in y.clone() {
            let line = &mut self.once[self.b[j]];
            (line.b, line.at) = (line.b + 1, j);
        }
        // The longest rising run, with the end of the best one of each length.
        let mut pairs: Vec<(usize, usize, Option<usize>)> = Vec::new();
        let mut ends: Vec<usize> = Vec::new();
        for i in x.clone() {
            let line = self.once[self.a[i]];
            if line.a == 1 && line.b == 1 {
                let length = ends.partition_point(|&end| pairs[end].1 < line.at);
                let before = length.checked_sub(1).map(|shorter| ends[shorter]);
                match ends.get_mut(length) {
                    Some(end) => *end = pairs.len(),
                    None => ends.push(pairs.len()),
                }
                pairs.push((i, line.at, before));
            }
        }
        for &id in self.a[x.clone()].iter().chain(&self.b[y.clone()]) {
            self.once[id] = Once::default();
        }
        if ends.is_empty() {
            return false;
        }
        let (mut x_end, mut y_end) = (x.end, y.end);
        let mut next = ends.last().copied();
        while let Some((i, j, before)) = next.map(|n| pairs[n]) {
            self.keep(i, j);
            open.push((i + 1..x_end, j + 1..y_end));
            (x_end, y_end, next) = (i, j, before);
        }
        open.push((x.start..x_end, y.start..y_end));
        true
    }
}

pub(super) fn diff(old: &str, new: &str) -> (usize, usize, String) {
    let a: Vec<&str> = old.split_inclusive('\n').collect();
    let b: Vec<&str> = new.split_inclusive('\n').collect();
    let ops = line_edits(&a, &b);
    let added = ops.iter().filter(|(t, _)| *t == b'+').count();
    let removed = ops.iter().filter(|(t, _)| *t == b'-').count();
    let changed: Vec<usize> = (0..ops.len()).filter(|&i| ops[i].0 != b' ').collect();
    let mut patch = String::new();
    let mut k = 0;
    let (mut inserted, mut deleted) = (0, 0);
    while k < changed.len() {
        let first = changed[k];
        let mut last = first;
        while k + 1 < changed.len() && changed[k + 1] - last <= 2 * CONTEXT + 1 {
            k += 1;
            last = changed[k];
        }
        k += 1;
        let lo = first.saturating_sub(CONTEXT);
        let hi = (last + CONTEXT + 1).min(ops.len());
        let count =
            |range: &[(u8, &str)], skip: u8| range.iter().filter(|(t, _)| *t != skip).count();
        // Hunk ranges never overlap. Count each edit only once.
        let (old_at, new_at) = (lo - inserted, lo - deleted);
        let (old_n, new_n) = (count(&ops[lo..hi], b'+'), count(&ops[lo..hi], b'-'));
        inserted += hi - lo - old_n;
        deleted += hi - lo - new_n;
        let from = |at: usize, n: usize| if n == 0 { at } else { at + 1 };
        patch += &format!(
            "@@ -{},{old_n} +{},{new_n} @@\n",
            from(old_at, old_n),
            from(new_at, new_n)
        );
        for (tag, text) in &ops[lo..hi] {
            patch.push(*tag as char);
            match text.strip_suffix('\n') {
                Some(body) => {
                    patch += body;
                    patch.push('\n');
                }
                None => {
                    patch += text;
                    patch += "\n\\ No newline at end of file\n";
                }
            }
        }
    }
    (added, removed, patch)
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::tests::Repo;
    use super::{WORK, compare, diff};

    pub(in crate::changes) struct Dice(pub u64);
    impl Dice {
        pub fn below(&mut self, limit: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % limit as u64) as usize
        }
    }

    // Reads a patch as any other program would, by its line numbers.
    fn apply(old: &str, patch: &str) -> String {
        let old: Vec<&str> = old.split_inclusive('\n').collect();
        let (mut new, mut at) = (String::new(), 0);
        let mut rows = patch.split_inclusive('\n').peekable();
        while let Some(row) = rows.next() {
            if let Some(head) = row.strip_prefix("@@ -") {
                let (start, rest) = head.split_once(',').unwrap();
                let count: usize = rest.split(' ').next().unwrap().parse().unwrap();
                let start = start.parse::<usize>().unwrap() - usize::from(count > 0);
                new.extend(old[at..start].iter().copied());
                at = start;
                continue;
            }
            let (mark, mut text) = row.split_at(1);
            if rows.next_if(|next| next.starts_with('\\')).is_some() {
                text = text.strip_suffix('\n').unwrap();
            }
            if mark != "+" {
                assert_eq!(old[at], text);
                at += 1;
            }
            if mark != "-" {
                new += text;
            }
        }
        new.extend(old[at..].iter().copied());
        new
    }

    // Short functions that share their blank lines, braces and some calls.
    pub(in crate::changes) fn source(dice: &mut Dice, lines: usize) -> Vec<String> {
        let mut text = Vec::new();
        while text.len() < lines {
            let name = dice.below(1_000_000);
            text.push(format!("fn tide_{name}(shore: &Shore) -> usize {{\n"));
            for _ in 0..dice.below(9) + 2 {
                text.push(match dice.below(6) {
                    0 => "    if shore.empty() {\n        return 0;\n    }\n".into(),
                    1 => "\n".into(),
                    2 => "    shore.settle();\n".into(),
                    _ => format!("    let wave = shore.at({});\n", dice.below(5000)),
                });
            }
            text.push("    wave\n}\n\n".into());
        }
        let text = text.concat();
        text.split_inclusive('\n')
            .take(lines)
            .map(str::to_owned)
            .collect()
    }

    // Rewrites, removes, adds and moves short runs of lines all over a file.
    pub(in crate::changes) fn edited(
        dice: &mut Dice,
        old: &[String],
        places: usize,
    ) -> Vec<String> {
        let mut new = old.to_vec();
        for _ in 0..places {
            let at = dice.below(new.len() - 40);
            let run = at..at + dice.below(12) + 1;
            match dice.below(5) {
                0 => drop(new.drain(run)),
                1 => {
                    let lines = source(dice, run.len());
                    new.splice(at..at, lines);
                }
                2 => {
                    let moved: Vec<_> = new.drain(run).collect();
                    let to = dice.below(new.len());
                    new.splice(to..to, moved);
                }
                _ => {
                    for line in &mut new[run] {
                        *line = line.replace("wave", "swell");
                    }
                }
            }
        }
        new
    }

    #[test]
    fn a_shown_change_always_turns_the_old_text_into_the_new_one() {
        let mut dice = Dice(0x7469_6465);
        let words = [
            "\n",
            "}\n",
            "a\n",
            "b\r\n",
            "+c\n",
            "-d\n",
            "@@ -1,2\n",
            "終\n",
        ];
        for round in 0..4000 {
            let mut text = |limit: usize| -> String {
                let kinds = dice.below(words.len()) + 1;
                let count = dice.below(limit);
                let mut text: String = (0..count).map(|_| words[dice.below(kinds)]).collect();
                if dice.below(3) == 0 {
                    text += "end";
                }
                text
            };
            let limit = if round % 200 == 0 { 3000 } else { 60 };
            let (old, new) = (text(limit), text(limit));
            let (added, removed, patch) = diff(&old, &new);
            assert_eq!(apply(&old, &patch), new, "round {round}");
            let all = |text: &str| text.split_inclusive('\n').count();
            assert_eq!(all(&old) + added, all(&new) + removed);
        }
        for places in [1, 9, 60, 400, 3000] {
            let old = source(&mut dice, 6000);
            let new = edited(&mut dice, &old, places).concat();
            let old = old.concat();
            assert_eq!(apply(&old, &diff(&old, &new).2), new, "{places} places");
        }
    }

    #[test]
    fn a_long_file_counts_about_as_many_changed_lines_as_git() {
        let repo = Repo::new();
        let mut dice = Dice(0x7265_6566);
        for (lines, places) in [(2648, 40), (3000, 150), (20_000, 60), (20_000, 900)] {
            let old = source(&mut dice, lines);
            let new = edited(&mut dice, &old, places).concat();
            let old = old.concat();
            repo.write("old.txt", &old);
            repo.write("new.txt", &new);
            let args = ["hash-object", "-w", "old.txt", "new.txt"];
            let ids = repo.git(&args);
            let ids: Vec<&str> = ids.lines().collect();
            let count = repo.git(&["diff", "--numstat", ids[0], ids[1]]);
            let mut count = count.split('\t').map(|n| n.parse::<usize>());
            let git = (
                count.next().unwrap().unwrap(),
                count.next().unwrap().unwrap(),
            );
            let (added, removed, _) = diff(&old, &new);
            eprintln!("{lines} lines, {places} places: +{added} -{removed}, Git {git:?}");
            assert!(added + removed <= (git.0 + git.1) * 21 / 20);
        }
    }

    #[test]
    fn a_new_block_is_shown_in_one_piece() {
        let block = |name: &str| format!("{name} {{\n}}\n\n");
        let old = [block("low"), block("high")].concat();
        let new = [block("low"), block("mid"), block("high")].concat();
        let shown = "@@ -1,6 +1,9 @@\n low {\n }\n \n+mid {\n+}\n+\n high {\n }\n \n";
        assert_eq!(diff(&old, &new), (3, 0, shown.into()));
        let shown = "@@ -1,9 +1,6 @@\n low {\n }\n \n-mid {\n-}\n-\n high {\n }\n \n";
        assert_eq!(diff(&new, &old), (0, 3, shown.into()));
        // The added lines here could also be shown around the last "a".
        let shown = "@@ -1,2 +1,5 @@\n+a\n b\n a\n+a\n+b\n";
        assert_eq!(diff("b\na\n", "a\nb\na\na\nb\n").2, shown);
    }

    #[test]
    fn unchanged_parts_are_found_between_long_rewritten_ones() {
        // Too different to compare fully, on both sides of a part that is not.
        let mut dice = Dice(0x6f63_6561);
        let mut noise = |lines: usize| -> String {
            (0..lines)
                .map(|_| format!("{}\n", dice.below(300)))
                .collect()
        };
        let kept: String = (0..5000).map(|n| format!("kept {n}\n")).collect();
        let old = format!("{}{kept}{}", noise(30_000), noise(9000));
        let new = format!("{}{kept}{}", noise(12_000), noise(20_000));
        let (_, _, patch) = diff(&old, &new);
        assert!(apply(&old, &patch) == new);
        assert!(!patch.contains("-kept") && !patch.contains("+kept"));
    }

    #[test]
    fn no_text_makes_a_comparison_long() {
        let mut dice = Dice(0x7261_6679);
        let mut noise = |kinds: usize| -> String {
            let line = |_| format!("{}\n", dice.below(kinds));
            (0..100_000).map(line).collect()
        };
        let same = "a\n".repeat(100_000);
        let runs = |every: usize| -> String {
            let line = |n| if n % every == 0 { "b\n" } else { "a\n" };
            (0..100_000).map(line).collect()
        };
        let count =
            |from: usize| -> String { (0..100_000).map(|n| format!("{}\n", n + from)).collect() };
        let back: String = (0..100_000).rev().map(|n| format!("{n}\n")).collect();
        for (name, old, new) in [
            ("equal lines", same.clone(), same[..160_000].to_owned()),
            ("no shared line", count(0), count(100_000)),
            ("reversed", count(0), back),
            ("two kinds", noise(2), noise(2)),
            ("300 kinds", noise(300), noise(300)),
            ("50000 kinds", noise(50_000), noise(50_000)),
            ("long runs", runs(1000), runs(1009)),
            ("short runs", runs(7), runs(11)),
        ] {
            let split = |text: &'static str| text.split_inclusive('\n').collect::<Vec<_>>();
            let (a, b) = (split(old.leak()), split(new.leak()));
            let (rows, steps) = compare(&a, &b);
            eprintln!("{name}: {} rows, {steps} steps", rows.len());
            assert!(steps < 2 * WORK, "{name}");
            let side = |skip: u8| {
                rows.iter()
                    .filter(move |(mark, _)| *mark != skip)
                    .map(|(_, line)| line)
            };
            assert!(side(b'+').eq(&a) && side(b'-').eq(&b), "{name}");
        }
    }

    #[test]
    fn diff_keeps_context_splits_hunks_and_marks_missing_newlines() {
        let old: String = (1..=20).map(|n| format!("{n}\n")).collect();
        let new: String = (1..=20)
            .map(|n| match n {
                2 => "two\n".to_owned(),
                18 => "eighteen\n".to_owned(),
                _ => format!("{n}\n"),
            })
            .collect();
        let (added, removed, patch) = diff(&old, &new);
        assert_eq!((added, removed), (2, 2));
        assert_eq!(
            patch,
            "@@ -1,5 +1,5 @@\n 1\n-2\n+two\n 3\n 4\n 5\n\
             @@ -15,6 +15,6 @@\n 15\n 16\n 17\n-18\n+eighteen\n 19\n 20\n"
        );
        assert_eq!(
            diff("a\nb", "a\nc").2,
            "@@ -1,2 +1,2 @@\n a\n-b\n\\ No newline at end of file\n+c\n\\ No newline at end of file\n"
        );
        assert_eq!(diff("same\n", "same\n"), (0, 0, String::new()));
    }
}
