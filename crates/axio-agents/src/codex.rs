//! Codex's `app-server` protocol: JSON-RPC over lines, with one thread for
//! the conversation and one for each helper.

use std::{cmp::Reverse, collections::HashMap};

use serde_json::{Value, json};

use crate::{
    Abilities, Access, Answer, Approval, Cause, Choice, Command, Context, Delivery, Driver, End,
    Event, File, Helper, Kind, Limit, Model, OPTION_LIMIT, Output, Picture, PlanStep, Prompt,
    QUESTION_LIMIT, Question, Questions, Raw, Ready, Reply, Setup, State, Status, Step, Usage,
    Work,
    agent::version,
    asks::{Ask, Asks, Wants},
    fields::{heading, list, number, others, some, text},
    sent::Sent,
    steps::Steps,
    text::{clean, exact, exact_file, exact_line, outside, paths, places, stays_inside},
};

/// What a call was for, to know what its answer means.
enum Call {
    Initialize,
    /// With the number of the page.
    Models(usize),
    Open,
    Turn,
    Steer(String),
    /// With the turn that it was for.
    Interrupt(String),
}

/// What a request for a yes is about.
struct Action {
    kind: Kind,
    title: String,
    /// Written out already.
    text: String,
    complete: bool,
    /// Whether a yes to it would mean the same again.
    repeat: bool,
    outside: Vec<Raw>,
}

/// Fields of a request that only say where it belongs or what else could
/// be answered, which nobody agrees to with a plain yes.
const PLACE: [&str; 10] = [
    "threadId",
    "turnId",
    "itemId",
    "approvalId",
    "startedAtMs",
    "reason",
    "commandActions",
    "proposedExecpolicyAmendment",
    "proposedNetworkPolicyAmendments",
    "availableDecisions",
];

/// How many pages of models are asked for.
const MODEL_PAGES: usize = 10;

/// A thread that is not the conversation.
#[derive(Default)]
struct Other {
    name: Option<Raw>,
    /// The thread that sent it, if that is not the conversation.
    parent: Option<String>,
    running: bool,
    /// The turn at work.
    turn: Option<String>,
    /// A turn of it ended, and none began since.
    over: bool,
}

pub(crate) struct Codex {
    folder: String,
    resume: Option<String>,
    access: Access,
    calls: u64,
    open_calls: HashMap<u64, Call>,
    thread: Option<String>,
    turn: Option<String>,
    /// Waits for [`Event::Ready`].
    queued: Option<Prompt>,
    version: Option<String>,
    models: Vec<Model>,
    /// The list of models came, or will not come.
    listed: bool,
    running: bool,
    interrupted: bool,
    sent: Sent,
    asks: Asks,
    steps: Steps,
    /// The hooks that run, in the order they began.
    hooks: Vec<Hook>,
    hooks_seen: u64,
    /// What each change of files is, as requests only name it.
    changes: HashMap<String, Change>,
    others: HashMap<String, Other>,
    usage: Usage,
    /// Tokens of the whole thread before this turn: input, cached, output.
    before: Option<[u64; 3]>,
    limits: Vec<Limit>,
    /// The last failure it told of, in case the end of the turn has none.
    trouble: Option<String>,
    /// Nothing more can come of this agent.
    over: Option<End>,
}

struct Hook {
    thread: String,
    /// The same each time this hook runs.
    theirs: String,
    /// When it was announced, in seconds.
    started: Option<u64>,
    step: String,
}

#[derive(PartialEq)]
struct Change {
    /// Written out already.
    action: String,
    outside: Vec<Raw>,
}

const ABILITIES: Abilities = Abilities {
    resume: true,
    steer: true,
    pictures: true,
    plan: true,
    effort: true,
    reasons: false,
    usage: true,
    // Its sandbox cannot promise it. A command that a rule of the person
    // allows, or a rule of a project they trust in Codex, runs outside of it
    // and without a question, whatever the turn says.
    read_only: false,
};

impl Codex {
    pub fn new(setup: Setup) -> Self {
        Self {
            folder: setup.folder,
            resume: setup.resume,
            access: setup.access,
            calls: 0,
            open_calls: HashMap::new(),
            thread: None,
            turn: None,
            queued: None,
            version: None,
            models: Vec::new(),
            listed: false,
            running: false,
            interrupted: false,
            sent: Sent::default(),
            asks: Asks::default(),
            steps: Steps::default(),
            hooks: Vec::new(),
            hooks_seen: 0,
            changes: HashMap::new(),
            others: HashMap::new(),
            usage: Usage::default(),
            before: None,
            limits: Vec::new(),
            trouble: None,
            over: None,
        }
    }

    fn call(&mut self, call: Call, method: &str, params: Value, out: &mut Output) {
        self.calls += 1;
        self.open_calls.insert(self.calls, call);
        let message = json!({ "id": self.calls, "method": method, "params": params });
        out.messages.push(message);
    }

