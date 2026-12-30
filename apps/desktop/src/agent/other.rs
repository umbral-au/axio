//! The turn of another agent, as its record tells it. The engine's `agent`
//! module lists every event. Another program wrote what is in them, so each
//! text is cleaned and cut before it is kept, and nothing in it is followed.
use super::*;

mod notices;

/// How many notices, limits and names of running work are kept.
const FEW_LINES: usize = 20;
/// The longest line another agent can add, in characters.
const LINE: usize = 500;
const TARGET: usize = 80;
const ADDRESS: usize = 200;
/// The steps a plan can have on screen.
const PLAN: usize = 200;
/// More steps of a plan than this fold the finished ones.
pub const LONG_PLAN: usize = 8;
/// A limit is worth a line from here on, in percent.
const NEARLY: u64 = 80;
/// A turn whose record is silent for this long says so.
const QUIET: u64 = 120;
/// A start that takes longer shows its time.
const SLOW: u64 = 10;

/// What another agent's turn adds to an answer. All of it shows in some way,
/// so a change of anything draws the conversation again.
#[derive(Default, Debug, Hash)]
pub struct Other {
    pub name: String,
    /// Stands for the agent, whatever its name is.
    pub(super) id: String,
    /// Which program it is, such as `codex`.
    pub(super) kind: String,
    /// What the agent can do, which is all that Axio goes by.
    pub can: Can,
    pub models: Vec<Model>,
    pub plan: Vec<Task>,
    /// The user wants to see the finished steps of a long plan.
    pub whole_plan: bool,
    /// The list above the message box is open.
    pub plan_open: bool,
    /// What still runs after the agent's answer.
    pub waits: Vec<String>,
    pub notices: Vec<String>,
    /// What the user told the agent while it worked.
    pub words: Vec<Word>,
    /// What came of the message itself.
    pub message: Option<Delivery>,
    limits: Vec<Limit>,
    /// The user said no to something that may have run in part by then.
    pub(super) late_no: bool,
    /// What was asked and not agreed to so far, whether the user said no or
    /// the agent took it back.
    pub(super) asked: BTreeSet<u64>,
    /// The latest of them, if the answer was a yes. It counts as one only when
    /// the next question comes, since the agent can still have taken it back.
    pub(super) agreed: Vec<u64>,
    /// The commands that the user said no to, in whichever window, until the
    /// chat has taken back that they are allowed.
    pub(super) refused: Vec<asks::Refused>,
    // The number of the latest question that this version cannot show.
    unshown: Option<u64>,
    // The number of the latest item.
    last: u64,
    // The saved chat has more of the turn: text that found no more room here,
    // or an action that belongs to no step.
    pub(super) cut: bool,
    failure: Option<Failure>,
}

#[derive(Clone, Copy, Default, Debug, Hash, PartialEq)]
pub struct Can {
    pub resume: bool,
    pub steer: bool,
    pub pictures: bool,
    pub plan: bool,
    pub effort: bool,
    pub reasons: bool,
    pub usage: bool,
    pub read_only: bool,
}

#[derive(Clone, Debug, Hash, PartialEq)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub efforts: Vec<String>,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq)]
pub enum Progress {
    Open,
    Active,
    Done,
}

/// One step of the agent's plan.
#[derive(Clone, Debug, Hash, PartialEq)]
pub struct Task {
    pub text: String,
    pub progress: Progress,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq)]
pub enum Delivery {
    Arrived,
    NotArrived,
    Unknown,
}

/// A word from the user to an agent at work.
#[derive(Clone, Debug, Hash)]
pub struct Word {
    pub(super) number: u64,
    /// The question that it answers, which `text` then has as well.
    pub answers: Option<u64>,
    pub text: String,
    pub state: Delivery,
    // The latest item when the agent got it.
    pub(super) after: u64,
}

/// A helper that the agent gave some of its work.
#[derive(Clone, Debug, Hash, PartialEq)]
pub struct Helper {
    pub id: String,
    pub name: String,
    /// Whether the conversation lists its steps.
    pub open: bool,
}

#[derive(Debug, Hash)]
struct Limit {
    name: String,
    used: Option<u64>,
    resets: Option<u64>,
}

