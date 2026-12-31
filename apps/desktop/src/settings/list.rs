//! One source for the sections on the page and the links in Commands.
use super::*;
use crate::Command;

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

type Fill = fn(&Axio, &mut Section);
pub(super) const SECTIONS: &[(&str, Fill)] = &[
    ("Chat", Axio::chat_settings),
    ("Look", Axio::look_settings),
    ("Notifications", Axio::notification_settings),
    ("Voice", Axio::voice_settings),
    ("Projects", Axio::project_settings),
    ("Terminal", Axio::terminal_settings),
    ("Sign-in and keys", |app, section| {
        section.accounts(app.signing_in.as_ref())
    }),
    ("General", Axio::general_settings),
];

/// What a press on a row does, which its look says before.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Form {
    /// Goes on or off.
    Switch,
    /// Goes to the next value, or does something at once.
    Value,
    /// Opens a list, a question or a page, or leads to a project.
    Door,
}

fn voice_form(command: &voice::Command) -> Form {
    use voice::Command as Voice;
    match command {
        #[cfg(feature = "voice-local")]
        Voice::Toggle | Voice::ToggleReplies | Voice::ToggleInterruption => Form::Switch,
        #[cfg(feature = "voice-local")]
        Voice::ToggleShortReplies => Form::Value,
        Voice::ToggleKey | Voice::ToggleStyle | Voice::NextSpelling => Form::Value,
        _ => Form::Door,
    }
}

impl Form {
    /// What the command does as a rule. Only a row for notifications can differ.
    fn of(command: &Command) -> Self {
        use {activity::Command as Tell, terminal::Command as Shell};
        match command {
            Command::Sidebar
            | Command::Files(files::Command::ToggleWrap)
            | Command::Activity(Tell::ToggleAttention | Tell::Notify(_)) => Self::Switch,
            #[cfg(unix)]
            Command::Terminal(Shell::ToggleStartup) => Self::Switch,
            Command::Voice(command) => voice_form(command),
            Command::LargerText
            | Command::SmallerText
            | Command::DefaultText
            | Command::Wider
            | Command::Narrower
            | Command::ResetLayout
            | Command::Terminal(Shell::Taller | Shell::Shorter | Shell::Reset)
            | Command::Settings(settings::Command::ReturnKey)
            | Command::Chats(chats::Command::ForgetRecent(_)) => Self::Value,
            _ => Self::Door,
        }
    }

    pub fn role(self) -> gpui::Role {
        match self {
            Self::Switch => gpui::Role::Switch,
            Self::Value | Self::Door => gpui::Role::Button,
        }
    }
}

/// Which way a button changes a value that has several.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Step {
    Less,
    More,
    /// To what it was at first.
    Back,
}

#[derive(Clone)]
pub(crate) struct Row {
    pub label: String,
    pub value: String,
    pub note: &'static str,
    pub command: Command,
    pub enabled: bool,
    /// How a switch stands. Other rows have none.
    pub on: Option<bool>,
    pub(super) form: Form,
}

impl Row {
    pub fn form(&self) -> Form {
        self.form
    }

    /// Whether the page shows it. What leads back to a value is gone while the
    /// value is there.
    pub(super) fn shown(&self) -> bool {
        self.enabled || !matches!(self.step(), Some((_, Step::Back)))
    }

    /// What the page calls it. In Commands a row says what it does now.
    pub fn title(&self) -> &str {
        match self.command {
            Command::Sidebar => "Sidebar",
            _ => &self.label,
        }
    }

    /// The one row that the page has for this value, and what this does to it.
    pub(super) fn step(&self) -> Option<(&'static str, Step)> {
        use terminal::Command as Shell;
        const TEXT: &str = "Text size";
        const SIDEBAR: &str = "Sidebar width";
        const TERMINAL: &str = "Terminal height";
        Some(match self.command {
            Command::SmallerText => (TEXT, Step::Less),
            Command::LargerText => (TEXT, Step::More),
            Command::DefaultText => (TEXT, Step::Back),
            Command::Narrower => (SIDEBAR, Step::Less),
            Command::Wider => (SIDEBAR, Step::More),
            Command::Terminal(Shell::Shorter) => (TERMINAL, Step::Less),
            Command::Terminal(Shell::Taller) => (TERMINAL, Step::More),
            Command::Terminal(Shell::Reset) => (TERMINAL, Step::Back),
            _ => return None,
        })
    }

