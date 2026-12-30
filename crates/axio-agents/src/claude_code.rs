//! Claude Code's `stream-json` protocol: one JSON object per line, with
//! requests for permission and interrupts as `control_request`s.

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::{
    Abilities, Access, Answer, Approval, Cause, Choice, Command, Context, Delivery, Driver, End,
    Event, File, Helper, Kind, Limit, Model, OPTION_LIMIT, Output, Picture, PlanStep, Prompt,
    QUESTION_LIMIT, Question, Questions, Raw, Ready, Reply, Setup, State, Status, Step, Usage,
    Work,
    agent::{permission_mode, version},
    asks::{Ask, Asks, Wants},
    fields::{heading, list, number, others, some, text},
    sent::Sent,
    steps::Steps,
    text::{clean, exact, exact_file, exact_line, outside, paths, places},
};

/// Modes that let more happen without a question than was agreed to.
const LOOSER: [&str; 4] = ["acceptEdits", "auto", "dontAsk", "bypassPermissions"];

const TOO_LONG: &str = "Claude Code sent the result of a step that is too long to show.";

/// Fields of a tool with which a yes to one step would allow later ones too:
/// commands that a plan asks for, and what a helper may do. Newer versions
/// ignore both.
const WIDER: [(&str, &str); 3] = [
    ("ExitPlanMode", "allowedPrompts"),
    ("Agent", "mode"),
    ("Task", "mode"),
];

/// Tools that run commands, one for each system.
const SHELLS: [&str; 2] = ["Bash", "PowerShell"];

/// Tools that change something, by the start of their names.
const WRITERS: [&str; 7] = [
    "Bash",
    "PowerShell",
    "Edit",
    "MultiEdit",
    "Write",
    "NotebookEdit",
    "mcp__",
];

pub(crate) struct ClaudeCode {
    folder: String,
    resume: Option<String>,
    model: Option<String>,
    effort: Option<String>,
    access: Access,
    abilities: Abilities,
    requests: u64,
    greeting: Option<String>,
    /// Requests that a turn cannot go on without, and the one that says so.
    mode: Option<String>,
    model_change: Option<String>,
    /// The model of that request, which it has only once it says so.
    wished: Option<String>,
    /// The request to stop this turn.
    stopping: Option<String>,
    /// Messages that are gone, of which its receipt knows more, each with
    /// the state it was told in.
    unsure: Vec<(String, String)>,
    conversation: String,
    /// The message that comes in pieces, and the part of it.
    message: Option<String>,
    part: u64,
    /// The last message that came whole, and how many parts of it did.
    whole: (String, u64),
    running: bool,
    interrupted: bool,
    /// Whether any of the reply was passed on in this turn.
    spoke: bool,
    /// A limit refused the turn. Whether it was told already.
    refused: Option<bool>,
    signed_out: bool,
    sent: Sent,
    asks: Asks,
    steps: Steps,
    helpers: HashMap<String, Helper>,
    /// The helper that each step sent, if it has an id of its own.
    sent_by: HashMap<String, String>,
    background: Vec<(String, Raw)>,
    usage: Usage,
    /// Input, cached and output tokens of this turn, and how many of them
    /// came before the message that is counted now.
    spent: [u64; 3],
    before: [u64; 3],
    counted: String,
    /// The model of that message, and of the one that says how full the
    /// conversation is. Another model can have another window.
    by: Option<String>,
    filled_by: Option<String>,
    /// Whether a result came, after which the next can hold its cost too.
    had_result: bool,
    /// How the turn ends if nothing that waits to be read is read any more.
    held: Option<End>,
    /// Nothing more can come of this agent.
    over: Option<End>,
}

impl ClaudeCode {
    pub fn new(setup: Setup) -> Self {
        Self {
            folder: setup.folder,
            conversation: setup.resume.clone().unwrap_or(setup.fresh),
            resume: setup.resume,
            model: setup.model,
            effort: setup.effort,
            access: setup.access,
            abilities: Abilities {
                resume: true,
                // Known once it is open. Older versions do not say what
                // becomes of an addition.
                steer: false,
                pictures: true,
                plan: true,
                effort: true,
                reasons: true,
                usage: true,
                // Its planning mode and the tools it is started with are
                // no sandbox.
                read_only: false,
            },
            requests: 0,
            greeting: None,
            mode: None,
            model_change: None,
            wished: None,
            stopping: None,
            unsure: Vec::new(),
            message: None,
            part: 0,
            whole: (String::new(), 0),
            running: false,
            interrupted: false,
            spoke: false,
            refused: None,
            signed_out: false,
            sent: Sent::default(),
            asks: Asks::default(),
            steps: Steps::default(),
            helpers: HashMap::new(),
            sent_by: HashMap::new(),
            background: Vec::new(),
            usage: Usage::default(),
            spent: [0; 3],
            before: [0; 3],
            counted: String::new(),
            by: None,
            filled_by: None,
            had_result: false,
            held: None,
            over: None,
        }
    }

    /// Asks Claude Code for something and gives the id of the request.
    fn control(&mut self, request: Value, out: &mut Output) -> String {
        self.requests += 1;
        let id = format!("axio-{}", self.requests);
        out.messages.push(json!({
            "type": "control_request", "request_id": id, "request": request,
        }));
        id
    }

