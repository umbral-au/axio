//! The original chat owns the draft until this turn begins.
use super::*;

impl Axio {
    /// Waits for the engine to say that the turn began. It can still fail, and
    /// the prompt must not be gone then.
    pub(super) fn await_turn(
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
