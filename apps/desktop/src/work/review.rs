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
        let decision = ask::choose(
            PromptLevel::Warning,
            "Stop this turn?",
            &detail,
            vec![(None, "Cancel"), (Some(()), "Stop turn")],
            window,
            cx,
        );
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let accepted = decision.await.is_some();
            let _ = this.update_in(cx, move |app, _, cx| {
                app.confirming = false;
                if accepted
                    && (app.index, app.project().selected) == (project, chat)
                    && let Some(late) = app.project_mut().chat_mut().stop_turn(id)
                {
                    app.tell(late);
                }
                cx.notify();
            });
        })
        .detach();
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
            self.project_mut()
                .chat_mut()
                .agent
                .decide(id, request, false);
            return;
        }
        if !self.has_read(id, request) {
            return;
        }
        let p = self.project();
        let Some((_, review)) = p.chat().agent.pending_review() else {
            return;
        };
        let root = p.root.display();
        let (title, detail, yes) = if let Some(missing) = review.missing() {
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
            self.approve(id, request, false);
            return;
        };
        self.ask_again(title, &detail, yes, window, cx, move |app| {
            app.approve(id, request, false);
        });
    }

    // A button belongs to one request. A click counts once that request has
    // been on screen in full.
    fn has_read(&self, id: u64, request: u64) -> bool {
        self.asked
            .as_ref()
            .is_some_and(|asked| asked.read(id, request, std::time::Instant::now()))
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
        let Some((_, review)) = p.chat().agent.pending_review().filter(|(_, r)| r.shell()) else {
            return;
        };
        let detail = format!("{ALLOWING}\n\n{}\n\n{}", p.root.display(), review.preview);
        let title = "Allow this command in this chat?";
        self.ask_again(title, &detail, "Allow", window, cx, move |app| {
            app.approve(id, request, true);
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
        then: impl FnOnce(&mut Self) + 'static,
    ) {
        let decision = decision::ask(title, detail, vec![(yes, ())], window, cx);
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let accepted = decision.await.is_some();
            let _ = this.update(cx, move |app, cx| {
                app.confirming = false;
                if accepted {
                    then(app);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn approve(&mut self, id: u64, request: u64, always: bool) {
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
            self.follow_reply();
            self.project_mut().changes.stale = true;
        } else {
            self.fail("The request changed. Nothing was approved.");
        }
    }
}

// A run id is unique across all windows and projects, even after a chat is removed.
pub(crate) fn ready_action(p: &Project, id: u64, request: u64) -> Option<&agent::Review> {
    let (run, r) = p.chat().agent.pending_review()?;
    if !r.open || run != id || r.request != request {
        return None;
    }
    if !r.shell() && p.has_pending_edit(&p.root.join(&r.path)) {
        return None;
    }
    Some(r)
}
