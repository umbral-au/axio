//! The chat's model and reasoning lists. The CLI lists both offline, and
//! choosing only changes the flags of this chat's next turn.
use super::*;
use crate::choice::{Catalogue, Choice, Lacks, Pick};
use crate::pictures::Message;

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
            Self::Models => {
                "Choosing sends nothing. New chats here use it too. To use an unlisted model, type PROVIDER:ID."
            }
            Self::Levels => "Choosing sends nothing. It applies from this chat's next turn.",
        }
    }
}

const SIGN_IN: &str = "Sign in with ChatGPT…";

fn entry(label: String, hint: String, pick: Pick) -> Entry {
    let mut entry = Entry::new(
        label,
        "",
        Command::Models(crate::models::Command::Choose(pick)),
    );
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
        // What can be used at once comes first.
        let offer = |entries: &mut Vec<Entry>, ready: bool| {
            for row in list.rows.iter().filter(|row| row.ready() == ready) {
                let chosen = choice.model.as_ref() == Some(&row.spec);
                let mut entry = entry(
                    row.spec.clone(),
                    mark(chosen, row.access()),
                    Pick::Model(list.clone(), Some(row.spec.clone())),
                );
                entry.searchable = format!("{} {}", entry.searchable, row.access().to_lowercase());
                entries.push(entry);
            }
        };
        offer(&mut entries, true);
        if !list.signed_in() {
            let hint = "Uses your ChatGPT plan";
            entries.push(Entry::new(
                SIGN_IN.into(),
                hint,
                Command::Settings(settings::Command::SignIn),
            ));
        }
        offer(&mut entries, false);
        let mut picker = Self {
            choosing: Some(List::Models),
            listed: entries.len(),
            catalogue: Some(list),
            rows: Rows {
                entries,
                ..Default::default()
            },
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
            rows: Rows {
                entries,
                ..Default::default()
            },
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
        self.rows.entries.truncate(self.listed);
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

/// Asks the engine for the models that apply in `root`. It can take seconds.
pub fn listed(root: &std::path::Path, sends: bool) -> Listed {
    // The turn needs this. Wait here rather than hold up the window.
    #[cfg(unix)]
    if sends {
        shell::path();
    }
    #[cfg(windows)]
    let _ = sends;
    let exe = work::executable().map_err(|_| "Could not find the bundled engine.")?;
    Catalogue::load(&exe, root)
}

const CHECKING: &str = "Checking the model…";
const REPLACED: &str = "Checking the model… Your earlier send was cancelled. Nothing was sent.";

#[derive(PartialEq)]
pub(super) enum Purpose {
    Send(Message),
    // Reviews this prompt for a new worktree.
    Worktree(Message),
    Choose(List),
}

/// One request that waits for the models that apply in a chat.
pub struct Check {
    // Unique to the chat until its queue changes.
    owner: Arc<()>,
    choice: Choice,
    purpose: Purpose,
}

impl Check {
    pub(super) fn new(chat: &crate::project::Chat, purpose: Purpose) -> Self {
        Self {
            owner: chat.queue_version.clone(),
            choice: chat.agent.choice.clone(),
            purpose,
        }
    }

    fn sends(&self) -> bool {
        matches!(self.purpose, Purpose::Send(_) | Purpose::Worktree(_))
    }

    fn repeats(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.owner, &other.owner)
            && self.choice == other.choice
            && self.purpose == other.purpose
    }

    pub(super) fn owns(&self, chat: &crate::project::Chat) -> bool {
        Arc::ptr_eq(&chat.queue_version, &self.owner)
    }

    // Why the open chat can no longer take the answer. It names no chat,
    // since another one may be on screen.
    fn left(&self, chat: &crate::project::Chat) -> Option<&'static str> {
        if !self.owns(chat) {
            Some("The open chat or its queue changed during the model check.")
        } else if chat.agent.choice != self.choice {
            Some("The model choice changed during the model check.")
        } else if chat.agent.running() {
            Some("A turn started in this chat during the model check.")
        } else {
            None
        }
    }
}

impl Axio {
    // Runs `done` with the models that apply here, unless the user moved to
    // another chat, changed this one or opened something else meanwhile.
    // Stop and approvals stay available, since the CLI can take seconds.
    pub(super) fn list_models(
        &mut self,
        purpose: Purpose,
        window: &mut Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, Listed, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let check = Check::new(self.project().chat(), purpose);
        // Holding the shortcut must not start a pair of processes each time.
        if self.checking.as_ref().is_some_and(|c| c.repeats(&check)) {
            self.tell(CHECKING);
            return;
        }
        let replaced = self.checking.as_ref().is_some_and(|c| c.sends());
        self.tell(if replaced { REPLACED } else { CHECKING });
        let check = Arc::new(check);
        self.checking = Some(check.clone());
        let root = self.project().root.clone();
        let sends = check.sends();
        let task = cx
            .background_executor()
            .spawn(async move { listed(&root, sends) });
        cx.spawn_in(window, async move |this, cx| {
            let list = task.await;
            let _ = this.update_in(cx, move |app, window, cx| {
                let newest = app.checking.as_ref();
                // The check that replaced this one has already said so.
                if !newest.is_some_and(|c| Arc::ptr_eq(c, &check)) {
                    return;
                }
                app.checking = None;
                if app.notice.text.starts_with(CHECKING) {
                    app.notice.settle();
                }
                cx.notify();
                if let Some(reason) = app.superseded(&check, window) {
                    if check.sends() {
                        app.tell(format!("Nothing sent. {reason}"));
                    }
                    return;
                }
                done(app, list, window, cx);
            });
        })
        .detach();
    }

