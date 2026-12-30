//! Codex's `app-server` protocol: JSON-RPC over lines, with one thread for
//! the conversation and one for each helper.

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::{
    Abilities, Access, Cause, Command, Context, Delivery, Driver, End, Event, Limit, Model, Output,
    Picture, PlanStep, Prompt, Raw, Ready, Setup, State, Usage,
    agent::version,
    fields::{heading, list, number, some, text},
    sent::Sent,
    text::clean,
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

/// How many pages of models are asked for.
const MODEL_PAGES: usize = 10;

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
    usage: Usage,
    /// Tokens of the whole thread before this turn: input, cached, output.
    before: Option<[u64; 3]>,
    limits: Vec<Limit>,
    /// The last failure it told of, in case the end of the turn has none.
    trouble: Option<String>,
    /// Nothing more can come of this agent.
    over: Option<End>,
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

    /// Whether something belongs to another turn than the one at work.
    fn is_of_another_turn(&self, params: &Value) -> bool {
        let turn = some(&params["turnId"]).or_else(|| some(&params["turn"]["id"]));
        turn.is_some_and(|turn| match &self.turn {
            Some(now) => *now != turn,
            None => !self.running,
        })
    }

    fn notified(&mut self, method: &str, params: &Value, out: &mut Output) {
        let thread = text(&params["threadId"]);
        // Each helper has a thread of its own.
        if !self.is_own(&thread) || method != "turn/started" && self.is_of_another_turn(params) {
            return;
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
            "item/started" => self.item(&params["item"], false, out),
            "item/completed" => self.item(&params["item"], true, out),
            _ => {}
        }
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

    fn item(&mut self, item: &Value, done: bool, out: &mut Output) {
        let Some(id) = some(&item["id"]) else {
            return;
        };
        match item["type"].as_str() {
            // A plan that it proposes, not the list of its steps.
            Some("agentMessage" | "plan") if done => {
                let text = clean(&text(&item["text"]));
                out.events.push(Event::TextDone { item: id, text });
            }
            Some("userMessage") => {
                let known = text(&item["clientId"]);
                self.sent.settle(&known, Delivery::Accepted, out);
            }
            Some("contextCompaction") if done => {
                out.notice("Codex summed up earlier messages to make room.");
            }
            _ => {}
        }
    }

    fn asked(id: &Value, method: &str, params: &Value, out: &mut Output) {
        match method {
            "item/commandExecution/requestApproval"
            | "item/fileChange/requestApproval"
            | "item/permissions/requestApproval"
            | "item/tool/requestUserInput"
            | "mcpServer/elicitation/request" => {
                let words = "Codex asked for something that Axio does not show yet. \
                             It was declined.";
                refuse(id, method, params, words, out);
            }
            _ => {
                let error = json!({ "code": -32601, "message": "Axio does not support this" });
                out.messages.push(json!({ "id": id, "error": error }));
            }
        }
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
            (Some(method), Some(id)) => Self::asked(id, method, &message["params"], out),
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
            // It has asked nothing that is still open.
            Command::Approve { .. } | Command::Reply { .. } => {}
            Command::End => {
                self.command(Command::Interrupt, out);
                out.close = true;
            }
        }
    }

    fn closed(&mut self, errors: &str, out: &mut Output) {
        let cause = match self.interrupted {
            true => Cause::Interrupted,
            false => Cause::Crashed,
        };
        self.give_up(cause, Raw::output(errors.trim()).0, out);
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
