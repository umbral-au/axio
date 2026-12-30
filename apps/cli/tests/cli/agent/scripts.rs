//! What the made-up agent says and hears, in the words of each protocol.

use serde_json::{Value, json};

pub fn say(message: Value) -> Value {
    json!({ "say": message })
}

pub fn hear(like: Value, name: &str) -> Value {
    json!({"hear": {"like": like, "as": name}})
}

/// Claude Code.
pub mod claude {
    use super::*;

    /// Answers the greeting, hears the message and opens the conversation.
    pub fn open(mode: &str) -> Vec<Value> {
        let mut steps = greet();
        steps.extend([prompt(), init(mode, "$arguments/--session-id")]);
        steps
    }

    pub fn greet() -> Vec<Value> {
        let models = json!([
            {"value": "default", "displayName": "Default", "supportedEffortLevels": ["low", "high"]},
            {"value": "large", "displayName": "Large"},
        ]);
        vec![
            hear(
                json!({"type": "control_request", "request": {"subtype": "initialize"}}),
                "hello",
            ),
            say(json!({"type": "control_response", "response": {
                "subtype": "success", "request_id": "$hello/request_id",
                "response": {"models": models}}})),
        ]
    }

    pub fn prompt() -> Value {
        hear(json!({"type": "user"}), "prompt")
    }

    pub fn init(mode: &str, conversation: &str) -> Value {
        say(
            json!({"type": "system", "subtype": "init", "session_id": conversation,
            "permissionMode": mode, "tools": ["Read", "Grep"]}),
        )
    }

    pub fn begin(message: &str) -> Value {
        stream(json!({"type": "message_start", "message": {"id": message}}))
    }

    pub fn piece(text: &str) -> Value {
        stream(json!({"type": "content_block_delta", "index": 0,
            "delta": {"type": "text_delta", "text": text}}))
    }

    pub fn thought(text: &str) -> Value {
        stream(json!({"type": "content_block_delta", "index": 0,
            "delta": {"type": "thinking_delta", "thinking": text}}))
    }

    fn stream(event: Value) -> Value {
        say(
            json!({"type": "stream_event", "event": event, "parent_tool_use_id": null,
            "user_message_uuid": "$prompt/uuid"}),
        )
    }

    pub fn text(message: &str, text: &str) -> Value {
        block(message, json!({"type": "text", "text": text}))
    }

    pub fn tool(id: &str, name: &str, input: Value) -> Value {
        block(
            "tools",
            json!({"type": "tool_use", "id": id, "name": name, "input": input}),
        )
    }

    fn block(message: &str, block: Value) -> Value {
        // It names the message that it answers.
        say(json!({"type": "assistant", "parent_tool_use_id": null,
            "user_message_uuid": "$prompt/uuid", "message": {"id": message, "content": [block]}}))
    }

    pub fn output(id: &str, text: &str, failed: bool) -> Value {
        say(
            json!({"type": "user", "parent_tool_use_id": null, "message": {"content": [
                {"type": "tool_result", "tool_use_id": id, "content": text, "is_error": failed}]}}),
        )
    }

    /// Asks whether it may use a tool it has named before.
    pub fn ask(request: &str, id: &str, name: &str, input: Value) -> Value {
        say(
            json!({"type": "control_request", "request_id": request, "request": {
                "subtype": "can_use_tool", "tool_name": name, "input": input, "tool_use_id": id}}),
        )
    }

    pub fn answer(request: &str) -> Value {
        hear(
            json!({"type": "control_response", "response": {"request_id": request}}),
            request,
        )
    }

    pub fn cancel(request: &str) -> Value {
        say(json!({"type": "control_cancel_request", "request_id": request}))
    }

    /// What becomes of a message, by its id in what was heard.
    pub fn read(message: &str, state: &str) -> Value {
        say(
            json!({"type": "command_lifecycle", "command_uuid": format!("${message}/uuid"),
            "state": state}),
        )
    }

