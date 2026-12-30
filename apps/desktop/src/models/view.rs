use super::*;
use crate::Command;
use crate::ui::{Icon, button, muted, row};
use gpui::Div;

impl Axio {
    /// The chat's model and reasoning, as buttons while they can change,
    /// and what the engine used last.
    pub(crate) fn choice_controls(&self, last: bool, cx: &mut Context<Self>) -> Div {
        let agent = &self.project().chat().agent;
        let choice = &agent.choice;
        let used = agent.history.last().map_or("", |a| a.used.as_str());
        let controls = row().gap(px(4.)).min_w_0();
        #[cfg(feature = "navigation-trial")]
        let controls =
            controls.on_children_prepainted(runner::watch_each(&["model-name", "reasoning-name"]));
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
        // The list and the spoken name have all of it.
        let (short, heard) = match &choice.agent {
            Some(other) => (
                short(&other.name),
                format!(
                    "Agent and model for this chat, {}, its own default",
                    other.name
                ),
            ),
            None if agents::offered() => (
                short(model),
                format!("Agent and model for this chat, Axio, {model}"),
            ),
            None => (short(model), format!("Model for this chat, {model}")),
        };
        let level = choice.reasoning.unwrap_or("Default");
        controls
            .child(
                button(
                    "model",
                    short,
                    Icon::Down,
                    Command::Models(models::Command::Open),
                    cx,
                )
                .flex_shrink(1.)
                .min_w_0()
                .aria_label(heard),
            )
            .when(choice.agent.is_none(), |s| {
                s.child(
                    button(
                        "reasoning",
                        format!("Reasoning: {level}"),
                        Icon::Down,
                        Command::Models(models::Command::Choose(crate::choice::Pick::Levels)),
                        cx,
                    )
                    .flex_shrink(1.)
                    .min_w_0()
                    .aria_label(format!("Reasoning for this chat, {level}")),
                )
            })
            .when(last && !used.is_empty(), |s| {
                let last = muted(format!("Last turn: {used}")).min_w_0().truncate();
                #[cfg(feature = "navigation-trial")]
                let last = last.on_children_prepainted(runner::watch("last-turn".into()));
                s.child(last)
            })
    }
}

// A model's name as far as it fits on its button. The provider goes first,
// then the middle, since a name often ends in what tells it from the next.
fn short(model: &str) -> String {
    const MOST: usize = 28;
    let name = model.split_once(':').map_or(model, |(_, name)| name);
    let count = name.chars().count();
    if count <= MOST {
        return name.into();
    }
    let start: String = name.chars().take(MOST / 2).collect();
    let end: String = name.chars().skip(count - (MOST / 2 - 1)).collect();
    format!("{start}…{end}")
}

#[test]
fn a_model_button_keeps_what_tells_two_models_apart() {
    assert_eq!(short("Default model"), "Default model");
    assert_eq!(short("coast:tide-large-5-5"), "tide-large-5-5");
    let (low, high) = (
        short("coast:tide-large-experimental-2026-10-01-low"),
        short("coast:tide-large-experimental-2026-10-01-high"),
    );
    assert_eq!(low, "tide-large-exp…026-10-01-low");
    assert_ne!(low, high);
    assert!(
        short("coast:潮潮潮潮潮潮潮潮潮潮潮潮潮潮潮潮潮潮潮潮潮潮潮潮潮潮潮潮潮潮").contains('…')
    );
}