    /// Whether it can ask for more than its sandbox allows. When it may only
    /// read it cannot. This lowers the risk and does not make it read only.
    fn policy(&self) -> &'static str {
        match self.access {
            Access::Read => "never",
            Access::Review | Access::Alone => "on-request",
        }
    }

    fn open(&mut self, out: &mut Output) {
        let mut params = json!({
            "cwd": self.folder,
            "approvalPolicy": self.policy(),
            "approvalsReviewer": "user",
            // Never more, even if the turn may write. Codex takes a thread
            // that starts with more as trust in the project, notes that for
            // good and loads the project's own settings, which can start
            // programs. Each turn sets its sandbox.
            "sandbox": "read-only",
        });
        let method = match &self.resume {
            Some(thread) => {
                params["threadId"] = json!(thread);
                params["excludeTurns"] = json!(true);
                "thread/resume"
            }
            None => "thread/start",
        };
        self.call(Call::Open, method, params, out);
    }

    fn input(words: &str, pictures: &[Picture]) -> Value {
        let words = (!words.is_empty())
            .then(|| json!({ "type": "text", "text": words, "text_elements": [] }));
        let pictures = pictures.iter().map(|picture| {
            let url = format!("data:{};base64,{}", picture.media, picture.base64);
            json!({ "type": "image", "url": url })
        });
        words.into_iter().chain(pictures).collect()
    }

    fn send(&mut self, prompt: Prompt, out: &mut Output) {
        if self.running || self.over.is_some() {
            out.delivery(prompt.id, Delivery::Refused);
            let end = self.over.clone().filter(|_| !self.running);
            return out.events.extend(end.map(Event::TurnEnded));
        }
        self.begin();
        self.queued = Some(prompt);
        self.send_queued(out);
    }

    fn send_queued(&mut self, out: &mut Output) {
        if self.listed
            && self.thread.is_some()
            && let Some(prompt) = self.queued.take()
        {
            self.begin_turn(prompt, out);
        }
    }

    fn begin(&mut self) {
        self.running = true;
        self.interrupted = false;
        self.trouble = None;
        self.before = None;
        self.usage = Usage {
            context: self.usage.context,
            ..Usage::default()
        };
    }

    fn begin_turn(&mut self, prompt: Prompt, out: &mut Output) {
        self.access = prompt.access;
        let words = match prompt.earlier.filter(|_| self.resume.is_none()) {
            // It also holds what an agent wrote, and Codex loads each skill
            // that a message names with a `$`. A quote that begins like this
            // it takes as it stands.
            Some(earlier) => {
                let quote = earlier.replace('\n', "\n> ");
                format!("> Re: {quote}\n\n{}", prompt.text)
            }
            None => prompt.text,
        };
        // Said every time, whatever its own settings start with.
        let sandbox = match self.access {
            // Where changes are to be asked about, the sandbox allows none.
            Access::Read | Access::Review => json!({ "type": "readOnly", "networkAccess": false }),
            Access::Alone => json!({
                "type": "workspaceWrite", "writableRoots": [self.folder], "networkAccess": false,
                "excludeTmpdirEnvVar": false, "excludeSlashTmp": false,
            }),
        };
        let params = json!({
            "threadId": self.thread,
            "input": Self::input(&words, &prompt.pictures),
            "model": prompt.model,
            "effort": prompt.effort,
            "approvalPolicy": self.policy(),
            "approvalsReviewer": "user",
            "sandboxPolicy": sandbox,
            "clientUserMessageId": prompt.id,
        });
        self.call(Call::Turn, "turn/start", params, out);
        self.sent.prompt(prompt.id);
    }

    fn end_turn(&mut self, cause: Cause, said: Option<Raw>, out: &mut Output) {
        self.turn = None;
        self.asks.end_turn(out);
        if let Some(prompt) = self.queued.take() {
            out.delivery(prompt.id, Delivery::Refused);
        }
        self.sent.end(Delivery::Unknown, out);
        if std::mem::take(&mut self.running) {
            out.events.push(Event::TurnEnded(End { cause, said }));
        }
    }

    /// Ends the turn and everything after it.
    fn give_up(&mut self, cause: Cause, said: Raw, out: &mut Output) {
        if self.over.is_none() {
            let said = Some(said);
            self.asks.end_all(out);
            self.end_turn(cause, said.clone(), out);
            self.over = Some(End { cause, said });
        }
    }

    /// Whether Codex says that it has no such thread. It has no code for
    /// that, and a thread that did not open for another reason is still
    /// there: one that is archived, that belongs to another provider or
    /// whose tool server did not start.
    fn lost(&self, words: &str) -> bool {
        let gone = ["no rollout found for thread id ", "thread not found: "];
        let goes_on = |rest: &str| rest.starts_with(|it: char| it.is_alphanumeric() || it == '-');
        self.resume.as_ref().is_some_and(|thread| {
            let named = gone.iter().map(|it| format!("{it}{thread}"));
            named
                .into_iter()
                .any(|it| words.split(&it).skip(1).any(|rest| !goes_on(rest)))
        })
    }

    fn answered(&mut self, call: Call, message: &Value, out: &mut Output) {
        if let Some(error) = message.get("error").filter(|error| !error.is_null()) {
            let why = text(&error["message"]);
            match call {
                // It can work without a list, or with a part of it.
                Call::Models(_) => self.all_listed(out),
                Call::Steer(id) => {
                    self.sent.settle(&id, Delivery::Refused, out);
                }
                // It goes on, and can be asked again.
                Call::Interrupt(turn) => {
                    if self.turn == Some(turn) {
                        self.interrupted = false;
                        out.notice(&format!("Codex did not stop. {why}"));
                    }
                }
                Call::Initialize | Call::Open => {
                    let cause = match self.lost(&why) {
                        true => Cause::ConversationLost,
                        false => Cause::Failed,
                    };
                    self.give_up(cause, Raw::line(&why), out);
                }
                Call::Turn => {
                    self.sent.settle_prompt(Delivery::Refused, out);
                    self.end_turn(Cause::Failed, Some(Raw::text(&why)), out);
                }
            }
            return;
        }
        let result = &message["result"];
        match call {
            Call::Initialize => {
                self.version = own_version(&text(&result["userAgent"]));
                out.messages.push(json!({ "method": "initialized" }));
                self.call(Call::Models(1), "model/list", json!({}), out);
                self.open(out);
            }
            Call::Models(page) => self.listed(page, result, out),
            Call::Open => {
                let Some(thread) = some(&result["thread"]["id"]) else {
                    let words = "Codex opened a conversation without saying which.";
                    return self.give_up(Cause::Protocol, Raw::line(words), out);
                };
                if self.resume.as_ref().is_some_and(|asked| *asked != thread) {
                    let words = "Codex opened another conversation than this one.";
                    return self.give_up(Cause::Protocol, Raw::line(words), out);
                }
                out.events.push(Event::Conversation(thread.clone()));
                self.thread = Some(thread);
                self.started(out);
            }
            Call::Turn => {
                if some(&result["turn"]["id"]).is_some() {
                    self.sent.settle_prompt(Delivery::Accepted, out);
                }
                self.turn_named(&result["turn"], out);
            }
            // It was taken in, and the message itself tells when it is read.
            Call::Steer(id) => {
                let turn = some(&result["turnId"]);
                if turn.is_some() && turn != self.turn {
                    self.sent.settle(&id, Delivery::Unknown, out);
                }
            }
            Call::Interrupt(_) => {}
        }
    }

    fn listed(&mut self, page: usize, result: &Value, out: &mut Output) {
        let shown = list(&result["data"]).filter(|model| model["hidden"] != true);
        for model in shown.map(model) {
            if !self.models.iter().any(|known| known.id == model.id) {
                self.models.push(model);
            }
        }
        match some(&result["nextCursor"]) {
            Some(cursor) if page < MODEL_PAGES => {
                let params = json!({ "cursor": cursor });
                self.call(Call::Models(page + 1), "model/list", params, out);
            }
            _ => self.all_listed(out),
        }
    }

    fn all_listed(&mut self, out: &mut Output) {
        self.listed = true;
        self.started(out);
    }

    /// One part of the start is done. The one that comes last makes it ready.
    fn started(&mut self, out: &mut Output) {
        if !self.listed || self.thread.is_none() {
            return;
        }
        out.events.push(Event::Ready(Ready {
            version: self.version.take(),
            models: std::mem::take(&mut self.models),
            abilities: ABILITIES,
        }));
        self.send_queued(out);
    }

    /// A turn can be stopped only by its id, which comes after its start.
    fn turn_named(&mut self, turn: &Value, out: &mut Output) {
        let turn = some(&turn["id"]);
        if self.running && turn.is_some() && self.turn != turn {
            self.turn = turn;
            if self.interrupted {
                self.stop(out);
            }
        }
    }

    fn stop(&mut self, out: &mut Output) {
        if let (Some(thread), Some(turn)) = (&self.thread, &self.turn) {
            let params = json!({ "threadId": thread, "turnId": turn });
            self.call(Call::Interrupt(turn.clone()), "turn/interrupt", params, out);
        }
    }

    fn is_own(&self, thread: &str) -> bool {
        thread.is_empty() || Some(thread) == self.thread.as_deref()
    }

    fn helper(&self, thread: &str) -> Option<Helper> {
        let known = self.others.get(thread);
        (!self.is_own(thread)).then(|| Helper {
            id: thread.into(),
            parent: known.and_then(|it| it.parent.clone()),
            name: known.and_then(|it| it.name.clone()),
        })
    }

    /// The id of an item here. Two threads can have the same one for theirs.
    fn item_id(&self, thread: &str, id: &Value) -> String {
        match self.is_own(thread) {
            true => text(id),
            false => format!("{thread}:{}", text(id)),
        }
    }

    /// Whether something belongs to another turn of its thread than the one
    /// at work.
    fn is_of_another_turn(&self, thread: &str, params: &Value) -> bool {
        let turn = some(&params["turnId"]).or_else(|| some(&params["turn"]["id"]));
        let (now, over) = match (self.is_own(thread), self.others.get(thread)) {
            (true, _) => (&self.turn, !self.running),
            (false, Some(helper)) => (&helper.turn, helper.over),
            (false, None) => return false,
        };
        turn.is_some_and(|turn| match now {
            Some(now) => *now != turn,
            None => over,
        })
    }

    fn notified(&mut self, method: &str, params: &Value, out: &mut Output) {
        let thread = text(&params["threadId"]);
        if !self.is_own(&thread) {
            return self.beneath(&thread, method, params, out);
        }
        if method.starts_with("hook/") {
            // It can run before a turn and past it.
            return self.worked(&thread, method, params, out);
        }
        if method != "turn/started" && self.is_of_another_turn(&thread, params) {
            // Only a step that began before can still end.
            let item = some(&params["itemId"]).or_else(|| some(&params["item"]["id"]));
            if !item.is_some_and(|item| self.steps.is_open(&item)) {
                return;
            }
        }
        match method {
            "turn/started" if self.turn.is_none() => {
                if !self.running {
                    self.begin();
                    out.events.push(Event::TurnStarted);
                }
                self.turn_named(&params["turn"], out);
            }
            "turn/completed" if self.turn.is_some() => self.completed(&params["turn"], out),
            "turn/plan/updated" => {
                let steps = list(&params["plan"]).map(|step| PlanStep {
                    text: Raw::line(&text(&step["step"])),
                    state: match step["status"].as_str() {
                        Some("completed") => State::Done,
                        Some("inProgress") => State::Active,
                        _ => State::Pending,
                    },
                });
                out.events.push(Event::Plan(steps.collect()));
            }
            "item/agentMessage/delta" | "item/plan/delta" => {
                let (item, delta) = (text(&params["itemId"]), clean(&text(&params["delta"])));
                if !delta.is_empty() {
                    out.events.push(Event::Text { item, delta });
                }
            }
            "item/reasoning/summaryTextDelta" => {
                let (item, delta) = (text(&params["itemId"]), clean(&text(&params["delta"])));
                if !delta.is_empty() {
                    out.events.push(Event::Reasoning { item, delta });
                }
            }
            "item/reasoning/summaryPartAdded" if number(&params["summaryIndex"]) > Some(0) => {
                let (item, delta) = (text(&params["itemId"]), "\n\n".into());
                out.events.push(Event::Reasoning { item, delta });
            }
            "thread/tokenUsage/updated" => self.used(&params["tokenUsage"], out),
            "account/rateLimits/updated" => {
                self.limits = limits(&params["rateLimits"]);
                out.events
                    .extend(self.limits.iter().cloned().map(Event::Limit));
            }
            "error" => {
                let why = text(&params["error"]["message"]);
                if params["willRetry"] == true {
                    out.notice(&format!("Codex tries again. {why}"));
                } else {
                    self.trouble = Some(why);
                }
            }
            _ => self.worked(&thread, method, params, out),
        }
    }

    /// What a helper does. What it says stays with it.
    fn beneath(&mut self, thread: &str, method: &str, params: &Value, out: &mut Output) {
        match method {
            "turn/started" => {
                self.turn_of(thread, some(&params["turn"]["id"]), false, out);
                self.other(thread, None, Some(true), out);
            }
            // The end of a turn can come after the start of the next one.
            "turn/completed" if self.is_of_another_turn(thread, params) => {}
            "turn/completed" | "thread/closed" => {
                self.turn_of(thread, None, true, out);
                self.other(thread, None, Some(false), out);
            }
            _ => self.worked(thread, method, params, out),
        }
    }

    /// Learns which turn a helper is in. What it asked in another is over.
    fn turn_of(&mut self, thread: &str, turn: Option<String>, over: bool, out: &mut Output) {
        let helper = self.others.entry(thread.into()).or_default();
        helper.over = over;
        if over || helper.turn != turn {
            helper.turn = turn;
            self.asks.end_helper(thread, out);
        }
    }

    /// Learns what a helper is called or that it began or ended its work.
    fn other(&mut self, thread: &str, name: Option<Raw>, running: Option<bool>, out: &mut Output) {
        let other = self.others.entry(thread.into()).or_default();
        let named = name.is_some() && other.name != name;
        if named {
            other.name = name;
        }
        let was = other.running;
        other.running = running.unwrap_or(was);
        if other.running != was || named && other.running {
            let running = other.running;
            let title = other.name.clone();
            out.events.push(Event::Background(Work {
                id: thread.into(),
                title: title.unwrap_or_else(|| Raw::line("Work without a name")),
                running,
            }));
        }
    }

    /// Steps and requests, which are the same for every thread.
    fn worked(&mut self, thread: &str, method: &str, params: &Value, out: &mut Output) {
        match method {
            "item/started" => self.item(thread, &params["item"], false, out),
            "item/completed" => self.item(thread, &params["item"], true, out),
            "hook/started" => {
                let run = &params["run"];
                let step = self.hook(thread, run, out);
                self.hooks.push(Hook {
                    thread: thread.into(),
                    theirs: text(&run["id"]),
                    started: number(&run["startedAt"]),
                    step,
                });
            }
            "hook/completed" => self.hook_ended(thread, &params["run"], out),
            "item/commandExecution/outputDelta" => {
                let id = self.item_id(thread, &params["itemId"]);
                self.steps.output(&id, &text(&params["delta"]), out);
            }
            "item/fileChange/patchUpdated" => {
                let id = self.item_id(thread, &params["itemId"]);
                self.learn_change(&id, &params["changes"], out);
            }
            "serverRequest/resolved" => self.asks.withdraw(&params["requestId"], out),
            _ => {}
        }
    }

    /// The step of a hook, under an id of its own: Codex gives a hook the
    /// same one every time it runs.
    fn hook(&mut self, thread: &str, run: &Value, out: &mut Output) -> String {
        self.hooks_seen += 1;
        let id = format!("hook:{}:{}", text(&run["startedAt"]), self.hooks_seen);
        let target = [&run["eventName"], &run["sourcePath"]].map(text).join(", ");
        let kind = match run["handlerType"] == "command" {
            true => Kind::Run,
            false => Kind::Other,
        };
        let from = self.helper(thread);
        self.steps.hook(&id, kind, &target, from, out);
        id
    }

    /// Which of the open runs of a hook has ended. Codex takes the time anew
    /// when the hook really starts, so an end can name a later one than was
    /// announced: it is the last run announced by then, and of several in one
    /// second the oldest.
    fn hook_run(&self, thread: &str, run: &Value) -> Option<usize> {
        let (theirs, started) = (text(&run["id"]), number(&run["startedAt"]));
        let open = self.hooks.iter().enumerate();
        let mut open = open.filter(|(_, it)| it.thread == thread && it.theirs == theirs);
        let by_then = open.clone().filter(|(_, it)| it.started <= started);
        let last = by_then.min_by_key(|(_, it)| Reverse(it.started));
        last.or_else(|| open.next()).map(|(at, _)| at)
    }

    fn hook_ended(&mut self, thread: &str, run: &Value, out: &mut Output) {
        let id = match self.hook_run(thread, run) {
            Some(at) => self.hooks.remove(at).step,
            None => self.hook(thread, run, out),
        };
        let (status, title) = match run["status"].as_str() {
            Some("completed") => (Status::Done, None),
            // It said no to what Codex was about to do, or to all of the turn.
            Some("blocked") => (Status::Declined, Some("Blocked by a hook")),
            Some("stopped") => (Status::Declined, Some("Stopped by a hook")),
            _ => (Status::Failed, None),
        };
        if let Some(title) = title {
            self.steps.rename(&id, title);
        }
        let entries: Vec<String> = list(&run["entries"]).map(|it| text(&it["text"])).collect();
        self.steps
            .finish(&id, status, Some(&entries.join("\n")), out);
    }

    fn completed(&mut self, turn: &Value, out: &mut Output) {
        let error = &turn["error"];
        let why = some(&error["message"]).or_else(|| self.trouble.take());
        let cause = match turn["status"].as_str() {
            // Also when it was done before it could stop.
            Some("completed") => Cause::Completed,
            Some("interrupted") => Cause::Interrupted,
            Some("failed") if self.interrupted => Cause::Interrupted,
            Some("failed") => match error["codexErrorInfo"].as_str() {
                // Those of a plan, a key, a project or an organization.
                Some("usageLimitExceeded" | "rateLimitExceeded") => Cause::Limit,
                Some(info) if info.ends_with("SpendLimitExceeded") => Cause::Limit,
                Some("unauthorized") => Cause::NotSignedIn,
                _ => Cause::Failed,
            },
            _ => {
                let words = "Codex ended a turn without saying how.";
                return self.give_up(Cause::Protocol, Raw::line(words), out);
            }
        };
        if cause == Cause::Limit {
            // It does not say which of them it was, so the last to start over
            // is the one to wait for.
            let full = self.limits.iter().filter(|it| it.used_percent >= Some(100));
            let limit = full.max_by_key(|it| it.resets_at).cloned();
            out.events.push(Event::Limit(Limit {
                reached: true,
                ..limit.unwrap_or(Limit {
                    name: Raw::line("Usage"),
                    used_percent: None,
                    resets_at: None,
                    reached: true,
                })
            }));
        }
        let ended = !matches!(cause, Cause::Completed | Cause::Interrupted);
        let said = why.filter(|_| ended).map(|why| Raw::text(&why));
        self.end_turn(cause, said, out);
    }

    fn used(&mut self, usage: &Value, out: &mut Output) {
        let tokens = |of: &Value| {
            ["inputTokens", "cachedInputTokens", "outputTokens"]
                .map(|field| number(&of[field]).unwrap_or(0))
        };
        // A thread that was reopened tells of its past before the turn.
        if self.turn.is_some() && usage["total"].is_object() {
            // The total is that of the thread. The first report of a turn
            // holds the first request of it already.
            let (total, last) = (tokens(&usage["total"]), tokens(&usage["last"]));
            let before = *self.before.get_or_insert_with(|| {
                std::array::from_fn(|at| total[at].saturating_sub(last[at]))
            });
            let [input, cached, output] =
                std::array::from_fn(|at| Some(total[at].saturating_sub(before[at])));
            (self.usage.input, self.usage.cached, self.usage.output) = (input, cached, output);
        }
        if let Some(used) = number(&usage["last"]["totalTokens"]) {
            let window = number(&usage["modelContextWindow"]);
            self.usage.context = Some(Context { used, window });
        }
        out.events.push(Event::Usage(self.usage));
    }

    fn item(&mut self, thread: &str, item: &Value, done: bool, out: &mut Output) {
        let own = self.is_own(thread);
        if some(&item["id"]).is_none() {
            return;
        }
        let id = self.item_id(thread, &item["id"]);
        let (kind, title, target, output) = match item["type"].as_str() {
            // A plan that it proposes, not the list of its steps.
            Some("agentMessage" | "plan") => {
                if own && done {
                    let text = clean(&text(&item["text"]));
                    out.events.push(Event::TextDone { item: id, text });
                }
                return;
            }
            Some("userMessage") => {
                let known = text(&item["clientId"]);
                self.sent.settle(&known, Delivery::Accepted, out);
                return;
            }
            Some("contextCompaction") => {
                if own && done {
                    out.notice("Codex summed up earlier messages to make room.");
                }
                return;
            }
            Some("commandExecution") => {
                let command = text(&item["command"]);
                let command = Raw::line(inner_command(&command));
                let output = some(&item["aggregatedOutput"]);
                let (kind, title) = command_kind(&item["commandActions"]);
                (kind, Raw::line(title), Some(command), output)
            }
            Some("fileChange") => {
                if done {
                    self.changes.remove(&id);
                } else {
                    self.learn_change(&id, &item["changes"], out);
                }
                let paths: Vec<String> = list(&item["changes"])
                    .map(|change| text(&change["path"]))
                    .collect();
                let target = Raw::line(&paths.join(", "));
                (Kind::Edit, Raw::line("Edit files"), Some(target), None)
            }
            Some("mcpToolCall") => {
                let (server, tool) = (text(&item["server"]), text(&item["tool"]));
                let parts = list(&item["result"]["content"]).filter_map(|it| it["text"].as_str());
                let output = some(&item["error"]["message"])
                    .unwrap_or_else(|| parts.collect::<Vec<_>>().join("\n"));
                let title = Raw::line(&format!("Use {tool} from {server}"));
                (Kind::Other, title, None, Some(output))
            }
            Some("webSearch") => {
                let query = some(&item["query"]).map(|it| Raw::line(&it));
                (Kind::Web, Raw::line("Search the web"), query, None)
            }
            Some("collabAgentToolCall") => {
                let prompt = some(&item["prompt"]).map(|it| Raw::line(&it));
                let sender = some(&item["senderThreadId"]).unwrap_or_else(|| thread.into());
                for helper in list(&item["receiverThreadIds"]).filter_map(Value::as_str) {
                    if item["tool"] == "spawnAgent" {
                        self.sent_by(&sender, helper);
                    }
                    if !self.is_own(helper) && prompt.is_some() {
                        self.other(helper, prompt.clone(), None, out);
                    }
                }
                let title = match item["tool"].as_str() {
                    Some("spawnAgent") => "Send a helper",
                    Some("wait") => "Wait for helpers",
                    Some("closeAgent" | "interruptAgent") => "Stop a helper",
                    _ => "Work with helpers",
                };
                (Kind::Other, Raw::line(title), prompt, None)
            }
            // That a helper is done is no step. Its own turn says so too.
            Some("subAgentActivity") if item["kind"] == "completed" || self.steps.is_open(&id) => {
                if done {
                    self.steps.finish(&id, Status::Done, None, out);
                }
                return;
            }
            Some("subAgentActivity") => {
                let path = text(&item["agentPath"]);
                let name = path.rsplit('/').next().unwrap_or_default();
                let name = Some(Raw::line(name)).filter(|it| !it.unfiltered().is_empty());
                let title = match item["kind"].as_str() {
                    Some("started") => "Send a helper",
                    Some("interrupted") => "Stop a helper",
                    _ => "Work with helpers",
                };
                if let Some(helper) = some(&item["agentThreadId"]) {
                    if item["kind"] == "started" {
                        self.sent_by(thread, &helper);
                    }
                    self.other(&helper, name.clone(), None, out);
                }
                (Kind::Other, Raw::line(title), name, None)
            }
            Some("imageView") => {
                let path = Some(Raw::line(&text(&item["path"])));
                (Kind::Read, Raw::line("Look at a picture"), path, None)
            }
            Some("imageGeneration") => {
                let path = some(&item["savedPath"]).map(|it| Raw::line(&it));
                (Kind::Other, Raw::line("Make a picture"), path, None)
            }
            _ => return,
        };
        let changed: Vec<&str> = list(&item["changes"]).flat_map(changed).collect();
        let files = changed.iter().map(|path| File {
            path: Raw::line(path),
            outside: outside(&self.folder, path),
        });
        let files = files.collect();
        let named = ["path", "savedPath", "cwd"].iter();
        let named = named.filter_map(|field| item[field].as_str());
        let command = paths(inner_command(&text(&item["command"])));
        let named = command.iter().map(String::as_str).chain(named);
        let status = match item["status"].as_str() {
            Some("failed") => Status::Failed,
            Some("declined") => Status::Declined,
            _ if done => Status::Done,
            _ => Status::Running,
        };
        let step = Step {
            id: id.clone(),
            kind,
            title,
            target,
            outside: places(&self.folder, changed.into_iter().chain(named)),
            status: Status::Running,
            output: None,
            omitted: 0,
            files,
            from: self.helper(thread),
        };
        if !self.steps.is_open(&id) {
            self.steps.begin(step, out);
        } else if done {
            // Only its end says what it really did.
            self.steps.learn(step);
        }
        if done {
            self.steps.finish(&id, status, output.as_deref(), out);
        }
    }

    fn sent_by(&mut self, sender: &str, helper: &str) {
        let parent = (!self.is_own(sender)).then(|| sender.to_string());
        if !self.is_own(helper) {
            self.others.entry(helper.into()).or_default().parent = parent;
        }
    }

    fn learn_change(&mut self, id: &str, changes: &Value, out: &mut Output) {
        let parts = list(changes).map(|change| {
            let kind = &change["kind"];
            let more = others(kind, &["type"]);
            let kind = kind.as_str().or(kind["type"].as_str());
            let mut what = exact_line(kind.unwrap_or("change"));
            if let Some(more) = more.strip_prefix('\n') {
                what = format!("{what}, {}", exact_line(more));
            }
            let more = exact(&others(change, &["path", "diff", "kind"]));
            let path = exact_line(&text(&change["path"]));
            let diff = exact_file(&text(&change["diff"]));
            format!("{what} {path}\n{diff}{more}")
        });
        let action = parts.collect::<Vec<_>>().join("\n\n");
        let outside = places(&self.folder, list(changes).flat_map(changed));
        let change = Change { action, outside };
        if change.action.is_empty() || self.changes.get(id) == Some(&change) {
            return;
        }
        self.changes.insert(id.into(), change);
        // What was shown is not what would happen any more.
        for ask in self.asks.withdraw_step(id, out) {
            let method = text(&ask.request["method"]);
            self.asked(&ask.theirs, &method, &ask.request["params"], out);
        }
    }

    fn asked(&mut self, id: &Value, method: &str, params: &Value, out: &mut Output) {
        const TOOL: &str = "mcp_tool_call";
        let thread = text(&params["threadId"]);
        let from = self.helper(&thread);
        let request = json!({ "method": method, "params": params });
        if self.asks.knows(id, &request, out) {
            return;
        }
        let step = self.item_id(&thread, &params["itemId"]);
        let action = match method {
            _ if self.is_of_another_turn(&thread, params) => {
                let words = "Codex asked for something in a turn that is over. It was declined.";
                return refuse(id, method, params, words, out);
            }
            "item/tool/requestUserInput" => return self.questions(id, request, step, from, out),
            // For the whole turn, for a folder or for good.
            "item/permissions/requestApproval" => return too_much(id, method, params, out),
            "item/commandExecution/requestApproval" | "item/fileChange/requestApproval"
                if !params["grantRoot"].is_null() || !offers(params, "accept") =>
            {
                return too_much(id, method, params, out);
            }
            "item/commandExecution/requestApproval" => self.run(params, from.as_ref()),
            "item/fileChange/requestApproval" => self.edit(&step, params),
            "mcpServer/elicitation/request" if params["_meta"]["codex_approval_kind"] == TOOL => {
                use_tool(params)
            }
            "mcpServer/elicitation/request" => {
                let words = "A tool server asked for a form, which Axio does not show yet. \
                             It was declined.";
                return refuse(id, method, params, words, out);
            }
            _ => {
                let error = json!({ "code": -32601, "message": "Axio does not support this" });
                return out.messages.push(json!({ "id": id, "error": error }));
            }
        };
        let complete = action.complete;
        let ask = Ask {
            theirs: id.clone(),
            request,
            step: step.clone(),
            helper: from.as_ref().map(|it| it.id.clone()),
            wants: Wants::Yes { complete },
        };
        let Some(own) = self.asks.open(ask, out) else {
            return;
        };
        out.events.push(Event::Approval(Approval {
            id: own,
            step: Some(step).filter(|step| self.steps.is_open(step)),
            kind: action.kind,
            title: Raw::line(&action.title),
            action: Raw::written_out(action.text),
            complete,
            repeat: complete && action.repeat,
            outside: action.outside,
            folder: some(&params["cwd"]).map(|it| Raw::written_out(exact_line(&it))),
            why: some(&params["reason"]).map(|it| Raw::text(&it)),
            from,
            tried: tried(method, params),
            reasons: ABILITIES.reasons,
            leaves_planning: false,
        }));
    }

    fn run(&self, params: &Value, from: Option<&Helper>) -> Action {
        let command = text(&params["command"]);
        let host = some(&params["networkApprovalContext"]["host"]);
        let kind = some(&params["kind"]).unwrap_or_else(|| "command".into());
        let more = more(params, &["command", "cwd"]);
        // A helper that nobody announced could be any of them.
        let known = from.is_none_or(|helper| helper.name.is_some());
        let folder = some(&params["cwd"]);
        let script = inner_command(&command);
        let outside = places(&self.folder, paths(script).iter().chain(&folder));
        let inside = folder.is_some() && outside.is_empty() && stays_inside(&self.folder, script);
        // What is compared later is the text that was shown.
        let plain =
            exact(&command) == command && folder.as_ref().is_none_or(|it| exact_line(it) == *it);
        Action {
            kind: Kind::Run,
            title: match host.as_ref() {
                _ if kind == "writeStdin" => "Type into a running command".into(),
                Some(host) => format!("Reach {host}"),
                None => "Run a command".into(),
            },
            // It does not say which running command it would type into.
            complete: kind == "command" && (!command.trim().is_empty() || host.is_some()),
            repeat: known && inside && plain && more.is_empty(),
            outside,
            text: exact(&command) + &exact(&more),
        }
    }

    /// The request only names the change, which came before.
    fn edit(&self, step: &str, params: &Value) -> Action {
        let change = self.changes.get(step);
        let what = change.map(|it| it.action.clone()).unwrap_or_default();
        Action {
            kind: Kind::Edit,
            title: "Edit files".into(),
            text: what + &exact(&more(params, &[])),
            complete: change.is_some(),
            repeat: false,
            outside: change.map(|it| it.outside.clone()).unwrap_or_default(),
        }
    }

    fn questions(
        &mut self,
        id: &Value,
        request: Value,
        step: String,
        from: Option<Helper>,
        out: &mut Output,
    ) {
        const METHOD: &str = "item/tool/requestUserInput";
        let params = &request["params"];
        let asked = &params["questions"];
        let count = list(asked).count();
        let fits = |it: &Value| {
            list(&it["options"]).count() <= OPTION_LIMIT && some(&it["question"]).is_some()
        };
        if list(asked).any(|it| it["isSecret"] == true) {
            // It would be kept with the chat.
            let words = "Codex asked for a secret, which Axio does not pass on. It was declined.";
            return refuse(id, METHOD, params, words, out);
        }
        if count == 0 || count > QUESTION_LIMIT || !list(asked).all(fits) {
            let words = "Codex asked something that Axio cannot show. It was declined.";
            return refuse(id, METHOD, params, words, out);
        }
        let questions = list(asked).map(question).collect();
        let ask = Ask {
            theirs: id.clone(),
            request,
            step,
            helper: from.as_ref().map(|it| it.id.clone()),
            wants: Wants::Words,
        };
        if let Some(id) = self.asks.open(ask, out) {
            out.events.push(Event::Questions(Questions {
                id,
                questions,
                from,
            }));
        }
    }

    fn answer(&mut self, ask: &Ask, answer: &Answer, out: &mut Output) {
        let method = text(&ask.request["method"]);
        let result = if *answer == Answer::Allow && ask.can_be_allowed(self.access) {
            match method.as_str() {
                "mcpServer/elicitation/request" => json!({ "action": "accept" }),
                _ => json!({ "decision": "accept" }),
            }
        } else {
            self.steps.decline(&ask.step);
            refusal(&method, &ask.request["params"])
        };
        out.messages
            .push(json!({ "id": ask.theirs, "result": result }));
    }

    fn reply(&mut self, ask: &Ask, replies: Option<Vec<Reply>>, out: &mut Output) {
        let Some(replies) = replies.filter(|_| ask.wants == Wants::Words) else {
            return self.answer(ask, &Answer::Decline { words: None }, out);
        };
        let answers: serde_json::Map<String, Value> = list(&ask.request["params"]["questions"])
            .zip(replies)
            .map(|(question, reply)| {
                let options = reply.options.iter();
                let labels = options.filter_map(|at| some(&question["options"][*at]["label"]));
                let words: Vec<String> = labels.chain(reply.text).collect();
                (text(&question["id"]), json!({ "answers": words }))
            })
            .collect();
        let result = json!({ "answers": answers });
        out.messages
            .push(json!({ "id": ask.theirs, "result": result }));
    }
}

