//! The chat's model and reasoning lists. The CLI lists both offline, and
//! choosing only changes the flags of this chat's next turn.
use super::*;
use crate::Command;
use crate::choice::{Catalogue, Choice, Lacks, Pick};
use crate::pictures::Message;
use crate::ui::muted;
use gpui::{Div, ParentElement as _};
use picker::{Entry, Picker, Place, ROW_LIMIT, Rows, list::Fill};
use std::{borrow::Cow, sync::Arc};

/// Which of a chat's choices a list offers.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum List {
    Models,
    Levels,
}

pub(super) const FIELD: (i32, &str) = (22, "Search choices for this chat");
pub(super) const NOTHING: &str = "Try a shorter search or clear the field.";
pub(super) const CHOOSE: Option<&str> = Some("↵  Choose");

pub(super) const NOTE: &str = "Choosing sends nothing. New chats here use it too. To use an unlisted model, type PROVIDER:ID.";

/// The models, and behind the first `listed` rows one that a person has typed.
struct Models {
    catalogue: Arc<Catalogue>,
    listed: usize,
}

impl picker::List for Models {
    fn title(&self, _: &Axio) -> Cow<'static, str> {
        "Model for this chat".into()
    }
    fn field(&self) -> (i32, &'static str) {
        FIELD
    }
    fn nothing(&self, _: &Rows, _: &Axio) -> &'static str {
        NOTHING
    }
    fn fill(&self) -> Option<Fill> {
        Some(|app, _, _| {
            let typed = app.field.text();
            if let Some((list, rows)) = app.picker.as_mut().and_then(|p| p.shown_mut::<Self>()) {
                list.search(rows, &typed);
            }
        })
    }
    fn returns(&self) -> Option<&'static str> {
        CHOOSE
    }
    fn add(&self, place: Place, to: Div, _: &Axio, _: &mut Context<Axio>) -> Div {
        match place {
            Place::Note => to.child(muted(NOTE)),
            _ => to,
        }
    }
}

impl Models {
    // Offers an explicit id the list lacks as the last row.
    fn search(&self, rows: &mut Rows, typed: &str) {
        let before = rows.entries.len();
        rows.entries.truncate(self.listed);
        rows.entries.extend(unlisted(&self.catalogue, typed));
        // Ids that differ only in case can add or drop the row.
        if rows.entries.len() != before {
            rows.query = None;
        }
        sift(rows, typed, ROW_LIMIT);
    }
}

/// The reasoning levels of one model.
struct Levels;

impl picker::List for Levels {
    fn title(&self, _: &Axio) -> Cow<'static, str> {
        "Reasoning for this chat".into()
    }
    fn field(&self) -> (i32, &'static str) {
        FIELD
    }
    fn nothing(&self, _: &Rows, _: &Axio) -> &'static str {
        NOTHING
    }
    fn fill(&self) -> Option<Fill> {
        Some(|app, _, _| {
            let typed = app.field.text();
            if let Some((_, rows)) = app.picker.as_mut().and_then(|p| p.shown_mut::<Self>()) {
                sift(rows, &typed, ROW_LIMIT);
            }
        })
    }
    fn returns(&self) -> Option<&'static str> {
        CHOOSE
    }
    fn add(&self, place: Place, to: Div, _: &Axio, _: &mut Context<Axio>) -> Div {
        match place {
            Place::Note => to.child(muted(
                "Choosing sends nothing. It applies from this chat's next turn.",
            )),
            _ => to,
        }
    }
}

/// Keeps the rows that have every word, in their order, but only so many.
pub(super) fn sift(rows: &mut Rows, typed: &str, most: usize) {
    let words = typed.trim().to_lowercase();
    if rows.query.as_ref() == Some(&words) {
        return;
    }
    let fits = |entry: &Entry| {
        words
            .split_whitespace()
            .all(|word| entry.searchable.contains(word))
    };
    let hits: Vec<_> = (0..rows.entries.len())
        .filter(|&i| fits(&rows.entries[i]))
        .collect();
    let total = hits.len();
    rows.show(words, hits.into_iter().take(most).collect(), total);
}

pub(super) const SIGN_IN: &str = "Sign in with ChatGPT…";

pub(super) fn entry(label: String, hint: String, pick: Pick) -> Entry {
    let mut entry = Entry::new(
        label,
        "",
        Command::Models(crate::models::Command::Choose(pick)),
    );
    entry.hint = hint;
    entry
}