    pub fn background(tasks: &[&str]) -> Value {
        let tasks = tasks
            .iter()
            .map(|it| json!({"task_id": it, "description": it}));
        say(
            json!({"type": "system", "subtype": "background_tasks_changed",
            "tasks": tasks.collect::<Vec<_>>()}),
        )
    }

    pub fn interrupt() -> Value {
        hear(
            json!({"type": "control_request", "request": {"subtype": "interrupt"}}),
            "interrupt",
        )
    }

    pub fn done() -> Value {
        say(json!({"type": "result", "subtype": "success", "is_error": false, "result": ""}))
    }

    pub fn broke(error: &str) -> Value {
        say(
            json!({"type": "result", "subtype": "error_during_execution", "is_error": true,
            "errors": [error]}),
        )
    }

    /// The same as [`open`] for a conversation that goes on.
    pub fn reopen(mode: &str) -> Vec<Value> {
        let mut steps = greet();
        steps.extend([prompt(), init(mode, "$arguments/--resume")]);
        steps
    }

    /// All of a turn that only says `reply`.
    pub fn whole(reply: &str) -> Vec<Value> {
        let mut steps = open("default");
        steps.extend([text("m1", reply), done()]);
        steps
    }
}

/// Codex.
pub mod codex {
    use super::*;

    pub fn call(method: &str) -> Value {
        hear(json!({ "method": method }), &name(method))
    }

    pub fn reply(method: &str, result: Value) -> Value {
        say(json!({"id": format!("${}/id", name(method)), "result": result}))
    }

    pub fn refuse(method: &str, why: &str) -> Value {
        let id = format!("${}/id", name(method));
        say(json!({"id": id, "error": {"code": -32000, "message": why}}))
    }

    /// A slash would end the name in a script.
    fn name(method: &str) -> String {
        method.replace('/', " ")
    }

    pub fn note(method: &str, params: Value) -> Value {
        say(json!({"method": method, "params": params}))
    }

    /// Answers the greeting and names a model.
    pub fn greet() -> Vec<Value> {
        let models = json!({"data": [{"model": "large", "displayName": "Large", "isDefault": true,
            "supportedReasoningEfforts": [{"reasoningEffort": "low"}]}]});
        vec![
            call("initialize"),
            reply("initialize", json!({})),
            call("model/list"),
            reply("model/list", models),
        ]
    }

    /// Opens a conversation and begins the turn in it.
    pub fn open() -> Vec<Value> {
        let mut steps = greet();
        steps.extend([
            call("thread/start"),
            reply("thread/start", json!({"thread": {"id": "thread-1"}})),
        ]);
        steps.extend(begin());
        steps
    }

    pub fn begin() -> Vec<Value> {
        vec![
            call("turn/start"),
            reply("turn/start", json!({"turn": {"id": "turn-1"}})),
        ]
    }

    pub fn item(method: &str, item: Value) -> Value {
        note(
            method,
            json!({"threadId": "thread-1", "turnId": "turn-1", "item": item}),
        )
    }

    pub fn text(id: &str, text: &str) -> Value {
        item(
            "item/completed",
            json!({"type": "agentMessage", "id": id, "text": text}),
        )
    }

    pub fn command(id: &str, line: &str, status: &str) -> Value {
        let method = match status {
            "inProgress" => "item/started",
            _ => "item/completed",
        };
        item(
            method,
            json!({"type": "commandExecution", "id": id, "command": line, "status": status}),
        )
    }

    /// Asks to run a command, by the number of the request.
    pub fn ask(request: u64, id: &str, line: &str, folder: &str) -> Value {
        say(
            json!({"id": request, "method": "item/commandExecution/requestApproval",
            "params": {"threadId": "thread-1", "turnId": "turn-1", "itemId": id,
                "command": line, "cwd": folder}}),
        )
    }

    pub fn answer(request: u64) -> Value {
        hear(json!({ "id": request }), &format!("answer {request}"))
    }

    pub fn done(status: &str) -> Value {
        note(
            "turn/completed",
            json!({"threadId": "thread-1", "turn": {"id": "turn-1", "status": status}}),
        )
    }
}