impl Driver for Codex {
    fn abilities(&self) -> Abilities {
        ABILITIES
    }

    fn start(&mut self, out: &mut Output) {
        let client =
            json!({ "name": "axio", "title": "Axio", "version": env!("CARGO_PKG_VERSION") });
        let params = json!({ "clientInfo": client, "capabilities": null });
        self.call(Call::Initialize, "initialize", params, out);
    }

    fn message(&mut self, message: &Value, out: &mut Output) {
        if self.over.is_some() {
            return;
        }
        let id = message.get("id").filter(|id| !id.is_null());
        match (message["method"].as_str(), id) {
            (Some(method), Some(id)) => self.asked(id, method, &message["params"], out),
            (Some(method), None) => self.notified(method, &message["params"], out),
            (None, Some(id)) => {
                if let Some(call) = number(id).and_then(|id| self.open_calls.remove(&id)) {
                    self.answered(call, message, out);
                }
            }
            (None, None) => {}
        }
    }

    fn unreadable(&mut self, head: &[u8], out: &mut Output) {
        let method = heading(head, "method");
        match method.as_str() {
            "item/started" | "item/completed" | "hook/completed" => {
                out.notice("Codex sent a step that is too long to show.");
            }
            "turn/diff/updated" => {}
            _ if method.ends_with("/delta") || method.ends_with("/outputDelta") => {}
            _ => {
                let words = "Codex sent a message that Axio cannot read.";
                self.give_up(Cause::Protocol, Raw::line(words), out);
            }
        }
    }