/// Why a turn failed, in the words of the turn's process.
#[derive(Debug, Hash)]
struct Failure {
    cause: String,
    error: String,
    next: String,
}

impl Can {
    fn read(v: &Value) -> Self {
        let can = |key: &str| v[key] == true;
        Self {
            resume: can("resume"),
            steer: can("steer"),
            pictures: can("pictures"),
            plan: can("plan"),
            effort: can("effort"),
            reasons: can("reasons"),
            usage: can("usage"),
            read_only: can("read_only"),
        }
    }
}

impl Delivery {
    fn read(v: &Value) -> Result<Self, ()> {
        match v.as_str() {
            Some(status::ARRIVED) => Ok(Self::Arrived),
            Some(status::NOT_ARRIVED) => Ok(Self::NotArrived),
            Some(status::UNKNOWN) => Ok(Self::Unknown),
            _ => Err(()),
        }
    }
}

impl Helper {
    pub(super) fn read(actor: &Value) -> Option<Self> {
        let id = actor["id"].as_str().filter(|id| id.len() <= LINE)?;
        let name = one_line(actor["name"].as_str().unwrap_or_default(), 60);
        Some(Self {
            id: id.into(),
            name,
            open: false,
        })
    }

    /// The helper in a sentence, with the name its agent gave it.
    pub fn label(&self) -> String {
        match self.name.as_str() {
            "" => "A helper".into(),
            name => format!("Helper “{name}”"),
        }
    }
}

pub(super) fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn line(v: &Value) -> String {
    one_line(v.as_str().unwrap_or_default(), LINE)
}

/// The places outside the folder that a step or an action names, on a line.
/// At most `most` of them, each of at most `long` characters.
pub(super) fn places(v: &Value, most: usize, long: usize) -> String {
    let all = list(v);
    let named = all.iter().filter_map(Value::as_str);
    let named = named.map(|place| one_line(place, long));
    let shown: Vec<_> = named.filter(|place| !place.is_empty()).take(most).collect();
    match all.len().saturating_sub(shown.len()) {
        _ if shown.is_empty() => String::new(),
        0 => shown.join(", "),
        more => format!("{} and {more} more", shown.join(", ")),
    }
}

impl Other {
    pub(super) fn new(agent: &run::Who) -> Self {
        Self {
            name: agent.name.clone(),
            id: agent.id.clone(),
            kind: agent.kind.clone(),
            ..Self::default()
        }
    }

    /// How far the plan is, unless there is none.
    pub fn progress(&self) -> Option<(usize, usize)> {
        let done = |task: &&Task| task.progress == Progress::Done;
        let count = self.plan.iter().filter(done).count();
        (!self.plan.is_empty()).then_some((count, self.plan.len()))
    }

    /// The rows of a plan. The finished steps of a long one share the first.
    pub fn plan_rows(&self) -> Vec<Task> {
        let done = |task: &Task| task.progress == Progress::Done;
        let count = self.plan.iter().filter(|task| done(task)).count();
        if self.plan.len() <= LONG_PLAN || count < 2 || self.whole_plan {
            return self.plan.clone();
        }
        let folded = Task {
            text: format!("{count} done steps"),
            progress: Progress::Done,
        };
        let rest = self.plan.iter().filter(|task| !done(task)).cloned();
        std::iter::once(folded).chain(rest).collect()
    }

    /// The step the agent is at, or the next one.
    pub fn at(&self) -> Option<&str> {
        let first = |progress| self.plan.iter().find(|task| task.progress == progress);
        let task = first(Progress::Active).or_else(|| first(Progress::Open))?;
        Some(&task.text)
    }

    /// The limits that are nearly used up, each in a few words.
    pub fn limits(&self) -> Vec<String> {
        let near = |limit: &Limit| {
            let used = limit.used.filter(|used| *used >= NEARLY)?;
            Some(format!("{}: {used}% used", limit.name))
        };
        self.limits.iter().filter_map(near).collect()
    }

    // When the last limit starts over that can be used up, if the agent said
    // that of each. The time of another one would be wrong.
    fn resets(&self) -> Option<u64> {
        let full = |limit: &&Limit| limit.used.is_none_or(|used| used >= 100);
        let resets = self.limits.iter().filter(full).map(|limit| limit.resets);
        resets.collect::<Option<Vec<_>>>()?.into_iter().max()
    }

