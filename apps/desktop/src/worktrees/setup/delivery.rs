//! The original chat owns the draft until this turn begins.
use super::*;

impl Axio {
    /// Looks at the worktree once more and then sends the prompt that waited.
    pub(super) fn send_waiting(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(set_up) = &mut self.setting_up else {
            return;
        };
        let Some(waiting) = set_up.waiting.clone() else {
            return;
        };
        set_up.starting = true;
        let (made, mine) = (set_up.made.clone(), set_up.run.clone());
        let review = waiting.clone();
        let look = cx.background_executor().spawn(async move {
            made.unchanged()
                .map_err(str::to_owned)
                .and_then(|()| review.checked(&made))
        });
        cx.spawn_in(window, async move |this, cx| {
            let same = look.await;
            let _ = this.update_in(cx, |app, w, cx| {
                let current = app.setting_up.as_mut();
                if let Some(set_up) = current.filter(|s| Arc::ptr_eq(&s.run, &mine)) {
                    set_up.starting = false;
                    app.start_set_up(waiting, same, w, cx);
                    app.refresh_set_up();
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Goes on as if the folder had just been looked at, so that a trial can
    /// change it in between.
    #[cfg(feature = "window-trial")]
    pub fn start_looked_at(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let waiting = self.setting_up.as_ref().unwrap().waiting.clone().unwrap();
        self.start_set_up(waiting, Ok(None), window, cx);
    }

    /// The set-up is over only once the agent runs, or the prompt is gone.
    fn start_set_up(
        &mut self,
        waiting: Arc<Waiting>,
        same: Result<Option<choice::Plan>, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(set_up) = &self.setting_up else {
            return;
        };
        let (name, title) = (set_up.name().to_owned(), set_up.title());
        let (made, ready) = (set_up.made.clone(), matches!(set_up.state, State::Ready));
        let still = self.still(&waiting);
        if let Err(why) = same {
            self.fail(format!(
                "{why} {still} To use the folder on {name} as it is now, open it with Switch worktree and send your prompt there."
            ));
        } else if self.waits_here(&waiting, window) {
            match self.start_waiting(&waiting, &made, same, window, cx) {
                Ok(turn) => self.await_turn(waiting, turn, window, cx),
                Err(why) => self.fail(format!("{why} Choose {title}… in Commands to try again.")),
            }
        } else if ready && self.home(&waiting).is_some() {
            // It must not pull the user away from something else.
            self.tell(format!(
                "The worktree on {name} is ready, but the agent hasn’t started, because you went on elsewhere. Choose {title}… in Commands to start it."
            ));
        } else if ready {
            self.setting_up = None;
            self.tell(format!(
                "The worktree on {name} is ready. {still} Use Switch worktree to open {name}."
            ));
        } else {
            self.tell(still);
        }
    }

    /// Waits for the engine to say that the turn began. It can still fail, and
    /// the prompt must not be gone then.
    fn await_turn(
        &mut self,
        waiting: Arc<Waiting>,
        turn: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(set_up) = &mut self.setting_up else {
            return;
        };
        set_up.starting = true;
        set_up.turn = Some(turn);
        let mine = set_up.run.clone();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(POLL).await;
                let waits = this.update_in(cx, |app, w, cx| {
                    let current = app.setting_up.as_ref();
                    if !current.is_some_and(|s| Arc::ptr_eq(&s.run, &mine)) {
                        return false;
                    }
                    let began = app.began(turn);
                    if let Some(began) = began {
                        app.end_waiting(&waiting, turn, began, w, cx);
                    }
                    began.is_none()
                });
                if !waits.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    /// Whether a turn began, wherever its chat is now. `None` means not yet.
    fn began(&self, turn: u64) -> Option<bool> {
        let here = self.projects.iter().flat_map(|p| &p.work.chats);
        let mut all = here.chain(self.returned.iter().map(|away| &away.chat));
        let chat = all.find(|chat| chat.agent.latest_id == turn);
        chat.map_or(Some(false), |chat| chat.agent.began())
    }

    fn end_waiting(
        &mut self,
        waiting: &Waiting,
        turn: u64,
        began: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.notify();
        let location = self.projects.iter().enumerate().find_map(|(i, p)| {
            Some((
                i,
                p.work
                    .chats
                    .iter()
                    .position(|c| c.agent.latest_id == turn)?,
            ))
        });
        if began {
            self.setting_up = None;
            if self
                .picker
                .as_ref()
                .is_some_and(|p| p.shown::<Steps>().is_some())
            {
                self.dismiss_picker(window, cx);
            }
            self.sent(waiting, cx);
            if let Some((i, n)) = location {
                self.give_back(i, n, cx);
            }
            return;
        }
        let Some(set_up) = &mut self.setting_up else {
            return;
        };
        // The original chat still has the draft.
        if let Some((i, n)) = location {
            self.projects[i].work.chats[n].agent.undelivered = false;
        }
        set_up.starting = false;
        set_up.turn = None;
        let (name, title) = (set_up.name().to_owned(), set_up.title());
        let still = self.still(waiting);
        self.fail(format!(
            "The agent did not start on {name}. {still} Choose {title}… in Commands to try again."
        ));
        self.refresh_set_up();
    }
}
