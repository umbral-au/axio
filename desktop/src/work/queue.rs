//! Sends a chat's queued follow-ups in order, one after each turn that
//! finishes, whether or not the chat is on screen. What the chat may do and
//! which provider it uses were agreed before. Nothing here widens either.
use super::*;
use std::sync::Arc;

/// What starts the first follow-up of a chat.
#[derive(Default)]
pub enum Flow {
    /// The end of a turn that finishes. Until one runs, the queue is paused.
    #[default]
    Follows,
    /// Such a turn has ended. It goes as soon as nothing is in the way.
    Due,
    /// It goes once the engine has listed the models that apply.
    Checking(Arc<()>),
    /// Only the user. An earlier window left these messages.
    Held,
}

enum Next {
    Nothing,
    Blocked,
    Unasked,
    Ready,
}

const UNASKED: &str = "Load it and send it yourself to choose what this chat may do.";

impl Chat {
    /// Whether the draft is a queued message that the user took out to edit.
    pub fn edits_queued(&self) -> bool {
        self.recalled.is_some() && !self.note.is_empty()
    }

    /// Lets the queue go on after a turn that finished. Any other end may
    /// change what the next message should say, so that is up to the user.
    pub fn turn_ended(&mut self) -> bool {
        let finished = self
            .agent
            .history
            .last()
            .is_some_and(agent::Answer::finished);
        if finished
            && matches!(self.flow, Flow::Follows)
            && (!self.follow_ups.is_empty() || self.edits_queued())
        {
            self.flow = Flow::Due;
        }
        matches!(self.flow, Flow::Due)
    }

    pub fn turn_started(&mut self) {
        self.unread = false;
        if !matches!(self.flow, Flow::Held) {
            self.flow = Flow::Follows;
        }
    }

    /// Keeps the next message back. False if it was not about to go.
    pub fn pause_queue(&mut self) -> bool {
        let going = matches!(self.flow, Flow::Due | Flow::Checking(_));
        if going {
            self.flow = Flow::Follows;
        }
        going
    }

    /// Call when the draft is emptied or moves away. A message the user took
    /// out and dropped must not make the one behind it leave at once.
    pub fn drop_draft(&mut self) {
        if self.recalled.take().is_some() {
            self.pause_queue();
        }
    }

    pub fn queue_paused(&self) -> bool {
        match self.flow {
            Flow::Held => true,
            Flow::Follows => !self.agent.running(),
            Flow::Due | Flow::Checking(_) => false,
        }
    }

    pub fn queue_state(&self) -> &'static str {
        match self.flow {
            _ if self.queue_paused() => "Paused",
            Flow::Due if self.edits_queued() => "Waits for your edit",
            Flow::Due => "Waiting to send",
            Flow::Checking(_) => "Sending…",
            Flow::Follows | Flow::Held => "Sends after this turn",
        }
    }
}

impl Project {
    fn next_queued(&self, n: usize) -> Next {
        let chat = &self.work.chats[n];
        if !matches!(chat.flow, Flow::Due)
            || chat.follow_ups.is_empty()
            || chat.edits_queued()
            || chat.archived
        {
            return Next::Nothing;
        }
        match chat.agent.access {
            None => Next::Unasked,
            Some(mode) if self.allows_turn_in(n, mode) => Next::Ready,
            Some(_) => Next::Blocked,
        }
    }

    /// Lets a message queued in an idle chat go once the turn that keeps it
    /// waiting, in another chat of this folder, has ended.
    pub fn follow_other_chat(&mut self) {
        let n = self.selected;
        let chat = self.chat();
        if matches!(chat.flow, Flow::Follows)
            && !chat.agent.running()
            && self.work.running()
            && chat
                .agent
                .history
                .last()
                .is_none_or(agent::Answer::finished)
            && chat
                .agent
                .access
                .is_some_and(|mode| !self.allows_turn_in(n, mode))
        {
            self.chat_mut().flow = Flow::Due;
        }
    }
}

impl Axio {
    fn on_screen(&self, project: usize, chat: usize) -> bool {
        (project, chat) == (self.index, self.project().selected)
    }

    /// Sends every follow-up that is due. True while one has to wait.
    pub(super) fn send_due(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if matches!(self.project().chat().flow, Flow::Due) {
            self.capture_prompt();
        }
        let pending = self.decision_pending(window);
        let mut waits = false;
        for i in 0..self.projects.len() {
            for n in 0..self.projects[i].work.chats.len() {
                match self.projects[i].next_queued(n) {
                    Next::Nothing => {}
                    Next::Unasked => self.keep_queued(i, n, UNASKED, window),
                    Next::Ready if !pending => self.send_next(i, n, window, cx),
                    Next::Ready | Next::Blocked => waits = true,
                }
            }
        }
        waits
    }