    fn command(&mut self, command: Command, out: &mut Output) {
        match command {
            Command::Send(prompt) => self.send(prompt, out),
            Command::Steer { id, text, pictures } => match (&self.thread, &self.turn) {
                (Some(thread), Some(turn)) if !self.interrupted => {
                    let params = json!({
                        "threadId": thread,
                        "expectedTurnId": turn,
                        "input": Self::input(&text, &pictures),
                        "clientUserMessageId": id,
                    });
                    self.sent.addition(id.clone());
                    self.call(Call::Steer(id), "turn/steer", params, out);
                }
                _ => out.delivery(id, Delivery::Refused),
            },
            Command::Interrupt => {
                if self.queued.is_some() {
                    self.end_turn(Cause::Interrupted, None, out);
                } else if self.running && !std::mem::replace(&mut self.interrupted, true) {
                    self.stop(out);
                }
            }
            Command::Approve { id, answer } => {
                if let Some(ask) = self.asks.take(&id) {
                    self.answer(&ask, &answer, out);
                }
            }
            Command::Reply { id, replies } => {
                if let Some(ask) = self.asks.take(&id) {
                    self.reply(&ask, replies, out);
                }
            }
            Command::End => {
                for ask in self.asks.take_all() {
                    self.answer(&ask, &Answer::Decline { words: None }, out);
                }
                self.command(Command::Interrupt, out);
                out.close = true;
            }
        }
    }

