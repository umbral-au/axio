//! What a failed request says to the person, in one line.

use axio_protocol::words;
use axio_providers::provider::{Class, Failure, SEARCHES};

/// Says the same as `axio doctor`'s fix, and where each key comes from.
pub const NO_MODEL: &str = "No model is configured. Choose one with axio --model ID or /model in a \
                            session, where Ctrl+S saves it as your default, or set AXIO_MODEL or \
                            model in user-settings.json. axio models lists the models Axio knows. \
                            Run axio providers to see what each provider needs.";

pub(super) fn explain_plan(failure: Failure, attempts: u32) -> String {
    match failure {
        Failure::PlanResponse { .. } => {
            format!("{failure}. Try another ChatGPT model with /model or try again later.")
        }
        Failure::ChatGpt(message) => crate::launcher::hint(message).into_owned(),
        Failure::Searches => format!(
            "{} after the {SEARCHES} that one message may use, so \
             Axio stopped the reply. Ask again with a narrower question, or switch web search off \
             for this chat.",
            words::SEARCH_LIMIT
        ),
        Failure::Status { status: 401, .. } => crate::launcher::hint(words::REFUSED).into_owned(),
        Failure::Status { status: 403, .. } => {
            "ChatGPT plan access is unavailable for this account, workspace or policy.".into()
        }
        Failure::Status { status: 429, .. }
        | Failure::Busy {
            class: Class::RateLimit,
        } => "Review your ChatGPT plan and app limits at https://chatgpt.com/settings/usage".into(),
        _ => explain(failure, None, attempts),
    }
}

/// One line for a failure. `variable` holds the provider's key, if any,
/// and `attempts` how often the request was sent.
pub(super) fn explain(failure: Failure, variable: Option<&str>, attempts: u32) -> String {
    let after = match attempts {
        0 | 1 => String::new(),
        attempts => format!(" after {attempts} attempts"),
    };
    let (code, class) = match failure {
        Failure::Status { status, class } => (status, class),
        // A limit the stream reported has no status to name.
        Failure::Busy {
            class: Class::RateLimit,
        } => return format!("The provider's rate limit was reached{after}. Try again later."),
        Failure::Busy { .. } => {
            return format!("The provider is overloaded{after}. Try again later.");
        }
        Failure::ContextLength => {
            return "The conversation is too long for the model.".into();
        }
        _ => return format!("The provider failed{after}: {failure}."),
    };
    let status = format!("(status {code}){after}");
    match class {
        Class::Authentication => match variable {
            Some(variable) => format!("The provider refused the API key in {variable} {status}."),
            None => {
                format!("The provider refused the request, which carried no API key {status}.")
            }
        },
        Class::RateLimit => {
            format!("The provider's rate limit was reached {status}. Try again later.")
        }
        Class::Quota => format!("The provider account has no quota left {status}."),
        Class::SpendLimit => format!(
            "The spending limit of your Anthropic account is reached {status}. \
             Axio will not try again by itself."
        ),
        Class::ContextLength => format!("The conversation is too long for the model {status}."),
        Class::Invalid => {
            format!("The provider rejected the request {status}. Check that the model id is right.")
        }
        Class::Overloaded => format!("The provider is overloaded {status}. Try again later."),
        Class::Server => format!("The provider had a server error {status}. Try again later."),
        _ => format!("The provider answered with status {code}{after}."),
    }
}
