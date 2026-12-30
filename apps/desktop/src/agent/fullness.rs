//! How much of the model's window a chat takes up, as last reported.
use super::*;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
pub(crate) struct Fullness {
    used: u64,
    window: u64,
    pub(super) percent: u64,
    estimated: bool,
}

impl Fullness {
    pub(super) fn read(used: &Value, window: &Value, estimated: bool) -> Option<Self> {
        let (used, window) = (used.as_u64()?, window.as_u64()?);
        // Rounded down like the engine's, also for counts a float can't hold.
        let percent = (u128::from(used) * 100).checked_div(u128::from(window))? as u64;
        (1..=window).contains(&used).then_some(Self {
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

impl Answer {
    pub(super) fn report(&mut self, context: Option<Fullness>) {
        self.context = context;
        self.reported = true;
    }
}

impl Agent {
    /// A turn that has only begun leaves the number of the one before it, so
    /// that it doesn't go away and come back with every message.
    pub(crate) fn fullness(&self) -> Option<Fullness> {
        let mut turns = self.history.iter().rev();
        let mut last = turns.next()?;
        if self.running() && !last.reported {
            last = turns.next()?;
        }
        last.context.filter(|_| last.model == self.choice.model)
    }
}
