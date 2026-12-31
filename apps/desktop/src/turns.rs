//! A turn: ask, stop, answer what an agent wants to do.
use super::*;
use rules::{On, OnField, OnList, OnPage, Rules};

mod decline;
pub mod plan;
pub(crate) mod queue;
pub mod stop;
pub(crate) use decline::Decline;

#[derive(Clone)]
pub enum Command {
    Files(turn_files::Action, u64),
    Ask,
    ReviewAction(u64, u64, bool),
    DecideAction(u64, u64, bool),
    AllowInChat(u64, u64),
    /// Turn, request, question and option.
    ChooseOption(u64, u64, usize, usize),
    TurnQuestion(u64, u64, usize, bool),
    AnswerQuestions(u64, u64, usize, bool),
    MakeRoom,
    ForgetAllowed,
    TogglePlan,
    DeclineNote(u64, u64),
    SendDecline(u64, u64),
    /// Asks before it stops the turn, or keeps back the next message.
    Stop,
    /// Stops the turn at once, for a click on Stop.
    StopNow,
    Access,
    WebSearch,
    GoOn(u64),
}

impl areas::Act for Command {
    fn rules(&self, open: &rules::Open) -> Rules {
        Rules {
            list: match self {
                // Somebody can be writing in it. Stop asks above it.
                Command::DeclineNote(..) | Command::Stop => OnList::Stays,
                _ => OnList::Closes,
            },
            page: match self {
                Command::Ask => OnPage::Ends,
                Command::Stop if open.over => OnPage::Stays,
                _ => OnPage::Closes,
            },
            #[cfg(any(test, feature = "voice-local"))]
            stops_reply: matches!(self, Command::Ask | Command::Stop | Command::StopNow),
            field: match self {
                // It uses what the text field in the sidebar holds.
                Command::Ask | Command::Stop => OnField::Stays,
                _ => OnField::Clears,
            },
            once: matches!(
                self,
                Command::DecideAction(..)
                    | Command::AllowInChat(..)
                    | Command::AnswerQuestions(..)
                    | Command::ReviewAction(..)
                    | Command::Stop
                    | Command::StopNow
            ),
            acts: matches!(self, Command::Ask | Command::DecideAction(.., false))
                .then_some(On::Chat),
            ..Rules::default()
        }
    }

    fn icon(&self) -> ui::Icon {
        match self {
            Command::Access => ui::Icon::Chat,
            _ => ui::Icon::Search,
        }
    }

    fn ready(&self, app: &mut Axio, window: &mut Window, cx: &mut Context<Axio>) -> Option<Held> {
        match self {
            Command::SendDecline(run, request) => {
                app.confirm_decline(*run, *request, window, cx);
                return None;
            }
            Command::DeclineNote(run, request) => {
                if app.decision_pending(window) {
                    return None;
                }
                if app.decline_target(*run, *request).is_none() {
                    app.tell("This request is no longer waiting.");
                    cx.notify();
                    return None;
                }
            }
            // A page closes for Stop. What is open in front of it goes too, or it
            // would stay on screen without the keyboard.
            Command::Stop if app.page.is_some() && !rules::Open::now(app).over => {
                if app.picker.is_some() {
                    app.dismiss_picker(window, cx);
                }
                if app.input.is_some() {
                    app.cancel_field(window, cx);
                }
            }
            #[cfg(feature = "voice-local")]
            Command::Ask
                if app.voice_controls
                    && app.input.is_none()
                    && !work::scripted()
                    && !app.agent_draft_ready() =>
            {
                app.tell("Agent sends need an enabled, idle draft.");
                app.end_earlier_send();
                return None;
            }
            _ => {}
        }
        Some(Held::default())
    }
}

pub struct Here;

impl areas::Area for Here {}

impl Axio {
    pub fn run_turns(&mut self, cmd: Command, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            Command::SendDecline(..) => unreachable!(),
            Command::DeclineNote(run, request) => {
                if let Some(back) = self.leave_list(window, cx) {
                    self.show_list(Decline { run, request }, "", back, window, cx);
                }
            }
            Command::GoOn(turn) => {
                let free = !self.decision_pending(window);
                let agent = &mut self.project_mut().chat_mut().agent;
                match free.then(|| agent.go_on(turn)) {
                    Some(Ok(true)) => {
                        let waits = agent.asks().is_some();
                        self.tell(if waits {
                            "This question waits for you. After it, this turn works without asking."
                        } else {
                            "This turn works without asking from its next question on."
                        });
                        self.watch_work(window, cx);
                    }
                    Some(Err(_)) => self.fail(
                        "Axio couldn’t read what this turn has asked, so it still waits. Try again.",
                    ),
                    _ => {}
                }
            }
            Command::Files(action, run) => self.turn_files(action, run, window, cx),
            Command::Ask if self.input == Some(Field::Rename) => self.apply_title(window, cx),
            Command::Ask if self.input.is_some() => self.cancel_field(window, cx),
            Command::Ask if self.index == 0 => self.pick(false, window, cx),
            // The key that sends also queues, and says when that goes out.
            Command::Ask if self.project().chat().agent.running() => {
                self.act(
                    crate::Command::Prompt(prompt::Command::QueueFollowUp),
                    window,
                    cx,
                );
            }
            Command::Ask => self.confirm_agent(window, cx),
            Command::ReviewAction(id, request, open) => {
                self.project_mut()
                    .chat_mut()
                    .agent
                    .show_review(id, request, open);
            }
            Command::DecideAction(id, request, allow) => {
                self.review_action(id, request, allow, window, cx);
            }
            Command::AllowInChat(id, request) => self.allow_command(id, request, window, cx),
            Command::ChooseOption(run, request, page, at) => {
                self.choose_option(run, request, page, at)
            }
            Command::TurnQuestion(run, request, page, next) => {
                self.turn_question((run, request, page), next, window, cx);
            }
            Command::AnswerQuestions(run, request, page, send) => {
                self.answer_questions((run, request, page), send, window, cx);
            }
            Command::MakeRoom => self.make_room(),
            Command::TogglePlan => {
                self.strip_scroll.set_offset(Default::default());
                let last = self.project_mut().chat_mut().agent.history.last_mut();
                if let Some(other) = last.and_then(|answer| answer.other.as_mut()) {
                    other.plan_open = !other.plan_open;
                }
            }
            Command::ForgetAllowed => {
                self.project_mut().chat_mut().agent.forget_allowed();
                self.tell("This chat asks before every command again.");
            }
            Command::Stop | Command::StopNow => {
                // A Return that still waits in a list opens nothing after this.
                if let Some(picker) = &mut self.picker {
                    picker.pending_open = None;
                }
                let agent = &self.project().chat().agent;
                let running = agent.running();
                if let Some(id) = agent.target() {
                    match cmd {
                        Command::StopNow => self.stop_now(id, window),
                        _ => self.confirm_stop(id, window, cx),
                    }
                } else if self.project_mut().chat_mut().pause_queue() {
                    self.tell("Queue paused. Nothing was sent.");
                } else if running {
                    self.tell("This turn is stopping already.");
                } else if self.projects.iter().any(|p| p.work.running()) {
                    self.tell("This chat is idle. Open Agent activity to find the running turn.");
                } else {
                    self.tell("No turn is running.");
                }
            }
            Command::Access => self.choose_access(window, cx),
            Command::WebSearch => self.choose_web_search(window, cx),
        }
    }
}
