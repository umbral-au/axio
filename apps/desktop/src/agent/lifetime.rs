//! Who follows a turn, when it may continue and when to stop or let go.
use super::*;

/// Why nothing was passed on, for a disk that may be full and for a folder that
/// Axio may not change.
type Reasons = [&'static str; 2];

pub(super) const UNSTOPPED: Reasons = [
    "Axio could not pass on your stop, so this turn is still running. Check that your disk isn’t full, then press Stop again.",
    "Axio could not pass on your stop, so this turn is still running. Check that you may change Axio’s data folder, then press Stop again.",
];
pub(super) const UNSENT: Reasons = [
    "Axio could pass on neither your answer nor a stop, so this turn is still running. Check that your disk isn’t full, then try again.",
    "Axio could pass on neither your answer nor a stop, so this turn is still running. Check that you may change Axio’s data folder, then try again.",
];
const UNCLOSED: Reasons = [
    "Axio could not pass on your stop, so an agent may still be running and Axio stays open. Check that your disk isn’t full, then close Axio again.",
    "Axio could not pass on your stop, so an agent may still be running and Axio stays open. Check that you may change Axio’s data folder, then close Axio again.",
];

/// The end of the line about several turns that go on.
pub const UNHEARD: &str =
    "Check that your disk isn’t full and that you may change Axio’s data folder, then try again.";

pub(super) fn reason(e: &io::Error, reasons: Reasons) -> &'static str {
    use io::ErrorKind::{PermissionDenied, ReadOnlyFilesystem};
    reasons[usize::from(matches!(e.kind(), PermissionDenied | ReadOnlyFilesystem))]
}

/// Whether `problem` says that a turn still runs, maybe after a chat's name.
pub fn unheard(problem: &str) -> bool {
    let all = [UNSTOPPED, UNSENT, UNCLOSED].into_iter().flatten();
    all.chain([UNHEARD]).any(|said| problem.ends_with(said))
}

impl Flight {
    // Whether the record has more that decides which questions the user knows.
    fn behind(&self) -> bool {
        self.error.is_none() && self.read < self.written.max(self.goes_on.unwrap_or_default())
    }
    // Works without asking from the question after `last`, the last one read,
    // once every question that was waiting has been read.
    pub(super) fn go_on(&mut self, last: u64) {
        if self.goes_on.is_some_and(|written| self.read >= written) {
            self.goes_on = None;
            self.kept = Some(last);
        }
    }
    // Also true while nobody can tell, so nothing is deleted then.
    pub(super) fn alive(&mut self) -> bool {
        match &mut self.child {
            Some(child) => matches!(child.try_wait(), Ok(None)),
            None => self.lock.state() != run::State::Ended,
        }
    }
    // Ends an engine that did not stop in time. One that another app started
    // ends by itself soon after it is asked to, if it still is. That nobody
    // can tell does not say so.
    pub(super) fn kill(&mut self) -> io::Result<()> {
        match &mut self.child {
            Some(child) => child.kill(),
            None if self.run.stopping() => Ok(()),
            None => self.run.stop(),
        }
    }
    // Ends an engine that cannot be understood. One that this app did not
    // start may be from another version, and only the user can stop that.
    pub(super) fn give_up(&mut self, error: &'static str, answer: &mut Answer) {
        if self.child.is_some() {
            self.error = Some(error);
            let _ = self.kill();
            // It can read no answer from here on.
            answer.see_last_answer(&self.run);
            answer.unask();
            if self.stopped.is_none() {
                answer.status = error;
            }
        } else {
            self.error = Some(UNREADABLE);
            answer.unask();
            answer.notice.clear();
            answer.status = UNREADABLE;
        }
    }
    // Neither the user's answer nor a stop got to the turn.
    pub(super) fn missed(&mut self, e: &io::Error, reasons: Reasons) -> &'static str {
        let why = reason(e, reasons);
        self.unheard = Some((why, false));
        why
    }
    // Another window can answer too, and then what failed here is over.
    pub(super) fn see_answer(&mut self, answer: &mut Answer) -> bool {
        let seen = answer.see_answer(&self.run);
        if seen {
            self.unheard = None;
        }
        seen
    }
    fn stop(&mut self) -> io::Result<()> {
        match (self.run.stop(), &mut self.child) {
            (Err(_), Some(child)) => child.kill(),
            (told, _) => told,
        }
    }
    /// Stops following the turn and lets it work on.
    fn leave(mut self) {
        self.run.leave();
        self.left = true;
    }
}

impl Drop for Flight {
    fn drop(&mut self) {
        self.over.store(true, Ordering::Release);
        if self.left {
            return;
        }
        if self.alive() {
            let _ = self.stop();
            // Several can have been asked at once, and share that time.
            let deadline = self.stopped.unwrap_or_else(Instant::now) + self.grace;
            while self.alive() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(8));
            }
            if self.alive() {
                let _ = self.kill();
            }
            if let Some(child) = &mut self.child {
                let _ = child.wait();
            }
        }
        if !self.alive() {
            self.run.remove();
        }
    }
}

