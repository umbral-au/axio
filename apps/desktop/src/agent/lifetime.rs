//! Who follows a turn, when it may continue and when to stop or let go.
use super::*;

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
    // ends by itself soon after it is asked to.
    pub(super) fn kill(&mut self) {
        match &mut self.child {
            Some(child) => {
                let _ = child.kill();
            }
            None => {
                let _ = self.run.stop();
            }
        }
    }
    // Ends an engine that cannot be understood. One that this app did not
    // start may be from another version, and only the user can stop that.
    pub(super) fn give_up(&mut self, error: &'static str, answer: &mut Answer) {
        if self.child.is_some() {
            self.error = Some(error);
            self.kill();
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
    fn stop(&mut self) {
        if self.run.stop().is_err() {
            self.kill();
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
            self.stop();
            // Several can have been asked at once, and share that time.
            let deadline = self.stopped.unwrap_or_else(Instant::now) + self.grace;
            while self.alive() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(8));
            }
            if self.alive() {
                self.kill();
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
        if self.held() != Some(id) || self.alone() {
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

    /// Asks the running turn to stop and does not wait for it. Its folder
    /// stays for the next launch to read.
    pub fn quit(&mut self) {
        if let Some(flight) = &mut self.flight
            && flight.stopped.is_none()
        {
            flight.stop();
        }
        self.leave();
    }

    pub fn stop_target(&mut self, id: u64) -> bool {
        if self.target() != Some(id) {
            return false;
        }
        self.stop();
        true
    }

    pub(super) fn stop(&mut self) {
        if let Some(f) = &mut self.flight
            && f.stopped.is_none()
        {
            // Lets the engine end its commands and save the chat first.
            f.stop();
            f.stopped = Some(Instant::now());
            let answer = self.history.last_mut().unwrap();
            answer.see_refusal(&f.run);
            answer.put_aside();
            answer.notice.clear();
            answer.status = "Stopping";
            answer.stopped = true;
            self.take_back();
        }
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
