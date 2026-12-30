//! Warnings and usage limits that Codex reports.

use super::{Codex, Event, Limit, Output, Raw, Value, number, some};

/// How many different warnings a turn shows. More would hide the turn.
const WARNINGS: usize = 20;

impl Codex {
    /// Warnings can come before the conversation is known. Helpers often
    /// repeat the same warning, so keep one copy of each line shown.
    pub(super) fn warned(&mut self, params: &Value, out: &mut Output) {
        let Some(shown) = &mut self.warnings else {
            return;
        };
        let Some(message) = params["message"].as_str() else {
            return;
        };
        let line = Raw::line(message);
        if line.unfiltered().is_empty() {
            return;
        }
        let notice = Raw::line(&format!("Codex warns: {}", line.unfiltered()));
        if shown.contains(&notice) {
            return;
        }
        if shown.len() == WARNINGS {
            self.warnings = None;
            return out.notice("Codex sent more warnings.");
        }
        shown.push(notice.clone());
        out.events.push(Event::Notice(notice));
    }
}

/// The windows of an allowance.
pub(super) fn limits(told: &Value) -> Vec<Limit> {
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