    /// Why a turn that did not complete ended, and what to do next.
    pub(super) fn cause(&self, status: &str, hint: Option<&'static str>) -> String {
        let name = &self.name;
        let Some(failure) = &self.failure else {
            return match status {
                UNSURE => {
                    "Something may still run, so check the project before you send another message."
                        .into()
                }
                "Could not start" => hint.map_or_else(
                    || format!("Axio could not start {name}, so nothing was sent."),
                    Into::into,
                ),
                "Incomplete reply" | "Engine failed" => {
                    let words = format!("Axio lost touch with {name} in the middle of its work.");
                    format!("{words} {PARTLY}")
                }
                _ => super::cause(status, None, hint).into(),
            };
        };
        // The turn's process ended it for a reason of its own, and says which.
        if matches!(status, "Stopped" | UNSURE) {
            return [&*failure.error, &failure.next].join(" ").trim().into();
        }
        let mut said = match failure.cause.as_str() {
            cause::NOT_INSTALLED => format!("{name} isn’t on this computer."),
            cause::TOO_OLD => format!("This version of {name} is too old for Axio."),
            cause::NOT_SIGNED_IN => format!("{name} isn’t signed in."),
            cause::START_TIMEOUT => format!("{name} didn’t start in time."),
            cause::SILENT | cause::CRASHED => {
                format!("{name} ended in the middle of its work. {PARTLY}")
            }
            cause::PROTOCOL => {
                format!("{name} sent something Axio couldn’t read, so Axio stopped it.")
            }
            cause::LIMIT => {
                let when = match self.resets() {
                    Some(at) => clock(at).map(|at| format!(" It starts over {at}.")),
                    None => Some(" The agent doesn’t say when it starts over.".into()),
                };
                let when = when.unwrap_or_default();
                format!("Your {name} limit is used up.{when}")
            }
            cause::CONVERSATION_LOST => {
                format!("{name} no longer has this conversation. The text here is still saved.")
            }
            cause::CANNOT_READ_ONLY => format!("{name} can’t promise Read only."),
            cause::FOLDER_BUSY => "Another turn is at work in this folder.".into(),
            cause::TOO_LARGE => format!("This message is too large for {name}."),
            cause::PROGRAM_CHANGED => {
                format!("The program that runs as {name} is not the one you allowed.")
            }
            _ if failure.error.is_empty() => format!("{name} gave up without a reason."),
            _ => format!("{name} could not finish: {}", failure.error),
        };
        // Said only with the proof for it.
        said.push_str(match self.message {
            Some(Delivery::NotArrived) => " Nothing was sent.",
            Some(Delivery::Unknown) => " Axio can’t tell whether your message arrived.",
            _ => "",
        });
        if !failure.next.is_empty() {
            said.push(' ');
            said.push_str(&failure.next);
        }
        said
    }
}

/// Stands for an approved action that belongs to no step.
pub(super) fn loose(request: u64) -> String {
    format!("request {request}")
}

// What the turn's process says when it could not use an answer. It then asks
// the same again, so nobody has to hear that the first question is gone.
const AGAIN: &str = "Axio could not use an answer, so nothing was allowed. It asks again.";
const PARTLY: &str = "The last step may have partly run, so check Changes.";
const NO_ROOM: &str = "The agent wrote more than Axio shows of one turn.";

/// The time of day where the user is, with the day unless that is today.
#[cfg(unix)]
fn clock(seconds: u64) -> Option<String> {
    let local = |seconds: u64| {
        let at = libc::time_t::try_from(seconds).ok()?;
        let mut parts = std::mem::MaybeUninit::<libc::tm>::uninit();
        // SAFETY: both pointers are valid, and `localtime_r` fills `parts`
        // whole unless it returns null.
        unsafe {
            (!libc::localtime_r(&at, parts.as_mut_ptr()).is_null()).then(|| parts.assume_init())
        }
    };
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    let (at, now) = (local(seconds)?, local(now.ok()?.as_secs())?);
    let time = format!("at {:02}:{:02}", at.tm_hour, at.tm_min);
    if (at.tm_year, at.tm_yday) == (now.tm_year, now.tm_yday) {
        return Some(time);
    }
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let month = MONTHS.get(usize::try_from(at.tm_mon).ok()?)?;
    Some(format!("on {} {month} {time}", at.tm_mday))
}
#[cfg(not(unix))]
fn clock(_: u64) -> Option<String> {
    None
}

