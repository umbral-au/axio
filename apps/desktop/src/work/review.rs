use super::*;

impl Axio {
    pub fn confirm_stop(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        if self.decision_pending(window) || self.project().chat().agent.target() != Some(id) {
            return;
        }
        let project = self.index;
        let chat = self.project().selected;
        let detail = format!(
            "Project {} · {}. The partial reply will remain here.",
            self.project().root.display(),
            self.project().chat().label()
        );
        let decision = decision::ask_to_stop(
            "Stop this turn?",
            &detail,
            vec![("Stop turn", ())],
            window,
            cx,
        );
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let accepted = decision.await.is_some();
            let _ = this.update_in(cx, move |app, _, cx| {
                app.confirming = false;
                if accepted && (app.index, app.project().selected) == (project, chat) {
                    app.stop_turn(id);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Stops the turn on screen. If that did not work it says so and returns
    /// false.
    pub fn stop_turn(&mut self, id: u64) -> bool {
        let stopped = self.project_mut().chat_mut().stop_turn(id);
        self.heard();
        if let Ok(Some(late)) = stopped {
            self.tell(late);
        }
        matches!(stopped, Ok(None))
    }

    pub fn review_action(
        &mut self,
        id: u64,
        request: u64,
        allow: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.decision_pending(window) {
            return;
        }
        if !allow {
            let agent = &mut self.project_mut().chat_mut().agent;
            if agent.decide(id, request, false) {
                self.heard();
                self.answered((id, request), cx);
            }
            return;
        }
        if !self.has_read(id, request) {
            return;
        }
        let p = self.project();
        let Some((_, review)) = p.chat().agent.pending_review() else {
            return;
        };
        if !review.approvable() {
            return;
        }
        let root = p.root.display();
        let (title, detail, yes) = if let Some(asks) = review
            .other
            .as_ref()
            .filter(|_| review.open && review.twice())
        {
            foreign_again(asks, review, &root.to_string())
        } else if let Some(missing) = review.missing() {
            (
                "Apply a change you can’t see in full?",
                format!(
                    "{missing} Axio applies the whole change, also what you have not seen.\n\n{root}\n\n{}",
                    review.path
                ),
                "Apply all of it",
            )
        } else if review.open && review.shell() {
            // Too long to show whole beside its button, or with letters that can
            // look like others. A command cannot be undone, so ask once more.
            (
                "Run this command once?",
                format!(
                    "Runs with your account permissions, including access beyond this folder. Output can go to the provider.\n\n{root}\n\n{}",
                    review.preview
                ),
                "Run once",
            )
        } else {
            self.approve(id, request, false, cx);
            return;
        };
        self.ask_again(title, &detail, yes, window, cx, move |app, cx| {
            app.approve(id, request, false, cx);
        });
    }

    // A button belongs to one request. A click counts once that request has
    // been on screen in full.
    pub(crate) fn has_read(&self, id: u64, request: u64) -> bool {
        self.asked
            .as_ref()
            .is_some_and(|asked| asked.read(id, request, std::time::Instant::now()))
    }

    /// Whether a press that `began` then was made on a request that could be
    /// answered, and nothing started its time again since.
    pub(crate) fn takes(&self, id: u64, request: u64, began: Option<std::time::Instant>) -> bool {
        let asked = self.asked.as_ref().zip(began);
        asked.is_some_and(|(asked, at)| asked.read(id, request, at))
    }

    /// Moves the keyboard with Tab. While a request waits in the chat, one that
    /// repeats moves nothing. That and the step after it start the time again.
    pub(crate) fn step_with_tab(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let agent = &self.project().chat().agent;
        let waits = agent.pending_review().is_some() || agent.questions().is_some();
        let nothing = waits && question::tab_repeats(cx);
        if let Some(asked) = &mut self.asked
            && (nothing || asked.skipped)
        {
            asked.count_again(nothing, std::time::Instant::now());
            cx.notify();
        }
        if !nothing {
            self.act(Command::Step(forward), window, cx);
        }
    }

    /// Asks whether the command that waits may run, now and whenever the agent
    /// wants the same one in this chat.
    pub fn allow_command(
        &mut self,
        id: u64,
        request: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.decision_pending(window) || !self.has_read(id, request) {
            return;
        }
        let p = self.project();
        let waiting = p.chat().agent.pending_review();
        let Some((_, review)) = waiting.filter(|(_, r)| r.repeats()) else {
            return;
        };
        let root = p.root.display().to_string();
        let detail = match &review.other {
            None => format!("{ALLOWING}\n\n{root}\n\n{}", review.preview),
            Some(asks) => {
                let who = asks.who();
                format!(
                    "It runs now. From then on Axio allows exactly this command without asking when {who} wants it in the same folder, until you close the project. What you allow a helper ends with this turn. The command can do something else once the files it uses have changed.\n\n{}",
                    foreign_detail(asks, review, &root)
                )
            }
        };
        let title = "Allow this command in this chat?";
        self.ask_again(title, &detail, "Allow", window, cx, move |app, cx| {
            app.approve(id, request, true, cx);
        });
    }

    // Asks a second time and does `then` once the user says `yes`.
    fn ask_again(
        &mut self,
        title: &str,
        detail: &str,
        yes: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &App) + 'static,
    ) {
        let decision = decision::ask(title, detail, vec![(yes, ())], window, cx);
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let accepted = decision.await.is_some();
            let _ = this.update(cx, move |app, cx| {
                app.confirming = false;
                if accepted {
                    then(app, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn approve(&mut self, id: u64, request: u64, always: bool, cx: &App) {
        self.capture();
        let agent = &mut self.project_mut().chat_mut().agent;
        let open = agent.pending_review().is_some_and(|(_, r)| r.open);
        agent.show_review(id, request, true);
        if ready_action(self.project(), id, request).is_none() {
            let agent = &mut self.project_mut().chat_mut().agent;
            agent.show_review(id, request, open);
            self.fail("The request changed, or its file has unsaved edits. Nothing was approved.");
            return;
        }
        let agent = &mut self.project_mut().chat_mut().agent;
        let approved = if always {
            agent.allow_command(id, request)
        } else {
            agent.decide(id, request, true)
        };
        if approved {
            self.heard();
            self.answered((id, request), cx);
            self.follow_reply();
            self.project_mut().changes.stale = true;
        } else {
            // One that still waits asks as it did before.
            agent.show_review(id, request, open);
            if !self.say_unheard() {
                self.fail("The request changed. Nothing was approved.");
            }
        }
    }
}

// A run id is unique across all windows and projects, even after a chat is removed.
pub(crate) fn ready_action(p: &Project, id: u64, request: u64) -> Option<&agent::Review> {
    let (run, r) = p.chat().agent.pending_review()?;
    if !r.open || run != id || r.request != request {
        return None;
    }
    if !r.approvable() || meets_edits(&p.root, &p.buffers, r) {
        return None;
    }
    Some(r)
}

// The title, the text and the yes of the second question about another
// agent's action.
pub(crate) fn foreign_again(
    asks: &agent::Asks,
    review: &agent::Review,
    root: &str,
) -> (&'static str, String, &'static str) {
    let detail = foreign_detail(asks, review, root);
    if review.shell() {
        ("Run this command once?", detail, "Run once")
    } else {
        ("Allow this once?", detail, "Allow once")
    }
}

// All that a second question about another agent's action says, with the
// action itself where that fits.
fn foreign_detail(asks: &agent::Asks, review: &agent::Review, root: &str) -> String {
    const FITS: usize = 4096;
    let mut said = vec![format!(
        "{} {}",
        asks.intro(review.question()),
        asks.effect("this folder")
    )];
    said.extend(asks.here().then(|| root.to_owned()));
    said.extend(asks.warning());
    said.extend(asks.reason(usize::MAX));
    said.extend(asks.adds());
    said.push(if review.preview.len() <= FITS {
        review.preview.clone()
    } else {
        "All of it is in the view behind this question.".into()
    });
    said.join("\n\n")
}
