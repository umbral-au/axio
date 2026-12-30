//! How a turn ends: why it stopped, in words, and how long its commands get.

use std::time::Duration;

use axio_core::Stop;

use crate::provider::Provider;

/// How long commands may take to stop once the run is over.
pub(crate) const SHUTDOWN_GRACE: Duration = Duration::from_secs(2);

/// Why a turn stopped, for the user. `max_steps` is the turn's step limit.
pub(crate) fn stopped(stop: Stop, provider: &Provider, max_steps: u32) -> String {
    match stop {
        Stop::Cancelled => "Interrupted.".into(),
        Stop::Output => "Could not write the response.".into(),
        Stop::Provider => provider
            .failure()
            .unwrap_or_else(|| "Provider failed.".into()),
        Stop::StepLimit => format!(
            "Reached the step limit of {max_steps} requests; the last reply still called tools."
        ),
        Stop::Tool => "A tool could not run.".into(),
        Stop::Input => "Could not read the answer from Desktop.".into(),
    }
}