    pub(super) fn superseded(&self, check: &Check, window: &Window) -> Option<&'static str> {
        if let Some(reason) = check.left(self.project().chat()) {
            return Some(reason);
        }
        if self.voice.active.is_some() {
            return Some("Dictation started during the model check.");
        }
        #[cfg(feature = "voice-local")]
        if self.voice.hands_free.is_some() || self.replies.busy() {
            return Some("Local voice started during the model check.");
        }
        if self.decision_pending(window) {
            Some("Another prompt opened during the model check.")
        } else if self.covered() || self.input.is_some() {
            Some("Something else opened during the model check.")
        } else if check.sends() && self.work().expanded {
            Some("The terminal covered the chat during the model check.")
        } else {
            None
        }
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
        let Ok(message) = self.project().chat().message() else {
            return;
        };
        let purpose = Purpose::Send(message.clone());
        self.list_models(purpose, window, cx, move |app, list, window, cx| {
            app.capture();
            if !app.project().chat().still_says(&message) {
                app.tell("Draft kept. It changed during the model check, so send it again.");
                return;
            }
            let choice = &app.project().chat().agent.choice;
            let list = match list {
                Ok(list) => list,
                Err(e) => return app.fail(e),
            };
            match list.lacks(choice) {
                Some(Lacks::Key(missing)) => {
                    let why = format!(
                        "This chat’s model needs a key for {}. Nothing was sent, and your draft is still here.",
                        missing.name
                    );
                    return app.api_key(missing, Some(why), window, cx);
                }
                Some(Lacks::SignIn) => {
                    let why = "This chat’s model uses a ChatGPT plan. Nothing was sent, and your draft is still here.";
                    return app.sign_in(Some(why), window, cx);
                }
                None => {}
            }
            if list.undecided(choice) {
                let picker = Picker::models(Arc::new(list), choice);
                app.tell("Choose a model for this chat. Nothing was sent, and your draft is still here.");
                return app.show_choice(picker, "", (22, "Search choices for this chat"), window, cx);
            }
            let plan = (list.plan(choice))
                .and_then(|plan| plan.with(message.pictures.len()))
                .and_then(|plan| plan.searching(app.project().chat().agent.web_search()));
            match plan {
                Ok(plan) => app.confirm_turn(Some(plan), window, cx),
                Err(e) => app.fail(e),
            }
        });
    }
}

impl Axio {
    /// Opens the list, with `said` at the foot of the window.
    pub fn choose_model(
        &mut self,
        said: Option<&'static str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_choice(List::Models, said, window, cx);
    }

    pub fn choose_for_chat(&mut self, pick: Pick, window: &mut Window, cx: &mut Context<Self>) {
        if self.index == 0 || self.project().chat().agent.running() || work::scripted() {
            return;
        }
        let agent = &mut self.project_mut().chat_mut().agent;
        let before = agent.choice.clone();
        let choice = &mut agent.choice;
        let dropped = match pick {
            Pick::Levels => return self.open_choice(List::Levels, None, window, cx),
            Pick::Model(list, model) => list.select(choice, model),
            Pick::Level(level) => {
                choice.reasoning = level;
                None
            }
        };
        let choice = choice.clone();
        let label = choice.label();
        // The notice shows about 80 characters without scrolling.
        let said = if agent.search_ends(&before) {
            let ended = format!("Web search is off now: {label} pays for it in another way.");
            dropped.map_or(ended.clone(), |dropped| format!("{ended} {dropped}"))
        } else {
            let used = || format!("This chat and new ones here use {label}. Nothing sent.");
            dropped.unwrap_or_else(used)
        };
        if self.remember_choice(&choice) {
            self.tell(said);
        } else {
            self.fail(format!(
                "{said} Axio could not keep that for its next start. Check the data folder."
            ));
        }
        self.focus_editor(window, cx);
        cx.notify();
    }