    /// Text that goes `as_written` opens no file and runs none of the
    /// agent's own commands.
    fn say(id: &str, words: &str, as_written: bool, pictures: &[Picture], out: &mut Output) {
        // Text alone goes as it is, so that its own commands still work.
        let content = if pictures.is_empty() {
            json!(words)
        } else {
            let pictures = pictures.iter().map(|picture| {
                json!({ "type": "image", "source": {
                    "type": "base64", "media_type": picture.media, "data": picture.base64 } })
            });
            // An empty text would be refused.
            let words = (!words.is_empty()).then(|| json!({ "type": "text", "text": words }));
            pictures.chain(words).collect()
        };
        let mut message = json!({
            "type": "user",
            "message": { "role": "user", "content": content },
            "parent_tool_use_id": null,
            "session_id": "",
            "uuid": id,
            // Without it, it is not counted among those that wait.
            "origin": { "kind": "human" },
        });
        if as_written {
            message["client_composed"] = json!(true);
        }
        out.messages.push(message);
    }

    fn send(&mut self, prompt: Prompt, out: &mut Output) {
        if self.running || self.over.is_some() {
            out.delivery(prompt.id, Delivery::Refused);
            let end = self.over.clone().filter(|_| !self.running);
            return out.events.extend(end.map(Event::TurnEnded));
        }
        self.access = prompt.access;
        // Said every time, whatever its own settings start with.
        let mode = json!({
            "subtype": "set_permission_mode", "mode": permission_mode(prompt.access),
        });
        self.mode = Some(self.control(mode, out));
        if prompt.model != self.model || self.model_change.is_some() {
            let model = prompt.model.as_deref().unwrap_or("default");
            let change = json!({ "subtype": "set_model", "model": model });
            self.model_change = Some(self.control(change, out));
            self.wished = prompt.model;
        }
        if prompt.effort != self.effort {
            out.notice("Claude Code goes on with the effort it was started with.");
        }
        self.begin();
        let (words, as_written) = match prompt.earlier.filter(|_| self.resume.is_none()) {
            // It also holds what an agent wrote, and an `@` in that must not
            // open a file.
            Some(earlier) => (format!("{earlier}\n\n{}", prompt.text), true),
            None => (prompt.text, false),
        };
        Self::say(&prompt.id, &words, as_written, &prompt.pictures, out);
        self.sent.prompt(prompt.id);
    }

    fn begin(&mut self) {
        self.running = true;
        self.interrupted = false;
        self.spoke = false;
        self.refused = None;
        self.signed_out = false;
        self.usage = Usage {
            context: self.usage.context,
            ..Usage::default()
        };
        (self.spent, self.before) = ([0; 3], [0; 3]);
        self.counted.clear();
    }

    /// Notices a turn that nobody asked for.
    fn wake(&mut self, out: &mut Output) {
        if !self.running {
            self.begin();
            out.events.push(Event::TurnStarted);
        }
    }

    fn end_turn(&mut self, cause: Cause, said: Option<Raw>, out: &mut Output) {
        (self.held, self.stopping) = (None, None);
        self.unsure.clear();
        self.asks.end_turn(out);
        // Without the conversation there was nothing to read it in.
        let state = match cause {
            Cause::ConversationLost => Delivery::Refused,
            _ => Delivery::Unknown,
        };
        self.sent.end(state, out);
        if std::mem::take(&mut self.running) {
            out.events.push(Event::TurnEnded(End { cause, said }));
        }
    }

    /// Ends the turn as its last result said, if one waits.
    fn end_held(&mut self, out: &mut Output) {
        if let Some(End { cause, said }) = self.held.take() {
            self.end_turn(cause, said, out);
        }
    }

    /// Something that waited is read, so the last result was not the end.
    fn go_on(&mut self, out: &mut Output) {
        let failure = self.held.take().and_then(|end| end.said);
        if let Some(words) = failure {
            out.notice(words.unfiltered());
        }
    }

    /// Learns which messages of the person this one answers, and says
    /// whether it names any.
    fn answers(&mut self, message: &Value, out: &mut Output) -> bool {
        let named = list(&message["user_message_uuids"]).chain([&message["user_message_uuid"]]);
        let named: Vec<&str> = named.filter_map(Value::as_str).collect();
        for id in &named {
            self.sent.settle(id, Delivery::Accepted, out);
        }
        !named.is_empty()
    }

    /// Claude Code took these back unread, as we asked.
    fn given_back(&mut self, ids: &[&str], out: &mut Output) {
        let prompt = ids.iter().any(|id| self.sent.is_prompt(id));
        for id in ids {
            self.sent.settle(id, Delivery::Refused, out);
        }
        if prompt {
            // It never began, so there is no other end to wait for.
            self.end_turn(Cause::Interrupted, None, out);
        } else if !self.sent.is_open() {
            self.end_held(out);
        }
    }