pub(super) fn mark(chosen: bool, hint: String) -> String {
    match (chosen, hint.is_empty()) {
        (false, _) => hint,
        (true, true) => "Chosen".to_owned(),
        (true, false) => format!("Chosen · {hint}"),
    }
}

/// The rows of Axio's own models.
pub(super) fn own(list: &Arc<Catalogue>, choice: &Choice) -> Vec<Entry> {
    let own = choice.agent.is_none();
    let effective = list.default_model().unwrap_or("Not set");
    let mut entries = vec![entry(
        "Default model".into(),
        mark(own && choice.model.is_none(), effective.to_owned()),
        Pick::Model(list.clone(), None),
    )];
    // What can be used at once comes first.
    let offer = |entries: &mut Vec<Entry>, ready: bool| {
        for row in list.rows.iter().filter(|row| row.ready() == ready) {
            let chosen = own && choice.model.as_ref() == Some(&row.spec);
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
    entries
}

/// A row for an explicit id that the list lacks.
pub(super) fn unlisted(list: &Arc<Catalogue>, typed: &str) -> Option<Entry> {
    let spec = list.typed(typed)?;
    let pick = Pick::Model(list.clone(), Some(spec.clone()));
    Some(entry(spec, "Not in the list".into(), pick))
}

impl Picker {
    fn models(list: Arc<Catalogue>, choice: &Choice) -> Self {
        let entries = own(&list, choice);
        let listed = entries.len();
        let catalogue = list;
        Self::choices(Models { catalogue, listed }, entries)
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
        Self::choices(Levels, entries)
    }

    fn choices(list: impl picker::List, entries: Vec<Entry>) -> Self {
        let mut rows = Rows::default();
        rows.entries = entries;
        sift(&mut rows, "", ROW_LIMIT);
        Self::with(list, rows)
    }
}

type Listed = Result<Catalogue, &'static str>;

/// Asks the engine for the models that apply in `root`. It can take seconds.
pub fn listed(root: &std::path::Path, send: Option<&Choice>) -> Listed {
    // The turn needs this. Wait here rather than hold up the window.
    #[cfg(unix)]
    if send.is_some_and(|c| c.agent.is_none()) {
        shell::path();
    }
    let exe = work::executable().map_err(|_| "Could not find the bundled engine.")?;
    if send.is_some_and(|choice| choice.agent.is_some()) {
        if !agents::offered() {
            return Err("Choose an available agent. Nothing was sent.");
        }
        let found = agents::look(&exe, root, agents::search_path())?;
        return Ok(Catalogue::others(root, found));
    }
    Catalogue::load(&exe, root)
}

const CHECKING: &str = "Checking the model…";
const UNDECIDED: &str =
    "Choose a model for this chat. Nothing was sent, and your draft is still here.";
const ENDED: &str = "Your earlier send was cancelled. Nothing was sent.";

#[derive(PartialEq)]
pub(crate) enum Purpose {
    Send(Message),
    // Reviews this prompt for a new worktree.
    Worktree(Message),
    Choose(List),
    Access,
}

/// One request that waits for the models that apply in a chat.
pub struct Check {
    // Unique to the chat until its queue changes.
    owner: Arc<()>,
    choice: Choice,
    // What the chat may do, for a check that sends.
    rights: Option<agent::Rights>,
    // The opening of Settings where a row asked for the list, which then opens
    // over them.
    settings: Option<Arc<()>>,
    purpose: Purpose,
}

impl Check {
    pub(crate) fn new(chat: &crate::project::Chat, purpose: Purpose) -> Self {
        let sends = matches!(purpose, Purpose::Send(_) | Purpose::Worktree(_));
        Self {
            owner: chat.queue_version.clone(),
            choice: chat.agent.choice.clone(),
            rights: sends.then(|| chat.agent.rights()),
            settings: None,
            purpose,
        }
    }

    pub(crate) fn choice(&self) -> &Choice {
        &self.choice
    }

    fn sends(&self) -> bool {
        self.rights.is_some()
    }

    fn repeats(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.owner, &other.owner)
            && self.choice == other.choice
            && self.rights == other.rights
            && self.settings.as_ref().map(Arc::as_ptr) == other.settings.as_ref().map(Arc::as_ptr)
            && self.purpose == other.purpose
    }

    pub(crate) fn owns(&self, chat: &crate::project::Chat) -> bool {
        Arc::ptr_eq(&chat.queue_version, &self.owner)
    }

    // What changed so that the open chat can no longer take the answer. It
    // names no chat, since another one may be on screen.
    pub(crate) fn left(&self, chat: &crate::project::Chat) -> Option<&'static str> {
        if !self.owns(chat) {
            Some("The open chat or its queue changed")
        } else if chat.agent.choice.agent != self.choice.agent {
            Some("The agent changed")
        } else if chat.agent.choice != self.choice {
            Some("The model choice changed")
        } else if self
            .rights
            .as_ref()
            .is_some_and(|it| *it != chat.agent.rights())
        {
            Some("What this chat may do changed")
        } else if chat.agent.running() {
            Some("A turn started in this chat")
        } else {
            None
        }
    }
}

