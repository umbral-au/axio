//! What the chat allows, what still needs an answer and who answered first.
use super::*;

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Mode::ReadOnly => "Read only",
            Mode::Review => "Review actions",
            Mode::Alone => "Work without asking",
        }
    }
}

/// Whether a decline can carry `note`: one visible line of at most 1024 bytes,
/// with no space around it, that does not look like it holds a credential.
pub fn valid_decline_note(note: &str) -> bool {
    review_text::note(note)
        && !crate::drafts::sensitive("prompt", note)
        && !note
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_')
            .any(redact::token::secret)
}

impl Answer {
    // Closes the open question, once it has an answer.
    fn answered(&mut self, allow: bool) {
        let Some(review) = self.review.take() else {
            return;
        };
        // Its record does not say who declined a step.
        self.refused |= !allow && self.other.is_some();
        if allow && let Some(asks) = &review.other {
            let agreed = [Some(asks.what), review.command().map(|it| it.mark())];
            self.other_mut().agreed = agreed.into_iter().flatten().collect();
        }
        if !allow && review.tried() {
            self.other_mut().late_no = true;
        }
        if allow && let Some(call) = review.action() {
            if let Some(step) = self.tools.iter_mut().rev().find(|s| s.call_id == call) {
                step.held = false;
            }
            self.approved.insert(call);
        }
        self.status = if allow { "Running action" } else { "Declined" };
    }

    pub(super) fn waits(&self) -> bool {
        self.review.is_some() || self.questions.is_some()
    }

    // Nobody can answer any more.
    pub(super) fn unask(&mut self) {
        self.review = None;
        self.questions = None;
    }

    // The same while the turn stops. The engine may still get an answer that
    // came from another window.
    pub(super) fn put_aside(&mut self) {
        self.aside = (self.review.take(), self.questions.take());
    }

    pub(super) fn take_up(&mut self) {
        let (review, questions) = std::mem::take(&mut self.aside);
        // The engine asks one thing at a time, so it is done with the older one.
        if !self.waits() {
            (self.review, self.questions) = (review, questions);
        }
    }

    // The engine says what came of `call`, so an answer to it says no more.
    pub(super) fn reported(&mut self, call: &str) {
        self.approved.remove(call);
        let of_it = |review: &mut Review| review.action().as_deref() == Some(call);
        self.aside.0.take_if(of_it);
    }

    pub(super) fn open_review(&mut self) {
        if let Some(review) = &mut self.review {
            review.open = true;
        }
    }

    // Another window can answer first, and a turn picked up again may have
    // been answered long ago.
    pub(super) fn see_answer(&mut self, run: &run::Run) -> bool {
        if let Some(asked) = &self.questions {
            let reply = run.reply(asked.request, self.longest()).ok().flatten();
            let kept = reply.is_some_and(|it| self.keep_reply(&it, !run.may_be_stopping()));
            self.see_stop(run);
            return kept;
        }
        let request = self.review.as_ref().map(|review| review.request);
        let Some(Ok(Some(allow))) = request.map(|n| run.answered(n, self.longest())) else {
            return false;
        };
        self.given(allow, !run.may_be_stopping());
        self.see_stop(run);
        true
    }

    // An answer that may have come after a stop does not say that there is one.
    pub(super) fn see_stop(&mut self, run: &run::Run) {
        if self.status == "Stopping" && !run.stopping() {
            self.status = UNCHECKED;
        }
    }

    // The same once the engine is gone. An answer that this window cannot read
    // may have been a yes that the engine could read.
    pub(super) fn see_last_answer(&mut self, run: &run::Run) {
        self.take_up();
        let request = self.review.as_ref().map(|review| review.request);
        let longest = self.longest();
        if !self.see_answer(run) && request.is_some_and(|n| run.answered(n, longest).is_err()) {
            self.unsettled();
        }
        if self.ended.is_none() {
            self.settle_reply(Delivery::Unknown);
        }
    }

    // Another window's no still ends a chat permission. A yes cannot count
    // here, even if this window could not write the stop file.
    pub(super) fn see_refusal(&mut self, run: &run::Run) {
        if let Some(review) = &self.review
            && review.other.is_some()
            && let Ok(Some(false)) = run.answered(review.request, self.longest())
        {
            self.given(false, false);
        }
    }

    // How long an answer can be for the process of this turn.
    fn longest(&self) -> usize {
        if self.other.is_some() {
            answer::AGENT_LIMIT
        } else {
            answer::NATIVE_LIMIT
        }
    }

    // The answer is in its place, and `counts` unless a stop may have come
    // first.
    pub(super) fn given(&mut self, allow: bool, counts: bool) {
        if !allow && self.other.is_some() {
            let command = self.review.as_ref().and_then(Review::refused);
            self.other_mut().refused.extend(command);
        }
        if counts {
            self.answered(allow);
        } else if allow {
            // Nothing says that the action runs.
            self.unsettled();
        } else {
            // A no counts whenever it came.
            self.answered(false);
            self.status = "Stopping";
        }
    }

