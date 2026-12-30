//! What closing the window asks, and what then happens to agents that are
//! still at work. Nothing closes, stops or works on without an answer.
use super::*;
use project::Chat;
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

// A longer list would push the buttons off a small screen.
const LISTED: usize = 8;
// Reading a long turn takes far less. The window does not move meanwhile.
const READING: Duration = Duration::from_secs(1);
const TERMINALS: &str = "Open terminals will close and their running commands will stop.";

/// What the user wants for the agents at work.
#[derive(PartialEq)]
pub(super) enum Agents {
    Work,
    Stop,
    /// Closes even if one of these turns cannot be told to stop.
    StopOrWork(BTreeSet<u64>),
}

#[derive(Debug, PartialEq)]
pub(super) enum End {
    Open,
    Closed,
    /// Once more, an agent could not be told to stop.
    Unheard,
}

/// An agent at work, as the question names it.
struct AtWork {
    turn: u64,
    project: String,
    chat: String,
    stance: &'static str,
    other: bool,
    alone: bool,
    asks: bool,
    queued: bool,
}

impl AtWork {
    fn new(project: String, chat: &Chat) -> Option<Self> {
        let agent = &chat.agent;
        let alone = agent.alone() || agent.held().is_some();
        Some(Self {
            turn: agent.untold()?,
            project,
            chat: chat.label(),
            stance: agent.stance(),
            other: agent.choice.agent.is_some(),
            alone,
            asks: agent.reviewing() && !alone || agent.asks().is_some(),
            queued: !chat.follow_ups.is_empty(),
        })
    }
}

// Whoever wants the turns in `asked` to stop does not want a queue to go on
// after one of them. It may have ended by itself while the question was open,
// and Axio may stay open. If nobody gets to tell them, they can also finish
// later.
fn hold_queues<'a>(chats: impl Iterator<Item = &'a mut Chat>, asked: &BTreeSet<u64>, go_on: bool) {
    for chat in chats.filter(|it| asked.contains(&it.agent.latest_id)) {
        if go_on && chat.agent.running() {
            chat.flow = work::queue::Flow::Held;
        } else {
            chat.pause_queue();
        }
    }
}

/// Stops every turn at once, before any is waited for. Also returns those that
/// were told to. One that could not be may only go on if the user was asked
/// about exactly that turn.
pub(super) fn stop_turns(chats: &mut [&mut Chat], agents: &Agents) -> (End, BTreeSet<u64>) {
    let named = match agents {
        Agents::StopOrWork(turns) => Some(turns),
        _ => None,
    };
    let (mut stopped, mut unheard) = (BTreeSet::new(), false);
    for chat in &mut *chats {
        chat.agent.check_stop();
        let Some(turn) = chat.agent.untold() else {
            continue;
        };
        if chat.agent.stop_to_close().is_ok() {
            stopped.insert(turn);
        } else {
            unheard |= named.is_none_or(|turns| !turns.contains(&turn));
        }
    }
    if !unheard {
        return (End::Closed, stopped);
    }
    let mut before = true;
    for chat in chats.iter_mut().filter(|it| it.agent.untold().is_some()) {
        before &= chat.agent.stays_unclosed();
    }
    let end = if before || named.is_some() {
        End::Unheard
    } else {
        End::Open
    };
    (end, stopped)
}

fn listed(agents: &[AtWork]) -> String {
    let mut list = String::new();
    for agent in agents.iter().take(LISTED) {
        list.push_str(&format!(
            "{} · {}: {}\n",
            agent.project, agent.chat, agent.stance
        ));
    }
    if agents.len() > LISTED {
        list.push_str(&format!("and {} more\n", agents.len() - LISTED));
    }
    list
}

