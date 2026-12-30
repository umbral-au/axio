//! One recording from the moment the key goes down until its words are known.
use crate::{
    Failure,
    sound::{Converter, Parts, RATE, silent},
};
use std::{
    any::Any,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU8, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};

/// Longer than anybody holds a key on purpose.
const LIMIT: usize = 5 * 60 * RATE;
/// How long a microphone may take before its first sound.
const START: Duration = Duration::from_secs(5);
/// The model takes about a gigabyte of memory while it is loaded.
const IDLE: Duration = Duration::from_secs(5 * 60);
const TICK: Duration = Duration::from_millis(10);

/// Something that turns 16 kHz sound into words.
pub trait Hear {
    /// `words` are names to expect, with the most important first.
    fn hear(&mut self, samples: &[f32], words: &[String]) -> Result<String, Failure>;
}

/// Where a source of sound sends what it records.
#[derive(Clone)]
pub struct Feed(Sender<Option<Vec<f32>>>);

impl Feed {
    /// Samples between -1 and 1, with the channels in turn.
    pub fn sound(&self, samples: Vec<f32>) {
        let _ = self.0.send(Some(samples));
    }

    /// The source is gone, for example because it was unplugged.
    pub fn end(&self) {
        let _ = self.0.send(None);
    }
}

/// A source that records until this is dropped.
pub struct Opened {
    rate: u32,
    channels: u16,
    _source: Box<dyn Any>,
}