    fn closed(&mut self, errors: &str, out: &mut Output) {
        let working: Vec<String> = self
            .others
            .iter()
            .filter(|(_, other)| other.running)
            .map(|(thread, _)| thread.clone())
            .collect();
        for thread in working {
            self.other(&thread, None, Some(false), out);
        }
        let cause = match self.interrupted {
            true => Cause::Interrupted,
            false => Cause::Crashed,
        };
        self.give_up(cause, Raw::output(errors.trim()).0, out);
    }
}

/// What else a request says, beside the fields that were `named`.
fn more(params: &Value, named: &[&str]) -> String {
    // Said without need where they are the usual. A command can also be
    // meant for another machine or be typed into one that runs.
    let usual = [("environmentId", "local"), ("kind", "command")];
    let usual = usual.iter().filter(|(field, it)| params[field] == *it);
    let mut shown = [&PLACE[..], named].concat();
    shown.extend(usual.map(|(field, _)| *field));
    others(params, &shown)
}

/// Whether Codex asks after its sandbox stopped a first try, of which some
/// may have happened. First questions can have an id too. A change of files
/// never has one, but only its second question has a reason.
fn tried(method: &str, params: &Value) -> bool {
    match method {
        "item/commandExecution/requestApproval" => {
            text(&params["approvalId"]).starts_with("sandbox-retry:")
        }
        "item/fileChange/requestApproval" => some(&params["reason"]).is_some(),
        _ => false,
    }
}