// Whether a send was waiting. The list of models stays under way.
fn end_send(checking: &mut Option<Arc<Check>>) -> bool {
    checking.take_if(|check| check.sends()).is_some()
}

// An agent check never looks at Axio's models. Its result, even a failure,
// says nothing about the default in another chat of the same project.
pub(crate) fn checking_default(project: &mut Project, look: &Arc<()>, send: Option<&Choice>) {
    if send.is_none_or(|choice| choice.agent.is_none()) {
        project.work.look = Arc::downgrade(look);
    }
}

/// Tells a project's chats what a look at its models found. After a failed one
/// nobody knows the default, since the settings can have changed. An earlier
/// look can end after a later one, and then says nothing.
pub(crate) fn note_default(projects: &mut [Project], look: &Arc<()>, list: &Listed) {
    let default = list.as_ref().ok().and_then(Catalogue::default_model);
    let latest = projects
        .iter_mut()
        .filter(|p| p.work.look.as_ptr() == Arc::as_ptr(look));
    for chat in latest.flat_map(|p| &mut p.work.chats) {
        chat.agent.default_is(default);
    }
}

impl Axio {
    // Runs `done` with the models that apply here, unless the user moved to
    // another chat, changed this one or opened something else meanwhile.
    // Stop and approvals stay available, since the CLI can take seconds.
    pub(crate) fn list_models(
        &mut self,
        purpose: Purpose,
        window: &mut Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, Listed, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let mut check = Check::new(self.project().chat(), purpose);
        if !check.sends() && self.settings_open() {
            check.settings = self.settings_page().map(|page| page.opening.clone());
        }
        // Holding the shortcut must not start a pair of processes each time.
        if self.checking.as_ref().is_some_and(|c| c.repeats(&check)) {
            self.tell(CHECKING);
            return;
        }
        let replaced = self.checking.as_ref().is_some_and(|c| c.sends());
        self.tell(match replaced {
            true => format!("{CHECKING} {ENDED}"),
            false => CHECKING.into(),
        });
        let check = Arc::new(check);
        self.checking = Some(check.clone());
        let root = self.project().root.clone();
        let send = check.sends().then(|| check.choice.clone());
        let look = Arc::new(());
        checking_default(self.project_mut(), &look, send.as_ref());
        let task = cx
            .background_executor()
            .spawn(async move { listed(&root, send.as_ref()) });
        cx.spawn_in(window, async move |this, cx| {
            let list = task.await;
            let _ = this.update_in(cx, move |app, window, cx| {
                // This stays true when the user has moved on meanwhile.
                note_default(&mut app.projects, &look, &list);
                cx.notify();
                let newest = app.checking.as_ref();
                // The check that replaced this one has already said so.
                if !newest.is_some_and(|c| Arc::ptr_eq(c, &check)) {
                    return;
                }
                app.checking = None;
                if app.notice.text.starts_with(CHECKING) {
                    app.notice.settle();
                }
                if let Some(reason) = app.superseded(&check, window) {
                    if check.sends() {
                        app.tell(format!("Nothing sent. {reason} during the model check."));
                    }
                    return;
                }
                done(app, list, window, cx);
            });
        })
        .detach();
    }

