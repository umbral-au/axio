//! The latest counts for a single chat. The engine has already added up
//! each turn and session. An agent reports a replacement, never a delta.
use super::*;

#[cfg(test)]
mod tests;

#[derive(Debug, Default, PartialEq)]
pub(super) struct Totals {
    pub input: Option<u64>,
    pub output: Option<u64>,
    pub total: Option<u64>,
    pub cached: Option<u64>,
    pub written: Option<u64>,
    pub thinking: Option<u64>,
    pub searches: Option<u64>,
}

impl Totals {
    fn read(v: &Value) -> Self {
        Self {
            input: v["input_tokens"].as_u64(),
            output: v["output_tokens"].as_u64(),
            total: v["total_tokens"].as_u64(),
            cached: v["cached_tokens"].as_u64(),
            written: v["cache_write_tokens"].as_u64(),
            thinking: v["reasoning_tokens"].as_u64(),
            searches: v["web_searches"].as_u64(),
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Fullness {
    used: u64,
    window: u64,
    percent: u64,
    estimated: bool,
}

impl Fullness {
    fn read(used: &Value, window: &Value, estimated: bool) -> Option<Self> {
        let used = used.as_u64()?;
        let window = window.as_u64().filter(|&n| n != 0 && used <= n)?;
        // Use the same whole percentage as the engine even for very large counts.
        let percent = (u128::from(used) * 100 / u128::from(window)) as u64;
        Some(Self {
            used,
            window,
            percent,
            estimated,
        })
    }

    pub(super) fn reported(v: &Value) -> Option<Self> {
        let value = Self::read(&v["tokens"], &v["window"], v["estimated"].as_bool()?)?;
        (v["percent"].as_u64()? == value.percent).then_some(value)
    }

    pub fn high(self) -> bool {
        self.percent >= 80
    }

    pub fn label(self) -> String {
        let about = if self.estimated { "~" } else { "" };
        let warning = if self.high() { " · High" } else { "" };
        format!("Context {about}{}%{warning}", self.percent)
    }

    pub fn description(self) -> String {
        let about = if self.estimated { ", estimated" } else { "" };
        let warning = if self.high() { ", high" } else { "" };
        format!(
            "Context {}%{about}{warning}, {} of {} tokens",
            self.percent,
            grouped(self.used),
            grouped(self.window)
        )
    }
}

impl Agent {
    pub(crate) fn fullness(&self) -> Option<Fullness> {
        let answer = self.history.last()?;
        answer
            .context
            .filter(|_| answer.context_model == self.choice.model)
    }
}

impl Answer {
    pub(super) fn result_usage(&mut self, v: &Value) {
        self.context = Fullness::reported(&v["context"]);
        self.turn_usage = Totals::read(&v["usage"]);
        self.session_usage = Totals::read(&v["session_usage"]);
        let cost = &v["session_cost"];
        self.session_cost = cost["usd"]
            .as_f64()
            .filter(|&n| cost["source"] == "estimate" && (0. ..1e9).contains(&n));
        self.usage = spent(&self.turn_usage, &v["cost"]);
    }

    pub(super) fn agent_usage(&mut self, v: &Value) {
        self.turn_usage = Totals {
            input: v["input"].as_u64(),
            output: v["output"].as_u64(),
            cached: v["cached"].as_u64(),
            ..Totals::default()
        };
        let context = &v["context"];
        self.context = Fullness::read(&context["used"], &context["window"], false);
        let mut said = spent(&self.turn_usage, &Value::Null);
        let mut add = |more: String| {
            if !said.is_empty() {
                said.push_str(" · ");
            }
            said.push_str(&more);
        };
        if let Some(value) = self.context {
            add(format!("{}% of its context used", value.percent));
        }
        if v["cost"]["source"] == "agent"
            && let Some(usd) = money(&v["cost"]["usd"])
        {
            add(format!(
                "{} says {}",
                self.other_mut().name,
                usd.trim_start_matches('~')
            ));
        }
        self.usage = said;
    }
}
