//! How many tokens a turn used, and how full they leave the conversation.
use serde_json::Map;

use super::*;

impl ClaudeCode {
    /// A turn counts from nothing, but leaves how full the conversation is.
    pub(super) fn count_anew(&mut self) {
        self.usage = Usage {
            context: self.usage.context,
            ..Usage::default()
        };
        (self.spent, self.before) = ([0; 3], [0; 3]);
        self.counted.clear();
    }

    /// Takes in what one message used, which is said several times and only
    /// grows until it is done.
    pub(super) fn used(&mut self, message: &str, from: &Value, out: &mut Output) {
        if self.counted != message {
            self.counted = message.into();
            self.before = self.spent;
            self.by = None;
        }
        self.by = some(&from["model"]).or_else(|| self.by.take());
        let usage = &from["usage"];
        let field = |name: &str| number(&usage[name]).unwrap_or(0);
        let cached = field("cache_read_input_tokens");
        let fresh = field("input_tokens").saturating_add(field("cache_creation_input_tokens"));
        let now = [fresh.saturating_add(cached), cached, field("output_tokens")];
        let was = self.spent;
        self.spent = std::array::from_fn(|at| was[at].max(self.before[at].saturating_add(now[at])));
        let same = self.by.is_some() && self.by == self.filled_by;
        if self.spent != self.before {
            // The model can be named after the tokens, which then don't grow.
            self.filled_by.clone_from(&self.by);
        }
        if self.spent == was {
            return;
        }
        let [input, cached, output] = self.spent;
        let window = self.usage.context.and_then(|it| it.window);
        self.usage = Usage {
            input: Some(input),
            cached: Some(cached),
            output: Some(output),
            // Without an id nobody knows where one ends and the next begins.
            context: (!message.is_empty()).then(|| Context {
                used: (input - self.before[0]).saturating_add(output - self.before[2]),
                window: window.filter(|_| same),
            }),
            ..self.usage
        };
        out.events.push(Event::Usage(self.usage));
    }
}

/// The window of this model, or none if the names leave more than one. A name
/// here can go on with the size of the window in brackets.
pub(super) fn window_of(model: Option<&str>, models: &Map<String, Value>) -> Option<u64> {
    let plain = |name: &str| name.split('[').next().map(str::to_owned);
    let mut windows = models
        .iter()
        .filter(|(name, _)| model.is_none_or(|model| plain(name) == plain(model)))
        .map(|(_, it)| number(&it["contextWindow"]));
    let window = windows.next()??;
    windows.all(|other| other == Some(window)).then_some(window)
}
