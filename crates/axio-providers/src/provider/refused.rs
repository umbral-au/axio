//! What an error answer says: its structured fields, and the class that
//! decides whether the request is sent again.

use super::*;

/// The most bytes of an error response read to classify it.
const ERROR_LIMIT: usize = 16 * 1024;

/// What an error response says about itself: its structured `code` and
/// `type`, the code in its `details`, and whether its message names an
/// overflow of the context.
#[derive(Debug, Default)]
pub(super) struct Fields {
    pub(super) code: Option<String>,
    kind: Option<String>,
    /// The Messages API names some limits in `error.details.error_code` alone.
    detail: Option<String>,
    /// Whether the message says the request is too long for the model.
    /// The message itself is dropped once read.
    overflow: bool,
}

/// The fields of an error body, from at most [`ERROR_LIMIT`] bytes of it.
/// The error is under `error`, as every format Axio speaks puts it, or at
/// the top level, as some compatible servers do. The body is dropped here.
pub(super) fn error_fields(response: &mut Response, bridge: &Bridge, prefix: &[u8]) -> Fields {
    #[derive(serde::Deserialize)]
    struct Body {
        error: Option<Detail>,
        #[serde(flatten)]
        top: Detail,
    }
    #[derive(serde::Deserialize)]
    struct Detail {
        // Some compatible servers send the status as a numeric code.
        code: Option<serde_json::Value>,
        #[serde(rename = "type")]
        kind: Option<serde_json::Value>,
        message: Option<serde_json::Value>,
        details: Option<serde_json::Value>,
    }

    let mut body = prefix[..prefix.len().min(ERROR_LIMIT)].to_vec();
    while body.len() < ERROR_LIMIT {
        let Ok(wake) = bridge.arm() else {
            return Fields::default();
        };
        let chunk = response.chunk();
        drop(wake);
        let Ok(Some(chunk)) = chunk else { break };
        let room = ERROR_LIMIT - body.len();
        body.extend_from_slice(&chunk[..chunk.len().min(room)]);
    }
    let Ok(body) = serde_json::from_slice::<Body>(&body) else {
        return Fields::default();
    };
    let text = |value: &Option<serde_json::Value>| {
        value
            .as_ref()
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
    };
    // Only the Messages format puts an `error` beside the type `error`.
    let messages = body.error.is_some() && text(&body.top.kind).as_deref() == Some("error");
    let detail = match body.error {
        Some(error) => error,
        None => body.top,
    };
    let code = |details: serde_json::Value| details.get("error_code").cloned();
    Fields {
        code: text(&detail.code),
        kind: text(&detail.kind),
        detail: text(&detail.details.filter(|_| messages).and_then(code)),
        overflow: text(&detail.message).is_some_and(|message| overflow_message(&message)),
    }
}

/// The codes and types that say the request is too long for the model:
/// the OpenAI APIs' code, and a local server's type.
const OVERFLOWS: [&str; 2] = ["context_length_exceeded", "exceed_context_size_error"];

/// Phrases of the messages providers and compatible servers give for a
/// request too long for the model, when no structured field says so:
/// Anthropic's `prompt is too long`, and the context length, window or
/// size that others name.
const OVERFLOW_PHRASES: [&str; 4] = [
    "prompt is too long",
    "context length",
    "context window",
    "context size",
];

fn overflow_message(message: &str) -> bool {
    let message = message.to_ascii_lowercase();
    OVERFLOW_PHRASES
        .iter()
        .any(|phrase| message.contains(phrase))
}

/// Error types that say only that the request was refused, so its message
/// may say why: the Messages and Responses type, and a compatible
/// server's.
const GENERIC: [&str; 2] = ["invalid_request_error", "BadRequestError"];

/// Error types that blame the request itself in the formats Axio speaks:
/// the Messages types, the Responses `type`, and the types compatible
/// servers send. A server error that names one would fail again.
const BLAMED: [&str; 6] = [
    "invalid_request_error",
    "authentication_error",
    "permission_error",
    "not_found_error",
    "request_too_large",
    "not_supported_error",
];

/// The code of Anthropic's spending limit. Its `type` is that of any rate
/// limit, but nothing is answered until the limit is raised or a new month
/// begins.
const SPEND_LIMIT: &str = "enforced_spend_limit_reached";

/// The class of an error status, from the error's structured `code`, or
/// its `type` when it has none. A server error whose code or type blames
/// the request is an invalid request. Only a request refused with status
/// 400 or 413, no structured code and at most a [`GENERIC`] type is
/// classed by its message, and then only as too long for the model: a
/// structured field that says more always decides.
pub(super) fn classify(status: u16, fields: &Fields) -> Class {
    let (code, kind) = (fields.code.as_deref(), fields.kind.as_deref());
    let named = code.or(kind);
    let blamed = [code, kind]
        .into_iter()
        .flatten()
        .any(|name| BLAMED.contains(&name));
    let overflow = [code, kind]
        .into_iter()
        .flatten()
        .any(|name| OVERFLOWS.contains(&name));
    let generic = kind.is_none_or(|kind| GENERIC.contains(&kind));
    match (status, named) {
        (401 | 403, _) => Class::Authentication,
        (429, Some("insufficient_quota")) | (_, Some("billing_error")) => Class::Quota,
        (429, _) if fields.detail.as_deref() == Some(SPEND_LIMIT) => Class::SpendLimit,
        (429, _) => Class::RateLimit,
        (400..=599, _) if overflow => Class::ContextLength,
        (400 | 413, _) if code.is_none() && generic && fields.overflow => Class::ContextLength,
        (400..=499, _) => Class::Invalid,
        (500..=599, _) if blamed => Class::Invalid,
        (503 | 529, _) => Class::Overloaded,
        (500..=599, _) => Class::Server,
        _ => Class::Other,
    }
}