/// Whether a request can be answered with a word. One that offers none
/// takes the usual ones.
fn offers(params: &Value, word: &str) -> bool {
    let offered = &params["availableDecisions"];
    !offered.is_array() || list(offered).any(|it| it == word)
}

/// The no to a request, in the words it takes.
fn refusal(method: &str, params: &Value) -> Value {
    match method {
        "mcpServer/elicitation/request" => json!({ "action": "decline" }),
        "item/tool/requestUserInput" => json!({ "answers": {} }),
        "item/permissions/requestApproval" => json!({ "permissions": {}, "scope": "turn" }),
        // This one stops the turn as well.
        _ if !offers(params, "decline") && offers(params, "cancel") => {
            json!({ "decision": "cancel" })
        }
        _ => json!({ "decision": "decline" }),
    }
}

/// Declines what the person cannot be asked, and says so.
fn refuse(id: &Value, method: &str, params: &Value, words: &str, out: &mut Output) {
    out.messages
        .push(json!({ "id": id, "result": refusal(method, params) }));
    out.notice(words);
}

fn too_much(id: &Value, method: &str, params: &Value, out: &mut Output) {
    let words = "Codex asked for more than a single action, which Axio never allows. \
                 It was declined.";
    refuse(id, method, params, words, out);
}

fn use_tool(params: &Value) -> Action {
    let about = &params["_meta"];
    let (server, tool) = (text(&params["serverName"]), text(&about["tool_name"]));
    let given = about.get("tool_params");
    let shown = given.filter(|it| !it.is_null());
    let shown = shown.and_then(|it| serde_json::to_string_pretty(it).ok());
    let (shown, words) = (shown.unwrap_or_default(), text(&params["message"]));
    Action {
        kind: Kind::Other,
        title: format!("Use {tool} from {server}"),
        text: format!(
            "{}: {}\n{}\n\n{}",
            exact_line(&server),
            exact_line(&tool),
            exact(&shown),
            exact(&words)
        ),
        complete: !server.is_empty() && !tool.is_empty() && given.is_some(),
        repeat: false,
        outside: Vec::new(),
    }
}

