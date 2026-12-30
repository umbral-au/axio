//! The experimental JSON Lines encoding of a run's events. The fields are
//! documented in `docs/architecture.md`; decoders ignore what they do not
//! know.

use std::path::Path;

use axio_core::{Event, Item, Kind, Reason, Status, Stop};
use axio_protocol::cause;
use axio_protocol::event::EventName;
use axio_protocol::item;
use axio_protocol::status;
use axio_providers::provider::{self, Retry};
use axio_runtime::files::ResumeSummary;
use axio_runtime::usage::{Spent, Usage};
use axio_settings::instructions::Instructions;
use serde_json::{Value, json};

use crate::compaction::{Report, Uncompacted};
use crate::context::{self, Context};
use crate::session::display_path;
use crate::settings::Loaded;

/// The stream's version, in its first event and in the result.
pub(crate) use axio_protocol::VERSION;

pub(super) fn stop_name(stop: Stop) -> &'static str {
    match stop {
        Stop::Cancelled => cause::CANCELLED,
        Stop::Input => cause::INPUT,
        Stop::Provider => cause::PROVIDER,
        Stop::Output => cause::OUTPUT,
        Stop::StepLimit => cause::STEP_LIMIT,
        Stop::Tool => cause::TOOL,
    }
}

pub(super) fn outcome_name(outcome: Result<(), Stop>) -> &'static str {
    match outcome {
        Ok(()) => status::COMPLETED,
        Err(Stop::Cancelled) => status::INTERRUPTED,
        Err(_) => status::FAILED,
    }
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Steer => item::STEER,
        Kind::Message => item::MESSAGE,
        Kind::Reasoning => item::REASONING,
        Kind::Search => item::WEB_SEARCH,
        Kind::ToolCall => item::TOOL_CALL,
        Kind::ToolResult => item::TOOL_RESULT,
        _ => item::UNKNOWN,
    }
}

/// What the run says about settings files: its `notices`, as on stderr,
/// whether the project folder is trusted, or null when it has no settings,
/// and those that do not apply.
pub(super) fn settings(notices: &[String], loaded: &Loaded) -> Value {
    let project = loaded.found.waiting().next().is_some();
    let not_applied: Vec<Value> = loaded
        .unapplied()
        .map(|entry| json!({ "file": entry.file, "key": entry.key, "value": entry.value }))
        .collect();
    json!({
        "type": EventName::Settings.name(),
        "notices": notices,
        "trusted": project.then_some(loaded.trusted()),
        "not_applied": not_applied,
    })
}

/// The instruction files the run loaded and left out.
pub(super) fn instructions(found: &Instructions) -> Value {
    let files: Vec<Value> = found
        .files
        .iter()
        .map(|file| {
            json!({
                "name": file.name,
                "source": context::source(file.source),
                "bytes": file.text.len(),
                "size": file.size,
                "truncated": file.truncated,
            })
        })
        .collect();
    let skipped: Vec<Value> = found
        .skipped
        .iter()
        .map(|skipped| {
            json!({
                "name": skipped.name,
                "source": context::source(skipped.source),
                "reason": context::reason(skipped.reason),
            })
        })
        .collect();
    json!({"type": EventName::Instructions.name(), "files": files, "skipped": skipped})
}

/// Token counts, or null when no reply reported any. A count no reply
/// reported is null.
pub(super) fn usage(usage: Option<Usage>) -> Value {
    serde_json::to_value(usage).unwrap_or(Value::Null)
}

/// An estimated cost in US dollars, or null when it is unknown.
pub(super) fn cost(picodollars: Option<u64>) -> Value {
    match picodollars {
        Some(picodollars) => json!({
            "usd": picodollars as f64 / 1e12,
            "source": "estimate",
        }),
        None => Value::Null,
    }
}

