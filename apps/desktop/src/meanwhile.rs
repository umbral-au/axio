//! Turns that went on, or ended, while no window followed them. The next
//! launch picks them up, lists them and shows each in its chat.
use super::*;
use project::{Chat, Earlier};
use state::State;
use std::time::{Duration, Instant};

// An engine that has not said anything by then is listed as it is.
const PATIENCE: Duration = Duration::from_secs(3);

/// A turn whose project is not open in this window.
pub struct Returned {
    pub root: PathBuf,
    /// Whose worktree the folder is, once that was read.
    pub linked: Option<group::Linked>,
    pub chat: Chat,
}

impl Returned {
    fn pick_up(dir: &Path) -> std::io::Result<Self> {
        let mut chat = Chat::default();
        let (root, continues) = chat.agent.attach(dir)?;
        if continues {
            chat.earlier = Earlier::Waits;
        }
        Ok(Self {
            root,
            linked: None,
            chat,
        })
    }

    pub fn project(&self) -> String {
        if let Some(linked) = &self.linked {
            return linked.label();
        }
        let name = self.root.file_name().unwrap_or(self.root.as_os_str());
        name.to_string_lossy().into_owned()
    }

    /// Reads what the turn did. True if anything changed.
    pub fn pump(&mut self) -> bool {
        self.read(agent::Agent::pump)
    }

    /// Reads all that it did by now, but not past `end`.
    pub fn catch_up(&mut self, end: Instant) {
        self.read(|agent| {
            agent.catch_up(end);
            true
        });
    }

    fn read(&mut self, read: impl FnOnce(&mut agent::Agent) -> bool) -> bool {
        let running = self.chat.agent.running();
        let changed = read(&mut self.chat.agent);
        // No file of this project is open here, so none has unsaved edits.
        let approved = self.chat.agent.approve_unasked(|_| false);
        self.chat.unread |= running && !self.chat.agent.running();
        changed || approved
    }
}

/// The turns found at launch, until they are listed.
pub struct Arrivals {
    turns: Vec<u64>,
    since: Instant,
}

#[cfg(feature = "window-trial")]
impl Arrivals {
    pub fn of(turn: u64) -> Self {
        Self {
            turns: vec![turn],
            since: Instant::now(),
        }
    }
}

// Counts turns by how they stand, the ones that need the user first.
fn summary<'a>(chats: impl Iterator<Item = &'a Chat>) -> String {
    let mut counts = [0; 6];
    for chat in chats {
        let kind = match state::turn(chat) {
            Some(State::NeedsYou) => 0,
            Some(State::Running) => 1,
            Some(State::CantTell) => 5,
            Some(State::Ended { word, .. }) => match word {
                "Done" | "Errors" | "Declined" | "Blocked" => 2,
                "Stopped" => 3,
                _ => 4,
            },
            _ => 4,
        };
        counts[kind] += 1;
    }
    let words = [
        "waiting for your answer",
        "still working",
        "finished",
        "stopped",
        "did not finish",
        "from another version of Axio",
    ];
    let parts: Vec<_> = counts
        .iter()
        .zip(words)
        .filter(|(count, _)| **count > 0)
        .map(|(count, words)| format!("{count} {words}"))
        .collect();
    format!("While Axio was closed: {}.", parts.join(", "))
}

/// Follows every turn in `data` that no window follows. Also counts those
/// that cannot be followed, which stay for a week.
fn find(data: &Path) -> std::io::Result<(Vec<Returned>, usize)> {
    let mut turns = Vec::new();
    let mut unreadable = 0;
    for dir in agent::left(data)? {
        match Returned::pick_up(&dir) {
            Ok(turn) => turns.push(turn),
            Err(_) if agent::expire(&dir) => {}
            Err(_) => unreadable += 1,
        }
    }
    Ok((turns, unreadable))
}

// A folder on a share that is gone can take minutes to answer.
fn name_worktree(root: PathBuf, cx: &mut Context<Axio>) {
    let folder = root.clone();
    let read = cx
        .background_executor()
        .spawn(async move { group::Linked::read(&folder) });
    cx.spawn(async move |this, cx| {
        let Some(linked) = read.await else { return };
        let _ = this.update(cx, |app, cx| {
            for turn in app.returned.iter_mut().filter(|turn| turn.root == root) {
                turn.linked = Some(linked.clone());
            }
            cx.notify();
        });
    })
    .detach();
}