    pub(crate) fn superseded(&self, check: &Check, window: &Window) -> Option<&'static str> {
        if let Some(reason) = check.left(self.project().chat()) {
            return Some(reason);
        }
        if self.voice.active.is_some() {
            return Some("Dictation started");
        }
        #[cfg(feature = "voice-local")]
        if self.voice.hands_free.is_some() || self.replies.busy() {
            return Some("Local voice started");
        }
        // A list that Settings asked for needs them still there, and not closed
        // or searched since.
        let covered = match &check.settings {
            Some(asked) => {
                let page = self.settings_page().filter(|_| self.settings_open());
                !page.is_some_and(|page| Arc::ptr_eq(&page.opening, asked))
            }
            None => self.covered(),
        };
        if self.decision_pending(window) {
            Some("Another prompt opened")
        } else if covered || self.input.is_some() {
            Some("Something else opened")
        } else if check.sends() && self.work().expanded {
            Some("The terminal covered the chat")
        } else {
            None
        }
    }

    /// Ends a send that still waits for its models, once the user has sent
    /// again and that was refused. Adds it to the reason.
    pub(crate) fn end_earlier_send(&mut self) {
        if !end_send(&mut self.checking) {
            return;
        }
        if self.notice.text.starts_with(CHECKING) {
            self.notice.settle();
        }
        match self.notice.problem.take() {
            Some(why) => self.fail(format!("{why} {ENDED}")),
            None => self.tell(format!("{} {ENDED}", self.notice.text).trim_start()),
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
            return self.end_earlier_send();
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
                if agents::offered() {
                    app.check_agents(window, cx);
                    app.tell(UNDECIDED);
                    return app.show_agents(Ok(Arc::new(list)), window, cx);
                }
                let picker = Picker::models(Arc::new(list), choice);
                app.tell(UNDECIDED);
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
        if let Pick::Agent(other) = &pick
            && (!agents::offered()
                || !self.agents.here(&self.project().root)
                || !self.agents.found.iter().any(|row| {
                    row.agent == *other && (row.state == agents::State::Ready || row.can_try())
                }))
        {
            return;
        }
        let before = self.project().chat().agent.choice.clone();
        let mut choice = before.clone();
        let dropped = match pick {
            Pick::Agent(other) => {
                choice.agent = Some(other);
                None
            }
            Pick::Levels => return self.open_choice(List::Levels, None, window, cx),
            Pick::Model(list, model) => list.select(&mut choice, model),
            Pick::Level(level) => {
                choice.reasoning = level;
                None
            }
        };
        let label = choice.label();
        self.capture_prompt();
        let from = self.project().selected;
        let draft = self.project().chat().draft_words();
        // The notice shows about 80 characters without scrolling.
        let changed = before.agent.as_ref().map(|a| &a.id) != choice.agent.as_ref().map(|a| &a.id);
        let had_search = self.project().chat().agent.web_search();
        if changed {
            end_send(&mut self.checking);
        }
        let mut said = if self.project_mut().choose_for_chat(choice.clone()) {
            let (i, to) = (self.index, self.project().selected);
            self.editor
                .rename(&format!("chat {i} {from}"), &format!("chat {i} {to}"));
            self.switch_to_chat(window, cx);
            match draft {
                "" => format!("New chat with {label}. Nothing sent."),
                draft => format!("New chat with {label}, and {draft} in it. Nothing sent."),
            }
        } else if self.project_mut().chat_mut().agent.chose_model(&before) || changed && had_search
        {
            let ended = if choice.agent.is_some() {
                format!("Web search is off now: Axio can’t switch it for {label}.")
            } else {
                format!("Web search is off now: {label} pays for it in another way.")
            };
            dropped.map_or(ended.clone(), |dropped| format!("{ended} {dropped}"))
        } else {
            let used = || format!("This chat and new ones here use {label}. Nothing sent.");
            dropped.unwrap_or_else(used)
        };
        if changed && !self.project().work.chats[from].follow_ups.is_empty() {
            said.push_str(" The queue is paused.");
        }
        match self.remember_choice(&choice) {
            Ok(()) => self.tell(said),
            Err(why) => self.fail(format!("{said} {why}")),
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
        let all = kind == List::Models && agents::offered();
        let purpose = Purpose::Choose(kind);
        self.list_models(purpose, window, cx, move |app, list, window, cx| {
            if all {
                if let Some(said) = said {
                    app.tell(said);
                }
                // Other agents can be chosen whatever became of Axio's list.
                app.check_agents(window, cx);
                return app.show_agents(list.map(Arc::new), window, cx);
            }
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
}

#[cfg(test)]
fn search(picker: &mut Picker, typed: &str) {
    let (list, rows) = picker.shown_mut::<Models>().unwrap();
    list.search(rows, typed);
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
    search(&mut picker, "openai:gpt-TIDE");
    assert_eq!(labels(&picker), ["openai:gpt-tide", "openai:gpt-TIDE"]);
    search(&mut picker, "openai:gpt-tide");
    assert_eq!(labels(&picker), ["openai:gpt-tide"]);
    search(&mut picker, "openai:reef");
    assert_eq!(labels(&picker), ["openai:reef"]);
    assert!(matches!(
        picker.choice(),
        Some(Command::Models(crate::models::Command::Choose(Pick::Model(_, Some(spec))))) if spec == "openai:reef"
    ));
    search(&mut picker, "elsewhere:reef");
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
    // One that the chat asked for never opens over Settings, so a row asks
    // anew, and so does the same row once Settings have opened again.
    let row = |opening: &Arc<()>| {
        let mut check = Check::new(&chat, Purpose::Choose(List::Models));
        check.settings = Some(opening.clone());
        check
    };
    let (first, second) = (Arc::new(()), Arc::new(()));
    assert!(!row(&first).sends() && !row(&first).repeats(&models));
    assert!(!models.repeats(&row(&first)) && row(&first).repeats(&row(&first)));
    assert!(!row(&second).repeats(&row(&first)));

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

/// Neither the old rights nor the new ones are what the user sent it with.
#[test]
fn a_send_ends_when_what_the_chat_may_do_changes_either_way() {
    use crate::agent::{Agent, Mode::*};
    use crate::project::Chat;
    let agreed = |mode| {
        let mut chat = Chat::default();
        let _ = chat.agent.agree(mode);
        chat.agent.consent = Some("openai".into());
        chat
    };
    let other = agents::Other {
        id: "claude".into(),
        name: "Claude Code".into(),
    };
    for (before, after) in [(None, Some(other.clone())), (Some(other), None)] {
        let mut chat = agreed(Review);
        chat.agent.choice.agent = before;
        let send = Check::new(&chat, Purpose::Send("reef".into()));
        let elsewhere = Check::new(&chat, Purpose::Worktree("reef".into()));
        chat.agent.choice.agent = after;
        assert_eq!(send.left(&chat), Some("The agent changed"));
        assert_eq!(elsewhere.left(&chat), Some("The agent changed"));
        assert!(!send.repeats(&Check::new(&chat, Purpose::Send("reef".into()))));
        assert!(!elsewhere.repeats(&Check::new(&chat, Purpose::Worktree("reef".into()))));
    }
    let changes: [(_, fn(&mut Agent)); 7] = [
        (ReadOnly, |agent| {
            let _ = agent.agree(Alone);
        }),
        (Review, |agent| {
            let _ = agent.agree(Alone);
        }),
        (Alone, |agent| {
            let _ = agent.agree(ReadOnly);
        }),
        (Review, |agent| agent.set_web_search(true)),
        (Review, |agent| agent.consent = None),
        (Review, |agent| agent.consent = Some("anthropic".into())),
        (Review, |agent| agent.forget_rights()),
    ];
    for (n, (mode, change)) in changes.into_iter().enumerate() {
        let mut chat = agreed(mode);
        let send = |chat: &Chat| Check::new(chat, Purpose::Send("reef".into()));
        let check = send(&chat);
        let elsewhere = Check::new(&chat, Purpose::Worktree("reef".into()));
        let list = Check::new(&chat, Purpose::Choose(List::Models));
        change(&mut chat.agent);
        for check in [&check, &elsewhere] {
            assert_eq!(
                check.left(&chat),
                Some("What this chat may do changed"),
                "{n}"
            );
        }
        // Sending again is another send, and a list only shows models.
        assert!(!check.repeats(&send(&chat)), "{n}");
        assert_eq!(list.left(&chat), None);
    }

    let mut chat = agreed(Review);
    let check = Check::new(&chat, Purpose::Send("reef".into()));
    let elsewhere = Check::new(&chat, Purpose::Worktree("reef".into()));
    chat.agent.choice.model = Some("local:reef".into());
    for check in [check, elsewhere] {
        assert_eq!(check.left(&chat), Some("The model choice changed"));
    }
}

#[test]
fn a_send_that_is_refused_ends_the_one_that_still_waits() {
    let chat = crate::project::Chat::default();
    for (purpose, ends) in [
        (Purpose::Send("reef".into()), true),
        (Purpose::Worktree("reef".into()), true),
        (Purpose::Choose(List::Models), false),
    ] {
        let mut checking = Some(Arc::new(Check::new(&chat, purpose)));
        assert_eq!(end_send(&mut checking), ends);
        assert_eq!(checking.is_none(), ends);
        assert!(!end_send(&mut checking));
    }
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
        search(&mut picker, query);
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