/// Summary of changed files when resuming an existing session.
pub(super) fn resume_files(root: &Path, summary: &ResumeSummary) -> Value {
    let map = |paths: &[std::path::PathBuf]| -> Vec<String> {
        paths.iter().map(|path| display_path(root, path)).collect()
    };
    json!({
        "type": EventName::ResumeFiles.name(),
        "intact": map(&summary.intact),
        "changed_outside": map(&summary.changed_outside),
        "removed_outside": map(&summary.removed_outside),
        "command_paths": map(&summary.command_paths),
        "command_incomplete": summary.command_incomplete,
    })
}

/// One reply's usage and cost, after the items of its step.
pub(super) fn step_usage(step: u32, spent: &Spent) -> Value {
    json!({
        "type": EventName::StepUsage.name(),
        "step": step,
        "purpose": spent.purpose,
        "usage": usage(spent.usage),
        "cost": cost(spent.cost),
    })
}

/// A request sent again after a wait: whether it is the step's own or an
/// automatic compaction's summary request, as in `step.usage`, the attempt
/// that comes next and the most there can be, why, the failed attempt's
/// status, or null when no response came, and whether that attempt may
/// have been sent, and so billed. `broken` says the failed attempt's reply
/// broke off once it may have begun, and `discarded` lists the ids of the
/// items it had started: they are void, and every earlier event about
/// them is superseded.
pub(super) fn step_retrying(step: u32, purpose: &str, retry: &Retry, discarded: &[u32]) -> Value {
    json!({
        "type": EventName::StepRetrying.name(),
        "step": step,
        "purpose": purpose,
        "attempt": retry.attempt,
        "attempts": retry.attempts,
        "delay_ms": u64::try_from(retry.delay.as_millis()).unwrap_or(u64::MAX),
        "reason": match retry.reason {
            provider::Reason::RateLimit => cause::RATE_LIMIT,
            provider::Reason::Overloaded => cause::OVERLOADED,
            provider::Reason::Server => cause::SERVER_ERROR,
            provider::Reason::Network => cause::NETWORK,
            provider::Reason::Truncated => cause::ENDED_EARLY,
            provider::Reason::ContextLength => cause::CONTEXT_LENGTH,
        },
        "status": retry.status,
        "sent": retry.sent,
        "broken": retry.broken,
        "discarded": discarded,
    })
}

/// How an automatic compaction ended. `items` is how many it replaced,
/// `after` the estimated context use after it, and `over` whether that is
/// still over the threshold, so the turn compacts automatically no more.
pub(super) fn compaction(report: &Report) -> Value {
    let (outcome, reason, error) = match (&report.result, &report.unrecorded) {
        (_, Some(problem)) => (
            status::FAILED,
            None,
            Some(format!("Could not record the session: {problem}.")),
        ),
        (Ok(_), None) => (status::COMPACTED, None, None),
        (Err(Uncompacted::Nothing), None) => (status::UNCHANGED, Some(cause::NOTHING), None),
        (Err(Uncompacted::Larger), None) => (status::UNCHANGED, Some(cause::LARGER), None),
        (Err(Uncompacted::Failed(error)), None) => (status::FAILED, None, Some(error.clone())),
        (Err(Uncompacted::Stopped), None) => (status::INTERRUPTED, None, None),
    };
    json!({
        "type": EventName::CompactionCompleted.name(),
        "step": report.step,
        "automatic": true,
        "trigger": report.trigger.name(),
        "outcome": outcome,
        "reason": reason,
        "items": report.result.as_ref().map_or(0, |dropped| *dropped),
        "before": report.before,
        "after": report.after,
        "over": report.over(),
        "error": error,
    })
}

/// The status, and the reason a call was not run, as the session log
/// names them.
pub(super) fn status_names(status: Status) -> (&'static str, Option<&'static str>) {
    match status {
        Status::Running => (status::RUNNING, None),
        Status::Done => (status::DONE, None),
        Status::Failed => (status::FAILED, None),
        Status::Interrupted => (status::INTERRUPTED, None),
        Status::NotRun(reason) => (
            status::NOT_RUN,
            Some(match reason {
                Reason::Truncated => cause::TRUNCATED,
                Reason::Unknown => cause::UNKNOWN,
                Reason::Invalid => cause::INVALID,
                Reason::Refused => cause::REFUSED,
                Reason::Stopped(_) => cause::STOPPED,
                _ => cause::OTHER,
            }),
        ),
        _ => (status::UNKNOWN, None),
    }
}