    fn send_next(&mut self, i: usize, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        // A scripted run has no model to check.
        if scripted() {
            return self.send_planned(i, n, None, window, cx);
        }
        let token = Arc::new(());
        self.projects[i].work.chats[n].flow = Flow::Checking(token.clone());
        let root = self.projects[i].root.clone();
        let list = cx
            .background_executor()
            .spawn(async move { picker::models::listed(&root, true) });
        cx.spawn_in(window, async move |this, cx| {
            let list = list.await;
            let _ = this.update_in(cx, |app, window, cx| {
                // Projects can close and queues can change meanwhile.
                let found = app.projects.iter().enumerate().find_map(|(i, p)| {
                    let owns =
                        |c: &Chat| matches!(&c.flow, Flow::Checking(t) if Arc::ptr_eq(t, &token));
                    Some((i, p.work.chats.iter().position(owns)?))
                });
                let Some((i, n)) = found else { return };
                app.projects[i].work.chats[n].flow = Flow::Due;
                if app.on_screen(i, n) {
                    app.capture_prompt();
                }
                cx.notify();
                if app.decision_pending(window)
                    || !matches!(app.projects[i].next_queued(n), Next::Ready)
                {
                    return app.watch_work(window, cx);
                }
                let choice = &app.projects[i].work.chats[n].agent.choice;
                match list.map_err(str::to_owned).and_then(|l| l.plan(choice)) {
                    Ok(plan) => app.send_planned(i, n, Some(plan), window, cx),
                    Err(e) => app.keep_queued(i, n, &e, window),
                }
            });
        })
        .detach();
    }

    fn send_planned(
        &mut self,
        i: usize,
        n: usize,
        plan: Option<choice::Plan>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let provider = plan.as_ref().map_or("", choice::Plan::provider);
        let Some(mode) = self.projects[i].work.chats[n].agent.agreed(provider) else {
            return self.keep_queued(i, n, UNASKED, window);
        };
        let item = match self.projects[i].take_queued(n, 0) {
            Ok(item) => item,
            Err(reason) => return self.keep_queued(i, n, reason, window),
        };
        if let Err(e) = self.launch_turn(i, n, mode, plan.as_ref(), &item.text) {
            let p = &mut self.projects[i];
            p.work.chats[n].follow_ups.push_front(item);
            let _ = p.save_queues(drafts::now());
            let reason = format!("Could not start the bundled Axio engine. {e}");
            return self.keep_queued(i, n, &reason, window);
        }
        if self.on_screen(i, n) {
            self.editor.set_prompts(&self.project().chat().recall());
            self.tell("Sent the next queued message.");
        }
        self.watch_work(window, cx);
        cx.notify();
    }

    fn keep_queued(&mut self, i: usize, n: usize, reason: &str, window: &mut Window) {
        let active = window.is_window_active();
        let away = !active || !self.on_screen(i, n);
        let chat = &mut self.projects[i].work.chats[n];
        chat.pause_queue();
        chat.unread |= away;
        let label = chat.label();
        if !active && !self.quiet {
            window.request_attention();
        }
        self.fail(format!(
            "A queued message in “{label}” was not sent. {reason}"
        ));
    }

    /// Starts this chat's queue, or lets it go on after the running turn.
    pub fn resume_queue(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chat = self.project_mut().chat_mut();
        if chat.follow_ups.is_empty() {
            return self.tell("No follow-ups in this chat.");
        }
        if chat.edits_queued() {
            return self.tell("Send or queue the message you are editing first.");
        }
        chat.flow = Flow::Follows;
        if chat.agent.running() {
            return self.tell("The queue goes on when this turn finishes.");
        }
        if chat.agent.access.is_none() && chat.note.is_empty() {
            // The question what this chat may do is asked about a draft.
            self.act(Command::NextFollowUp, window, cx);
            return self.act(Command::Ask, window, cx);
        }
        chat.flow = Flow::Due;
        self.watch_work(window, cx);
    }

    pub fn tell_queued(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.project_mut().follow_other_chat();
        let chat = self.project().chat();
        let first = chat.follow_ups.len() == 1;
        let said = match chat.flow {
            Flow::Held => "Queued. This queue is paused.",
            Flow::Due | Flow::Checking(_) => "Queued. It sends as soon as this folder is free.",
            Flow::Follows if !chat.agent.running() => {
                "Queued. It sends after this chat’s next turn, or when you choose Send next."
            }
            Flow::Follows if first => "Queued. It sends when this turn finishes.",
            Flow::Follows => "Queued. It sends after the messages before it.",
        };
        self.tell_queue(said);
        self.watch_work(window, cx);
    }
}

#[cfg(test)]
mod tests;