    // Closes the open question, whose action may run or not.
    fn unsettled(&mut self) {
        let review = self.review.take();
        self.approved.extend(review.and_then(|it| it.action()));
        self.status = "Stopping";
    }
}

impl Agent {
    pub fn reviewing(&self) -> bool {
        self.flight
            .as_ref()
            .is_some_and(|f| f.mode != Mode::ReadOnly)
    }

    // Only Axio’s own read-only turns can share a folder.
    pub fn needs_folder(&self) -> bool {
        self.reviewing() || self.running() && self.choice.agent.is_some()
    }

    /// What a turn may do without asking again, for the same provider only.
    pub fn agreed(&self, provider: &str) -> Option<Mode> {
        self.access
            .filter(|_| self.consent.as_deref() == Some(provider))
    }

    /// Whether Axio approves the running turn's actions as they arrive.
    pub fn alone(&self) -> bool {
        let chosen = |f: &Flight| f.kept.is_some() || f.goes_on.is_some();
        let flight = self.flight.as_ref().filter(|f| f.mode == Mode::Alone);
        !self.defied() && flight.is_some_and(chosen)
    }

    /// Whether the user tried to stop the latest turn and it went on. From then
    /// on nobody else answers for them.
    pub fn defied(&self) -> bool {
        self.history.last().is_some_and(|answer| answer.unstopped)
    }

    // Whether only the user may answer `request`.
    fn waits(&self, request: u64) -> bool {
        let kept = self.flight.as_ref().and_then(|f| f.kept);
        kept.is_none_or(|seen| request <= seen)
    }

    /// The running turn, if it works without asking and yet waits for the
    /// user. Either Axio closed without asking them about it, or its question
    /// was already waiting when they let it work on.
    pub fn held(&self) -> Option<u64> {
        // Nobody could tell what one that cannot be read does next.
        let mode = self.flight.as_ref().filter(|f| f.error.is_none())?.mode;
        let asked = self.pending_review().map(|(_, review)| review.request);
        let waits = !self.alone() || asked.is_some_and(|n| self.waits(n));
        self.target().filter(|_| mode == Mode::Alone && waits)
    }