/// The files that one change is about: where it is, and where it goes.
fn changed(change: &Value) -> impl Iterator<Item = &str> {
    let paths = [&change["path"], &change["kind"]["move_path"]];
    paths.into_iter().filter_map(Value::as_str)
}

fn model(value: &Value) -> Model {
    Model {
        id: text(&value["model"]),
        name: clean(&text(&value["displayName"])),
        efforts: list(&value["supportedReasoningEfforts"])
            .map(|it| text(&it["reasoningEffort"]))
            .collect(),
        default: value["isDefault"] == true,
    }
}

fn question(value: &Value) -> Question {
    let choices = list(&value["options"]).map(|option| Choice {
        label: Raw::line(&text(&option["label"])),
        detail: Raw::text(&text(&option["description"])),
    });
    Question {
        text: Raw::text(&text(&value["question"])),
        free: value["isOther"] == true || list(&value["options"]).count() == 0,
        options: choices.collect(),
        many: false,
    }
}

/// What a command does, as far as Codex can tell for all of its parts.
fn command_kind(actions: &Value) -> (Kind, &'static str) {
    let all = |kinds: &[&str]| {
        let mut parts = list(actions).peekable();
        parts.peek().is_some() && parts.all(|it| kinds.contains(&text(&it["type"]).as_str()))
    };
    if all(&["read"]) {
        (Kind::Read, "Read files")
    } else if all(&["read", "search", "listFiles"]) {
        (Kind::Search, "Look through files")
    } else {
        (Kind::Run, "Run a command")
    }
}

