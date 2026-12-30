//! How the agent's part of a turn ended, and what is told about it.

use axio_agents::Cause;
use axio_runtime::process::StartError;

/// How the agent's part of the turn ended.
#[derive(Clone, Debug)]
pub(in crate::agent) struct Over {
    pub(in crate::agent) cause: Cause,
    /// What there is to say beyond the cause.
    pub(in crate::agent) said: Option<String>,
    /// What to do about it, where the cause alone does not tell.
    pub(in crate::agent) next: Option<String>,
}

impl Over {
    pub(in crate::agent) fn new(cause: Cause) -> Over {
        Over {
            cause,
            said: None,
            next: None,
        }
    }

    pub(in crate::agent) fn failed(said: impl Into<String>) -> Over {
        Over {
            said: Some(said.into()),
            ..Over::new(Cause::Failed)
        }
    }

    /// The same if Axio did not know yet which program to start. Then it was
    /// not the agent that took too long.
    pub(super) fn before_it_was_found(self, name: &str) -> Over {
        if self.cause != Cause::StartTimeout {
            return self;
        }
        Over::failed(format!(
            "Axio could not find out in time which program to start for {name}."
        ))
        .then(format!(
            "Check your version manager in a terminal, or install {name} with its own installer"
        ))
    }

    pub(super) fn then(self, next: impl Into<String>) -> Over {
        Over {
            next: Some(format!("{}, then send the message again.", next.into())),
            ..self
        }
    }
}

pub(super) fn changed(name: &str) -> Over {
    Over::failed(format!("{name} changed while it was starting."))
}

pub(super) fn not_started(name: &str, error: &StartError) -> Over {
    Over {
        said: Some(format!("{name} could not be started: {error}.")),
        ..Over::new(Cause::Crashed)
    }
}
