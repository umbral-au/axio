//! Warnings and usage limits that Codex reports.

use super::{Codex, Event, Limit, Output, Raw, Value, number, some};

/// How many different warnings a turn shows. More would hide the turn.
const WARNINGS: usize = 5;

impl Codex {
    /// Warnings can come before the conversation is known. Helpers often
    /// repeat the same warning, so keep one copy of each line shown.
    pub(super) fn warned(&mut self, method: &str, params: &Value, out: &mut Output) {
        let Some(shown) = &mut self.warnings else {
            return;
        };
        // Settings warnings also carry configuration details and a path.
        let field = if method == "configWarning" {
            "summary"
        } else {
            "message"
        };
        let Some(notice) = params[field]
            .as_str()
            .and_then(|words| Raw::quoted("Codex warns:", words))
        else {
            return;
        };
        if shown.contains(&notice) {
            return;
        }
        if shown.len() == WARNINGS {
            self.warnings = None;
            out.events.push(Event::MoreWarnings);
            return;
        }
        shown.push(notice.clone());
        out.events.push(Event::Notice(notice));
    }
}

pub(super) fn said(label: &str, words: &str, out: &mut Output) {
    let notice = Raw::quoted(label, words).unwrap_or_else(|| Raw::line(label));
    out.events.push(Event::Notice(notice));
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