    /// Its value, unless a switch shows as much.
    pub fn words(&self) -> Option<&str> {
        let shown = self.on.is_some_and(|it| on(it) == self.value);
        (!shown).then_some(&*self.value)
    }

    // A row can change its name without moving the keyboard.
    pub fn id(&self) -> String {
        let name = match self.command {
            Command::Sidebar => "Toggle sidebar",
            Command::Chats(chats::Command::RememberProject(_)) => "Remember this project",
            _ => &self.label,
        };
        format!("setting-{name}")
    }

    /// Each name of a row whose choice changes it. A search that found the row
    /// still finds it then.
    fn names(&self) -> &'static str {
        match self.command {
            Command::Sidebar => "Hide sidebar Show sidebar",
            Command::Prompt(prompt::Command::DraftRecovery) => "Project recovery",
            Command::LargerText | Command::SmallerText | Command::DefaultText => "zoom",
            Command::Chats(chats::Command::RememberProject(_)) => {
                "Remember this project Update recent project"
            }
            _ => "",
        }
    }

    pub fn spoken(&self) -> String {
        format!("{}. {} {}", self.title(), self.note, self.value)
    }
}

pub(crate) struct Section {
    pub title: &'static str,
    pub scope: Option<String>,
    pub message: Option<&'static str>,
    pub rows: Vec<Row>,
}

fn on(value: bool) -> &'static str {
    if value { "On" } else { "Off" }
}

impl Section {
    fn new(title: &'static str) -> Self {
        Self {
            title,
            scope: None,
            message: None,
            rows: Vec::new(),
        }
    }

    pub(crate) fn add(&mut self, label: &str, note: &'static str, value: &str, command: Command) {
        self.rows.push(Row {
            label: label.into(),
            note,
            value: value.into(),
            form: Form::of(&command),
            command,
            enabled: true,
            on: None,
        });
    }

    /// Its value is On or Off, unless there is more to say.
    fn switch(
        &mut self,
        label: &str,
        note: &'static str,
        is_on: bool,
        more: Option<&str>,
        command: Command,
    ) {
        self.add(label, note, more.unwrap_or(on(is_on)), command);
        self.rows.last_mut().unwrap().on = Some(is_on);
    }

    /// The row looks like what a press on it does now.
    pub fn tells(&mut self, kind: notify::Kind, (stands, words): (notify::Stands, &str)) {
        use notify::{Kind, Stands};
        let note = match kind {
            Kind::Needs => "Get a system notification when a question needs an answer.",
            Kind::Failed => "Get a system notification when a turn fails.",
            Kind::Done => "Get a system notification when a turn finishes.",
        };
        let command = Command::Activity(activity::Command::Notify(kind));
        let is_on = stands == Stands::Switch(true);
        self.switch(kind.row(), note, is_on, Some(words), command);
        let row = self.rows.last_mut().unwrap();
        match stands {
            Stands::Switch(_) => {}
            Stands::Open => (row.form, row.on) = (Form::Value, None),
            Stands::Elsewhere => (row.form, row.on) = (Form::Door, None),
            Stands::Never => (row.enabled, row.note) = (false, notify::Heard::Unavailable.says()),
        }
    }

    pub fn results(&self, selected: &str, query: &str) -> Vec<&Row> {
        let query = query.trim().to_lowercase();
        if query.is_empty() {
            return if selected == self.title {
                self.rows.iter().collect()
            } else {
                Vec::new()
            };
        }
        self.rows
            .iter()
            .filter(|r| {
                let value = r.step().map_or("", |(value, _)| value);
                let words = [self.title, &r.label, r.note, r.names(), value].join(" ");
                let words = words.to_lowercase();
                query.split_whitespace().all(|word| words.contains(word))
            })
            .collect()
    }