impl Axio {
    /// Follows every turn that no window follows. Call before projects open,
    /// so each turn is in its chat before another can start there.
    pub fn pick_up_turns(&mut self, cx: &mut Context<Self>) {
        let (found, unreadable) = match drafts::data_dir().and_then(|data| find(&data)) {
            Ok(found) => found,
            Err(e) => return self.fail(format!("Could not look for earlier turns. {e}")),
        };
        let turns: Vec<_> = found.iter().map(|t| t.chat.agent.latest_id).collect();
        for turn in &found {
            name_worktree(turn.root.clone(), cx);
        }
        self.returned.extend(found);
        if unreadable > 0 {
            self.fail(format!("{unreadable} of the turns that ran while Axio was closed can’t be read. Their files stay in Axio’s data folder for a week."));
        }
        if !turns.is_empty() {
            self.arrivals = Some(Arrivals {
                turns,
                since: Instant::now(),
            });
        }
    }

    /// Moves the turns of a project that has just opened into its chats.
    pub fn place_turns(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let root = &self.projects[i].root;
        let (here, other) = std::mem::take(&mut self.returned)
            .into_iter()
            .partition(|turn| turn.root == *root);
        self.returned = other;
        for turn in here {
            self.projects[i].place_turn(turn.chat);
        }
        if self.projects[i].work.running() {
            self.watch_work(window, cx);
        }
    }

    /// Whether the work loop still has something to do here.
    pub fn expects_turns(&self) -> bool {
        self.arrivals.is_some() || self.returned.iter().any(|t| t.chat.agent.running())
    }

    /// Whether projects from the last window are still on their way.
    pub fn opening(&self) -> bool {
        self.place.as_ref().is_some_and(drafts::Place::reopening)
            || self.projects.iter().any(|p| p.history.loading)
    }

    /// Says what happened while Axio was closed, once each turn was read and
    /// the projects are open. The list opens unless the user is busy.
    pub fn show_arrivals(&mut self, changed: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(arrivals) = &self.arrivals else {
            return;
        };
        let starting = |c: &Chat| {
            c.agent
                .history
                .last()
                .is_some_and(|a| a.status == "Starting")
        };
        let here = |c: &&Chat| arrivals.turns.contains(&c.agent.latest_id);
        let unread = changed || self.chats().filter(here).any(starting);
        if self.opening() || self.decision_pending(window) {
            return;
        }
        if unread && arrivals.since.elapsed() < PATIENCE {
            return;
        }
        let said = summary(self.chats().filter(here));
        self.arrivals = None;
        // Somebody let agents work on without Axio.
        self.tell_me.leaves(true);
        let idle = !self.covered()
            && self.input.is_none()
            && self.find.surface.is_none()
            && self.editor.text() == self.project().chat().note;
        // A page would hide a question that is on screen already.
        let asks = self.project().chat().agent.asks().is_some();
        if idle && !asks {
            self.tell(said);
            self.toggle_page(page::Page::Activity, window, cx);
        } else {
            self.tell(format!("{said} Open Activity to see them."));
        }
        cx.notify();
    }

    /// Opens the project of a turn that is not in any open one.
    pub fn open_returned(&mut self, turn: u64, window: &mut Window, cx: &mut Context<Self>) {
        let wanted = |r: &Returned| r.chat.agent.latest_id == turn;
        let away = self.returned.iter().find(|r| wanted(r));
        let Some(root) = away.map(|r| r.root.clone()) else {
            // Its project opened after the list was made.
            return self.show_turn(turn, window, cx);
        };
        if !self.open(&root, window, cx) {
            return self.offer_stop(turn, window, cx);
        }
        // The folder can now have another path than when the turn was sent.
        if let Some(n) = self.returned.iter().position(wanted) {
            let chat = self.returned.remove(n).chat;
            self.project_mut().place_turn(chat);
        }
        self.display(window, cx);
        self.show_turn(turn, window, cx);
        self.watch_work(window, cx);
    }

    fn show_turn(&mut self, turn: u64, window: &mut Window, cx: &mut Context<Self>) {
        let holds = |c: &Chat| c.agent.latest_id == turn;
        let mut projects = self.projects.iter().enumerate();
        let found = projects.find_map(|(i, p)| Some((i, p.work.chats.iter().position(holds)?)));
        if let Some((i, n)) = found {
            self.act(Command::Chats(chats::Command::Show(i, n)), window, cx);
        }
    }

