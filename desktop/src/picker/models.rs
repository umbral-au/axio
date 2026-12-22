//! The chat's model and reasoning lists. The CLI lists both offline, and
//! choosing only changes the flags of this chat's next turn.
#![cfg_attr(
    all(feature = "voice-demo", not(feature = "voice-local")),
    allow(dead_code)
)]
use super::*;
use crate::choice::{Catalogue, Choice, Pick};

/// Which of a chat's choices a list offers.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum List {
    Models,
    Levels,
}

impl List {
    pub fn title(self) -> &'static str {
        match self {
            Self::Models => "Model for this chat",
            Self::Levels => "Reasoning for this chat",
        }
    }
    pub fn note(self) -> &'static str {
        match self {
            Self::Models => "Choosing sends nothing. To use an unlisted model, type PROVIDER:ID.",
            Self::Levels => "Choosing sends nothing. It applies from this chat's next turn.",
        }
    }
}

fn entry(label: String, hint: String, pick: Pick) -> Entry {
    let mut entry = Entry::new(label, "", Command::Choose(pick));
    entry.hint = hint;
    entry
}

impl Picker {
    fn models(list: Arc<Catalogue>, choice: &Choice) -> Self {
        let mark = |chosen: bool, hint: String| match (chosen, hint.is_empty()) {
            (false, _) => hint,
            (true, true) => "Chosen".to_owned(),
            (true, false) => format!("Chosen · {hint}"),
        };
        let effective = list.default_model().unwrap_or("Not set");
        let mut entries = vec![entry(
            "Default model".into(),
            mark(choice.model.is_none(), effective.to_owned()),
            Pick::Model(list.clone(), None),
        )];
        for row in &list.rows {
            let needs = row.needs.as_ref().map(|key| format!("Needs {key}"));
            entries.push(entry(
                row.spec.clone(),
                mark(
                    choice.model.as_ref() == Some(&row.spec),
                    needs.unwrap_or_default(),
                ),
                Pick::Model(list.clone(), Some(row.spec.clone())),
            ));
        }
        let mut picker = Self {
            choosing: Some(List::Models),
            listed: entries.len(),
            catalogue: Some(list),
            entries,
            ..Default::default()
        };
        picker.search("");
        picker
    }

    fn levels(configured: Option<&str>, levels: &[&'static str], choice: &Choice) -> Self {
        let chosen = |level| {
            if choice.reasoning == level {
                "Chosen"
            } else {
                ""
            }
        };
        let mut own = configured.map_or("The model's own".to_owned(), |l| format!("Setting: {l}"));
        if choice.reasoning.is_none() {
            own.insert_str(0, "Chosen · ");
        }
        let mut entries = vec![entry("Default".into(), own, Pick::Level(None))];
        entries.extend(levels.iter().map(|&level| {
            entry(
                level.into(),
                chosen(Some(level)).into(),
                Pick::Level(Some(level)),
            )
        }));
        let mut picker = Self {
            choosing: Some(List::Levels),
            entries,
            ..Default::default()
        };
        picker.search("");
        picker
    }

    // Offers an explicit id the list lacks as the last row.
    pub(super) fn offer_typed(&mut self, query: &str) {
        let Some(list) = self.catalogue.clone() else {
            return;
        };
        let before = self.entries.len();
        self.entries.truncate(self.listed);
        if let Some(spec) = list.typed(query) {
            self.entries.push(entry(
                spec.clone(),
                "Not in the list".into(),
                Pick::Model(list, Some(spec)),
            ));
        }
        // Ids that differ only in case can add or drop the row.
        if self.entries.len() != before {
            self.query = None;
        }
    }
}

type Listed = Result<Catalogue, &'static str>;

impl Axio {
    // Runs `done` with the models that apply here, unless the user moved to
    // another chat, changed this one or opened something else meanwhile.
    fn list_models(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, Listed, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let root = self.project().root.clone();
        let chat = self.project().chat();
        // Unique to the chat until its queue changes.
        let owner = chat.queue_version.clone();
        let choice = chat.agent.choice.clone();
        let task = cx.background_executor().spawn(async move {
            let exe = work::executable().map_err(|_| "Could not find the bundled engine.")?;
            Catalogue::load(&exe, &root)
        });
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let list = task.await;
            let _ = this.update_in(cx, move |app, window, cx| {
                app.confirming = false;
                cx.notify();
                let chat = app.project().chat();
                if !Arc::ptr_eq(&chat.queue_version, &owner)
                    || chat.agent.choice != choice
                    || chat.agent.running()
                    || app.picker.is_some()
                    || app.input.is_some()
                    || window.has_active_prompt()
                {
                    return;
                }
                done(app, list, window, cx);
            });
        })
        .detach();
    }

    /// Resolves the model and level this turn will use, then asks. The
    /// local script ignores both, so a scripted run asks at once.
    pub fn confirm_agent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if work::scripted() {
            self.confirm_turn(None, window, cx);
            return;
        }
        if !self.can_confirm(window) {
            return;
        }
        let note = self.project().chat().note.clone();
        self.list_models(window, cx, move |app, list, window, cx| {
            app.capture();
            if app.project().chat().note != note {
                app.tell("Draft kept. It changed during the model check, so send it again.");
                return;
            }
            let plan = list
                .map_err(str::to_owned)
                .and_then(|list| list.plan(&app.project().chat().agent.choice));
            match plan {
                Ok(plan) => app.confirm_turn(Some(plan), window, cx),
                Err(e) => app.fail(e),
            }
        });
    }
}

