//! What comes from an agent.
//!
//! Ids come from the agent. That of an item is the same in all its events
//! and in no other item's, and says nothing else.

use crate::Raw;

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The start is over: the agent answered the greeting and, if it opens
    /// the conversation before the first message, did that too. Comes once,
    /// before the reply.
    Ready(Ready),
    /// An ability was found or lost after [`Event::Ready`].
    Abilities(Abilities),
    /// The agent's own id of the conversation, for
    /// [`Setup::resume`](crate::Setup::resume). It can change when a
    /// conversation is reopened. The agent keeps nothing under it before it
    /// read a message, so while every one was [`Delivery::Refused`], start
    /// anew instead. Else the agent says that it has no such conversation.
    Conversation(String),
    /// The agent began a turn that nobody asked for, such as when work in
    /// the background is done. It ends with an [`Event::TurnEnded`] too.
    TurnStarted,
    Text {
        item: String,
        delta: String,
    },
    /// The whole text, which replaces what was streamed.
    TextDone {
        item: String,
        text: String,
    },
    Reasoning {
        item: String,
        delta: String,
    },
    /// A tool began, changed or ended. Each holds all there is to say, so
    /// the last one of an id counts. That no [`Approval`] came before it
    /// says nothing about why it ran: no agent tells that.
    Step(Step),
    /// More output of a step that runs.
    StepOutput {
        id: String,
        delta: Raw,
    },
    /// The whole plan every time.
    Plan(Vec<PlanStep>),
    Approval(Approval),
    Questions(Questions),
    /// An [`Approval`] or [`Questions`] needs no answer any more. Nothing
    /// else takes one away, and other events go on while it waits.
    Withdrawn {
        id: String,
    },
    /// Work that goes on beside the reply and can outlast the turn. Comes
    /// when it begins and when it ends.
    Background(Work),
    Usage(Usage),
    Limit(Limit),
    /// Something the person should know, in one line.
    Notice(Raw),
    /// The driver left out more warnings after the first five.
    MoreWarnings,
    /// What came of a [`Command::Send`](crate::Command::Send) or a
    /// [`Command::Steer`](crate::Command::Steer), by the id it was given.
    /// Comes once for each, before the end of the turn.
    Delivery {
        id: String,
        state: Delivery,
    },
    /// Requests that were still open have been withdrawn before it.
    TurnEnded(End),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ready {
    /// The version of the agent that answered, if it says one.
    pub version: Option<String>,
    /// Empty if the agent names none. The first with `default` is the one
    /// it takes when no model is given.
    pub models: Vec<Model>,
    pub abilities: Abilities,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Model {
    pub id: String,
    pub name: String,
    /// The agent's own words, weakest first. Empty if it has none.
    pub efforts: Vec<String>,
    pub default: bool,
}

/// Whether the agent has a message of the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    /// The agent itself showed that it took it.
    Accepted,
    /// The agent has not read it and never will, so it can be sent again.
    Refused,
    /// It was sent, and nobody can say whether it was read. Only the person
    /// can decide to send it again. An agent that goes on may still answer
    /// it, in a turn that begins with [`Event::TurnStarted`].
    Unknown,
}

/// What an agent can do. The app asks this and never which agent it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Abilities {
    /// Goes on with a conversation after its program was ended.
    pub resume: bool,
    /// Reads what is added while it works.
    pub steer: bool,
    pub pictures: bool,
    /// Tells its plan as steps.
    pub plan: bool,
    /// Lets the effort be chosen.
    pub effort: bool,
    /// Is told why something was declined.
    pub reasons: bool,
    /// Says how many tokens it used.
    pub usage: bool,
    /// Is kept from changing files in [`Access::Read`](crate::Access::Read)
    /// by a sandbox that nothing in the agent's own settings, such as a rule
    /// or a hook, gets around. Without it, that access is only what the
    /// agent is told, and the turn counts as one that writes. Neither Claude
    /// Code nor Codex has such a sandbox.
    pub read_only: bool,
}

/// What a tool does, whatever the agent calls it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Read,
    Search,
    Edit,
    Run,
    Web,
    Other,
}

/// What a tool did, or a hook: a command that the person's own settings of
/// the agent run beside the turn. A hook can run outside of any turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub id: String,
    pub kind: Kind,
    /// What the tool does, in Axio's words where it knows the tool. One line
    /// of at most [`TITLE_LIMIT`](crate::TITLE_LIMIT) characters.
    pub title: Raw,
    /// The command, path, pattern or address it is about, in one line.
    pub target: Option<Raw>,
    /// The places outside the folder that it names, at most
    /// [`PLACE_LIMIT`](crate::PLACE_LIMIT), each in one line that ends in `…`
    /// if it was cut. Judged by the text alone: a command can reach anywhere
    /// without naming it.
    pub outside: Vec<Raw>,
    pub status: Status,
    /// At most [`OUTPUT_LIMIT`](crate::OUTPUT_LIMIT) bytes.
    pub output: Option<Raw>,
    /// How many bytes of the output were left out, where a line of `…` is.
    pub omitted: usize,
    /// The files it changed, if the agent says so. One that moved is two of
    /// them, by its old and its new path.
    pub files: Vec<File>,
    /// The helper that did it, if it was not the agent itself.
    pub from: Option<Helper>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Running,
    Done,
    Failed,
    /// The person or the agent's own rules refused it. A hook with this
    /// status is the one that refused.
    Declined,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    pub path: Raw,
    pub outside: bool,
}