// The words of Axio's own steps for what another agent did. One that is
// something else has the name its agent gives it.
fn called(kind: &Value) -> &'static str {
    match kind.as_str() {
        Some(item::READ) => "Read file",
        Some(item::SEARCH) => "Search files",
        Some(item::EDIT) => "File change",
        Some(item::RUN) => "Command",
        Some(item::WEB) => "Web page",
        _ => "",
    }
}

impl Step {
    /// What it is, in the words a conversation has for it.
    pub fn says(&self) -> &str {
        if self.title.is_empty() || !self.name.is_empty() && !self.target.is_empty() {
            self.name
        } else {
            &self.title
        }
    }

    /// Whether another agent did it.
    pub fn foreign(&self) -> bool {
        !self.title.is_empty()
    }

    fn doing(&self) -> &'static str {
        match self.name {
            "Read file" => "Reading a file",
            "Search files" => "Searching",
            "File change" => "Changing a file",
            "Command" => "Running a command",
            "Web page" => "Opening a page",
            _ => "Working",
        }
    }
}

impl Answer {
    /// Who answers.
    pub fn who(&self) -> &str {
        self.other.as_ref().map_or("Axio", |other| &other.name)
    }

    /// Takes in one line of another agent's record. Unlike a turn of Axio's
    /// own, it goes on while a question is open. What Axio itself wrote has to
    /// be right, or the turn cannot be relied on. What only decorates the turn
    /// is left out instead.
    pub(super) fn other_event(&mut self, v: &Value, kind: EventName) -> Result<(), ()> {
        match kind {
            EventName::TurnStarted if v["version"] == VERSION && self.session.is_none() => {
                self.session = Some(session(v).ok_or(())?);
                return Ok(());
            }
            EventName::TurnEnded if self.session.is_some() && self.ended.is_none() => {
                self.ended = Some(v["outcome"].as_str().ok_or(())?.to_owned());
                self.stop = stop(&v["stop"]);
                self.settle_reply(Delivery::Arrived);
                self.unask();
                self.other_mut().waits.clear();
                self.status = "Thinking";
                return Ok(());
            }
            EventName::Result => return self.other_result(v),
            _ if self.session.is_none() => return Err(()),
            EventName::TurnStarted | EventName::TurnEnded => return Err(()),
            // The process still tells what became of the agent, whose own
            // events count no more.
            EventName::ItemStarted
            | EventName::ItemUpdated
            | EventName::ItemDelta
            | EventName::ItemCompleted
                if self.ended.is_some() => {}
            EventName::ItemStarted
            | EventName::ItemUpdated
            | EventName::ItemDelta
            | EventName::ItemCompleted => {
                self.other_item(v, kind)?;
            }
            EventName::AgentStarting => {
                self.status = "Starting";
                if self.read_only && self.other_mut().kind == "claude" {
                    self.other_mut().told(
                        "Claude Code keeps to Read only itself. Your organisation’s managed hooks can still run.".into(),
                    );
                }
            }
            EventName::AgentReady => self.other_ready(v),
            EventName::AgentCan => self.other_mut().can = Can::read(&v["can"]),
            EventName::AgentPlan => {
                let tasks = list(&v["steps"]).iter().take(PLAN).map(|step| Task {
                    text: line(&step["text"]),
                    progress: match step["state"].as_str() {
                        Some(status::DONE) => Progress::Done,
                        Some(status::ACTIVE) => Progress::Active,
                        _ => Progress::Open,
                    },
                });
                self.other_mut().plan = tasks.filter(|task| !task.text.is_empty()).collect();
            }
            EventName::AgentWaiting => {
                let work = list(&v["for"]).iter().map(|work| line(&work["title"]));
                self.other_mut().waits = work
                    .filter(|title| !title.is_empty())
                    .take(FEW_LINES)
                    .collect();
            }
            EventName::AgentUsage => self.usage = self.other_mut().usage(v),
            EventName::AgentLimit => {
                let limit = Limit {
                    name: line(&v["name"]),
                    used: v["used_percent"].as_u64().map(|used| used.min(100)),
                    resets: v["resets_at"].as_u64(),
                };
                let limits = &mut self.other_mut().limits;
                match limits.iter().position(|known| known.name == limit.name) {
                    Some(at) => limits[at] = limit,
                    None if limits.len() < FEW_LINES => limits.push(limit),
                    None => {}
                }
            }
            EventName::DesktopReview if self.ended.is_none() => self.other_review(v)?,
            EventName::DesktopQuestion if self.ended.is_none() => {
                let next = self.number(v)?;
                let asked = Questions::read(v, next, self.who())?;
                if asked.all.iter().any(|it| it.text.is_empty()) {
                    self.other_mut().unshown = Some(next);
                } else {
                    self.questions = Some(asked);
                }
            }
            EventName::DesktopReview | EventName::DesktopQuestion => return Err(()),
            EventName::RequestWithdrawn => self.withdrawn(v["request"].as_u64().ok_or(())?),
            EventName::AgentNotice if v["axio"] == true => self.other_mut().told(line(&v["text"])),
            EventName::AgentNotice => self.other_mut().reported(line(&v["text"])),
            EventName::AgentDelivery => {
                let state = Delivery::read(&v["state"])?;
                let other = self.other_mut();
                match v["steer"].as_u64() {
                    None if v["message"].is_string() => other.message = Some(state),
                    None => return Err(()),
                    Some(number) => match other
                        .words
                        .iter_mut()
                        .find(|w| w.answers.is_none() && w.number == number)
                    {
                        Some(word) => word.state = state,
                        None => other.words.push(Word {
                            number,
                            answers: None,
                            text: String::new(),
                            state,
                            after: other.last,
                        }),
                    },
                }
            }
            _ => {}
        }
        if self.ended.is_none() && kind != EventName::AgentStarting {
            self.status = self.doing();
        }
        Ok(())
    }