/// The script in a call of a shell such as `/bin/sh -lc 'ls'`.
fn inner_command(command: &str) -> &str {
    let mut parts = command.splitn(3, ' ');
    let (Some(shell), Some("-lc" | "-c"), Some(script)) =
        (parts.next(), parts.next(), parts.next())
    else {
        return command;
    };
    if !shell.ends_with("sh") {
        return command;
    }
    let script = script.trim();
    let mark = script.chars().next().filter(|it| ['\'', '"'].contains(it));
    match mark {
        Some(mark) if script.len() > 1 && script.ends_with(mark) => &script[1..script.len() - 1],
        _ => script,
    }
}

/// The version in how Codex names itself, such as `axio/0.180.0 (Linux)`.
fn own_version(agent: &str) -> Option<String> {
    version(agent.split_once('/')?.1.split_whitespace().next()?)
}

/// The windows of an allowance.
fn limits(told: &Value) -> Vec<Limit> {
    let whose = some(&told["limitName"]);
    [&told["primary"], &told["secondary"]]
        .into_iter()
        .filter(|window| window.is_object())
        .map(|window| {
            let stretch = match number(&window["windowDurationMins"]) {
                Some(10_080) => "Week".into(),
                Some(1_440) => "Day".into(),
                Some(minutes) if minutes > 60 && minutes % 1_440 == 0 => {
                    format!("{} days", minutes / 1_440)
                }
                Some(60) => "Hour".into(),
                Some(minutes) if minutes > 60 && minutes % 60 == 0 => {
                    format!("{} hours", minutes / 60)
                }
                Some(minutes) => format!("{minutes} minutes"),
                None => "Usage".into(),
            };
            Limit {
                name: Raw::line(&match &whose {
                    Some(whose) => format!("{stretch}, {whose}"),
                    None => stretch,
                }),
                used_percent: number(&window["usedPercent"]).and_then(|it| it.try_into().ok()),
                resets_at: number(&window["resetsAt"]),
                reached: false,
            }
        })
        .collect()
}