    /// What the running turn does about its next action, in a few words.
    pub fn stance(&self) -> &'static str {
        if self.target().is_none() && self.untold().is_some() {
            "may still be working"
        } else if self.asks().is_some() {
            "waiting for your answer"
        } else if self.held().is_some() {
            "waits before its next change"
        } else if self.alone() {
            "works without asking"
        } else if self.choice.agent.is_some() {
            if self.reviewing() {
                "asks before some actions"
            } else {
                "keeps to Read only itself"
            }
        } else if self.reviewing() {
            "asks before each action"
        } else {
            "reads only"
        }
    }

    /// Records what the user lets this chat's turns do. Commands they allowed
    /// before belong to the earlier choice. True if that switched web search
    /// off: a page could try to make the model act, and nobody would be asked.
    #[must_use]
    pub fn agree(&mut self, mode: Mode) -> bool {
        self.configured = true;
        if self.choice.agent.is_some() && self.access != Some(mode) {
            self.consent = None;
        }
        self.access = Some(mode);
        self.allowed.clear();
        mode == Mode::Alone && std::mem::take(&mut self.web)
    }

    /// What the next turn may do, to tell whether it changed.
    pub fn rights(&self) -> Rights {
        Rights {
            access: self.access,
            consent: self.consent.clone(),
            web: self.web,
            allowed: self.allowed.clone(),
        }
    }

    /// Whether the running turn may search the web, or else the next one.
    pub fn web_search(&self) -> bool {
        self.flight.as_ref().map_or(self.web, |f| f.web)
    }

    /// Whether the user can switch it on or off. A chat whose model has no
    /// such search only gets to switch it off.
    pub fn offers_web_search(&self) -> bool {
        let model = self.choice.model.as_deref();
        self.access != Some(Mode::Alone)
            && self.choice.agent.is_none()
            && !self.running()
            && (self.web || model.is_none_or(crate::choice::searches))
    }

    pub fn set_web_search(&mut self, on: bool) {
        self.web = on && self.access != Some(Mode::Alone);
        self.configured |= self.web;
    }

    /// Records a model or reasoning choice. Search ends when another
    /// agent takes over or the new model pays for it in another way.
    #[must_use]
    pub fn chose_model(&mut self, before: &crate::choice::Choice) -> bool {
        self.configured = true;
        let plan = before.on_plan();
        let moved = self.choice.agent.is_some() || plan.is_some() && plan != self.choice.on_plan();
        moved && std::mem::take(&mut self.web)
    }

    /// How many commands run in this chat without a question, in words.
    pub fn allowed(&self) -> Option<String> {
        match self.allowed.len() {
            0 => None,
            1 => Some("1 command allowed".into()),
            n => Some(format!("{n} commands allowed")),
        }
    }

    /// Asks about every command again.
    pub fn forget_allowed(&mut self) {
        self.allowed.clear();
    }

    /// Takes back all the user agreed to in this chat.
    pub fn forget_rights(&mut self) {
        self.access = None;
        self.consent = None;
        self.web = false;
        self.allowed.clear();
    }

    /// The agent of a new chat that starts from this one. What the user agreed
    /// to holds for one folder, so in another one only the model goes along.
    pub fn next(&self, same_folder: bool) -> Self {
        Self {
            choice: self.choice.clone(),
            access: self.access.filter(|_| same_folder),
            consent: self
                .consent
                .clone()
                .filter(|_| same_folder && self.choice.agent.is_none()),
            ..Self::default()
        }
    }

    /// Approves the waiting command like `decide`, and the same command in
    /// this chat from now on.
    pub fn allow_command(&mut self, id: u64, request: u64) -> bool {
        let Some(command) = self.pending_review().and_then(|(_, it)| it.allowed()) else {
            return false;
        };
        let approved = self.decide(id, request, true);
        if approved {
            self.allowed.push(command);
        }
        approved
    }

    /// Approves the waiting action if the user needs no question about it. The
    /// turn works alone, or they allowed this command in this chat and the
    /// turn cannot search the web. A question
    /// they were told would wait stays with them, and so does a change to a
    /// file with unsaved edits, which they can lose. A second try always asks
    /// them, since some of it may have happened already.
    pub fn approve_unasked(&mut self, unsaved: impl Fn(&Review) -> bool) -> bool {
        let Some((run, review)) = self.pending_review() else {
            return false;
        };
        let request = review.request;
        if review.tried() {
            return false;
        }
        let alone = self.alone();
        let agreed = if alone {
            !self.waits(request) && !review.again() && !(review.changes() && unsaved(review))
        } else {
            // A web page can try to make the model run one of them.
            !self.defied()
                && !review.doubted()
                && !self.web_search()
                && self.held().is_none()
                && !self.allowed.is_empty()
                && review
                    .allowed()
                    .is_some_and(|it| self.allowed.contains(&it))
        };
        if !agreed {
            return false;
        }
        let (call, open) = (review.call.clone(), review.open);
        self.show_review(run, request, true);
        let approved = self.answer(run, request, true, None);
        if !approved {
            self.show_review(run, request, open);
        }
        if approved && !alone {
            let steps = self
                .history
                .last_mut()
                .into_iter()
                .flat_map(|a| &mut a.tools);
            for step in steps.filter(|s| call.as_ref() == Some(&s.call_id)) {
                step.unasked = true;
            }
        }
        approved
    }

    pub fn pending_review(&self) -> Option<(u64, &Review)> {
        let id = self.target().filter(|_| self.reviewing())?;
        Some((id, self.history.last()?.review.as_ref()?))
    }

    /// The turn and the number of what waits for the user.
    pub fn asks(&self) -> Option<(u64, u64)> {
        self.pending_review()
            .map(|(run, review)| (run, review.request))
            .or_else(|| self.questions().map(|(run, it)| (run, it.request)))
    }

    pub fn show_review(&mut self, id: u64, request: u64, open: bool) {
        if self
            .pending_review()
            .is_some_and(|(run, r)| run == id && r.request == request)
        {
            self.history
                .last_mut()
                .unwrap()
                .review
                .as_mut()
                .unwrap()
                .open = open;
        }
    }

    pub fn decide(&mut self, id: u64, request: u64, allow: bool) -> bool {
        let shown = |(_, review): (u64, &Review)| review.approvable();
        (!allow || self.pending_review().is_some_and(shown))
            && self.answer(id, request, allow, None)
    }

    /// Declines like `decide` and tells the model `note`. A note that is not
    /// valid sends nothing and leaves the review waiting.
    pub fn decline_with_note(&mut self, id: u64, request: u64, note: &str) -> bool {
        valid_decline_note(note) && self.answer(id, request, false, Some(note))
    }

    fn answer(&mut self, id: u64, request: u64, allow: bool, note: Option<&str>) -> bool {
        if !self
            .pending_review()
            .is_some_and(|(run, r)| run == id && r.request == request && (!allow || r.open))
        {
            return false;
        }
        let (Some(flight), Some(answer)) = (&mut self.flight, self.history.last_mut()) else {
            return false;
        };
        let mut reply = serde_json::json!({"request":request,"allow":allow});
        if let Some(note) = note {
            reply["note"] = note.into();
        }
        match flight.run.answer(request, &reply) {
            Ok(counts) => {
                flight.unheard = None;
                answer.given(allow, counts);
                answer.see_stop(&flight.run);
                self.take_back();
                counts
            }
            // The first answer counts, and this one came second.
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                flight.see_answer(answer);
                self.take_back();
                false
            }
            Err(_) => {
                // If neither got through, the question still waits.
                if let (Err(e), Some(flight)) = (self.stop(), &mut self.flight) {
                    flight.missed(&e, lifetime::UNSENT);
                }
                false
            }
        }
    }

    // A no to a command ends that it is allowed in this chat.
    pub(super) fn take_back(&mut self) {
        let other = self.history.last_mut().and_then(|it| it.other.as_mut());
        for command in other.map_or_else(Vec::new, |it| std::mem::take(&mut it.refused)) {
            self.allowed.retain(|it| !command.ends(it));
        }
    }
}