    fn open_choice(
        &mut self,
        kind: List,
        said: Option<&'static str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.index == 0 {
            self.tell("Open a project to choose its model.");
            return;
        }
        if self.confirming || self.project().chat().agent.running() || work::scripted() {
            return;
        }
        let purpose = Purpose::Choose(kind);
        self.list_models(purpose, window, cx, move |app, list, window, cx| {
            let choice = app.project().chat().agent.choice.clone();
            let list = match list {
                Ok(list) => list,
                Err(e) => return app.fail(e),
            };
            if kind == List::Models {
                let picker = Picker::models(Arc::new(list), &choice);
                if let Some(said) = said {
                    app.tell(said);
                }
                return app.show_choice(
                    picker,
                    "",
                    (22, "Search choices for this chat"),
                    window,
                    cx,
                );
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
            app.show_choice(picker, "", (22, "Search choices for this chat"), window, cx);
        });
    }

    pub(super) fn show_choice(
        &mut self,
        mut picker: Picker,
        text: &str,
        field: (i32, &'static str),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        picker.restore = window.focused(cx);
        self.picker = Some(picker);
        self.field
            .set(text, field, text.encode_utf16().count(), "", cx);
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
    assert_eq!(
        labels(&picker),
        ["Default model", SIGN_IN, "openai:gpt-tide"]
    );
    assert_eq!(picker.entries[0].hint, "Chosen · openai:gpt-tide");
    assert_eq!(picker.entries[2].hint, "Needs an OpenAI API key");
    picker.search("openai:gpt-TIDE");
    assert_eq!(labels(&picker), ["openai:gpt-tide", "openai:gpt-TIDE"]);
    picker.search("openai:gpt-tide");
    assert_eq!(labels(&picker), ["openai:gpt-tide"]);
    picker.search("openai:reef");
    assert_eq!(labels(&picker), ["openai:reef"]);
    assert!(matches!(
        picker.choice(),
        Some(Command::Models(crate::models::Command::Choose(Pick::Model(_, Some(spec))))) if spec == "openai:reef"
    ));
    picker.search("elsewhere:reef");
    assert!(picker.matches.is_empty());
}

#[test]
fn a_model_check_belongs_to_one_chat_choice_and_draft() {
    use crate::project::Chat;
    let mut chat = Chat::default();
    let other = Chat::default();
    let send = |chat: &Chat, note: &str| Check::new(chat, Purpose::Send(note.into()));
    let check = send(&chat, "reef");
    assert!(check.sends() && check.repeats(&send(&chat, "reef")));
    assert!(!check.repeats(&send(&chat, "lagoon")));
    assert!(!check.repeats(&send(&other, "reef")));
    let models = Check::new(&chat, Purpose::Choose(List::Models));
    assert!(!models.sends() && !check.repeats(&models));
    assert!(!models.repeats(&Check::new(&chat, Purpose::Choose(List::Levels))));

    assert_eq!(check.left(&chat), None);
    assert!(check.left(&other).unwrap().contains("open chat"));
    chat.agent.choice.reasoning = Some("low");
    assert!(check.left(&chat).unwrap().contains("model choice"));
    assert!(!check.repeats(&send(&chat, "reef")));
    chat.agent.choice.reasoning = None;
    assert_eq!(check.left(&chat), None);
    chat.note = "reef".into();
    chat.queue().unwrap();
    assert!(check.left(&chat).is_some());
}

#[test]
fn the_list_offers_what_can_be_used_at_once_before_what_needs_a_key() {
    let row = |spec: &str, credentials: &str| {
        serde_json::json!({
            "aliases": [], "credentials": credentials, "default": false,
            "key_variable": (!spec.starts_with("chatgpt")).then_some("SOME_KEY"),
            "reasoning": null, "spec": spec,
        })
        .to_string()
    };
    let shown = |rows: &[(&str, &str)], query: &str| {
        let rows: Vec<_> = rows.iter().map(|(spec, state)| row(spec, state)).collect();
        let none = r#"{"key":"reasoning","value":null}"#;
        let list = Catalogue::parse(&rows.join("\n"), none).unwrap();
        let mut picker = Picker::models(Arc::new(list), &Choice::default());
        picker.search(query);
        let label = |i: &usize| picker.entries[*i].label.clone();
        picker.matches.iter().map(label).collect::<Vec<_>>()
    };
    let (openai, anthropic) = ("openai:gpt-tide", "anthropic:claude-reef");
    let plan = "chatgpt:gpt-tide";
    // With nothing yet, the plan comes first, since it takes no key.
    let nothing = [(openai, "missing"), (anthropic, "missing")];
    let all = ["Default model", SIGN_IN, openai, anthropic];
    assert_eq!(shown(&nothing, ""), all);
    let key = [(openai, "missing"), (anthropic, "set")];
    let all = ["Default model", anthropic, SIGN_IN, openai];
    assert_eq!(shown(&key, ""), all);
    let account = [(openai, "missing"), (anthropic, "missing"), (plan, "set")];
    let all = ["Default model", plan, openai, anthropic];
    assert_eq!(shown(&account, ""), all);
    // The words of a row find it as well.
    assert_eq!(shown(&account, "chatgpt plan"), [plan]);
    assert_eq!(shown(&account, "api key"), [openai, anthropic]);
}
