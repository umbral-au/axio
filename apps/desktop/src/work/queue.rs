//! Sends a chat's queued follow-ups in order, one after each turn that
//! finishes, whether or not the chat is on screen. What the chat may do and
//! which provider it uses were agreed before. Nothing here widens either.
use super::*;
use std::{io, sync::Arc};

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
    /// Only the user. The queue was restored, the agent changed or the
    /// user tried to stop the turn before these messages and it went on.
    Held,
}

enum Next {
    Nothing,
    Blocked,
    Unasked,
    Ready,
}

const UNASKED: &str =
    "Load it and send it yourself, so Axio can ask what this chat may do with this provider.";

impl Chat {
    /// Neither an earlier list nor a pending check may take effect after a
    /// switch, even if the user goes straight back to the previous agent.
    pub fn changed_agent(&mut self) {
        self.agent.forget_rights();
        self.queue_version = Arc::new(());
        self.flow = if self.follow_ups.is_empty() && !self.edits_queued() {
            Flow::Follows
        } else {
            Flow::Held
        };
    }

    fn for_another(&self) -> Option<&'static str> {
        self.other_recipient(0)
    }

    pub fn queued_for(&self, index: usize) -> Option<String> {
        let intended = self.other_recipient(index)?;
        let chosen = self.agent.choice.agent.as_ref().map_or("Axio", |a| &a.name);
        Some(format!("For {intended} · Chat uses {chosen}"))
    }

    fn other_recipient(&self, index: usize) -> Option<&'static str> {
        let item = self.follow_ups.get(index)?;
        let selected = self.agent.choice.agent.as_ref().map(|a| &a.id);
        if item.agent.as_ref() == selected {
            return None;
        }
        Some(match item.agent.as_deref() {
            None => "Axio",
            Some("codex") => "Codex",
            Some("claude") => "Claude Code",
            Some(_) => "another agent",
        })
    }

    /// Whether the draft is a queued message that the user took out to edit.
    pub fn edits_queued(&self) -> bool {
        self.recalled.is_some() && !self.note.is_empty()
    }

    /// Lets the queue go on after a turn that finished. Any other end may
    /// change what the next message should say, so that is up to the user.
    pub fn turn_ended(&mut self) {
        if self.earlier == project::Earlier::Failed {
            self.earlier = project::Earlier::Waits;
        }
        if let Some(other) = self
            .agent
            .history
            .last()
            .and_then(|answer| answer.other.as_ref())
            && other.message != Some(agent::Delivery::Arrived)
        {
            self.flow = Flow::Held;
            return;
        }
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
    }

    /// Whether the next message has left the queue or is about to.
    pub fn moves_on(&self) -> bool {
        self.agent.running() || matches!(self.flow, Flow::Checking(_))
    }

    /// Stops the turn the user confirmed. If it ended first, what they meant
    /// to stop is the queue.
    pub fn stop_turn(&mut self, id: u64) -> io::Result<Option<&'static str>> {
        if self.agent.stop_target(id)? {
            return Ok(None);
        }
        Ok(Some(if self.pause_queue() {
            "That turn has already ended. Its queue is paused."
        } else {
            "That turn has already ended."
        }))
    }

    pub fn launch(&mut self, turn: agent::Prepared) -> Result<(), agent::NotStarted> {
        #[cfg(feature = "voice-local")]
        let full = self.agent.history.len() == agent::HISTORY_LIMIT;
        self.agent.launch(turn)?;
        #[cfg(feature = "voice-local")]
        if full {
            self.dialogue.retire_agent_turn();
        }
        self.turn_started();
        Ok(())
    }

    pub fn turn_started(&mut self) {
        self.returned_turn = None;
        self.unread = false;
        if !matches!(self.flow, Flow::Held) {
            self.flow = Flow::Follows;
        }
    }

    /// Keeps the next message back. False if it was not about to go.
    pub fn pause_queue(&mut self) -> bool {
        if !matches!(self.flow, Flow::Due | Flow::Checking(_)) {
            return false;
        }
        self.flow = Flow::Follows;
        !self.follow_ups.is_empty() || self.edits_queued()
    }

    /// Call when the draft is emptied or moves away. A message the user took
    /// out and dropped must not make the one behind it leave at once.
    pub fn drop_draft(&mut self) {
        self.returned_turn = None;
        if self.recalled.take().is_some() {
            self.pause_queue();
        }
    }

    pub fn clear_draft(&mut self) {
        self.note.clear();
        self.cursor = 0;
        self.drop_draft();
    }

    pub fn queue_paused(&self) -> bool {
        if self.for_another().is_some() {
            return true;
        }
        match self.flow {
            Flow::Held => true,
            Flow::Follows => !self.agent.running(),
            Flow::Due | Flow::Checking(_) => false,
        }
    }

    pub fn queue_state(&self) -> &'static str {
        match self.flow {
            _ if self.for_another().is_some() => "For another agent",
            _ if self.queue_paused() => "Paused",
            Flow::Due if self.edits_queued() => "Waits for your edit",
            Flow::Due => "Waiting to send",
            Flow::Checking(_) => "Sending…",
            Flow::Follows | Flow::Held => "Sends after this turn",
        }
    }
}