fn item(item: &Item) -> Value {
    match item {
        Item::Steer { text } => json!({ "type": item::STEER, "text": text }),
        Item::Message { text } => json!({ "type": item::MESSAGE, "text": text }),
        Item::Reasoning { text } => json!({ "type": item::REASONING, "text": text }),
        Item::Search {
            query,
            found,
            sources,
        } => {
            let sources: Vec<Value> = (sources.iter())
                .map(|page| json!({ "url": page.url(), "title": page.title() }))
                .collect();
            json!({
                "type": item::WEB_SEARCH,
                "query": query,
                "status": found.name(),
                "sources": sources,
            })
        }
        Item::ToolCall {
            call_id,
            name,
            arguments,
        } => json!({
            "type": item::TOOL_CALL,
            "call_id": call_id,
            "name": name,
            "arguments": arguments,
        }),
        Item::ToolResult {
            call_id,
            status,
            output,
        } => {
            let (name, reason) = status_names(*status);
            let mut value = json!({
                "type": item::TOOL_RESULT,
                "call_id": call_id,
                "status": name,
                "output": output,
            });
            if let Some(reason) = reason {
                value["reason"] = reason.into();
            }
            if let Status::NotRun(Reason::Stopped(stop)) = status {
                value["stop"] = stop_name(*stop).into();
            }
            value
        }
        _ => json!({ "type": item::UNKNOWN }),
    }
}

/// Leaves long texts, such as a whole new file, out of a call's arguments.
/// Desktop only names what the call is about, and reads lines up to a limit.
pub(super) fn shorten(event: &mut Value) {
    const TEXT: usize = 4096;
    let Some(Value::String(arguments)) = event.pointer_mut("/item/arguments") else {
        return;
    };
    if arguments.len() <= TEXT {
        return;
    }
    let mut named: serde_json::Map<_, _> = serde_json::from_str(arguments).unwrap_or_default();
    named.retain(|_, value| value.as_str().is_some_and(|text| text.len() <= TEXT));
    *arguments = Value::Object(named).to_string();
}

/// One Core event as a line's object, or `None` for an event this
/// version does not encode.
pub(super) fn event(event: Event<'_>, session: &str) -> Option<Value> {
    Some(match event {
        Event::TurnStarted => json!({
            "type": EventName::TurnStarted.name(),
            "version": VERSION,
            "experimental": true,
            "session": session,
        }),
        Event::StepStarted { step } => {
            json!({ "type": EventName::StepStarted.name(), "step": step })
        }
        Event::ItemStarted { id, item: started } => json!({
            "type": EventName::ItemStarted.name(),
            "id": id.get(),
            "item": item(started),
        }),
        Event::ItemDelta { id, kind, delta } => json!({
            "type": EventName::ItemDelta.name(),
            "id": id.get(),
            "kind": kind_name(kind),
            "delta": delta,
        }),
        Event::ItemCompleted {
            id,
            item: completed,
            stop,
        } => json!({
            "type": EventName::ItemCompleted.name(),
            "id": id.get(),
            "item": item(completed),
            "stop": stop.map(stop_name),
        }),
        Event::TurnEnded { outcome } => json!({
            "type": EventName::TurnEnded.name(),
            "outcome": outcome_name(outcome),
            "stop": outcome.err().map(stop_name),
        }),
        _ => return None,
    })
}

/// Context use against the model's window: `tokens`, `window` and
/// `percent`, null when the window is unknown, and whether the count is
/// `estimated` rather than the latest reply's.
pub(super) fn context(context: &Context) -> Value {
    json!({
        "tokens": context.tokens,
        "window": context.window,
        "percent": context.percent(),
        "estimated": context.estimated,
    })
}