    /// Nothing more comes of a message, which can have been read before.
    fn gone(&mut self, id: &str, state: &str, out: &mut Output) {
        let prompt = self.sent.is_prompt(id);
        self.sent.settle(id, Delivery::Unknown, out);
        if prompt && state == "cancelled" {
            // By a turn that read it and failed. Its result has the reason.
            self.go_on(out);
        } else if prompt {
            let words = "Claude Code did not say what became of the message.";
            let (cause, said) = match self.interrupted {
                true => (Cause::Interrupted, None),
                false => (Cause::Failed, Some(Raw::line(words))),
            };
            self.end_turn(cause, said, out);
        } else if !self.sent.is_open() {
            self.end_held(out);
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

    /// Whether Claude Code says that it has no such conversation.
    fn lost(&self, words: &str) -> bool {
        self.resume.is_some() && words.contains("No conversation found")
    }

    /// The part of the reply that comes in pieces now.
    fn piece(&self) -> String {
        format!(
            "{}:{}",
            self.message.as_deref().unwrap_or_default(),
            self.part
        )
    }

    /// The same for a part that is done. `alone` says that its message
    /// holds nothing else, which is how the parts of a stream end, each
    /// before the next begins.
    fn part(&mut self, message: &str, at: usize, alone: bool) -> String {
        if self.message.as_deref() == Some(message) {
            return match alone {
                true => self.piece(),
                false => format!("{message}:{at}"),
            };
        }
        if self.whole.0 != message {
            self.whole = (message.into(), 0);
        }
        self.whole.1 += 1;
        format!("{message}:{}", self.whole.1 - 1)
    }

    fn streamed(&mut self, message: &Value, out: &mut Output) {
        let event = &message["event"];
        match event["type"].as_str() {
            Some("message_start") => {
                self.wake(out);
                self.answers(message, out);
                self.go_on(out);
                self.message = some(&event["message"]["id"]);
                self.part = 0;
                let message = text(&event["message"]["id"]);
                self.used(&message, &event["message"], out);
            }
            Some("message_delta") => {
                let message = self.message.clone().unwrap_or_default();
                self.used(&message, event, out);
            }
            Some("content_block_start") => self.part = number(&event["index"]).unwrap_or(0),
            Some("content_block_delta") => {
                let item = self.piece();
                let delta = &event["delta"];
                let (words, thought) = (clean(&text(&delta["text"])), &delta["thinking"]);
                if !words.is_empty() {
                    self.spoke = true;
                    let delta = words;
                    out.events.push(Event::Text { item, delta });
                } else if let Some(thought) = thought.as_str().filter(|it| !it.is_empty()) {
                    let delta = clean(thought);
                    out.events.push(Event::Reasoning { item, delta });
                }
            }
            _ => {}
        }
    }

    fn assistant(&mut self, message: &Value, out: &mut Output) {
        // Its own words about a failure come again at the end of the turn.
        match message["error"].as_str() {
            Some("rate_limit") => {
                self.refused.get_or_insert(false);
                return;
            }
            Some("authentication_failed") => {
                self.signed_out = true;
                return;
            }
            Some(_) => return,
            None => {}
        }
        let own = message;
        let message = &message["message"];
        if message["model"] != "<synthetic>" && message.is_object() {
            self.wake(out);
            self.answers(own, out);
            self.go_on(out);
        }
        let id = some(&message["id"]).unwrap_or_else(|| text(&own["uuid"]));
        let alone = list(&message["content"]).count() == 1;
        for (at, block) in list(&message["content"]).enumerate() {
            let item = self.part(&id, at, alone);
            match block["type"].as_str() {
                Some("text") => {
                    self.spoke = true;
                    let text = clean(&text(&block["text"]));
                    out.events.push(Event::TextDone { item, text });
                }
                Some("tool_use") => self.tool(block, None, out),
                _ => {}
            }
        }
        self.used(&id, message, out);
    }

    /// Takes in what one message used, which is said several times and only
    /// grows until it is done.
    fn used(&mut self, message: &str, from: &Value, out: &mut Output) {
        if self.counted != message {
            self.counted = message.into();
            self.before = self.spent;
            self.by = None;
        }
        self.by = some(&from["model"]).or_else(|| self.by.take());
        let usage = &from["usage"];
        let field = |name: &str| number(&usage[name]).unwrap_or(0);
        let cached = field("cache_read_input_tokens");
        let fresh = field("input_tokens").saturating_add(field("cache_creation_input_tokens"));
        let now = [fresh.saturating_add(cached), cached, field("output_tokens")];
        let was = self.spent;
        self.spent = std::array::from_fn(|at| was[at].max(self.before[at].saturating_add(now[at])));
        if self.spent == was {
            return;
        }
        let [input, cached, output] = self.spent;
        let same = self.by.is_some() && self.by == self.filled_by;
        self.filled_by.clone_from(&self.by);
        let window = self.usage.context.and_then(|it| it.window);
        self.usage = Usage {
            input: Some(input),
            cached: Some(cached),
            output: Some(output),
            context: Some(Context {
                used: (input - self.before[0]).saturating_add(output - self.before[2]),
                window: window.filter(|_| same),
            }),
            ..self.usage
        };
        out.events.push(Event::Usage(self.usage));
    }

    fn tool(&mut self, block: &Value, from: Option<Helper>, out: &mut Output) {
        let (name, input) = (text(&block["name"]), &block["input"]);
        if name == "TodoWrite" {
            // A helper's plan is not the plan.
            if from.is_none() {
                let steps = list(&input["todos"]).map(|todo| PlanStep {
                    text: Raw::line(&text(&todo["content"])),
                    state: match todo["status"].as_str() {
                        Some("completed") => State::Done,
                        Some("in_progress") => State::Active,
                        _ => State::Pending,
                    },
                });
                out.events.push(Event::Plan(steps.collect()));
            }
            return;
        }
        let Some(id) = some(&block["id"]) else {
            return;
        };
        let tool = Tool::read(&name, input);
        let files = tool.paths.iter().filter(|_| tool.kind == Kind::Edit);
        let files = files.map(|path| File {
            path: Raw::line(path),
            outside: outside(&self.folder, path),
        });
        let step = Step {
            id,
            kind: tool.kind,
            files: files.collect(),
            title: tool.title,
            target: tool.target,
            outside: places(&self.folder, &tool.paths),
            status: Status::Running,
            output: None,
            omitted: 0,
            from,
        };
        self.steps.begin(step, out);
    }

    fn results(&mut self, message: &Value, out: &mut Output) {
        for block in list(&message["message"]["content"]) {
            if block["type"] != "tool_result" {
                continue;
            }
            let output = match &block["content"] {
                Value::Array(parts) => {
                    let parts = parts.iter().filter_map(|part| part["text"].as_str());
                    parts.collect::<Vec<_>>().join("\n")
                }
                content => text(content),
            };
            let status = match block["is_error"].as_bool() {
                Some(true) => Status::Failed,
                _ => Status::Done,
            };
            let id = text(&block["tool_use_id"]);
            self.steps.finish(&id, status, Some(&output), out);
            self.returned(&id, &message["tool_use_result"], out);
        }
    }

    /// The step that sent a helper is over, and so is the helper unless it
    /// went on in the background.
    fn returned(&mut self, step: &str, result: &Value, out: &mut Output) {
        let goes_on = ["async_launched", "remote_launched"].map(Value::from);
        let helper = self.sent_by.remove(step).unwrap_or_else(|| step.into());
        let listed = self.background.iter().any(|(id, _)| *id == helper);
        if !listed && !goes_on.contains(&result["status"]) {
            self.asks.end_helper(&helper, out);
        }
    }

    /// What a helper does. What it says stays with it.
    fn beneath(&mut self, call: &str, message: &Value, out: &mut Output) {
        let id = some(&message["agent_id"]).unwrap_or_else(|| call.into());
        self.meet(&id, call, &message["task_description"]);
        match message["type"].as_str() {
            Some("assistant") => {
                for block in list(&message["message"]["content"]) {
                    if block["type"] == "tool_use" {
                        self.tool(block, Some(self.helper(&id)), out);
                    }
                }
            }
            Some("user") => self.results(message, out),
            _ => {}
        }
    }

    /// Learns who a helper is from the step that sent it.
    fn meet(&mut self, id: &str, call: &str, name: &Value) {
        let parent = self.steps.helper(call).map(|it| it.id.clone());
        let known = self.helper(id);
        let helper = Helper {
            parent: parent.or(known.parent),
            name: some(name).map(|it| Raw::line(&it)).or(known.name),
            ..known
        };
        self.helpers.insert(id.into(), helper);
        if id != call {
            self.sent_by.insert(call.into(), id.into());
        }
    }

    fn helper(&self, id: &str) -> Helper {
        let known = self.helpers.get(id).cloned();
        known.unwrap_or_else(|| Helper {
            id: id.into(),
            parent: None,
            name: None,
        })
    }

    fn system(&mut self, message: &Value, out: &mut Output) {
        match message["subtype"].as_str() {
            Some("init") => self.opened(message, out),
            Some("task_started") => {
                if let Some(id) = some(&message["task_id"]) {
                    let call = text(&message["tool_use_id"]);
                    self.meet(&id, &call, &message["description"]);
                }
            }
            Some("task_notification") => self.asks.end_helper(&text(&message["task_id"]), out),
            Some("background_tasks_changed") => self.background(&message["tasks"], out),
            Some("hook_started") => self.hook(message, out),
            Some("hook_response") => self.hook_ended(message, out),
            Some("compact_boundary") => {
                // Unconfirmed: without it, the next reply says how full it is.
                if let Some(used) = number(&message["compact_metadata"]["post_tokens"]) {
                    let window = self.usage.context.and_then(|it| it.window);
                    self.usage.context = Some(Context { used, window });
                    out.events.push(Event::Usage(self.usage));
                }
                out.notice("Claude Code summed up earlier messages to make room.");
            }
            _ => {}
        }
    }

    fn hook(&mut self, message: &Value, out: &mut Output) {
        let id = format!("hook:{}", text(&message["hook_id"]));
        let name = text(&message["hook_name"]);
        self.steps.hook(&id, Kind::Run, &name, None, out);
    }

    fn hook_ended(&mut self, message: &Value, out: &mut Output) {
        let id = format!("hook:{}", text(&message["hook_id"]));
        // One that runs in the background tells only of its end.
        if !self.steps.is_open(&id) {
            self.hook(message, out);
        }
        let status = match message["outcome"] == "success" {
            true => Status::Done,
            false => Status::Failed,
        };
        let output = text(&message["output"]);
        self.steps.finish(&id, status, Some(&output), out);
    }

    /// Checks that it works the way it was told to.
    fn opened(&mut self, message: &Value, out: &mut Output) {
        let conversation = some(&message["session_id"]);
        if let Some(other) = conversation.filter(|it| *it != self.conversation) {
            self.conversation.clone_from(&other);
            out.events.push(Event::Conversation(other));
        }
        // Says that it tells what it read and takes back what it did not.
        let steers = |it: &Value| it == "interrupt_cancel_queued_v1";
        if !self.abilities.steer && list(&message["capabilities"]).any(steers) {
            self.abilities.steer = true;
            out.events.push(Event::Abilities(self.abilities));
        }
        let mode = text(&message["permissionMode"]);
        let reads = self.access == Access::Read;
        let writes = list(&message["tools"])
            .map(text)
            .any(|tool| WRITERS.iter().any(|writer| tool.starts_with(writer)));
        if LOOSER.contains(&mode.as_str()) || reads && (mode == "default" || writes) {
            self.stop(out);
            let words = "Claude Code did not take on what it may do in this turn.";
            self.give_up(Cause::Protocol, Raw::line(words), out);
        }
    }

    fn background(&mut self, tasks: &Value, out: &mut Output) {
        let now: Vec<(String, Raw)> = list(tasks)
            .map(|task| (text(&task["task_id"]), named(&task["description"])))
            .collect();
        let work = |(id, title): &(String, Raw), running| {
            Event::Background(Work {
                id: id.clone(),
                title: title.clone(),
                running,
            })
        };
        let known = |list: &[(String, Raw)], id: &str| list.iter().any(|(it, _)| it == id);
        for ended in self.background.iter().filter(|(id, _)| !known(&now, id)) {
            // A helper has the same id here as in its requests.
            self.asks.end_helper(&ended.0, out);
            out.events.push(work(ended, false));
        }
        let began = now.iter().filter(|(id, _)| !known(&self.background, id));
        out.events.extend(began.map(|it| work(it, true)));
        self.background = now;
    }

    fn limits(&mut self, info: &Value, out: &mut Output) {
        // Someone who pays beyond the limit is not stopped by it. The field
        // is unconfirmed: without it, theirs is told as reached too.
        let rejected = info["status"] == "rejected" && info["isUsingOverage"] != true;
        let kind = text(&info["rateLimitType"]);
        let limit = |name: &str, used: &Value, resets: &Value| {
            let used = used.as_f64().filter(|it| it.is_finite() && *it >= 0.);
            Event::Limit(Limit {
                name: Raw::line(match name {
                    "five_hour" => "5 hours",
                    "seven_day" => "Week",
                    "seven_day_opus" => "Week, Opus",
                    "seven_day_sonnet" => "Week, Sonnet",
                    _ => "Usage",
                }),
                used_percent: used.map(|it| (it * 100.).round() as u32),
                resets_at: number(resets),
                reached: rejected && name == kind,
            })
        };
        // Unconfirmed: without it, there is only the one limit it is about.
        let windows = info["unifiedWindows"].as_object();
        let known = windows.is_some_and(|it| it.contains_key(&kind));
        for (name, window) in windows.into_iter().flatten() {
            let (used, resets) = (&window["utilization"], &window["resetsAt"]);
            out.events.push(limit(name, used, resets));
        }
        if !known && (rejected || !kind.is_empty() || info["utilization"].is_number()) {
            let (used, resets) = (&info["utilization"], &info["resetsAt"]);
            out.events.push(limit(&kind, used, resets));
        }
        self.refused = rejected.then_some(true);
    }

    fn result(&mut self, message: &Value, out: &mut Output) {
        // Its own total can hold earlier turns, those before the program
        // began among them. Only the first of a new conversation cannot.
        // Its tokens are not used at all, as each message says its own.
        let first = !std::mem::replace(&mut self.had_result, true) && self.resume.is_none();
        let cost = message["total_cost_usd"].as_f64().filter(|_| first);
        self.usage.reported_cost = cost.filter(|it| it.is_finite() && *it >= 0.);
        if let (Some(context), Some(models)) =
            (&mut self.usage.context, message["modelUsage"].as_object())
        {
            context.window = window_of(self.filled_by.as_deref(), models);
        }
        if self.usage != Usage::default() {
            out.events.push(Event::Usage(self.usage));
        }

        let words = some(&message["result"]).or_else(|| some(&message["errors"][0]));
        let words = words.unwrap_or_default();
        let failed = message["is_error"] == true || message["subtype"] != "success";
        if failed && self.lost(&words) {
            return self.give_up(Cause::ConversationLost, Raw::line(&words), out);
        }
        self.go_on(out);
        let names = self.answers(message, out);
        // It goes straight on with what waits, and only its own count says
        // that something does: a hook can drop a message without a word.
        let waits = self.sent.is_open() && number(&message["queued_turn_count"]) > Some(0);
        if !failed && !waits && !names {
            self.sent.settle_prompt(Delivery::Accepted, out);
        }
        let refused = self.refused.take();
        let signed_out = std::mem::take(&mut self.signed_out);
        let reason = message["terminal_reason"].as_str();
        let aborted = matches!(reason, Some("aborted_streaming" | "aborted_tools"));
        // It can be done before the wish to stop it arrives.
        let whole = !failed && reason == Some("completed");
        let cause = if aborted || self.interrupted && !whole {
            Cause::Interrupted
        } else if !failed {
            // Its own commands answer nowhere else.
            if !self.spoke && self.running && !words.is_empty() {
                out.events.push(Event::TextDone {
                    item: format!("result:{}", text(&message["uuid"])),
                    text: clean(&words),
                });
            }
            Cause::Completed
        } else if signed_out || words.contains("Please run /login") {
            Cause::NotSignedIn
        } else if let Some(told) = refused {
            if !told {
                out.events.push(Event::Limit(Limit {
                    name: Raw::line("Usage"),
                    used_percent: None,
                    resets_at: None,
                    reached: true,
                }));
            }
            Cause::Limit
        } else {
            Cause::Failed
        };
        let said = match cause {
            Cause::Completed | Cause::Interrupted => None,
            _ if words.is_empty() => some(&message["subtype"]).map(|it| Raw::line(&it)),
            _ => Some(Raw::text(&words)),
        };
        if waits {
            self.spoke = false;
            self.held = Some(End { cause, said });
        } else if self.running {
            self.end_turn(cause, said, out);
        } else if let Some(words) = said {
            // Of something that nobody waited for any more.
            out.notice(words.unfiltered());
        }
    }

    fn request(&mut self, message: &Value, out: &mut Output) {
        let (id, request) = (&message["request_id"], &message["request"]);
        if self.asks.knows(id, request, out) {
            return;
        }
        match request["subtype"].as_str() {
            Some("can_use_tool") => self.permission(id, request, out),
            Some("elicitation") => {
                respond(id, json!({ "action": "decline" }), out);
                out.notice(
                    "A tool server asked for a form, which Axio does not show yet. \
                     It was declined.",
                );
            }
            _ => out.messages.push(json!({
                "type": "control_response",
                "response": { "subtype": "error", "request_id": id,
                    "error": "Axio does not support this request" },
            })),
        }
    }

    fn permission(&mut self, id: &Value, request: &Value, out: &mut Output) {
        let from = some(&request["agent_id"]).map(|it| self.helper(&it));
        let name = text(&request["tool_name"]);
        if name == "AskUserQuestion" {
            return self.questions(id, request, from, out);
        }
        if name == "Skill" {
            return self.skill(id, request, out);
        }
        let input = &one_step(request);
        let step = text(&request["tool_use_id"]);
        let mut tool = Tool::read(&name, input);
        // It can know of one that is not named.
        tool.paths.extend(some(&request["blocked_path"]));
        let (action, complete) = action(&name, input);
        let ask = Ask {
            theirs: id.clone(),
            request: request.clone(),
            step: step.clone(),
            helper: from.as_ref().map(|it| it.id.clone()),
            wants: Wants::Yes { complete },
        };
        let Some(own) = self.asks.open(ask, out) else {
            return;
        };
        let words = some(&input["description"]).filter(|_| SHELLS.contains(&name.as_str()));
        out.events.push(Event::Approval(Approval {
            id: own,
            step: Some(step).filter(|step| self.steps.is_open(step)),
            kind: tool.kind,
            title: tool.title,
            action,
            complete,
            // It does not say which folder a command runs in.
            repeat: false,
            folder: None,
            outside: places(&self.folder, &tool.paths),
            why: words
                .or_else(|| some(&request["decision_reason"]))
                .map(|it| Raw::text(&it)),
            from,
            // It asks before it begins, and a new try is a new step.
            tried: false,
            reasons: true,
            leaves_planning: name == "ExitPlanMode",
        }));
    }

    /// Claude Code asks for a skill that allows tools for the rest of the
    /// turn or brings hooks, and does not say which ones.
    fn skill(&mut self, id: &Value, request: &Value, out: &mut Output) {
        self.steps.decline(&text(&request["tool_use_id"]));
        let words = "This skill can allow more than a single step, which Axio never does. \
                     Go on without it.";
        respond(id, json!({ "behavior": "deny", "message": words }), out);
        let skill = match some(&request["input"]["skill"]) {
            Some(name) => format!("the skill “{}”", Raw::line(&name).unfiltered()),
            None => "a skill".into(),
        };
        let words = format!(
            "Claude Code wanted {skill}, which could then use tools without asking. \
             Axio declined it. Claude Code can do the same steps without it, one by one. \
             The skill still works in Claude Code itself."
        );
        // Not as a line, which would be cut before its end.
        out.events.push(Event::Notice(Raw::text(&words)));
    }

    fn questions(&mut self, id: &Value, request: &Value, from: Option<Helper>, out: &mut Output) {
        let asked = &request["input"]["questions"];
        let count = list(asked).count();
        let fits = |it: &Value| {
            list(&it["options"]).count() <= OPTION_LIMIT && some(&it["question"]).is_some()
        };
        if count == 0 || count > QUESTION_LIMIT || !list(asked).all(fits) {
            let words = format!(
                "Axio can ask at most {QUESTION_LIMIT} questions with {OPTION_LIMIT} options each."
            );
            return respond(id, json!({ "behavior": "deny", "message": words }), out);
        }
        let ask = Ask {
            theirs: id.clone(),
            request: request.clone(),
            step: text(&request["tool_use_id"]),
            helper: from.as_ref().map(|it| it.id.clone()),
            wants: Wants::Words,
        };
        if let Some(own) = self.asks.open(ask, out) {
            out.events.push(Event::Questions(Questions {
                id: own,
                questions: list(asked).map(question).collect(),
                from,
            }));
        }
    }

    fn answer(&mut self, ask: &Ask, answer: Answer, out: &mut Output) {
        let words = match answer {
            Answer::Allow if ask.can_be_allowed(self.access) => {
                // What was shown goes back, so that nothing else happens.
                let input = one_step(&ask.request);
                let response = json!({ "behavior": "allow", "updatedInput": input });
                return respond(&ask.theirs, response, out);
            }
            Answer::Allow if self.access == Access::Read => "This turn may only read.".into(),
            Answer::Allow => "Nobody can agree to what is not shown whole.".into(),
            Answer::Decline { words: None } => "The person declined this.".into(),
            Answer::Decline { words: Some(words) } => {
                format!("The person declined this and says: {words}")
            }
        };
        self.steps.decline(&ask.step);
        let response = json!({ "behavior": "deny", "message": words });
        respond(&ask.theirs, response, out);
    }

    fn reply(&mut self, ask: &Ask, replies: Option<Vec<Reply>>, out: &mut Output) {
        if ask.wants != Wants::Words {
            // A reply is no yes.
            return self.answer(ask, Answer::Decline { words: None }, out);
        }
        let Some(replies) = replies else {
            let words = "The person would rather not answer. Go on as you think best.";
            let response = json!({ "behavior": "deny", "message": words });
            return respond(&ask.theirs, response, out);
        };
        let questions = &ask.request["input"]["questions"];
        let answers: serde_json::Map<String, Value> = list(questions)
            .zip(replies)
            .map(|(question, reply)| {
                let options = reply.options.iter();
                let labels = options.filter_map(|at| some(&question["options"][*at]["label"]));
                let words: Vec<String> = labels.chain(reply.text).collect();
                (text(&question["question"]), words.join(", ").into())
            })
            .collect();
        // Nothing else of the input goes back. It can have notes that would
        // read as if the person had written them.
        let input = json!({ "questions": questions, "answers": answers });
        let response = json!({ "behavior": "allow", "updatedInput": input });
        respond(&ask.theirs, response, out);
    }

    fn response(&mut self, response: &Value, out: &mut Output) {
        let id = some(&response["request_id"]);
        let failed = response["subtype"] == "error";
        let was = |request: &mut Option<String>| {
            let it = id.is_some() && *request == id;
            if it {
                *request = None;
            }
            it
        };
        if was(&mut self.greeting) {
            // A version that cannot answer it can still work.
            out.events.push(Event::Ready(Ready {
                version: version(&text(&response["response"]["claude_code_version"])),
                models: list(&response["response"]["models"]).map(model).collect(),
                abilities: self.abilities,
            }));
        } else if was(&mut self.mode) && failed {
            self.stop(out);
            let words = "Claude Code did not take on what it may do in this turn.";
            self.give_up(Cause::Protocol, Raw::line(words), out);
        } else if was(&mut self.model_change) {
            let wished = self.wished.take();
            if failed {
                let why = text(&response["error"]);
                return out.notice(&format!("Claude Code did not change the model. {why}"));
            }
            self.model = wished;
        } else if was(&mut self.stopping) {
            let unsure = std::mem::take(&mut self.unsure);
            if failed {
                self.interrupted = false;
                let why = text(&response["error"]);
                out.notice(&format!("Claude Code did not stop. {why}"));
            } else {
                let receipt = &response["response"];
                let back = list(&receipt["cancelled"]).filter_map(Value::as_str);
                self.given_back(&back.collect::<Vec<_>>(), out);
                if list(&receipt["still_queued"]).count() == 0 {
                    self.end_held(out);
                }
            }
            for (id, state) in unsure {
                self.gone(&id, &state, out);
            }
        }
    }

    /// What becomes of a message. The change list of Claude Code's SDK has
    /// the states, but not what `discarded` means, and nothing names the
    /// field `command_uuid`. Without it a turn ends just as well.
    fn lifecycle(&mut self, message: &Value, out: &mut Output) {
        let id = text(&message["command_uuid"]);
        match message["state"].as_str() {
            None | Some("queued") => {}
            Some("started") => {
                if self.sent.settle(&id, Delivery::Accepted, out) {
                    self.go_on(out);
                }
            }
            Some("completed") => {
                self.sent.settle(&id, Delivery::Accepted, out);
                if !self.sent.is_open() {
                    self.end_held(out);
                }
            }
            Some(state) if self.stopping.is_some() => self.unsure.push((id, state.into())),
            Some(state) => self.gone(&id, state, out),
        }
    }

    /// Asks it to stop. What it has not read goes too, or it would begin
    /// again to read that.
    fn stop(&mut self, out: &mut Output) {
        let request = json!({ "subtype": "interrupt", "cancel_queued": true });
        self.stopping = Some(self.control(request, out));
    }
}

impl Driver for ClaudeCode {
    fn abilities(&self) -> Abilities {
        self.abilities
    }

    fn start(&mut self, out: &mut Output) {
        if self.resume.is_none() {
            let new = self.conversation.clone();
            out.events.push(Event::Conversation(new));
        }
        self.greeting = Some(self.control(json!({ "subtype": "initialize" }), out));
    }

    fn message(&mut self, message: &Value, out: &mut Output) {
        if self.over.is_some() {
            return;
        }
        // Helpers share the stream.
        if let Some(call) = message["parent_tool_use_id"].as_str() {
            return self.beneath(call, message, out);
        }
        match message["type"].as_str() {
            Some("stream_event") => self.streamed(message, out),
            Some("assistant") => self.assistant(message, out),
            Some("user") => self.results(message, out),
            Some("result") => self.result(message, out),
            Some("system") => self.system(message, out),
            Some("rate_limit_event") => self.limits(&message["rate_limit_info"], out),
            Some("command_lifecycle") => self.lifecycle(message, out),
            Some("control_request") => self.request(message, out),
            Some("control_cancel_request") => self.asks.withdraw(&message["request_id"], out),
            Some("control_response") => self.response(&message["response"], out),
            _ => {}
        }
    }

    fn unreadable(&mut self, head: &[u8], out: &mut Output) {
        match heading(head, "type").as_str() {
            // The result of a tool, such as a large picture.
            "user" => out.notice(TOO_LONG),
            "system" if heading(head, "subtype").starts_with("hook_") => out.notice(TOO_LONG),
            "stream_event" => {}
            _ => {
                let words = "Claude Code sent a message that Axio cannot read.";
                self.give_up(Cause::Protocol, Raw::line(words), out);
            }
        }
    }

    fn command(&mut self, command: Command, out: &mut Output) {
        match command {
            Command::Send(prompt) => self.send(prompt, out),
            Command::Steer { id, text, pictures } => {
                if self.running && self.abilities.steer && !self.interrupted {
                    Self::say(&id, &text, false, &pictures, out);
                    self.sent.addition(id);
                } else {
                    out.delivery(id, Delivery::Refused);
                }
            }
            Command::Interrupt => {
                if self.running && !std::mem::replace(&mut self.interrupted, true) {
                    self.stop(out);
                }
            }
            Command::Approve { id, answer } => {
                if let Some(ask) = self.asks.take(&id) {
                    self.answer(&ask, answer, out);
                }
            }
            Command::Reply { id, replies } => {
                if let Some(ask) = self.asks.take(&id) {
                    self.reply(&ask, replies, out);
                }
            }
            Command::End => {
                for ask in self.asks.take_all() {
                    self.answer(&ask, Answer::Decline { words: None }, out);
                }
                self.command(Command::Interrupt, out);
                out.close = true;
            }
        }
    }

    fn closed(&mut self, errors: &str, out: &mut Output) {
        let cause = if self.interrupted {
            Cause::Interrupted
        } else if self.lost(errors) {
            Cause::ConversationLost
        } else if errors.contains("Please run /login") {
            Cause::NotSignedIn
        } else {
            Cause::Crashed
        };
        self.background(&Value::Null, out);
        self.end_held(out);
        self.give_up(cause, Raw::output(errors.trim()).0, out);
    }
}

fn respond(id: &Value, response: Value, out: &mut Output) {
    out.messages.push(json!({
        "type": "control_response",
        "response": { "subtype": "success", "request_id": id, "response": response },
    }));
}

/// The window of this model, or none if the names leave more than one. A name
/// here can go on with the size of the window in brackets.
fn window_of(model: Option<&str>, models: &serde_json::Map<String, Value>) -> Option<u64> {
    let plain = |name: &str| name.split('[').next().map(str::to_owned);
    let mut windows = models
        .iter()
        .filter(|(name, _)| model.is_none_or(|model| plain(name) == plain(model)))
        .map(|(_, it)| number(&it["contextWindow"]));
    let window = windows.next()??;
    windows.all(|other| other == Some(window)).then_some(window)
}

fn model(value: &Value) -> Model {
    Model {
        id: text(&value["value"]),
        name: clean(&text(&value["displayName"])),
        efforts: list(&value["supportedEffortLevels"]).map(text).collect(),
        default: value["value"] == "default",
    }
}

fn question(value: &Value) -> Question {
    let choices = list(&value["options"]).map(|option| Choice {
        label: Raw::line(&text(&option["label"])),
        detail: Raw::text(&text(&option["description"])),
    });
    Question {
        text: Raw::text(&text(&value["question"])),
        options: choices.collect(),
        many: value["multiSelect"] == true,
        free: true,
    }
}

fn named(value: &Value) -> Raw {
    Raw::line(&some(value).unwrap_or_else(|| "Work without a name".into()))
}

/// What a tool does, for a list of steps.
struct Tool {
    kind: Kind,
    title: Raw,
    target: Option<Raw>,
    /// Every path it names.
    paths: Vec<String>,
}

impl Tool {
    fn read(name: &str, input: &Value) -> Self {
        let (kind, title, target) = match name {
            "Bash" | "PowerShell" => (Kind::Run, "Run a command", "command"),
            "Read" => (Kind::Read, "Read a file", "file_path"),
            "Edit" | "MultiEdit" => (Kind::Edit, "Edit a file", "file_path"),
            "Write" => (Kind::Edit, "Write a file", "file_path"),
            "NotebookEdit" => (Kind::Edit, "Edit a notebook", "notebook_path"),
            "Grep" => (Kind::Search, "Search in files", "pattern"),
            "Glob" => (Kind::Search, "Find files", "pattern"),
            "WebSearch" => (Kind::Web, "Search the web", "query"),
            "WebFetch" => (Kind::Web, "Read a page", "url"),
            "Agent" | "Task" => (Kind::Other, "Send a helper", "description"),
            "AskUserQuestion" => (Kind::Other, "Ask a question", ""),
            "ExitPlanMode" => (Kind::Other, "Start work on this plan", ""),
            _ => (Kind::Other, "", ""),
        };
        // Those of tool servers are named `mcp__server__tool`.
        let server = name
            .strip_prefix("mcp__")
            .and_then(|it| it.split_once("__"));
        let title = match server {
            Some((server, tool)) => Raw::line(&format!("Use {tool} from {server}")),
            None if title.is_empty() => Raw::line(&format!("Use {name}")),
            None => Raw::line(title),
        };
        let named = ["file_path", "notebook_path", "path"].iter();
        let mut named: Vec<String> = named.filter_map(|field| some(&input[field])).collect();
        if SHELLS.contains(&name) {
            named.extend(paths(&text(&input["command"])));
        }
        Self {
            kind,
            title,
            target: some(&input[target]).map(|it| Raw::line(&it)),
            paths: named,
        }
    }
}

/// The input of the tool in a request, without what goes beyond the step.
fn one_step(request: &Value) -> Value {
    let name = text(&request["tool_name"]);
    let mut input = request["input"].clone();
    if let Some(fields) = input.as_object_mut() {
        fields.retain(|field, _| !WIDER.contains(&(&name, field)));
    }
    input
}

/// Everything a yes would let happen, and whether that is all of it.
fn action(name: &str, input: &Value) -> (Raw, bool) {
    let field = |name: &str| text(&input[name]);
    let in_file = |what: &str| {
        let path = exact_line(&field("file_path"));
        format!("{path}\n\n{}", exact_file(what))
    };
    // How it reads, and the fields without which it says too little.
    let (action, needed): (String, &[&str]) = match name {
        "Bash" | "PowerShell" => (exact(&field("command")), &["command"]),
        "Write" => (in_file(&field("content")), &["file_path", "content"]),
        "Edit" => (
            in_file(&replaced(input)),
            &["file_path", "old_string", "new_string"],
        ),
        "WebSearch" => (exact(&field("query")), &["query"]),
        "WebFetch" => (exact(&field("url")), &["url"]),
        "ExitPlanMode" => (exact_file(&field("plan")), &["plan"]),
        _ => (String::new(), &[]),
    };
    let complete = needed.iter().all(|field| input[field].is_string())
        && needed.first().is_none_or(|it| some(&input[it]).is_some());
    if needed.is_empty() || !complete {
        let input = serde_json::to_string_pretty(input).unwrap_or_default();
        let action = format!("{}\n{}", exact_line(name), exact(&input));
        return (Raw::written_out(action), complete && !name.is_empty());
    }
    let mut shown = needed.to_vec();
    // It is shown as the reason.
    shown.extend(SHELLS.contains(&name).then_some("description"));
    let others = others(input, &shown);
    let action = match others.is_empty() {
        true => action,
        false => format!("{action}\n{}", exact(&others)),
    };
    (Raw::written_out(action), true)
}

fn replaced(input: &Value) -> String {
    let marked = |mark: char, field: &str| {
        let text = text(&input[field]);
        let lines = text.split('\n').filter(|_| !text.is_empty());
        lines
            .map(|line| format!("{mark} {line}"))
            .collect::<Vec<_>>()
    };
    let lines = [marked('-', "old_string"), marked('+', "new_string")];
    lines.concat().join("\n")
}
