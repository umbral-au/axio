use super::{Action, Review, Target};
use crate::{Axio, decision};
use gpui::{Context, Window};
use std::sync::Arc;

impl Target {
    fn current(&self, app: &Axio) -> bool {
        let p = app.project();
        app.index != 0
            && self.root == p.root
            && !p.chat().archived
            && p.chat().agent.session.as_ref() == Some(&self.session)
            && p.chat().agent.turn_files().as_ref() == Some(self)
    }

    fn ready(&self, app: &Axio, review: &Arc<Review>) -> bool {
        if !self.current(app)
            || app.creating_worktree
            || !review.can_undo()
            || !app
                .project()
                .chat()
                .agent
                .turn_review
                .as_ref()
                .is_some_and(|r| Arc::ptr_eq(r, review))
        {
            return false;
        }
        app.projects
            .iter()
            .filter(|p| self.overlaps(&p.root))
            .all(|p| {
                !p.changes.git_writing
                    && !p.work.running()
                    && !review
                        .files
                        .iter()
                        .any(|f| p.has_pending_edit(&self.root.join(&f.path)))
            })
    }
}

impl Axio {
    /// Says so if files are being restored. Every command waits for that.
    pub fn restores(&mut self, cx: &mut Context<Self>) -> bool {
        if self.restoring_files {
            self.tell("Wait for the file restore to finish.");
            cx.notify();
        }
        self.restoring_files
    }

    pub fn turn_files(&mut self, action: Action, run: u64, w: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.project().chat().agent.turn_files() else {
            return;
        };
        if target.run != run || !target.current(self) || self.decision_pending(w) {
            return;
        }
        match action {
            Action::Hide => self.project_mut().chat_mut().agent.turn_review = None,
            Action::Review => {
                self.show_draft(w, cx);
                self.project_mut().chat_mut().agent.turn_review = None;
                let token = Arc::new(());
                let checking = Arc::downgrade(&token);
                self.git_check = Some(token);
                self.tell("Checking this turn’s file edits…");
                let selection = self.transcript.selection_stamp();
                let read = cx.background_executor().spawn(async move {
                    let result = target.read();
                    (target, result)
                });
                cx.spawn_in(w, async move |this, cx| {
                    let (target, result) = read.await;
                    let _ = this.update_in(cx, move |app, w, cx| {
                        if checking.upgrade().is_none() {
                            return;
                        }
                        app.git_check = None;
                        if !target.current(app) || app.decision_pending(w) {
                            return;
                        }
                        if let Some(review) = result {
                            app.project_mut().chat_mut().agent.turn_review = Some(Arc::new(review));
                            app.tell(
                                "Showing this turn’s file edits. Command effects are separate.",
                            );
                            let reading = app.transcript.chosen_since(selection);
                            app.sync_transcript();
                            if !reading {
                                app.transcript.latest();
                            }
                        } else {
                            app.fail("Can't verify the preview. Check the files in Changes.");
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            Action::Undo => {
                if let Some(review) = self.project().chat().agent.turn_review.clone() {
                    self.confirm_restore(target, review, w, cx);
                }
            }
        }
    }

    fn confirm_restore(
        &mut self,
        target: Target,
        review: Arc<Review>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.capture();
        let stale = "Check for unsaved edits or active work, then review this turn again.";
        if !target.ready(self, &review) {
            self.fail(stale);
            return;
        }
        let answer = decision::ask(
            "Undo this turn’s file edits?",
            &review.detail(),
            vec![("Undo file edits", ())],
            w,
            cx,
        );
        self.confirming = true;
        cx.spawn_in(w, async move |this, cx| {
            let yes = answer.await.is_some();
            let ready = this.update_in(cx, |app, w, cx| {
                app.confirming = false;
                cx.notify();
                if !yes || app.decision_pending(w) {
                    return false;
                }
                app.capture();
                if !target.ready(app, &review) {
                    app.fail(stale);
                    return false;
                }
                app.restoring_files = true;
                app.tell("Restoring files…");
                true
            });
            if !matches!(ready, Ok(true)) {
                return;
            }
            let (target, outcome) = cx
                .background_executor()
                .spawn(async move {
                    let result = target.restore(&review);
                    (target, result)
                })
                .await;
            let _ = this.update_in(cx, move |app, w, cx| {
                app.restoring_files = false;
                target.invalidate(&mut app.projects);
                if target.current(app) {
                    let agent = &mut app.project_mut().chat_mut().agent;
                    if outcome.is_ok() {
                        agent.forget_turn_files();
                    } else {
                        agent.turn_review = None;
                    }
                    app.refresh_visible(w, cx);
                }
                match outcome {
                    Ok(message) => app.tell(message),
                    Err(error) => app.fail(error),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