impl Agent {
    // The child PID can be recycled while a confirmation is on screen.
    pub fn target(&self) -> Option<u64> {
        self.flight
            .as_ref()
            .filter(|f| f.stopped.is_none())
            .map(|f| f.id)
    }

    /// Lets a held turn work without asking from its next question on. One
    /// that is waiting already stays with the user, who may not have read it,
    /// and comes to the front. Fails if nobody can tell what is waiting.
    pub fn go_on(&mut self, id: u64) -> io::Result<bool> {
        if self.held() != Some(id) || self.alone() || self.defied() {
            return Ok(false);
        }
        let flight = self.flight.as_mut().unwrap();
        flight.goes_on = Some(flight.run.recorded()?);
        let mut last = 0;
        if let Some(answer) = self.history.last_mut() {
            last = answer.last_request;
            answer.open_review();
        }
        flight.go_on(last);
        Ok(true)
    }

    /// Reads all that the turn has written by now, but not past `end`. If
    /// that was too short, `keep` fails.
    pub fn catch_up(&mut self, end: Instant) {
        if let Some(f) = &mut self.flight {
            // If nobody can tell, there is always more to read.
            f.written = f.run.recorded().unwrap_or(u64::MAX);
        }
        loop {
            self.pump();
            if !self.flight.as_ref().is_some_and(Flight::behind) || Instant::now() >= end {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Records that the user lets the running turn work on without the app.
    /// Fails until this window has read what was there before it, and what
    /// `catch_up` found, since a question in it may need the user.
    pub fn keep(&self) -> io::Result<()> {
        let (Some(flight), Some(answer)) = (&self.flight, self.history.last()) else {
            return Ok(());
        };
        // An earlier window may have shown a question this one has not read.
        if flight.behind() {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        // Nobody knows what a turn that cannot be read has asked. Without a
        // number every question waits.
        if flight.error.is_some() {
            return Ok(());
        }
        flight
            .run
            .keep(flight.kept.unwrap_or_default().max(answer.last_request))
    }

    /// Takes that back while the app stays open after all.
    pub fn forget_choice(&self) {
        if let Some(flight) = &self.flight {
            let _ = flight.run.forget_choice();
        }
    }

    /// Keeps the folder of a turn that ends while the user is asked about
    /// closing. If Axio stays open after all, they can see how it ended.
    pub fn ask(&mut self, asked: bool) {
        self.asked = asked;
        if !asked {
            self.ended = None;
        }
    }

    /// Leaves a turn that ended while the user was asked for the next launch
    /// to show.
    pub fn leave_ended(&mut self) {
        self.ended.take().into_iter().for_each(Flight::leave);
    }

    /// Stops following the running turn, which works on as `keep` recorded.
    pub fn leave(&mut self) {
        self.flight.take().into_iter().for_each(Flight::leave);
        self.leave_ended();
    }

    /// The running turn, unless it was told to stop. Nobody may be able to tell
    /// whether it still runs.
    pub fn untold(&self) -> Option<u64> {
        self.flight.as_ref().filter(|f| !f.told).map(|f| f.id)
    }

    /// Looks once more whether a turn that was told to stop can still know.
    pub fn check_stop(&mut self) {
        if let (Some(f), Some(answer)) = (&mut self.flight, self.history.last_mut())
            && f.told
            && f.child.is_none()
            && !f.run.stopping()
            && f.lock.state() != run::State::Ended
        {
            f.told = false;
            answer.status = UNCHECKED;
        }
    }

    /// Why the turn goes on, if the last try to reach it failed.
    pub fn unheard(&self) -> Option<&'static str> {
        Some(self.flight.as_ref()?.unheard?.0)
    }

    /// Whether the user has yet to read that. They have after this.
    pub fn unsaid(&mut self) -> bool {
        let unheard = self.flight.as_mut().and_then(|f| f.unheard.as_mut());
        unheard.is_some_and(|(_, said)| !std::mem::replace(said, true))
    }

    /// Stops the turn because Axio closes. Unlike `stop_target` it also fails if
    /// the turn was not told to and nobody can tell whether it still runs.
    pub fn stop_to_close(&mut self) -> io::Result<()> {
        if let Some(f) = &mut self.flight
            && !f.alive()
        {
            // `pump` says how it ended. Nothing goes out after it.
            f.unheard = None;
            self.history.last_mut().unwrap().stopped = true;
            return Ok(());
        }
        let mut told = self.stop();
        let Some(f) = &mut self.flight else {
            return told;
        };
        if told.is_ok() && f.stopped.is_some() && !f.told {
            told = f.stop();
            if told.is_ok() {
                (f.told, f.unheard) = (true, None);
                self.history.last_mut().unwrap().status = "Stopping";
            }
        }
        if let Err(e) = &told {
            f.missed(e, UNCLOSED);
        }
        told
    }

    /// As if this window could not tell any more who holds the lock.
    #[cfg(all(unix, feature = "window-trial"))]
    pub fn lose_lock(&mut self) {
        if let Some(f) = &mut self.flight {
            f.lock = run::Lock::of(f.run.dir(), None);
        }
    }

    /// Notes that closing could not stop the turn. True if that was so before.
    pub fn stays_unclosed(&mut self) -> bool {
        let flight = self.flight.as_mut();
        flight.is_none_or(|f| std::mem::replace(&mut f.unclosed, true))
    }

    /// Asks the running turn to stop and does not wait for it. Its folder
    /// stays for the next launch to read.
    pub fn quit(&mut self) {
        if let Some(flight) = &mut self.flight
            && flight.stopped.is_none()
        {
            let _ = flight.stop();
        }
        self.leave();
    }

    /// Stops the turn, or says that it is over. Fails if it goes on because
    /// nobody could tell it to stop.
    pub fn stop_target(&mut self, id: u64) -> io::Result<bool> {
        if self.target() != Some(id) {
            return Ok(false);
        }
        self.stop()?;
        Ok(self.target() != Some(id))
    }

    pub(super) fn stop(&mut self) -> io::Result<()> {
        if let Some(f) = &mut self.flight
            && f.stopped.is_none()
        {
            let answer = self.history.last_mut().unwrap();
            // Lets the engine end its commands and save the chat first.
            let told = f.stop();
            f.told = told.is_ok();
            if let Err(e) = told {
                match f.lock.state() {
                    // Nobody can tell whether it runs, so let go of it in time.
                    run::State::Unknown => {}
                    run::State::Ended if f.child.is_none() => {
                        answer.stopped = true;
                        return Ok(());
                    }
                    _ => {
                        answer.unstopped = true;
                        f.missed(&e, UNSTOPPED);
                        return Err(e);
                    }
                }
            }
            (f.stopped, f.unheard) = (Some(Instant::now()), None);
            answer.see_refusal(&f.run);
            answer.put_aside();
            answer.notice.clear();
            answer.status = if f.told { "Stopping" } else { UNCHECKED };
            (answer.stopped, answer.unstopped) = (true, false);
            self.take_back();
        }
        Ok(())
    }

    // Looks after a turn that takes longer to stop than it may. If it can no
    // longer be told, it goes on as before. True if that changed anything.
    pub(super) fn insist(&mut self) -> bool {
        let late = |f: &&mut Flight| f.stopped.is_some_and(|at| at.elapsed() >= f.grace);
        let Some(f) = self.flight.as_mut().filter(late) else {
            return false;
        };
        // One that is over takes no stop, and `pump` says how it ended.
        if f.child.is_none() && f.lock.state() == run::State::Ended {
            return false;
        }
        let answer = self.history.last_mut().unwrap();
        let Err(e) = f.kill() else {
            f.unheard = None;
            answer.status = "Stopping";
            return !std::mem::replace(&mut f.told, true);
        };
        if f.child.is_none() {
            match f.lock.state() {
                // It can end in between.
                run::State::Ended => return false,
                // `give_way` lets go of it in time.
                run::State::Unknown => {
                    answer.status = UNCHECKED;
                    return std::mem::take(&mut f.told);
                }
                _ => {}
            }
        }
        (f.stopped, f.told, f.unsure) = (None, false, None);
        (answer.stopped, answer.unstopped) = (false, true);
        answer.take_up();
        answer.status = if answer.waits() {
            "Needs you"
        } else {
            "Thinking"
        };
        f.missed(&e, UNSTOPPED);
        true
    }

    // Lets go of a turn that the user stopped, once nobody could tell for as
    // long as an engine has to stop whether it did. Its folder stays for the
    // next launch.
    pub(super) fn give_way(&mut self) -> bool {
        let Some(f) = self.flight.as_mut().filter(|f| f.stopped.is_some()) else {
            return false;
        };
        if f.child.is_some() || f.lock.state() != run::State::Unknown {
            f.unsure = None;
            return false;
        }
        if f.unsure.get_or_insert_with(Instant::now).elapsed() < f.grace {
            return false;
        }
        let answer = self.history.last_mut().unwrap();
        answer.receipt = None;
        answer.status = UNCHECKED;
        answer.cause = cause(UNCHECKED, None, None).into();
        // An answer this window has not seen may yet let a step run.
        for step in &mut answer.tools {
            step.held = false;
        }
        answer.settle();
        self.flight.take().into_iter().for_each(Flight::leave);
        true
    }
}
