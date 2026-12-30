//! When to read GitHub again. One window has one pace for all of its branches,
//! and the clock is always handed in.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The least time between two reads that nobody asked for.
pub const STEP: Duration = Duration::from_secs(60);
const QUIET: Duration = Duration::from_secs(15 * 60);
const FAILED: Duration = Duration::from_secs(30 * 60);
const LIMITED: Duration = Duration::from_secs(15 * 60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Read {
    Changed,
    Same,
    Failed,
    /// GitHub asked for fewer requests. That counts for every branch.
    Limited,
}

struct Turn {
    due: Instant,
    wait: Duration,
    told: bool,
}

#[derive(Default)]
pub struct Pace {
    turns: BTreeMap<PathBuf, Turn>,
    asked: Option<PathBuf>,
    reading: bool,
    last: Option<Instant>,
    pause: Option<Instant>,
}

impl Pace {
    /// Reads this folder from now on.
    pub fn follow(&mut self, folder: &Path, now: Instant) {
        self.turns.entry(folder.to_owned()).or_insert(Turn {
            due: now + STEP,
            wait: STEP,
            told: false,
        });
    }

    pub fn follows(&self, folder: &Path) -> bool {
        self.turns.contains_key(folder)
    }

    pub fn idle(&self) -> bool {
        self.turns.is_empty()
    }

    pub fn keep(&mut self, open: impl Fn(&Path) -> bool) {
        self.turns.retain(|folder, _| open(folder));
        self.asked.take_if(|folder| !open(folder));
    }

    /// One read as soon as possible, after something the person did.
    pub fn ask(&mut self, folder: &Path) {
        if self.follows(folder) {
            self.asked = Some(folder.to_owned());
        }
    }

    /// The branch has moved, so its turn comes at the next step.
    pub fn hurry(&mut self, folder: &Path, now: Instant) {
        if let Some(turn) = self.turns.get_mut(folder) {
            turn.wait = STEP;
            turn.due = turn.due.min(now);
        }
    }

    /// How long GitHub still wants to be left alone.
    pub fn paused(&self, now: Instant) -> Option<Duration> {
        self.pause?
            .checked_duration_since(now)
            .filter(|d| !d.is_zero())
    }

    /// The folder to read now. The caller says when that is `over`.
    pub fn next(&mut self, now: Instant, front: bool) -> Option<PathBuf> {
        if self.reading || !front || self.paused(now).is_some() {
            return None;
        }
        let folder = match self.asked.take() {
            Some(folder) => folder,
            None => {
                if self.last.is_some_and(|last| now < last + STEP) {
                    return None;
                }
                let due = self.turns.iter().filter(|(_, turn)| turn.due <= now);
                due.min_by_key(|(_, turn)| turn.due)?.0.clone()
            }
        };
        self.reading = true;
        Some(folder)
    }

    /// The read that `next` gave out has ended. Nothing else may say so, or a
    /// second one could start beside it.
    pub fn over(&mut self) {
        self.reading = false;
    }

    /// Records a read, also one that a person's own action made. Returns
    /// whether a failure is news.
    pub fn done(&mut self, folder: &Path, now: Instant, read: Read) -> bool {
        self.last = Some(now);
        if read == Read::Limited {
            self.pause = Some(now + LIMITED);
        }
        let Some(turn) = self.turns.get_mut(folder) else {
            return false;
        };
        turn.wait = match read {
            Read::Changed => STEP,
            Read::Same => (turn.wait * 2).min(QUIET),
            Read::Failed => (turn.wait * 2).min(FAILED),
            Read::Limited => (turn.wait * 2).clamp(LIMITED, FAILED),
        };
        turn.due = now + turn.wait;
        let failed = matches!(read, Read::Failed | Read::Limited);
        let told = std::mem::replace(&mut turn.told, failed);
        failed && !told
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    // Follows the folders and lists the seconds at which each was read.
    fn reads(
        pace: &mut Pace,
        start: Instant,
        seconds: std::ops::Range<u32>,
        answer: impl Fn(u32) -> Read,
    ) -> Vec<(u32, PathBuf)> {
        let mut found = Vec::new();
        for second in seconds {
            let now = start + SECOND * second;
            if let Some(folder) = pace.next(now, true) {
                pace.over();
                pace.done(&folder, now, answer(second));
                found.push((second, folder));
            }
        }
        found
    }
    fn times(found: &[(u32, PathBuf)]) -> Vec<u32> {
        found.iter().map(|(second, _)| *second).collect()
    }

    #[test]
    fn nothing_is_read_before_the_person_asks_for_it() {
        let (mut pace, now) = (Pace::default(), Instant::now());
        pace.ask(Path::new("tide"));
        assert!(pace.idle());
        assert_eq!(reads(&mut pace, now, 0..4000, |_| Read::Changed), []);
    }

    #[test]
    fn a_minute_lies_between_reads_whatever_the_number_of_branches() {
        let (mut pace, now) = (Pace::default(), Instant::now());
        for folder in ["ebb", "reef", "tide"] {
            pace.follow(Path::new(folder), now);
        }
        let found = reads(&mut pace, now, 0..400, |_| Read::Changed);
        assert_eq!(times(&found), [60, 120, 180, 240, 300, 360]);
        for turn in found.chunks(3) {
            let mut folders: Vec<_> = turn.iter().map(|(_, folder)| folder).collect();
            folders.sort();
            assert_eq!(
                folders,
                [Path::new("ebb"), Path::new("reef"), Path::new("tide")]
            );
        }
    }

    #[test]
    fn a_state_that_stays_the_same_is_read_less_often() {
        let (mut pace, now) = (Pace::default(), Instant::now());
        pace.follow(Path::new("tide"), now);
        let found = reads(&mut pace, now, 0..4000, |_| Read::Same);
        assert_eq!(times(&found), [60, 180, 420, 900, 1800, 2700, 3600]);
        // A commit brings the next read forward, but not before its minute.
        pace.hurry(Path::new("tide"), now + SECOND * 3610);
        let found = reads(&mut pace, now, 3610..3800, |_| Read::Changed);
        assert_eq!(times(&found), [3660, 3720, 3780]);
    }

    #[test]
    fn nothing_is_read_behind_another_window_or_beside_another_read() {
        let (mut pace, now) = (Pace::default(), Instant::now());
        let tide = Path::new("tide");
        pace.follow(tide, now);
        assert_eq!(pace.next(now + STEP * 5, false), None);
        assert_eq!(pace.next(now + STEP * 5, true).as_deref(), Some(tide));
        assert_eq!(pace.next(now + STEP * 9, true), None);
        pace.ask(tide);
        assert_eq!(pace.next(now + STEP * 9, true), None);
        // A person’s own action has ended meanwhile, but not this read.
        pace.done(tide, now + STEP * 9, Read::Changed);
        assert_eq!(pace.next(now + STEP * 9, true), None);
        pace.over();
        assert_eq!(pace.next(now + STEP * 9, true).as_deref(), Some(tide));
    }

    #[test]
    fn the_persons_own_action_brings_one_read_at_once() {
        let (mut pace, now) = (Pace::default(), Instant::now());
        let tide = Path::new("tide");
        pace.follow(tide, now);
        pace.ask(tide);
        pace.ask(tide);
        let found = reads(&mut pace, now, 5..130, |_| Read::Changed);
        assert_eq!(times(&found), [5, 65, 125]);
    }

    #[test]
    fn a_failure_slows_the_reads_and_is_told_once() {
        let (mut pace, now) = (Pace::default(), Instant::now());
        let tide = Path::new("tide");
        pace.follow(tide, now);
        let at = |second: u32| now + SECOND * second;
        assert!(pace.done(tide, at(60), Read::Failed));
        assert!(!pace.done(tide, at(180), Read::Failed));
        let found = reads(&mut pace, now, 180..8000, |_| Read::Failed);
        assert_eq!(times(&found), [420, 900, 1860, 3660, 5460, 7260]);
        assert!(!pace.done(tide, at(8000), Read::Changed));
        assert!(
            pace.done(tide, at(8060), Read::Failed),
            "a new failure is news"
        );
    }

    #[test]
    fn a_rate_limit_holds_every_branch_and_every_click() {
        let (mut pace, now) = (Pace::default(), Instant::now());
        let (ebb, tide) = (Path::new("ebb"), Path::new("tide"));
        pace.follow(ebb, now);
        pace.follow(tide, now);
        assert!(pace.done(tide, now, Read::Limited));
        pace.ask(tide);
        assert_eq!(pace.paused(now + STEP), Some(STEP * 14));
        let found = reads(&mut pace, now, 0..970, |_| Read::Changed);
        assert_eq!(times(&found), [900, 960]);
        assert_eq!((found[0].1.as_path(), found[1].1.as_path()), (tide, ebb));
    }

    #[test]
    fn a_closed_project_is_not_read_again() {
        let (mut pace, now) = (Pace::default(), Instant::now());
        let tide = Path::new("tide");
        pace.follow(tide, now);
        pace.ask(tide);
        pace.keep(|folder| folder != tide);
        assert!(pace.idle());
        assert_eq!(reads(&mut pace, now, 0..200, |_| Read::Same), []);
    }
}