    // A turn whose folder is gone can only be stopped from here.
    fn offer_stop(&mut self, turn: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self
            .returned
            .iter()
            .find(|r| r.chat.agent.target() == Some(turn))
        else {
            return;
        };
        let detail = format!(
            "{} could not be opened, so Axio cannot show this chat. Stopping ends the turn now and saves the chat.",
            at.root.display()
        );
        let title = format!("Stop “{}”?", at.chat.label());
        let answer = decision::ask(&title, &detail, vec![("Stop it", ())], window, cx);
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let stop = answer.await.is_some();
            let _ = this.update(cx, |app, cx| {
                app.confirming = false;
                if stop {
                    for returned in &mut app.returned {
                        let _ = returned.chat.agent.stop_target(turn);
                    }
                    app.heard();
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Loads what came before a turn from an earlier window, once its engine
    /// has let go of the chat.
    pub fn read_earlier(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for i in 0..self.projects.len() {
            let p = &mut self.projects[i];
            let root = p.root.clone();
            for chat in &mut p.work.chats {
                let Some(id) = chat.agent.session.clone() else {
                    continue;
                };
                if chat.earlier != Earlier::Waits || chat.agent.running() {
                    continue;
                }
                chat.earlier = Earlier::Reading;
                let turns = chat.agent.history.len();
                let (root, session) = (root.clone(), id.clone());
                let task = cx.background_executor().spawn(async move {
                    let exe = work::executable().map_err(|_| "")?;
                    saved::transcript_selected(&exe, &root, &session, None)
                });
                cx.spawn_in(window, async move |this, cx| {
                    let read = task.await;
                    let _ = this.update_in(cx, |app, window, cx| {
                        app.show_earlier(i, &id, turns, read, window, cx);
                        cx.notify();
                    });
                })
                .detach();
            }
        }
    }

    fn show_earlier(
        &mut self,
        i: usize,
        session: &str,
        turns: usize,
        read: Result<saved::Transcript, &'static str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let p = &mut self.projects[i];
        let Some(n) = p.work.chats.iter().position(|c| {
            c.earlier == Earlier::Reading && c.agent.session.as_deref() == Some(session)
        }) else {
            return;
        };
        let shown = n == p.selected && i == self.index;
        let chat = &mut p.work.chats[n];
        if chat.agent.running() || chat.agent.history.len() != turns {
            // Another turn began, which the copy may have in part.
            chat.earlier = Earlier::Waits;
            return self.watch_work(window, cx);
        }
        let Ok(read) = read else {
            chat.earlier = Earlier::Failed;
            return;
        };
        chat.earlier = Earlier::Shown;
        chat.put_page(read);
        if shown {
            self.editor
                .set_prompts(&self.projects[i].work.chats[n].recall());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::{Mode, tests::*};
    use serde_json::json;
    use std::io::Write;

    fn settled(dir: &Path) -> Returned {
        let mut turn = Returned::pick_up(dir).unwrap();
        // One look is enough once its reader has caught up.
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(5));
            turn.pump();
        }
        turn
    }

    #[test]
    fn every_turn_that_went_on_is_counted_by_what_it_needs() {
        let data = project::fixture();
        let started = json!({"type":"turn.started","session":"bay","version":1});
        let call = json!({"type":"tool_call","call_id":"c","name":"shell","arguments":"{\"command\":\"make\"}"});
        let asks = [
            started.clone(),
            json!({"type":"item.started","id":1,"item":call}),
            json!({"type":"item.completed","id":1,"item":call}),
            json!({"type":"desktop.review","request":1,"call_id":"c","tool":"shell","path":"","preview":"make"}),
        ];
        let review = Some(Mode::Review);
        let (done, engine) = left_behind(&data, review, None, &whole_turn("reef", "High."));
        engine.unlock().unwrap();
        let (cut, engine) = left_behind(&data, review, None, &asks);
        engine.unlock().unwrap();
        std::fs::write(cut.join("answer-1"), "{\"request\":1,\"allow\":true}\n").unwrap();
        let (waits, a) = left_behind(&data, review, Some("bay"), &asks);
        let (alone, b) = left_behind(&data, Some(Mode::Alone), None, &asks);
        let (works, c) = left_behind(&data, Some(Mode::ReadOnly), None, &[started]);
        let (other, d) = left_behind(&data, None, None, &[]);

        let turns: Vec<_> = [&done, &cut, &waits, &alone, &works, &other]
            .map(|dir| settled(dir))
            .into();
        assert_eq!(
            summary(turns.iter().map(|t| &t.chat)),
            "While Axio was closed: 2 waiting for your answer, 1 still working, 1 finished, 1 did not finish, 1 from another version of Axio."
        );
        assert_eq!(
            summary(turns[..1].iter().map(|t| &t.chat)),
            "While Axio was closed: 1 finished."
        );
        // The turn that worked without asking did not answer itself.
        assert!(!alone.join("answer-1").exists());
        assert!(!waits.join("answer-1").exists());
        let unread: Vec<_> = turns.iter().map(|t| t.chat.unread).collect();
        assert_eq!(unread, [true, true, false, false, false, false]);
        assert!(turns[2].chat.earlier == Earlier::Waits);
        assert!(turns[3].chat.earlier == Earlier::Shown);
        assert!(
            turns[1]
                .chat
                .agent
                .activity()
                .contains("an action may have partly run")
        );
        assert_eq!(
            turns[0].project(),
            data.file_name().unwrap().to_str().unwrap()
        );
        end_engines([a, b, c, d]);
    }

    // Directory times can only be set this way on Unix.
    #[cfg(unix)]
    #[test]
    fn a_turn_that_cannot_be_followed_is_counted_for_a_week_and_then_deleted() {
        use std::{os::unix::fs::PermissionsExt, time::SystemTime};
        let data = project::fixture();
        let start = whole_turn("bay", "");
        let (dir, engine) = left_behind(&data, Some(Mode::Review), None, &start);
        // Others can open it, so nothing in it can be trusted.
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o750)).unwrap();
        let aged = |days: u32| {
            let folder = std::fs::File::open(&dir).unwrap();
            let age = days * Duration::from_secs(24 * 60 * 60);
            folder.set_modified(SystemTime::now() - age).unwrap();
        };
        let found = || {
            let (turns, unreadable) = find(&data).unwrap();
            (turns.len(), unreadable)
        };
        aged(8);
        assert_eq!(found(), (0, 1), "its engine is at work");
        assert!(dir.exists());
        engine.unlock().unwrap();
        aged(6);
        assert_eq!(found(), (0, 1));
        aged(8);
        assert_eq!(found(), (0, 0));
        assert!(!dir.exists());
    }

    #[test]
    fn an_action_goes_on_by_itself_only_after_the_user_chose_that() {
        let data = project::fixture();
        let call =
            json!({"type":"desktop.review","request":1,"tool":"shell","path":"","preview":"make"});
        let start = whole_turn("bay", "").swap_remove(0);
        for kept in [false, true] {
            let events = [start.clone(), call.clone()];
            let (dir, engine) = left_behind(&data, Some(Mode::Alone), None, &events);
            if kept {
                std::fs::write(dir.join("keep"), "{\"seen\":0}\n").unwrap();
            }
            let turn = settled(&dir);
            assert_eq!(dir.join("answer-1").exists(), kept);
            assert_eq!(turn.chat.agent.held().is_some(), !kept);
            end_engines([engine]);
        }
    }

    #[test]
    fn a_question_the_user_had_seen_waits_for_them_in_a_project_that_is_not_open() {
        let data = project::fixture();
        let ask = |request: u64| json!({"type":"desktop.review","request":request,"tool":"shell","path":"","preview":"make"});
        let start = whole_turn("bay", "").swap_remove(0);
        // Axio closed with the user's word that the turn may go on, or it
        // crashed and they gave it in the next window. Either way the
        // question that was waiting stays with them, even if this window has
        // not read it yet.
        for (closed, read) in [(true, true), (false, true), (false, false)] {
            let (dir, engine) =
                left_behind(&data, Some(Mode::Alone), None, &[start.clone(), ask(1)]);
            if closed {
                std::fs::write(dir.join("keep"), "{\"seen\":1}\n").unwrap();
            }
            let mut turn = if read {
                settled(&dir)
            } else {
                Returned::pick_up(&dir).unwrap()
            };
            let run = turn.chat.agent.held().or(turn.chat.agent.target()).unwrap();
            assert_eq!(turn.chat.agent.go_on(run).unwrap(), !closed);
            for _ in 0..40 {
                std::thread::sleep(Duration::from_millis(5));
                turn.pump();
            }
            assert!(!dir.join("answer-1").exists(), "it answered for the user");
            assert_eq!(
                summary([&turn.chat].into_iter()),
                "While Axio was closed: 1 waiting for your answer."
            );
            let agent = &mut turn.chat.agent;
            assert_eq!(agent.held(), Some(run));
            // Letting the turn go on brings the question to the front.
            assert_eq!(agent.pending_review().unwrap().1.open, !closed);
            agent.show_review(run, 1, true);
            assert!(agent.decide(run, 1, true));
            assert!(dir.join("answer-1").exists());
            // Later ones were covered when the user let it work on.
            let mut record = std::fs::OpenOptions::new()
                .append(true)
                .open(dir.join("record"))
                .unwrap();
            writeln!(record, "{}", ask(2)).unwrap();
            for _ in 0..40 {
                std::thread::sleep(Duration::from_millis(5));
                turn.pump();
            }
            assert!(dir.join("answer-2").exists(), "it stopped working alone");
            end_engines([engine]);
        }
    }

    #[test]
    fn a_turn_with_a_task_list_comes_back_once() {
        use saved::{Cursor, Part, Transcript};
        let call = json!({"type":"tool_call","call_id":"c","name":"update_tasks","arguments":"{}"});
        let result = json!({"type":"tool_result","call_id":"c","status":"done","output":""});
        let mut events = whole_turn("bay", "High.");
        events.splice(
            1..1,
            [
                json!({"type":"item.started","id":2,"item":call}),
                json!({"type":"item.completed","id":2,"item":call}),
                json!({"type":"item.started","id":3,"item":result}),
                json!({"type":"item.completed","id":3,"item":result}),
            ],
        );
        events.last_mut().unwrap()["items"] = 3.into();
        let data = project::fixture();
        let (dir, engine) = left_behind(&data, Some(Mode::Review), None, &events);
        engine.unlock().unwrap();
        let mut chat = settled(&dir).chat;
        assert!(chat.agent.history[0].complete());
        assert_eq!(chat.agent.history[0].tools.len(), 1);
        let ask = |text: &str| Part::Question(text.into());
        let last = Cursor {
            page: 1,
            pages: 1,
            snapshot: "s".into(),
        };
        let row = "- `update_tasks` · done\n\nHigh.".into();
        let saved = vec![ask("is it low?"), ask("check the tide"), Part::Reply(row)];
        let run = dir.file_name().unwrap().to_str().unwrap().to_owned();
        chat.put_page(Transcript {
            turns: vec![None, Some(run.clone()), Some(run)],
            ..Transcript::unnamed(saved, last)
        });
        let above: Vec<_> = chat.saved_parts().map(|(_, part)| part).collect();
        assert_eq!(above, [&ask("is it low?")]);
    }

    #[cfg(unix)]
    #[test]
    fn a_message_that_did_not_arrive_while_closing_is_labelled_on_restart() {
        let prompt = format!(
            "check the tide\n{}\nnear the reef",
            "both shores ".repeat(512)
        );
        for (state, begun) in [
            ("not_arrived", false),
            ("not_arrived", true),
            ("unknown", false),
            ("unknown", true),
        ] {
            let root = project::fixture();
            let data = root.join("data");
            let who = harbour();
            let start = json!({"type":"turn.started","session":"bay","version":1});
            let starting = if begun {
                format!("{}\n", json!({"type":"agent.starting","name":"Harbour"}))
            } else {
                String::new()
            };
            let receipt = json!({"type":"agent.delivery","message":who.message,"state":state});
            let cmd = stand_in(
                &root,
                &format!(
                    "echo held > \"$run/lock\"; printf '%s\\n' '{start}' '{starting}{receipt}'; exit 1"
                ),
            );
            let mut chat = Chat::default();
            chat.agent
                .start_other(cmd, Mode::Review, who, prompt.as_str())
                .unwrap();
            chat.agent.ask(true);
            let end = Instant::now() + Duration::from_secs(10);
            while chat.agent.running() {
                chat.agent.catch_up(end);
                assert!(Instant::now() < end);
                std::thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(chat.agent.undelivered, state == "not_arrived");
            chat.agent.leave();
            drop(chat);

            let (mut found, unreadable) = find(&data).unwrap();
            assert_eq!((found.len(), unreadable), (1, 0));
            let mut turn = found.pop().unwrap();
            while turn.chat.agent.running() {
                turn.catch_up(end);
                assert!(Instant::now() < end);
                std::thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(turn.chat.take_back(), None);
            assert!(!turn.chat.has_draft());
            let blocks = crate::transcript::blocks(&turn.chat, true);
            let text: Vec<_> = blocks.iter().map(|b| b.text()).collect();
            let at = text.iter().position(|line| line == &prompt).unwrap();
            assert_eq!(text.iter().filter(|line| **line == prompt).count(), 1);
            let labels = text[at + 1..].join("\n");
            if state == "not_arrived" {
                assert_eq!(text[at + 1], "Didn’t arrive.", "{labels}");
                assert!(
                    !labels.contains("Incomplete reply")
                        && !labels.contains("middle of its work")
                        && !labels.contains("partly run")
                        && !labels.contains("A command of this agent may still be running."),
                    "{labels}"
                );
            } else {
                assert!(
                    labels.contains("lost touch") && labels.contains("can’t tell"),
                    "{labels}"
                );
                assert!(!labels.contains("Didn’t arrive."));
                assert_eq!(
                    labels.contains("A command of this agent may still be running."),
                    begun,
                    "{labels}"
                );
            }
        }
    }

    #[test]
    fn a_turn_of_another_agent_comes_back_with_its_question_and_can_be_stopped() {
        use crate::agent::tests::left_by_other;
        let started = json!({"type":"turn.started","session":"bay","version":1});
        let review = json!({"type":"desktop.review","request":1,"tool":"agent","kind":"run","title":"Run a command","action":"make tidy","outside":false,"repeat":false,"note":false});
        let question = json!({"type":"desktop.question","request":1,"questions":[
            {"text":"Which table?","options":[{"label":"The long one"},{"label":"The short one"}],"many":false,"free":false}
        ]});
        for (mode, asks) in [
            (Mode::Review, &review),
            (Mode::Alone, &question),
            (Mode::ReadOnly, &question),
        ] {
            let data = project::fixture();
            let (dir, engine) =
                left_by_other(&data, mode, Some("bay"), &[started.clone(), asks.clone()]);
            // The user quit with the choice that it may go on.
            std::fs::write(dir.join("keep"), "{\"seen\":1}\n").unwrap();
            let (mut found, unreadable) = find(&data).unwrap();
            assert_eq!((found.len(), unreadable), (1, 0));
            let mut turn = found.remove(0);
            turn.catch_up(Instant::now() + Duration::from_secs(5));
            assert!(turn.chat.earlier == Earlier::Waits);
            assert!(turn.chat.agent.asks().is_some(), "{asks}");
            assert_eq!(turn.chat.answers(), "Harbour");
            assert_eq!(
                summary([&turn.chat].into_iter()),
                "While Axio was closed: 1 waiting for your answer."
            );
            assert!(!dir.join("answer-1").exists(), "it answered for the user");

            // It goes to its chat, which this window opened from the saved ones.
            let mut p = project::Project::default();
            let row = saved::Saved {
                id: "bay".into(),
                key: drafts::fingerprint(b"bay"),
                title: String::new(),
                turns: 1,
                state: "ready",
                modified: String::new(),
                agent: Some(crate::agents::Other {
                    id: "harbour-1".into(),
                    name: "Harbour".into(),
                }),
            };
            let at = p.restore(row, Vec::new());
            assert_eq!(p.place_turn(turn.chat), at);
            let agent = &mut p.work.chats[at].agent;
            assert!(agent.running() && agent.asks().is_some());
            let run = agent.target().unwrap();
            assert!(agent.stop_target(run).unwrap() && dir.join("stop").exists());
            drop(engine);
            let end = Instant::now() + Duration::from_secs(5);
            while agent.running() {
                agent.catch_up(end);
                assert!(Instant::now() < end, "it did not end");
            }
            assert!(agent.asks().is_none());
            assert!(!dir.join("answer-1").exists());
        }
    }
}