pub(super) fn not_started(e: std::io::Error) -> String {
    // A refusal from the check before launch already says what to do.
    if e.get_ref().is_some_and(|why| why.is::<turn::Refusal>()) {
        return e.to_string();
    }
    format!("Could not start the bundled Axio engine. {e}")
}

impl Project {
    /// Starts `turn`, which holds the next message of chat `n`. The message
    /// leaves the queue in between, when its turn's folder has it and no
    /// engine can have sent it. So a crash neither loses it nor sends it
    /// twice.
    fn start_queued(&mut self, n: usize, turn: agent::Prepared) -> Result<(), String> {
        let item = match self.take_queued(n, 0) {
            Ok(item) => item,
            Err(reason) => {
                self.discard_if_queued(n, turn);
                return Err(reason.into());
            }
        };
        self.work.chats[n].launch(turn).map_err(|failed| {
            let (e, turn) = *failed;
            self.work.chats[n].follow_ups.push_front(item);
            self.discard_if_queued(n, turn);
            not_started(e)
        })
    }

    // Only the turn's folder has the message for certain until the queue's
    // copy has it again. The next launch shows a folder that stays as a turn
    // that could not start, and never sends it.
    fn discard_if_queued(&mut self, n: usize, turn: agent::Prepared) {
        if self.next_is_copied(n) {
            turn.discard();
        }
    }

    fn next_queued(&self, n: usize) -> Next {
        let chat = &self.work.chats[n];
        if !matches!(chat.flow, Flow::Due)
            || chat.follow_ups.is_empty()
            || chat.for_another().is_some()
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
    pub fn send_due(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if matches!(self.project().chat().flow, Flow::Due) {
            self.capture_prompt();
        }
        let pending = self.decision_pending(window);
        let mut waits = false;
        for i in 0..self.projects.len() {
            for n in 0..self.projects[i].work.chats.len() {
                match self.projects[i].next_queued(n) {
                    Next::Nothing => {}
                    Next::Unasked => self.keep_queued(i, n, UNASKED, window, cx),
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
        let choice = self.projects[i].work.chats[n].agent.choice.clone();
        models::list::checking_default(&mut self.projects[i], &token, Some(&choice));
        let list = cx
            .background_executor()
            .spawn(async move { models::list::listed(&root, Some(&choice)) });
        cx.spawn_in(window, async move |this, cx| {
            let list = list.await;
            let _ = this.update_in(cx, |app, window, cx| app.checked(&token, list, window, cx));
        })
        .detach();
    }

    /// Goes on after the model check. Projects can close and queues,
    /// permissions and dialogs can change while it runs.
    pub fn checked(
        &mut self,
        token: &Arc<()>,
        list: Result<choice::Catalogue, &'static str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        models::list::note_default(&mut self.projects, token, &list);
        cx.notify();
        let found = self.projects.iter().enumerate().find_map(|(i, p)| {
            let owns = |c: &Chat| matches!(&c.flow, Flow::Checking(t) if Arc::ptr_eq(t, token));
            Some((i, p.work.chats.iter().position(owns)?))
        });
        let Some((i, n)) = found else { return };
        self.projects[i].work.chats[n].flow = Flow::Due;
        if self.on_screen(i, n) {
            self.capture_prompt();
        }
        if self.decision_pending(window) || !matches!(self.projects[i].next_queued(n), Next::Ready)
        {
            return self.watch_work(window, cx);
        }
        let agent = &self.projects[i].work.chats[n].agent;
        let plan = (list.map_err(str::to_owned))
            .and_then(|list| list.plan(&agent.choice)?.searching(agent.web_search()));
        match plan {
            Ok(plan) => self.send_planned(i, n, Some(plan), window, cx),
            Err(e) => self.keep_queued(i, n, &e, window, cx),
        }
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
            return self.keep_queued(i, n, UNASKED, window, cx);
        };
        let text = self.projects[i].work.chats[n].follow_ups[0].text.clone();
        let started = self
            .prepare_turn(i, n, mode, plan.as_ref(), (&*text).into())
            .map_err(not_started)
            .and_then(|turn| self.projects[i].start_queued(n, turn));
        if let Err(reason) = started {
            return self.keep_queued(i, n, &reason, window, cx);
        }
        if self.on_screen(i, n) {
            self.editor.set_prompts(&self.project().chat().recall());
            self.tell("Starting the next queued message.");
        }
        self.watch_work(window, cx);
        cx.notify();
    }

    fn keep_queued(
        &mut self,
        i: usize,
        n: usize,
        reason: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
        cx.notify();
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
        if let Some(who) = chat.for_another() {
            let selected = chat.agent.choice.agent.as_ref().map_or("Axio", |a| &a.name);
            let said = format!(
                "This follow-up is for {who}. Switch back and choose Send next, or load it to send to {selected} yourself."
            );
            return self.tell(said);
        }
        chat.flow = Flow::Follows;
        if chat.agent.running() {
            return self.tell("The queue goes on when this turn finishes.");
        }
        if chat.agent.consent.is_none() && !chat.has_draft() {
            // Sending a draft is what asks about this chat and its provider.
            self.act(Command::Prompt(prompt::Command::NextFollowUp), window, cx);
            return self.act(Command::Turns(turns::Command::Ask), window, cx);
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