/// An agent that works for the agent. What it says is not part of the
/// reply and is not passed on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Helper {
    pub id: String,
    /// The helper that it works for, if it is not the agent itself.
    pub parent: Option<String>,
    /// What it is there for, if that was said.
    pub name: Option<Raw>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanStep {
    pub text: Raw,
    pub state: State,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Pending,
    Active,
    Done,
}

/// The agent waits for a yes or a no to one action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Approval {
    pub id: String,
    /// The [`Step`] it is about, if the agent says.
    pub step: Option<String>,
    pub kind: Kind,
    /// One line that says what kind of thing this is, in Axio's words.
    pub title: Raw,
    /// All of what is allowed with a yes, in as many lines as it takes and
    /// never cut. Characters that do not show are written out as codes, and
    /// so are blanks that only look like the ordinary one.
    pub action: Raw,
    /// Whether `action` is all of it. If the agent left something out,
    /// nobody can agree to it: in [`Access::Review`](crate::Access::Review)
    /// a driver takes an [`Answer::Allow`](crate::Answer::Allow) for a no.
    pub complete: bool,
    /// Whether the app may remember a yes for the rest of the chat. True
    /// only for a command that has its whole text, its folder and who runs
    /// it, and that names nothing outside the folder. Its text and its
    /// folder are then written here exactly as they are. A remembered yes
    /// answers a later request only if `repeat` is true there too, and
    /// `action`, `folder` and the id of `from` are the same. Compare them as
    /// they came: with their secrets taken out, two can become alike.
    pub repeat: bool,
    /// The folder a command runs in, if the agent says, as it says it, in one
    /// line that is written out like `action`. Its links may not be resolved.
    pub folder: Option<Raw>,
    /// The same as [`Step::outside`]. The agent may know of places that
    /// `action` does not name.
    pub outside: Vec<Raw>,
    /// Why the agent wants it, in its own words. Not checked by anyone.
    pub why: Option<Raw>,
    /// The helper that asks, if it is not the agent itself.
    pub from: Option<Helper>,
    /// Whether the agent has tried it already and asks for a second time.
    /// Some of it may have happened then, also after a no.
    pub tried: bool,
    /// Whether words can go with a no.
    pub reasons: bool,
    /// A yes ends the agent's planning, after which it acts. `action` is
    /// the plan.
    pub leaves_planning: bool,
}

/// The agent wants to know something. At most
/// [`QUESTION_LIMIT`](crate::QUESTION_LIMIT) questions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Questions {
    pub id: String,
    pub questions: Vec<Question>,
    pub from: Option<Helper>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub text: Raw,
    /// At most [`OPTION_LIMIT`](crate::OPTION_LIMIT). Without any, only
    /// words can answer.
    pub options: Vec<Choice>,
    /// Whether several options can be chosen.
    pub many: bool,
    /// Whether the person can answer in their own words.
    pub free: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub label: Raw,
    pub detail: Raw,
}

/// A command or a helper that the agent left running.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Work {
    pub id: String,
    pub title: Raw,
    pub running: bool,
}

/// Only what the agent says. Nothing is reckoned from prices.
///
/// Every number counts the whole turn so far. A reading takes the place of
/// the one before and is never added to it. Agents also count by the
/// request, by the program or by the conversation. A driver makes the turn's
/// numbers out of those, and leaves out one of which nobody says what it
/// counts. What helpers used may be missing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Usage {
    /// Every input token of the turn, cached ones among them.
    pub input: Option<u64>,
    pub cached: Option<u64>,
    pub output: Option<u64>,
    pub context: Option<Context>,
    /// What the agent says the turn cost so far, in US dollars. With a
    /// subscription nobody may have to pay it.
    pub reported_cost: Option<f64>,
}

/// How full the conversation is, in tokens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Context {
    pub used: u64,
    pub window: Option<u64>,
}

/// How much of a subscription's allowance is used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limit {
    /// Such as `5 hours`.
    pub name: Raw,
    pub used_percent: Option<u32>,
    /// When it starts over, in seconds since 1970.
    pub resets_at: Option<u64>,
    /// The agent goes no further until then.
    pub reached: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct End {
    pub cause: Cause,
    /// What the agent said about it, if it was not simply done.
    pub said: Option<Raw>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    Completed,
    /// By [`Command::Interrupt`](crate::Command::Interrupt).
    Interrupted,
    /// A [`Limit`] was reached.
    Limit,
    NotSignedIn,
    /// The agent says that it has no such conversation. The prompt was not
    /// answered. Whether to start anew is for the person to say. One that
    /// did not open for another reason is still there and has
    /// [`Cause::Failed`].
    ConversationLost,
    /// The agent's program ended in the middle of the turn.
    Crashed,
    /// The agent said something that cannot be understood, so nobody knows
    /// how things stand. It must be ended.
    Protocol,
    /// The agent gave up for a reason of its own.
    Failed,
    /// Only the caller finds this and what follows, and no driver says it.
    NotInstalled,
    TooOld,
    /// The agent was not [`Event::Ready`] in time.
    StartTimeout,
    /// The agent said nothing for too long.
    Silent,
    /// The turn was to only read, which is not among the agent's
    /// [`accesses`](crate::Agent::accesses).
    CannotReadOnly,
    /// Another turn may write in the same folder.
    FolderBusy,
    /// A message cannot be passed on whole.
    TooLarge,
    /// It is not the program the person agreed to.
    ProgramChanged,
    /// Nobody followed the turn any more, and nobody had chosen to let it
    /// work on.
    Unattended,
}
