//! How much of the model's window a chat takes up, as last reported.
use super::*;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
pub(crate) struct Fullness {
    used: u64,
    window: u64,
    pub(super) percent: u64,
}

impl Fullness {
    pub(super) fn read(used: &Value, window: &Value) -> Option<Self> {
        let (used, window) = (used.as_u64()?, window.as_u64()?);
        // Rounded down like the engine's, also for counts a float can't hold.
        let percent = (u128::from(used) * 100).checked_div(u128::from(window))? as u64;
        (1..=window).contains(&used).then_some(Self {
            used,
            window,
            percent,
        })
    }

    /// The engine also sends counts that it worked out itself, such as for a
    /// request that got no reply. Those are left out.
    pub(super) fn reported(v: &Value) -> Option<Self> {
        let value = Self::read(&v["tokens"], &v["window"])?;
        (v["estimated"] == false && v["percent"].as_u64()? == value.percent).then_some(value)
    }

    pub fn high(self) -> bool {
        self.percent >= 80
    }

    pub fn label(self) -> String {
        let warning = if self.high() { " · High" } else { "" };
        format!("Context {}%{warning}", self.percent)
    }

    /// For a place without room for more. The colour says that it is high.
    pub fn short(self) -> String {
        format!("{}%", self.percent)
    }

    pub fn description(self) -> String {
        let warning = if self.high() { ", high" } else { "" };
        format!(
            "Context {}%{warning}, {} of {} tokens",
            self.percent,
            grouped(self.used),
            grouped(self.window)
        )
    }
}

impl Answer {
    /// The provider and model that the turn went to, if it was one of Axio's.
    pub(super) fn model(&self) -> Option<&str> {
        let own = self.other.is_none().then_some(&*self.used)?;
        crate::choice::model_of(own)
    }

    pub(super) fn report(&mut self, context: Option<Fullness>) {
        self.context = context;
        self.counted = true;
    }
}

impl Agent {
    /// Axio has looked what a chat without a chosen model uses.
    pub(crate) fn default_is(&mut self, model: Option<&str>) {
        self.default = model.map(str::to_owned);
    }

    /// The number is for the model that the next message goes to, since another
    /// one has another window. While nobody knows which one that is, as after a
    /// restart, there is none. A turn that has only begun leaves the number of
    /// the one before it, so that it doesn't go away and come back with every
    /// message.
    pub(crate) fn fullness(&self) -> Option<Fullness> {
        let mut turns = self.history.iter().rev();
        let mut last = turns.next()?;
        if last.other.is_some() {
            // No message goes to another agent from here yet.
            return last.context.filter(|_| self.running());
        }
        let next = self.choice.model.as_ref().or(self.default.as_ref())?;
        let same = |turn: &&Answer| turn.model() == Some(next.as_str());
        last = Some(last).filter(same)?;
        if self.running() && !last.counted {
            last = turns.next().filter(same)?;
        }
        last.context
    }
}