    fn late_no(&self) -> bool {
        self.other.as_ref().is_some_and(|other| other.late_no)
    }

    pub(super) fn other_mut(&mut self) -> &mut Other {
        self.other.get_or_insert_default()
    }

    // What the agent does now. Several steps can run at once.
    fn doing(&self) -> &'static str {
        if self.waits() {
            return "Needs you";
        }
        let other = self.other.as_ref();
        if other.is_some_and(|other| !other.waits.is_empty()) {
            return "Waiting";
        }
        let runs = |step: &&Step| step.result.is_empty() && !step.held;
        if let Some(step) = self.tools.iter().rev().find(runs) {
            return step.doing();
        }
        let last = other.map(|other| other.last);
        match self.messages.last() {
            Some((id, _)) if *id == last => "Responding",
            _ => "Thinking",
        }
    }

    // Only one question is open at a time, and each has the next number,
    // whatever it is about.
    fn number(&mut self, v: &Value) -> Result<u64, ()> {
        let next = self.last_request.checked_add(1).ok_or(())?;
        if self.waits() || v["request"] != next {
            return Err(());
        }
        self.settle_reply(Delivery::Arrived);
        self.last_request = next;
        let other = self.other_mut();
        for what in std::mem::take(&mut other.agreed) {
            other.asked.remove(&what);
        }
        Ok(next)
    }

    fn other_review(&mut self, v: &Value) -> Result<(), ()> {
        let next = self.number(v)?;
        let other = self.other.as_ref().ok_or(())?;
        let mut review = Review::of_other(v, next, &self.root, other)?;
        if let Some(step) = self.tools.iter_mut().find(|step| {
            let call = review.call.as_ref();
            call == Some(&step.call_id) && step.result.is_empty()
        }) {
            step.held = true;
        }
        if review.tried() {
            self.approved.extend(review.action());
        }
        let command = review.command().map(|it| it.mark());
        if let Some(asks) = &mut review.other {
            let asked = &mut self.other_mut().asked;
            asks.again = !asked.insert(asks.what);
            asks.doubted = command.is_some_and(|it| !asked.insert(it));
        }
        self.review = Some(review);
        Ok(())
    }

    // The agent went on without an answer. One that came too late did nothing.
    fn withdrawn(&mut self, request: u64) {
        if request != self.last_request {
            return;
        }
        let other = self.other_mut();
        other.agreed.clear();
        if other.unshown == Some(request) {
            return;
        }
        let tried = self.review.as_ref().is_some_and(Review::tried);
        let review = self.review.as_ref().and_then(|it| it.other.as_ref());
        let asked = self.questions.take().map(|asked| asked.who);
        let who = review.map(Asks::who).or(asked);
        let late = who.is_none();
        let who = who.unwrap_or_else(|| self.who().to_owned());
        let call = self.review.take().and_then(|review| review.call);
        for step in &mut self.tools {
            if call.as_ref() == Some(&step.call_id) {
                step.held = false;
            }
        }
        if !tried {
            self.approved.remove(&loose(request));
        }
        let stopped = self.stopped;
        let other = self.other_mut();
        let answer = |word: &&mut Word| word.answers == Some(request);
        if let Some(word) = other.words.iter_mut().rev().find(answer) {
            // It stands beside the answer itself.
            word.state = Delivery::NotArrived;
        } else if !stopped && other.notices.last().is_none_or(|last| last != AGAIN) {
            other.told(if late {
                format!("{who} had stopped asking before your answer arrived.")
            } else {
                format!("{who} no longer asks for this.")
            });
        }
    }

    fn other_ready(&mut self, v: &Value) {
        let models = list(&v["models"]).iter().filter_map(|model| {
            let efforts = list(&model["efforts"]).iter().filter_map(Value::as_str);
            let id = model["id"].as_str()?;
            Some(Model {
                id: id.into(),
                name: one_line(model["name"].as_str().unwrap_or(id), 60),
                efforts: efforts.map(str::to_owned).collect(),
            })
        });
        let model = one_line(v["model"].as_str().unwrap_or_default(), 60);
        let other = self.other_mut();
        other.can = Can::read(&v["can"]);
        other.models = models.collect();
        let known = other.models.iter().find(|known| known.id == model);
        let model = known.map_or(model, |known| known.name.clone());
        if !model.is_empty() {
            self.used = format!("{} · {model}", other.name);
        }
    }

    fn other_item(&mut self, v: &Value, kind: EventName) -> Result<(), ()> {
        let id = v["id"].as_u64().ok_or(())?;
        let delta = kind == EventName::ItemDelta;
        let part = if delta {
            &v["kind"]
        } else {
            &v["item"]["type"]
        };
        let new = id > self.other_mut().last;
        match part.as_str().ok_or(())? {
            item::MESSAGE => {
                if !new && !self.messages.iter().any(|(known, _)| *known == Some(id)) {
                    return Err(());
                }
                // Its place among the steps is where it began.
                let at = self.message(Some(id));
                let text = if delta {
                    &v["delta"]
                } else {
                    &v["item"]["text"]
                };
                let text = text.as_str().ok_or(())?;
                let replaced = if delta { 0 } else { self.messages[at].1.len() };
                let others = self.text.len().saturating_sub(replaced);
                let fits = |more: usize| others + more <= LIMIT;
                match kind {
                    EventName::ItemDelta if fits(text.len()) => self.add_text(at, text),
                    EventName::ItemCompleted if self.messages[at].1 == text => {}
                    EventName::ItemCompleted if fits(text.len()) => {
                        self.messages[at].1 = text.into();
                        self.join();
                    }
                    EventName::ItemDelta | EventName::ItemCompleted => {
                        let other = self.other_mut();
                        if !std::mem::replace(&mut other.cut, true) {
                            other.told(NO_ROOM.into());
                        }
                    }
                    _ => {}
                }
            }
            item::AGENT_STEP if !delta => self.other_step(id, new, &v["item"])?,
            // Thoughts do not show, and there may be more kinds one day.
            _ => {}
        }
        let other = self.other_mut();
        other.last = other.last.max(id);
        Ok(())
    }

    // Each event has the whole step, so the last one counts.
    fn other_step(&mut self, id: u64, new: bool, item: &Value) -> Result<(), ()> {
        if new && self.tools.len() < STEPS {
            self.tools.push(Step {
                id,
                call_id: id.to_string(),
                ..Default::default()
            });
        } else if new {
            self.unlisted.push(id);
        }
        let result = match &item["status"] {
            Value::Null => "",
            status => match status.as_str().ok_or(())? {
                status::DONE => "Done",
                status::FAILED => "Failed",
                status::DECLINED => "Declined",
                status::INTERRUPTED => "Stopped",
                status::NOT_RUN => "Skipped",
                _ => "Outcome unknown",
            },
        };
        let name = called(&item["kind"]);
        let looks = matches!(name, "Read file" | "Search files" | "Web page");
        if !result.is_empty() {
            self.approved.remove(&id.to_string());
            // Anything else can have written something, whatever came of it.
            self.writes += usize::from(!looks && !matches!(result, "Declined" | "Skipped"));
        }
        let Some(step) = self.tools.iter_mut().find(|step| step.id == id) else {
            let known = self.unlisted.contains(&id);
            return if known { Ok(()) } else { Err(()) };
        };
        let target = item["target"].as_str().unwrap_or_default();
        step.name = name;
        step.title = one_line(item["title"].as_str().unwrap_or_default(), TARGET);
        if step.title.is_empty() {
            step.title = if name.is_empty() { "Step" } else { name }.into();
        }
        step.outside = places(&item["places"], 3, ADDRESS);
        let long = if name == "Web page" { ADDRESS } else { TARGET };
        step.target = one_line(target, long);
        step.file = match markdown::target(&self.root, target) {
            markdown::Target::File(file) if matches!(name, "Read file" | "File change") => {
                Some(file)
            }
            _ => None,
        };
        if step.helper.is_none() {
            step.helper = Helper::read(&item["actor"]);
        }
        step.result = result;
        let says = matches!(name, "Command" | "") || !matches!(result, "Done");
        if !matches!(result, "" | "Declined" | "Skipped") && says {
            let mut output = redact::output(
                item["output"].as_str().unwrap_or_default(),
                std::env::home_dir().as_deref(),
            );
            if let Some(bytes) = item["omitted"].as_u64().filter(|bytes| *bytes > 0) {
                let more = format!("[{} more bytes were left out]", grouped(bytes));
                if !output.is_empty() && !output.ends_with('\n') {
                    output.push('\n');
                }
                output.push_str(&more);
            }
            step.gap = redact::excerpt(&output);
            step.output = output;
        }
        Ok(())
    }

    fn other_result(&mut self, v: &Value) -> Result<(), ()> {
        if v["version"] != VERSION
            || self.ended.is_none()
            || self.ended.as_deref() != v["turn_outcome"].as_str()
            || self.session.as_deref() != v["session"].as_str()
        {
            return Err(());
        }
        self.stop = stop(&v["stop"]).or(self.stop);
        self.messages = Vec::new();
        // The turn has a result, so what belonged to no step is settled too.
        let before = self.approved.len();
        self.approved.retain(|call| call.parse::<u64>().is_ok());
        self.other_mut().cut |= self.approved.len() < before;
        let declined = self.tools.iter().any(|step| step.result == "Declined");
        let ended = v["cleanup"] == status::COMPLETE;
        let outcome = match v["outcome"].as_str() {
            Some(status::INTERRUPTED) if v["cause"].is_null() || ended => "Stopped",
            Some(status::INTERRUPTED) => UNSURE,
            Some(status::COMPLETED) if v["exit_code"] == exit::SUCCESS => "Complete",
            _ => "Turn failed",
        };
        let error = v["error"].as_str().unwrap_or_default();
        if outcome == "Turn failed" || !v["cause"].is_null() {
            let home = std::env::home_dir();
            self.error = redact(error, home.as_deref());
            self.status = outcome;
            let failure = Failure {
                cause: line(&v["cause"]),
                error: one_line(&self.error, LINE),
                next: line(&v["next"]),
            };
            self.other_mut().failure = Some(failure);
        }
        // A rule of the agent's own is its own business. What the user or
        // Read only kept from happening is theirs to know.
        self.refused |= declined && self.read_only;
        self.why = match (outcome, self.read_only) {
            ("Complete", true) if self.refused => Some(READ_ONLY),
            ("Complete", false) if self.refused && self.late_no() => Some(DECLINED_LATE),
            ("Complete", false) if self.refused => Some(USER_DECLINED),
            _ => None,
        };
        self.outcome = Some(match outcome {
            _ if self.why.is_some() => "Tool refused",
            "Complete" if !ended => UNSURE,
            _ => outcome,
        });
        if !ended {
            let name = self.who().to_owned();
            // However many notices there are.
            self.other_mut().notices.push(format!(
                "Axio can’t tell whether everything that {name} started has ended."
            ));
        }
        Ok(())
    }

    /// Closes the open questions and keeps what the user said to them, if
    /// `reply` is an answer to these. The turn's process passes on no other.
    pub(super) fn keep_reply(&mut self, reply: &Value, counts: bool) -> bool {
        let asked = self.questions.as_ref();
        let Some((answers, text)) = asked.and_then(|it| Some((it.request, it.told(reply)?))) else {
            return false;
        };
        self.questions = None;
        self.status = if counts { "Thinking" } else { "Stopping" };
        let other = self.other_mut();
        other.words.push(Word {
            number: 0,
            answers: Some(answers),
            text,
            state: if counts {
                Delivery::Arrived
            } else {
                Delivery::Unknown
            },
            after: other.last,
        });
        true
    }

    // The process withdraws an unused answer before the next request or
    // turn.ended. A step of its own can run while the question still waits.
    pub(super) fn settle_reply(&mut self, state: Delivery) {
        let Some(other) = &mut self.other else { return };
        let reply = other
            .words
            .iter_mut()
            .rev()
            .find(|word| word.answers.is_some());
        if let Some(word) = reply
            && word.answers == Some(self.last_request)
            && word.state != Delivery::NotArrived
        {
            word.state = state;
        }
    }

    /// Reads what the user said to the agent, which only the folder has.
    pub(super) fn see_words(&mut self, run: &run::Run) {
        let words = self.other.iter_mut().flat_map(|other| &mut other.words);
        for word in words.filter(|word| word.text.is_empty()) {
            if let Some(text) = run.steered(word.number) {
                word.text = text;
            }
        }
    }

    /// Shows or hides the steps of the helper that did step `id`, in that
    /// place of the turn.
    pub fn toggle_helper(&mut self, id: u64) -> bool {
        let Some(at) = self.tools.iter().position(|step| step.id == id) else {
            return false;
        };
        let Some(helper) = self.tools[at].helper.clone() else {
            return false;
        };
        let Some(steps) = self.runs().into_iter().find(|steps| steps.contains(&at)) else {
            return false;
        };
        let own = self.tools[steps]
            .iter_mut()
            .flat_map(|step| &mut step.helper);
        for step in own.filter(|other| other.id == helper.id) {
            step.open = !helper.open;
        }
        true
    }
}