    fn chat(&mut self, agent: &agent::Agent, scripted: bool) {
        if agent.running() {
            self.message = Some("You can change these settings when this turn ends.");
            return;
        }
        if !scripted {
            let other = agent.choice.agent.as_ref().filter(|_| agents::offered());
            let model = other
                .map(|a| a.name.as_str())
                .or(agent.choice.model.as_deref())
                .unwrap_or("Default");
            self.add(
                "Chat model…",
                "Choose the model for this chat and new chats here.",
                model,
                Command::Models(models::Command::Open),
            );
            if other.is_none() {
                self.add(
                    "Chat reasoning…",
                    "Choose how much the model reasons on the next turn.",
                    agent.choice.reasoning.unwrap_or("Default"),
                    Command::Models(models::Command::Choose(choice::Pick::Levels)),
                );
            }
        }
        self.add(
            "What this chat may do…",
            "Choose when Axio asks before running commands or changing files.",
            agent
                .access
                .map_or("Asks when you send", agent::Mode::label),
            Command::Turns(turns::Command::Access),
        );
        if agent.offers_web_search() {
            self.add(
                "Search the web in this chat…",
                "Choose whether the model may look up information online.",
                on(agent.web_search()),
                Command::Turns(turns::Command::WebSearch),
            );
        }
    }

    fn text_size(&mut self, percent: u8) {
        let size = format!("{}%", percent);
        for (label, note, command, enabled) in [
            (
                "Larger text",
                "Increase text size throughout this window.",
                Command::LargerText,
                percent < 150,
            ),
            (
                "Smaller text",
                "Decrease text size throughout this window.",
                Command::SmallerText,
                percent > 85,
            ),
        ] {
            self.rows.push(Row {
                label: label.into(),
                note: if enabled {
                    note
                } else {
                    "Text size is already at this limit."
                },
                value: size.clone(),
                form: Form::Value,
                command,
                enabled,
                on: None,
            });
        }
        self.add(
            "Actual size (100%)",
            "Return text to its original size.",
            &size,
            Command::DefaultText,
        );
        self.rows.last_mut().unwrap().enabled = percent != 100;
    }

    fn reset(&mut self) {
        self.add(
            "Reset settings…",
            "Go back to the defaults. Chats, keys and drafts stay.",
            "Asks first",
            Command::Settings(settings::Command::Reset),
        );
    }

    fn accounts(&mut self, attempt: Option<&sign_in::Attempt>) {
        // The dialogs alone ask the bundled tool about credentials.
        let state = match attempt {
            Some(a) if a.waiting() => "Waiting for your browser",
            Some(_) => "Cancelling",
            None => "Check…",
        };
        self.add(
            "ChatGPT sign-in…",
            "Check your sign-in or choose which account to use.",
            state,
            Command::Settings(settings::Command::SignIn),
        );
        for provider in api_key::PROVIDERS {
            self.add(
                &format!("{} key…", provider.name),
                "Check, save or remove this provider’s API key.",
                "Check…",
                Command::Settings(settings::Command::ApiKey(provider)),
            );
        }
    }
}

/// Where the keyboard goes from the search. A hit that has nothing to do now has
/// no button, and none of the buttons beside it was searched for.
pub(super) fn first_hit<'a>(
    sections: &'a [Section],
    selected: &str,
    query: &str,
) -> Option<&'a Row> {
    let hits = sections.iter().flat_map(|it| it.results(selected, query));
    hits.into_iter().find(|row| row.shown())
}

impl Axio {
    pub(crate) fn setting_sections(&self) -> Vec<Section> {
        SECTIONS
            .iter()
            .filter_map(|&(title, fill)| {
                let mut section = Section::new(title);
                fill(self, &mut section);
                (!section.rows.is_empty() || section.message.is_some()).then_some(section)
            })
            .collect()
    }

