use super::*;

impl Axio {
    /// The chat's model and reasoning, as buttons while they can change,
    /// and what the engine used last.
    pub(super) fn choice_controls(&self, cx: &mut Context<Self>) -> Div {
        let agent = &self.project().chat().agent;
        let choice = &agent.choice;
        let used = agent.history.last().map_or("", |a| a.used.as_str());
        let controls = row().gap(px(4.)).min_w_0();
        if work::scripted() {
            return controls.child(muted("Offline fixture").ml(px(8.)));
        }
        if agent.running() {
            let label = if used.is_empty() {
                choice.label()
            } else {
                used.to_owned()
            };
            return controls.child(muted(label).ml(px(8.)).truncate());
        }
        let model = choice.model.as_deref().unwrap_or("Default model");
        let level = choice.reasoning.unwrap_or("Default");
        controls
            .child(
                button("model", model, Icon::Down, Command::Model, cx)
                    .flex_shrink(1.)
                    .min_w_0()
                    .max_w(px(240.))
                    .aria_label(format!("Model for this chat, {model}")),
            )
            .child(
                button(
                    "reasoning",
                    format!("Reasoning: {level}"),
                    Icon::Down,
                    Command::Choose(crate::choice::Pick::Levels),
                    cx,
                )
                .flex_shrink(1.)
                .min_w_0()
                .aria_label(format!("Reasoning for this chat, {level}")),
            )
            .when(!used.is_empty(), |s| {
                s.child(muted(format!("Last turn: {used}")).min_w_0().truncate())
            })
    }
}