impl Opened {
    pub fn new(rate: u32, channels: u16, source: impl Any) -> Self {
        Self {
            rate,
            channels,
            _source: Box::new(source),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// Waiting for the first sound.
    Opening,
    Recording,
    /// The microphone is off and the words are on their way.
    Finishing,
    Done(Result<Heard, Failure>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    pub text: String,
    pub ended: Ended,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    Released,
    TimeLimit,
    /// The microphone went away. The text is what it heard until then.
    Microphone,
}

/// Loads the engine for the first recording and keeps it for the next ones,
/// until nobody has dictated for a while.
pub struct Recogniser {
    open: Arc<dyn Fn() -> Result<Box<dyn Hear>, Failure> + Send + Sync>,
    jobs: Option<Sender<Job>>,
    idle: Duration,
}

enum Job {
    Load(Sender<Failure>),
    Hear(Vec<f32>, Arc<[String]>, Sender<Result<String, Failure>>),
}

impl Recogniser {
    pub fn new(open: impl Fn() -> Result<Box<dyn Hear>, Failure> + Send + Sync + 'static) -> Self {
        Self {
            open: Arc::new(open),
            jobs: None,
            idle: IDLE,
        }
    }

    /// Turns the microphone on. The engine loads at the same time, so the
    /// first words are not lost.
    pub fn listen(
        &mut self,
        source: impl FnOnce(Feed) -> Result<Opened, Failure> + Send + 'static,
        words: Vec<String>,
    ) -> Dictation {
        let shared = Arc::new(Shared {
            state: Mutex::new(State::Opening),
            wish: AtomicU8::new(HELD),
        });
        let (trouble, loading) = mpsc::channel();
        let jobs = self.engine(trouble);
        let work = shared.clone();
        let started = thread::Builder::new()
            .name("dictation".into())
            .spawn(move || {
                let done = work.record(source, &jobs, &loading, words.into());
                work.set(State::Done(done));
            });
        if started.is_err() {
            shared.set(State::Done(Err(Failure::Engine)));
        }
        Dictation(shared)
    }

    /// Lets go of the model, so that its file can be replaced or removed.
    pub fn unload(&mut self) {
        self.jobs = None;
    }

    fn engine(&mut self, trouble: Sender<Failure>) -> Sender<Job> {
        let mut load = Job::Load(trouble);
        if let Some(jobs) = &self.jobs {
            match jobs.send(load) {
                Ok(()) => return jobs.clone(),
                // Its thread could not start.
                Err(unsent) => load = unsent.0,
            }
        }
        let (jobs, work) = mpsc::channel();
        let _ = jobs.send(load);
        let (open, idle) = (self.open.clone(), self.idle);
        let _ = thread::Builder::new()
            .name("speech-engine".into())
            .spawn(move || serve(&*open, &work, idle));
        self.jobs = Some(jobs.clone());
        jobs
    }
}

fn serve(open: &dyn Fn() -> Result<Box<dyn Hear>, Failure>, work: &Receiver<Job>, idle: Duration) {
    let mut engine = None;
    loop {
        let job = match work.recv_timeout(idle) {
            // The model goes, and the thread stays. If it left too, it could
            // miss a recording that starts at that moment.
            Err(RecvTimeoutError::Timeout) => {
                engine = None;
                work.recv().ok()
            }
            job => job.ok(),
        };
        let Some(job) = job else { return };
        // A failure is tried again next time. The model may be there by then.
        let loaded = match engine.as_mut() {
            Some(ready) => Ok(ready),
            None => open().map(|new| engine.insert(new)),
        };
        match (job, loaded) {
            (Job::Load(_), Ok(_)) => {}
            (Job::Load(trouble), Err(why)) => {
                let _ = trouble.send(why);
            }
            (Job::Hear(samples, words, reply), loaded) => {
                let heard = loaded.and_then(|engine| engine.hear(&samples, &words));
                let _ = reply.send(heard);
            }
        }
    }
}

const HELD: u8 = 0;
const RELEASED: u8 = 1;
const CANCELLED: u8 = 2;

struct Shared {
    state: Mutex<State>,
    wish: AtomicU8,
}

/// A recording. Dropping it turns the microphone off and forgets the words.
pub struct Dictation(Arc<Shared>);

impl Dictation {
    pub fn state(&self) -> State {
        self.0.lock().clone()
    }

    /// Ends the recording. Its words follow in [`State::Done`].
    pub fn release(&self) {
        let wish = &self.0.wish;
        let _ = wish.compare_exchange(HELD, RELEASED, Ordering::AcqRel, Ordering::Acquire);
    }
}

impl Drop for Dictation {
    fn drop(&mut self) {
        self.0.wish.store(CANCELLED, Ordering::Release);
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set(&self, state: State) {
        *self.lock() = state;
    }

    fn wish(&self) -> u8 {
        self.wish.load(Ordering::Acquire)
    }

    fn record(
        &self,
        source: impl FnOnce(Feed) -> Result<Opened, Failure>,
        jobs: &Sender<Job>,
        loading: &Receiver<Failure>,
        words: Arc<[String]>,
    ) -> Result<Heard, Failure> {
        let (feed, sound) = mpsc::channel();
        let opened = source(Feed(feed))?;
        let mut converter =
            Converter::new(opened.rate, opened.channels).ok_or(Failure::NoMicrophone)?;
        let mut parts = Parts::default();
        let mut replies = Vec::new();
        let mut buffer = Vec::new();
        let (mut length, mut nothing) = (0, true);
        let mut take = |samples: &[f32], converter: &mut Converter| {
            buffer.clear();
            converter.push(samples, &mut buffer);
            length += buffer.len();
            nothing &= silent(&buffer);
            if let Some(part) = parts.push(&buffer) {
                replies.push(ask(jobs, part, &words));
            }
            length
        };
        let began = Instant::now();
        let mut recording = false;
        let ended = loop {
            match self.wish() {
                HELD => {}
                RELEASED => break Ended::Released,
                _ => return Err(Failure::TooShort),
            }
            // Say so now, not after everything has been said.
            if let Ok(why) = loading.try_recv() {
                return Err(why);
            }
            match sound.recv_timeout(TICK) {
                Ok(Some(samples)) => {
                    if !recording && !samples.is_empty() {
                        recording = true;
                        self.set(State::Recording);
                    }
                    if take(&samples, &mut converter) >= LIMIT {
                        break Ended::TimeLimit;
                    }
                }
                Ok(None) | Err(RecvTimeoutError::Disconnected) => break Ended::Microphone,
                Err(RecvTimeoutError::Timeout) if !recording && began.elapsed() > START => {
                    return Err(Failure::Silent);
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
        };
        drop(opened);
        self.set(State::Finishing);
        // What was said before the key came up, but not read yet.
        for samples in sound.try_iter().flatten() {
            recording = true;
            take(&samples, &mut converter);
        }
        if !recording {
            return Err(match ended {
                Ended::Microphone => Failure::NoMicrophone,
                _ => Failure::TooShort,
            });
        }
        if nothing {
            return Err(Failure::Silent);
        }
        let mut last = Vec::new();
        converter.finish(&mut last);
        let mut rest = parts.rest();
        rest.append(&mut last);
        replies.push(ask(jobs, rest, &words));

        let mut text = String::new();
        for reply in replies {
            let part = self.answer(&reply)??;
            let part = part.trim();
            if !text.is_empty() && !part.is_empty() {
                text.push(' ');
            }
            text.push_str(part);
        }
        if text.is_empty() {
            return Err(Failure::NoWords);
        }
        Ok(Heard { text, ended })
    }

    fn answer(
        &self,
        reply: &Receiver<Result<String, Failure>>,
    ) -> Result<Result<String, Failure>, Failure> {
        loop {
            match reply.recv_timeout(TICK) {
                Ok(heard) => return Ok(heard),
                Err(RecvTimeoutError::Timeout) if self.wish() != CANCELLED => {}
                Err(_) => return Err(Failure::Engine),
            }
        }
    }
}

fn ask(
    jobs: &Sender<Job>,
    samples: Vec<f32>,
    words: &Arc<[String]>,
) -> Receiver<Result<String, Failure>> {
    let (reply, heard) = mpsc::channel();
    let _ = jobs.send(Job::Hear(samples, words.clone(), reply));
    heard
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    // Answers with the length of what it was given and the names to expect.
    struct Counts;

    impl Hear for Counts {
        fn hear(&mut self, samples: &[f32], words: &[String]) -> Result<String, Failure> {
            let tenths = (samples.len() + RATE / 20) / (RATE / 10);
            Ok(format!(" {tenths} {}", words.join(" ")))
        }
    }

    fn counting() -> Recogniser {
        Recogniser::new(|| Ok(Box::new(Counts)))
    }

    // A source that has already heard `seconds` when it opens.
    fn heard(seconds: usize) -> impl FnOnce(Feed) -> Result<Opened, Failure> + Send {
        move |feed| {
            for _ in 0..seconds * 10 {
                feed.sound(vec![0.1; 4_800]);
            }
            Ok(Opened::new(48_000, 1, feed))
        }
    }

    fn until(held: &Dictation, wanted: impl Fn(&State) -> bool) -> State {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            let state = held.state();
            if wanted(&state) {
                return state;
            }
            assert!(Instant::now() < end, "stuck at {state:?}");
            thread::sleep(Duration::from_millis(1));
        }
    }

    fn done(held: &Dictation) -> Result<Heard, Failure> {
        match until(held, |s| matches!(s, State::Done(_))) {
            State::Done(result) => result,
            _ => unreachable!(),
        }
    }

    fn words(text: &str) -> Result<Heard, Failure> {
        Ok(Heard {
            text: text.into(),
            ended: Ended::Released,
        })
    }

    #[test]
    fn everything_said_until_the_key_comes_up_is_heard_with_the_names_to_expect() {
        let mut recogniser = counting();
        let held = recogniser.listen(heard(2), vec!["Reef".into(), "Tide".into()]);
        until(&held, |s| *s == State::Recording);
        held.release();
        assert_eq!(done(&held), words("20 Reef Tide"));
    }

    #[test]
    fn sound_before_the_engine_is_ready_is_kept() {
        let (ready, wait) = mpsc::channel::<()>();
        let wait = Mutex::new(wait);
        let mut recogniser = Recogniser::new(move || {
            let _ = wait.lock().unwrap().recv();
            Ok(Box::new(Counts))
        });
        let held = recogniser.listen(heard(1), Vec::new());
        until(&held, |s| *s == State::Recording);
        held.release();
        until(&held, |s| *s == State::Finishing);
        ready.send(()).unwrap();
        assert_eq!(done(&held), words("10"));
    }

    #[test]
    fn the_microphone_is_off_before_the_words_arrive() {
        struct On(Arc<AtomicUsize>);
        impl Drop for On {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::SeqCst);
            }
        }
        let on = Arc::new(AtomicUsize::new(0));
        let source = |on: &Arc<AtomicUsize>| {
            let on = on.clone();
            move |feed: Feed| {
                on.fetch_add(1, Ordering::SeqCst);
                feed.sound(vec![0.1; 1_600]);
                Ok(Opened::new(16_000, 1, (feed, On(on))))
            }
        };
        let mut recogniser = counting();
        let held = recogniser.listen(source(&on), Vec::new());
        until(&held, |s| *s == State::Recording);
        assert_eq!(on.load(Ordering::SeqCst), 1);
        held.release();
        until(&held, |s| !matches!(s, State::Recording));
        assert_eq!(on.load(Ordering::SeqCst), 0);
        done(&held).unwrap();
        // Letting go of the whole recording turns it off as well.
        let held = recogniser.listen(source(&on), Vec::new());
        until(&held, |s| *s == State::Recording);
        drop(held);
        let end = Instant::now() + Duration::from_secs(20);
        while on.load(Ordering::SeqCst) != 0 {
            assert!(Instant::now() < end, "the microphone stayed on");
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn letting_go_before_any_sound_says_so() {
        let held = counting().listen(|feed| Ok(Opened::new(48_000, 1, feed)), Vec::new());
        held.release();
        assert_eq!(done(&held), Err(Failure::TooShort));
    }

    #[test]
    fn a_muted_microphone_is_not_mistaken_for_missing_words() {
        let mut recogniser = counting();
        let held = recogniser.listen(
            |feed| {
                feed.sound(vec![0.; 48_000]);
                Ok(Opened::new(48_000, 1, feed))
            },
            Vec::new(),
        );
        until(&held, |s| *s == State::Recording);
        held.release();
        assert_eq!(done(&held), Err(Failure::Silent));

        struct Deaf;
        impl Hear for Deaf {
            fn hear(&mut self, _: &[f32], _: &[String]) -> Result<String, Failure> {
                Ok("  ".into())
            }
        }
        let mut recogniser = Recogniser::new(|| Ok(Box::new(Deaf)));
        let held = recogniser.listen(heard(1), Vec::new());
        until(&held, |s| *s == State::Recording);
        held.release();
        assert_eq!(done(&held), Err(Failure::NoWords));
    }

    #[test]
    fn a_microphone_that_goes_away_leaves_what_it_heard() {
        let source = |sound: bool| {
            move |feed: Feed| {
                if sound {
                    feed.sound(vec![0.1; 48_000]);
                }
                feed.end();
                Ok(Opened::new(48_000, 1, feed))
            }
        };
        let mut recogniser = counting();
        let held = recogniser.listen(source(true), Vec::new());
        assert_eq!(
            done(&held),
            Ok(Heard {
                text: "10".into(),
                ended: Ended::Microphone
            })
        );
        let held = recogniser.listen(source(false), Vec::new());
        assert_eq!(done(&held), Err(Failure::NoMicrophone));
        let held = recogniser.listen(|_| Err(Failure::Denied), Vec::new());
        assert_eq!(done(&held), Err(Failure::Denied));
    }

    #[test]
    fn a_missing_model_is_reported_while_the_key_is_still_down_and_tried_again() {
        let tries = Arc::new(AtomicUsize::new(0));
        let count = tries.clone();
        let mut recogniser = Recogniser::new(move || {
            if count.fetch_add(1, Ordering::SeqCst) == 0 {
                Err(Failure::Model)
            } else {
                Ok(Box::new(Counts))
            }
        });
        let held = recogniser.listen(heard(1), Vec::new());
        assert_eq!(done(&held), Err(Failure::Model));
        let held = recogniser.listen(heard(1), Vec::new());
        until(&held, |s| *s == State::Recording);
        held.release();
        assert_eq!(done(&held), words("10"));
    }

    #[test]
    fn a_long_recording_ends_by_itself_and_arrives_in_order() {
        let held = counting().listen(heard(301), Vec::new());
        let result = done(&held).unwrap();
        assert_eq!(result.ended, Ended::TimeLimit);
        let parts: Vec<usize> = result
            .text
            .split_whitespace()
            .map(|n| n.parse().unwrap())
            .collect();
        assert!(parts.len() > 5, "{parts:?}");
        assert!(parts.iter().sum::<usize>().abs_diff(3_010) <= parts.len());
    }

    // Counts what is loaded now.
    struct Loaded(Arc<AtomicUsize>);

    impl Hear for Loaded {
        fn hear(&mut self, samples: &[f32], words: &[String]) -> Result<String, Failure> {
            Counts.hear(samples, words)
        }
    }

    impl Drop for Loaded {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::SeqCst);
        }
    }

    fn once(recogniser: &mut Recogniser) -> Result<Heard, Failure> {
        let held = recogniser.listen(heard(1), Vec::new());
        until(&held, |s| *s != State::Opening);
        held.release();
        done(&held)
    }

    #[test]
    fn the_engine_stays_for_the_next_recording_and_leaves_when_idle() {
        let loads = Arc::new(AtomicUsize::new(0));
        let loaded = Arc::new(AtomicUsize::new(0));
        let (count, now) = (loads.clone(), loaded.clone());
        let mut recogniser = Recogniser::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
            now.fetch_add(1, Ordering::SeqCst);
            Ok(Box::new(Loaded(now.clone())))
        });
        let gone = || {
            let end = Instant::now() + Duration::from_secs(20);
            while loaded.load(Ordering::SeqCst) > 0 {
                assert!(Instant::now() < end, "the engine stayed");
                thread::sleep(Duration::from_millis(1));
            }
        };
        once(&mut recogniser).unwrap();
        once(&mut recogniser).unwrap();
        assert_eq!(loads.load(Ordering::SeqCst), 1);
        assert_eq!(loaded.load(Ordering::SeqCst), 1);
        recogniser.unload();
        gone();
        recogniser.idle = Duration::from_millis(20);
        once(&mut recogniser).unwrap();
        gone();
        let before = loads.load(Ordering::SeqCst);
        once(&mut recogniser).unwrap();
        assert!(loads.load(Ordering::SeqCst) > before);
    }

    #[test]
    fn a_recording_never_fails_because_the_engine_is_just_leaving() {
        let mut recogniser = counting();
        recogniser.idle = Duration::ZERO;
        for _ in 0..50 {
            once(&mut recogniser).unwrap();
        }
    }
}