impl Axio {
    pub fn choose_model(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_choice(List::Models, window, cx);
    }

    pub fn choose_for_chat(&mut self, pick: Pick, window: &mut Window, cx: &mut Context<Self>) {
        if self.index == 0 || self.project().chat().agent.running() || work::scripted() {
            return;
        }
        let choice = &mut self.project_mut().chat_mut().agent.choice;
        let dropped = match pick {
            Pick::Levels => return self.open_choice(List::Levels, window, cx),
            Pick::Model(list, model) => list.select(choice, model),
            Pick::Level(level) => {
                choice.reasoning = level;
                None
            }
        };
        let label = choice.label();
        self.tell(
            dropped.unwrap_or_else(|| format!("This chat's next turn uses {label}. Nothing sent.")),
        );
        self.focus_editor(window, cx);
        cx.notify();
    }

    fn open_choice(&mut self, kind: List, window: &mut Window, cx: &mut Context<Self>) {
        if self.index == 0 {
            self.tell("Open a project to choose its model.");
            return;
        }
        if self.confirming || self.project().chat().agent.running() || work::scripted() {
            return;
        }
        self.list_models(window, cx, move |app, list, window, cx| {
            let choice = app.project().chat().agent.choice.clone();
            let list = match list {
                Ok(list) => list,
                Err(e) => return app.fail(e),
            };
            if kind == List::Models {
                let picker = Picker::models(Arc::new(list), &choice);
                return app.show_choice(picker, window, cx);
            }
            let picker = match list.levels(&choice) {
                Some([]) => return app.tell("This model has no reasoning levels."),
                Some(levels) => Picker::levels(list.configured, levels, &choice),
                None => {
                    return app.tell(
                        "This model's reasoning levels are not known, so Axio uses its default.",
                    );
                }
            };
            app.show_choice(picker, window, cx);
        });
    }

    fn show_choice(&mut self, mut picker: Picker, window: &mut Window, cx: &mut Context<Self>) {
        picker.restore = window.focused(cx);
        self.picker = Some(picker);
        self.field.set("", 22, 0, "", cx);
        window.focus(&self.field.view.focus_handle(cx), cx);
        // The native field attaches on the next frame.
        let this = cx.weak_entity();
        window.on_next_frame(move |window, cx| {
            let _ = this.update(cx, |app, cx| {
                if app.picker.is_some() {
                    window.focus(&app.field.view.focus_handle(cx), cx);
                    app.field.focus_text();
                }
            });
        });
    }
}

#[test]
fn a_typed_model_id_is_offered_last_and_follows_the_query() {
    let row = r#"{"aliases":[],"credentials":"missing","default":true,"key_variable":"OPENAI_API_KEY","reasoning":["low"],"spec":"openai:gpt-tide"}"#;
    let list = Catalogue::parse(row, r#"{"key":"reasoning","value":null}"#).unwrap();
    let mut picker = Picker::models(Arc::new(list), &Choice::default());
    let labels = |p: &Picker| {
        let label = |i: &usize| p.entries[*i].label.clone();
        p.matches.iter().map(label).collect::<Vec<_>>()
    };
    assert_eq!(labels(&picker), ["Default model", "openai:gpt-tide"]);
    assert_eq!(picker.entries[0].hint, "Chosen · openai:gpt-tide");
    assert_eq!(picker.entries[1].hint, "Needs OPENAI_API_KEY");
    picker.search("openai:gpt-TIDE");
    assert_eq!(labels(&picker), ["openai:gpt-tide", "openai:gpt-TIDE"]);
    picker.search("openai:gpt-tide");
    assert_eq!(labels(&picker), ["openai:gpt-tide"]);
    picker.search("openai:reef");
    assert_eq!(labels(&picker), ["openai:reef"]);
    assert!(matches!(
        picker.choice(),
        Some(Command::Choose(Pick::Model(_, Some(spec)))) if spec == "openai:reef"
    ));
    picker.search("elsewhere:reef");
    assert!(picker.matches.is_empty());
}