fn question(agents: &[AtWork], terminals: bool) -> (String, String) {
    let title = match agents {
        [_] => "Let your agent keep working?".to_owned(),
        _ => format!("Let your {} agents keep working?", agents.len()),
    };
    let mut detail = listed(agents);
    detail.push_str("\nKeep working lets each turn go on after Axio closes.");
    if agents.iter().any(|a| a.asks) {
        detail.push_str(
            " An agent that asks first waits with its question until you open Axio again.",
        );
    }
    if agents.iter().any(|a| a.alone) {
        detail.push_str(
            " An agent that works without asking goes on changing files and running commands.",
        );
        if agents.iter().any(|a| a.other) {
            detail.push_str(" Axio’s deny rules apply only to its own agent.");
        } else {
            detail.push_str(" Your deny rules still apply.");
        }
    }
    if agents.iter().any(|a| a.queued) {
        detail.push_str(" Queued messages are not sent.");
    }
    detail.push_str(
        "\n\nStopping ends each turn now and saves its chat. Logging out or restarting the computer stops them too.",
    );
    if terminals {
        detail.push_str("\n\n");
        detail.push_str(TERMINALS);
    }
    (title, detail)
}

impl Axio {
    fn at_work(&self) -> Vec<AtWork> {
        let open = self.projects.iter().enumerate().flat_map(|(i, p)| {
            let name = move || ui::project_label(&self.projects, i);
            let chats = p.work.chats.iter();
            chats.filter_map(move |chat| AtWork::new(name(), chat))
        });
        let away = self.returned.iter();
        open.chain(away.filter_map(|r| AtWork::new(r.project(), &r.chat)))
            .collect()
    }

    fn terminals_open(&self) -> bool {
        self.projects.iter().any(|p| p.work.terminals.running())
    }