impl Other {
    // The tokens and the cost as the agent tells them, never added up.
    fn usage(&self, v: &Value) -> String {
        let usage = serde_json::json!({
            "input_tokens": v["input"],
            "output_tokens": v["output"],
            "cached_tokens": v["cached"],
        });
        let mut said = spent(&usage, &Value::Null);
        let mut add = |more: String| {
            if !said.is_empty() {
                said.push_str(" · ");
            }
            said.push_str(&more);
        };
        let context = &v["context"];
        if let (Some(used), Some(window)) = (context["used"].as_u64(), context["window"].as_u64())
            && (1..=window).contains(&used)
        {
            let percent = (used as f64 / window as f64 * 100.).ceil();
            add(format!("{percent}% of its context used"));
        }
        if v["cost"]["source"] == "agent"
            && let Some(usd) = money(&v["cost"]["usd"])
        {
            add(format!(
                "{} says {}",
                self.name,
                usd.trim_start_matches('~')
            ));
        }
        said
    }
}

impl Agent {
    /// How long the start of another agent takes, once that is long.
    pub fn starting(&self) -> Option<u64> {
        let last = self.history.last()?;
        (self.running()
            && last.other.is_some()
            && last.status == "Starting"
            && self.elapsed_seconds >= SLOW)
            .then_some(self.elapsed_seconds)
    }

    /// For how many minutes another agent at work has said nothing, from the
    /// second on.
    pub fn silent(&self) -> Option<u64> {
        let last = self.history.last()?;
        let quiet = self.elapsed_seconds.saturating_sub(self.last_update);
        (last.other.as_ref()?.waits.is_empty()
            && self.target().is_some()
            && self.asks().is_none()
            && last.status != "Starting"
            && quiet >= QUIET)
            .then_some(quiet / 60)
    }
}

#[cfg(test)]
mod tests;