    /// The first one with something to choose. Chat is empty without a project.
    pub(super) fn first_section(&self) -> &'static str {
        let filled = |&&(title, fill): &&(&'static str, Fill)| {
            let mut section = Section::new(title);
            fill(self, &mut section);
            !section.rows.is_empty()
        };
        SECTIONS.iter().find(filled).unwrap_or(&SECTIONS[0]).0
    }

    fn chat_settings(&self, section: &mut Section) {
        if self.index == 0 {
            section.message = Some("Open a project chat to choose its model and permissions.");
            return;
        }
        let chat = self.project().chat();
        section.scope = Some(chats::asked::line(chat));
        section.chat(&chat.agent, work::scripted());
    }

    fn look_settings(&self, section: &mut Section) {
        let panes = self.current_panes();
        // First, so that nothing above it grows and moves its buttons away.
        section.text_size(panes.text_size.percent());
        section.switch(
            "Wrap editor lines",
            "Fit long lines to the width of the editor.",
            !self.unwrapped,
            None,
            Command::Files(files::Command::ToggleWrap),
        );
        section.switch(
            if panes.visible {
                "Hide sidebar"
            } else {
                "Show sidebar"
            },
            "Show or hide the list of projects and chats.",
            panes.visible,
            None,
            Command::Sidebar,
        );
        let width = format!("{} px", panes.sidebar);
        section.add(
            "Widen sidebar",
            "Give the project list more room.",
            &width,
            Command::Wider,
        );
        section.add(
            "Narrow sidebar",
            "Give the chat more room.",
            &width,
            Command::Narrower,
        );
        let changed = panes != drafts::Panes::default() || self.work().expanded;
        section.add(
            "Reset window layout",
            "Restore the original pane sizes, sidebar and text size.",
            if changed { "Custom" } else { "Default" },
            Command::ResetLayout,
        );
    }

    fn notification_settings(&self, section: &mut Section) {
        section.switch(
            "Signal background reviews and replies",
            "Draw attention to chats that need you or have unread replies.",
            !self.quiet,
            None,
            Command::Activity(activity::Command::ToggleAttention),
        );
        for kind in notify::KINDS {
            section.tells(kind, self.tell_me.row(kind));
        }
    }

    fn voice_settings(&self, section: &mut Section) {
        #[cfg(feature = "voice-local")]
        if cfg!(feature = "voice-integrated") {
            section.switch(
                "Local voice controls",
                "Show controls for a local conversation in the prompt.",
                self.voice_controls,
                None,
                Command::Voice(voice::Command::Toggle),
            );
        }
        let outside = self.outside();
        self.add_dictation_key(outside.space_taken, &mut |label, value, command| {
            section.add(
                label,
                "Choose the key to hold while you dictate.",
                value,
                command,
            );
        });
        section.add(
            "Dictation style",
            "Choose how Axio writes the words you dictate.",
            if self.writing.style == writing::Style::Symbols {
                "Commands and code"
            } else {
                "Sentences"
            },
            Command::Voice(voice::Command::ToggleStyle),
        );
        section.add(
            "Dictation spelling",
            "Cycle through Australian, British and American spelling.",
            writing::spelling_name(self.writing.spelling),
            Command::Voice(voice::Command::NextSpelling),
        );
        section.add(
            "Dictation words…",
            "Choose how to write particular names and phrases.",
            &self.words_hint(),
            Command::Voice(voice::Command::Words),
        );
        section.add(
            "Speech model…",
            "Check or download the model for dictation on this device.",
            &dictate::model_hint(outside.model),
            Command::Voice(voice::Command::Model),
        );
        #[cfg(feature = "voice-local")]
        {
            section.add(
                "Voice setup…",
                "Check what is available for local conversations.",
                if speech::microphone() {
                    "Mic"
                } else {
                    "Sample"
                },
                Command::Voice(voice::Command::Setup),
            );
            section.switch(
                "Spoken replies",
                "Read replies aloud in local conversations.",
                !self.replies.muted,
                None,
                Command::Voice(voice::Command::ToggleReplies),
            );
            section.add(
                "Spoken reply length",
                "Choose how much of each reply to read aloud.",
                if self.replies.short {
                    "Short"
                } else {
                    "Standard"
                },
                Command::Voice(voice::Command::ToggleShortReplies),
            );
            if outside.can_interrupt {
                section.switch(
                    "Speak to interrupt replies",
                    "Start speaking to interrupt a reply that is playing.",
                    !self.voice.wait_for_playback,
                    None,
                    Command::Voice(voice::Command::ToggleInterruption),
                );
            }
        }
    }

    fn project_settings(&self, section: &mut Section) {
        if self.index == 0 {
            section.message = Some("Open a project to change its recovery and worktree settings.");
        } else {
            let p = self.project();
            section.scope = Some(format!(
                "In this project: {}",
                ui::project_label(&self.projects, self.index)
            ));
            let state = if p.panes.is_some() {
                "Drafts + layout"
            } else if p.drafts.is_some() {
                "Drafts only"
            } else if p.recoverable {
                "Copies found"
            } else {
                "Off"
            };
            section.add(
                "Draft recovery…",
                "Choose whether to keep draft copies and the window layout.",
                state,
                Command::Prompt(prompt::Command::DraftRecovery),
            );
            let remembered = self.recent.iter().any(|e| e.path == p.root);
            section.add(
                if remembered {
                    "Update recent project…"
                } else {
                    "Remember this project…"
                },
                "Keep a shortcut to this project for seven days.",
                if remembered { "Remembered" } else { "Off" },
                Command::Chats(chats::Command::RememberProject(self.index)),
            );
            let kept = match p.organized_chats() {
                _ if p.organization_unavailable => "Unavailable".into(),
                0 => "None saved".into(),
                1 => "1 chat".into(),
                n => format!("{n} chats"),
            };
            section.add(
                "Delete names and pins…",
                "Forget the names, pins and archive choices of this project’s chats.",
                &kept,
                Command::Chats(chats::Command::ChatOrganization),
            );
            section.add(
                "Follow-up recovery…",
                "Choose whether to keep copies of queued follow-ups.",
                &p.queue_summary(),
                Command::Prompt(prompt::Command::FollowUpRecovery),
            );
            section.add(
                "Set up new worktrees…",
                if cfg!(unix) {
                    "Choose files to copy and a command to run in new worktrees."
                } else {
                    "Choose files to copy into new worktrees."
                },
                self.settings_page().map_or("Not checked", |s| &s.setup),
                Command::Worktrees(worktrees::Command::SetUp),
            );
        }
        for entry in &self.recent {
            let path = entry.path.display();
            section.add(
                &format!("Resume {path}"),
                "Reopen this remembered project.",
                if entry.chat.is_some() {
                    "With chat"
                } else {
                    "Project"
                },
                Command::Chats(chats::Command::Resume(entry.clone())),
            );
            section.add(
                &format!("Forget {path}"),
                "Remove this shortcut from recent projects.",
                "Remembered",
                Command::Chats(chats::Command::ForgetRecent(entry.clone())),
            );
        }
    }

    fn terminal_settings(&self, section: &mut Section) {
        #[cfg(unix)]
        section.switch(
            "Load shell startup files in the terminal",
            "Let new terminals use your shell’s startup files.",
            !self.bare_shell,
            None,
            Command::Terminal(terminal::Command::ToggleStartup),
        );
        if self.work().panel {
            let height = self
                .current_panes()
                .terminal
                .map_or_else(|| "Automatic".into(), |n| format!("{n} px"));
            section.add(
                "Increase terminal height",
                "Give the terminal more vertical space.",
                &height,
                Command::Terminal(terminal::Command::Taller),
            );
            section.add(
                "Decrease terminal height",
                "Give the chat more vertical space.",
                &height,
                Command::Terminal(terminal::Command::Shorter),
            );
            if self.layout.terminal_height.is_some() {
                section.add(
                    "Automatic terminal height",
                    "Let the size of the window decide.",
                    &height,
                    Command::Terminal(terminal::Command::Reset),
                );
            }
        }
    }

    fn general_settings(&self, section: &mut Section) {
        section.add(
            "Keyboard shortcuts…",
            "Look up the keys for each command.",
            "View",
            Command::Shortcuts,
        );
        self.add_return_key(&mut |label, value, command| {
            section.add(
                label,
                "Choose whether it sends your message or makes a new line.",
                value,
                command,
            );
        });
        section.reset();
        section.add(
            "Open where I left off…",
            "Choose whether to reopen your projects and chats on launch.",
            if self.place.is_some() {
                "On"
            } else if self.place_unavailable {
                "Unavailable"
            } else {
                "Off"
            },
            Command::Settings(settings::Command::KeepPlace),
        );
    }
}