    // What closing would lose, apart from turns and terminals.
    fn losses(&self, incomplete: bool, unavailable: bool) -> Option<&'static str> {
        let any = |of: fn(&Project) -> bool| self.projects.iter().any(of);
        Some(if unavailable {
            "An open file is unavailable on disk. Save a copy before closing. Work without recovery copies will be lost."
        } else if !incomplete && !any(Project::unkept) {
            return None;
        } else if any(Project::loses_follow_ups) {
            "Queued follow-ups without a recovery copy will be lost. Unsaved work without a recovery copy will be lost."
        } else if incomplete {
            "Some drafts could not be backed up. Save a copy before closing to keep them."
        } else if any(|p| p.keep.is_some() && p.dirty() && p.expires_soon()) {
            "Some drafts or queued follow-ups are close to their seven-day limit and may be gone when you return. Save or send them to keep them. Work without a recovery copy will be lost."
        } else if any(Project::loses_pictures) {
            "Pictures in drafts are not kept. Only projects with recovery enabled keep the text of a draft. Other unsaved edits will be lost."
        } else if any(|p| p.drafts.is_some()) {
            "Only projects with recovery enabled keep eligible drafts. Other unsaved edits will be lost."
        } else {
            "Unsaved edits and drafts will be lost."
        })
    }

    pub(super) fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.projects.iter().any(|p| p.changes.git_writing) {
            self.tell("Wait for Git to finish before closing.");
            cx.notify();
            return false;
        }
        if self.creating_worktree {
            self.tell("Wait for Git to finish with the worktree before closing.");
            cx.notify();
            return false;
        }
        if self.decision_pending(window) {
            return false;
        }
        if self.setting_up.as_ref().is_some_and(|s| s.running()) {
            self.show_set_up(window, cx);
            self.tell("Wait for the new worktree’s set-up before closing, or cancel it here.");
            return false;
        }
        self.capture();
        let mut incomplete = false;
        for project in &mut self.projects {
            let _ = project.save_queues(drafts::now());
            incomplete |= !matches!(project.flush_recovery(false), Ok(0));
        }
        let unavailable: BTreeSet<_> = self
            .projects
            .iter()
            .flat_map(Project::unavailable_files)
            .collect();
        let losses = self.losses(incomplete, !unavailable.is_empty());
        let agents = !self.at_work().is_empty();
        let terminals = self.terminals_open();
        if losses.is_none() && !agents && !terminals {
            self.shut();
            return true;
        }
        self.asks_to_close(true);
        let offer = losses
            .filter(|_| !incomplete && unavailable.is_empty())
            .and_then(|_| self.keep_offer());
        let first = (losses.is_some() || !agents).then(|| {
            let mut detail = losses.unwrap_or_default().to_owned();
            if let Some(offer) = &offer {
                detail.push_str("\n\n");
                detail.push_str(offer);
            }
            if agents {
                detail.push_str("\n\nAxio asks about your agents next.");
            } else if terminals {
                detail.push_str("\n\n");
                detail.push_str(TERMINALS);
            }
            let accept = if agents {
                "Continue"
            } else {
                "Close workspace"
            };
            // Whether to keep the work for the next window.
            let mut answers = vec![(accept, false)];
            answers.extend(offer.map(|_| ("Keep and quit", true)));
            decision::ask(
                "Close this workspace?",
                detail.trim_start(),
                answers,
                window,
                cx,
            )
        });
        let mut next = match first {
            None => self.ask_about_agents(window, cx),
            Some(_) => None,
        };
        cx.spawn_in(window, async move |this, cx| {
            // The turns the user was asked about, and whether they work on.
            let mut answer = Some((BTreeSet::new(), false));
            if let Some(first) = first {
                match first.await {
                    // Some may have ended while that question was open.
                    Some(false) => {
                        let asked = this.update_in(cx, |app, w, cx| app.ask_about_agents(w, cx));
                        next = asked.ok().flatten();
                    }
                    Some(true) => {
                        let _ = this.update_in(cx, |app, window, cx| {
                            // Closing starts over, and may ask about agents.
                            app.closing = false;
                            if app.keep_and_close(window, cx) {
                                window.remove_window();
                            } else if !app.closing {
                                app.asks_to_close(false);
                            }
                            cx.notify();
                        });
                        return;
                    }
                    None => answer = None,
                }
            }
            if let Some((asked, reply)) = next {
                answer = reply.await.map(|keep| (asked, keep));
            }
            let mut next = answer.map(|(asked, keep)| {
                let agents = if keep { Agents::Work } else { Agents::Stop };
                (asked, agents)
            });
            while let Some((asked, agents)) = next.take() {
                let anyway = this.update_in(cx, |app, window, cx| {
                    match app.finish_closing(&unavailable, &asked, &agents, window, cx) {
                        End::Open => None,
                        End::Closed => {
                            window.remove_window();
                            None
                        }
                        End::Unheard => Some(app.ask_to_leave_agents(window, cx)),
                    }
                });
                if let Ok(Some((named, anyway))) = anyway
                    && anyway.await.is_some()
                {
                    // It can name one that lost its stop since the first.
                    next = Some((&asked | &named, Agents::StopOrWork(named)));
                }
            }
            let _ = this.update(cx, |app, cx| {
                app.asks_to_close(false);
                cx.notify();
            });
        })
        .detach();
        false
    }

    fn asks_to_close(&mut self, asks: bool) {
        self.closing = asks;
        for chat in self.chats_mut() {
            chat.agent.ask(asks);
        }
    }

    // Asks about the turns at work now, and names them for the answer, which
    // is whether they keep working.
    fn ask_about_agents(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(BTreeSet<u64>, impl Future<Output = Option<bool>> + use<>)> {
        let agents = self.at_work();
        if agents.is_empty() {
            return None;
        }
        let (title, detail) = question(&agents, self.terminals_open());
        let stop = if agents.len() == 1 {
            "Stop it"
        } else {
            "Stop them"
        };
        let answers = vec![(stop, false), ("Keep working", true)];
        let reply = decision::ask(&title, &detail, answers, window, cx);
        let turns = agents.iter().map(|a| a.turn).collect();
        Some((turns, reply))
    }

    // Asks about the agents that nobody could tell to stop, a second time, and
    // names their turns for the answer.
    fn ask_to_leave_agents(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (BTreeSet<u64>, impl Future<Output = Option<()>> + use<>) {
        let agents = self.at_work();
        let who = match &agents[..] {
            [_] => "This agent",
            _ => "These agents",
        };
        let detail = format!(
            "{}\nAxio could not pass on your stop again. {who} may keep working.",
            listed(&agents)
        );
        let answers = vec![("Close anyway", ())];
        let reply = decision::ask_or(
            "Keep Axio open",
            "Close Axio anyway?",
            &detail,
            answers,
            window,
            cx,
        );
        (agents.iter().map(|a| a.turn).collect(), reply)
    }

    // Does what the user chose for the turns in `asked`.
    pub(super) fn finish_closing(
        &mut self,
        unavailable: &BTreeSet<PathBuf>,
        asked: &BTreeSet<u64>,
        agents: &Agents,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> End {
        let gone = (self.projects.iter())
            .flat_map(Project::unavailable_files)
            .any(|path| !unavailable.contains(&path));
        let stays = if gone {
            Some("A file became unavailable. Workspace kept open. Save a copy before closing.")
        } else if self.at_work().iter().any(|a| !asked.contains(&a.turn)) {
            Some(
                "Another turn started. Workspace kept open. Close it again to choose what your agents do.",
            )
        } else {
            None
        };
        if *agents != Agents::Work {
            hold_queues(self.chats_mut(), asked, stays.is_some());
        }
        if let Some(why) = stays {
            self.fail(why);
            return End::Open;
        }
        if *agents == Agents::Work
            && let Err(e) = self.keep_agents(window)
        {
            self.fail(if e.kind() == std::io::ErrorKind::WouldBlock {
                "Axio hasn’t read all that your agents did yet, so it stays open and they go on as before. Try again in a moment."
            } else {
                "Your choice could not be saved, so Axio stays open and your agents go on as before. Check the free disk space and the data folder."
            });
            // Several turns can end during the last read in keep_agents.
            let mut returned = Vec::new();
            for i in 0..self.projects.len() {
                for n in 0..self.projects[i].work.chats.len() {
                    returned.extend(self.return_message(i, n, cx));
                }
            }
            match returned.as_slice() {
                [] => {}
                [one] => self.tell(one),
                many => self.tell(format!(
                    "{} messages didn’t arrive. Each is in its conversation. Any newer drafts are unchanged.",
                    many.len()
                )),
            }
            return End::Open;
        }
        let mut stopped = BTreeSet::new();
        if *agents != Agents::Work {
            let mut chats: Vec<_> = self.chats_mut().collect();
            let (end, told) = stop_turns(&mut chats, agents);
            match end {
                End::Closed => stopped = told,
                // The next question says it.
                End::Unheard => chats.iter_mut().for_each(|it| _ = it.agent.unsaid()),
                End::Open => _ = self.say_unheard(),
            }
            if end != End::Closed {
                return end;
            }
        }
        for chat in self.chats_mut() {
            if !stopped.contains(&chat.agent.latest_id) {
                chat.agent.leave();
            }
        }
        self.shut();
        End::Closed
    }

    // Records the choice for every turn, or for none of them.
    fn keep_agents(&mut self, window: &Window) -> std::io::Result<()> {
        let end = Instant::now() + READING;
        let front = self.shows_chat(window).then_some(self.index);
        let mut kept = Ok(());
        // Another window can close meanwhile and leave a question it had
        // shown. So nothing comes between reading a turn and its choice.
        let mut keep = |chat: &Chat| {
            if kept.is_ok() && chat.agent.target().is_some() {
                kept = chat.agent.keep();
            }
        };
        for (i, p) in self.projects.iter_mut().enumerate() {
            for (n, chat) in p.work.chats.iter_mut().enumerate() {
                let writes = chat.agent.writes();
                let ended = chat.catch_up(end, (Some(i), n) == (front, p.selected), |review| {
                    work::meets_edits(&p.open.root, &p.open.buffers, review)
                });
                keep(chat);
                p.changes.stale |= ended || chat.agent.writes() != writes;
            }
        }
        for turn in &mut self.returned {
            turn.catch_up(end);
            keep(&turn.chat);
        }
        if kept.is_err() {
            for chat in self.chats_mut() {
                chat.agent.forget_choice();
            }
        }
        kept
    }

    // Ends what is left and saves for the last time, before the platform can
    // end the app.
    fn shut(&mut self) {
        #[cfg(unix)]
        self.close_shells();
        for chat in self.chats_mut() {
            chat.agent.leave_ended();
        }
        self.close_place();
        for project in &mut self.projects {
            project.finish_recovery();
            project.selected = 0;
            project.work = Default::default();
        }
        self.returned.clear();
    }

    /// The platform ends the app without a question, as some do when the user
    /// logs out. Nobody chose to let an agent work on, so each one stops. Its
    /// folder stays, so the next launch can say so.
    pub(super) fn stop_agents(&mut self) {
        for chat in self.chats_mut() {
            chat.agent.quit();
        }
    }
}

impl Chat {
    // Reads all that the running turn did by now, for a window that is about
    // to close and may stay open after all. The work loop then never sees the
    // turn end, so what follows from that happens here. True if it ended.
    fn catch_up(
        &mut self,
        end: Instant,
        shown: bool,
        unsaved: impl Fn(&crate::agent::Review) -> bool,
    ) -> bool {
        let running = self.agent.running();
        self.agent.catch_up(end);
        // Axio still sees here which files have unsaved edits. The engine won't.
        self.agent.approve_unasked(unsaved);
        let ended = running && !self.agent.running();
        if ended {
            self.turn_ended();
            self.unread = !shown && !self.moves_on();
        }
        ended
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turn_that_ends_while_quitting_still_counts_if_axio_stays_open() {
        use crate::agent::tests::{left_behind, whole_turn};
        for shown in [true, false] {
            let data = project::fixture();
            let turn = whole_turn("reef", "High.");
            let (dir, engine) = left_behind(&data, Some(agent::Mode::Review), None, &turn);
            let mut chat = Chat::default();
            chat.agent.attach(&dir).unwrap();
            chat.turn_started();
            let next = project::FollowUp::new("And the low tide?", drafts::now());
            chat.follow_ups.push_back(next);
            drop(engine);
            let end = Instant::now() + Duration::from_secs(5);
            while !chat.catch_up(end, shown, |_| false) {
                assert!(chat.agent.running() && Instant::now() < end);
            }
            assert!(!chat.queue_paused(), "the queue does not go on");
            assert!(matches!(chat.flow, work::queue::Flow::Due));
            assert_eq!(chat.unread, !shown);
        }
    }

    #[test]
    fn a_queue_starts_no_turn_again_that_the_user_wanted_to_stop() {
        use crate::agent::tests::{left_behind, whole_turn};
        use work::queue::Flow;
        let data = project::fixture();
        let turn = whole_turn("reef", "High.");
        let begun = |events| {
            let mode = Some(agent::Mode::Review);
            let (dir, engine) = left_behind(&data, mode, None, events);
            let mut chat = Chat::default();
            chat.agent.attach(&dir).unwrap();
            chat.turn_started();
            let next = project::FollowUp::new("And the low tide?", drafts::now());
            chat.follow_ups.push_back(next);
            (chat, dir, engine)
        };
        let ends = |chat: &mut Chat| {
            let end = Instant::now() + Duration::from_secs(5);
            while !chat.catch_up(end, true, |_| false) {
                assert!(chat.agent.running() && Instant::now() < end);
            }
        };
        let ended = || {
            let (mut chat, _, engine) = begun(&turn);
            drop(engine);
            ends(&mut chat);
            assert!(matches!(chat.flow, Flow::Due));
            chat
        };
        let (mut due, mut checking, mut other) = (ended(), ended(), ended());
        checking.flow = Flow::Checking(Default::default());
        let asked = [&due, &checking].map(|chat| chat.agent.latest_id).into();
        let chats = [&mut due, &mut checking, &mut other];
        hold_queues(chats.into_iter(), &asked, false);
        assert!(due.queue_paused(), "the queue goes on");
        assert!(checking.queue_paused(), "the check still counts");
        assert!(matches!(other.flow, Flow::Due), "nobody asked about it");
        assert_eq!(due.follow_ups.len(), 1);

        // Closing was broken off before anybody told this one.
        let (mut runs, dir, engine) = begun(&turn[..1]);
        let asked = [runs.agent.latest_id].into();
        hold_queues([&mut runs].into_iter(), &asked, true);
        let mut record = std::fs::read_to_string(dir.join("record")).unwrap();
        for event in &turn[1..] {
            record.push_str(&format!("{event}\n"));
        }
        std::fs::write(dir.join("record"), record).unwrap();
        drop(engine);
        ends(&mut runs);
        assert_eq!(runs.agent.history[0].status, "Complete");
        assert!(runs.queue_paused(), "the queue goes on after all");
        assert_eq!(runs.queue_state(), "Paused");
    }

    fn agent(project: &str, stance: &'static str, alone: bool, asks: bool) -> AtWork {
        AtWork {
            turn: 1,
            project: project.into(),
            chat: "Check the tide table".into(),
            stance,
            other: false,
            alone,
            asks,
            queued: false,
        }
    }

    #[test]
    fn the_question_names_each_agent_and_only_what_applies() {
        let (title, detail) = question(&[agent("shore", "reads only", false, false)], false);
        assert_eq!(title, "Let your agent keep working?");
        assert!(detail.starts_with("shore · Check the tide table: reads only\n\n"));
        for absent in ["asks first", "without asking", "Queued", "terminals"] {
            assert!(!detail.contains(absent), "{absent}: {detail}");
        }

        let mut second = agent("reef", "works without asking", true, false);
        second.queued = true;
        let first = agent("shore", "waiting for your answer", false, true);
        let (title, detail) = question(&[first, second], true);
        assert_eq!(title, "Let your 2 agents keep working?");
        for present in [
            "shore · Check the tide table: waiting for your answer\n",
            "reef · Check the tide table: works without asking\n",
            "waits with its question until you open Axio again",
            "goes on changing files and running commands",
            "Queued messages are not sent",
            "Open terminals will close",
        ] {
            assert!(detail.contains(present), "{present}: {detail}");
        }
    }

    fn other(mode: agent::Mode) -> AtWork {
        let data = project::fixture();
        let (dir, engine) = agent::tests::left_by_other(&data, mode, None, &[]);
        let mut chat = Chat::default();
        chat.agent.attach(&dir).unwrap();
        let row = AtWork::new("shore".into(), &chat).unwrap();
        drop(engine);
        row
    }

    #[test]
    fn another_agent_can_act_without_asking_in_review() {
        let row = other(agent::Mode::Review);
        assert_eq!(row.stance, "asks before some actions");
        assert!(row.asks && !row.alone);
    }

    #[test]
    fn another_agent_keeps_to_read_only_itself() {
        let row = other(agent::Mode::ReadOnly);
        assert_eq!(row.stance, "keeps to Read only itself");
        assert!(!row.asks && !row.alone);
    }

    #[test]
    fn axios_deny_rules_apply_only_to_its_own_agent() {
        let own = || agent("reef", "works without asking", true, false);
        assert!(
            question(&[own()], false)
                .1
                .contains("Your deny rules still apply.")
        );
        for rows in [
            vec![other(agent::Mode::Alone)],
            vec![own(), other(agent::Mode::Alone)],
        ] {
            let text = question(&rows, false).1;
            assert!(!text.contains("Your deny rules still apply."), "{text}");
            assert!(
                text.contains("Axio’s deny rules apply only to its own agent."),
                "{text}"
            );
        }
    }

    #[test]
    fn a_long_list_of_agents_leaves_room_for_the_buttons() {
        let agents: Vec<_> = (0..11)
            .map(|n| agent(&format!("bay-{n}"), "reads only", false, false))
            .collect();
        let (title, detail) = question(&agents, false);
        assert_eq!(title, "Let your 11 agents keep working?");
        assert!(detail.contains("bay-7 ") && !detail.contains("bay-8 "));
        assert!(detail.contains("\nand 3 more\n"));
    }
}
