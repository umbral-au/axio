//! The list of settings.
use super::*;
use crate::Command;
use picker::{Entry, List, Rows};
use std::borrow::Cow;

struct Settings;

impl List for Settings {
    fn title(&self, _: &Axio) -> Cow<'static, str> {
        "Settings".into()
    }

    fn field(&self) -> (i32, &'static str) {
        (15, "Search settings")
    }

    fn nothing(&self, _: &Rows, _: &Axio) -> &'static str {
        "Try a shorter search or clear the field."
    }
}

impl Axio {
    pub fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(back) = self.leave_list(window, cx) else {
            return;
        };
        let mut rows = Rows::default();
        rows.entries = self.setting_rows();
        self.show_rows(Settings, rows, "", back, window, cx);
    }

    /// Commands offers these too.
    pub fn setting_rows(&self) -> Vec<Entry> {
        let mut rows = Vec::new();
        let mut add = |label: &str, hint: &str, cmd| rows.push(Entry::new(label.into(), hint, cmd));
        add("Keyboard shortcuts…", "", Command::Shortcuts);
        add(
            if cfg!(feature = "voice-local") {
                "Save window, editor and voice preferences"
            } else {
                "Save window, editor and dictation preferences"
            },
            "New windows",
            Command::Settings(settings::Command::SavePreferences),
        );
        add(
            "Clear saved preferences",
            "New windows",
            Command::Settings(settings::Command::ClearPreferences),
        );
        add(
            "Open where I left off…",
            if self.place.is_some() {
                "On"
            } else if self.place_unavailable {
                "Unavailable"
            } else {
                "Off"
            },
            Command::Settings(settings::Command::KeepPlace),
        );
        add(
            "Signal background reviews and replies",
            if self.quiet { "Off" } else { "On" },
            Command::Activity(activity::Command::ToggleAttention),
        );
        for kind in notify::KINDS {
            add(
                kind.row(),
                self.tell_me.hint(kind),
                Command::Activity(activity::Command::Notify(kind)),
            );
        }
        #[cfg(unix)]
        add(
            "Load shell startup files in the terminal",
            if self.bare_shell { "Off" } else { "On" },
            Command::Terminal(terminal::Command::ToggleStartup),
        );
        add(
            "Wrap editor lines",
            if self.unwrapped { "Off" } else { "On" },
            Command::Files(files::Command::ToggleWrap),
        );
        if self.index != 0 {
            let p = self.project();
            let state = if p.panes.is_some() {
                "Drafts + layout"
            } else if p.drafts.is_some() {
                "Drafts only"
            } else if p.recoverable {
                "Copies found"
            } else {
                "Off"
            };
            add(
                "Project recovery…",
                state,
                Command::Prompt(prompt::Command::DraftRecovery),
            );
            add(
                if self.recent.iter().any(|e| e.path == p.root) {
                    "Update recent project…"
                } else {
                    "Remember this project…"
                },
                "7 days",
                Command::Chats(chats::Command::RememberProject(self.index)),
            );
            let kept = match p.organized_keys().len() {
                _ if p.organization_unavailable => "Unavailable".into(),
                0 => "None saved".into(),
                1 => "1 chat".into(),
                n => format!("{n} chats"),
            };
            add(
                "Names and pins…",
                &kept,
                Command::Chats(chats::Command::ChatOrganization),
            );
            add(
                "Follow-up recovery…",
                &p.queue_summary(),
                Command::Prompt(prompt::Command::FollowUpRecovery),
            );
            if !p.chat().agent.running() {
                let access = p.chat().agent.access;
                add(
                    "What this chat may do…",
                    access.map_or("Asks when you send", agent::Mode::label),
                    Command::Turns(turns::Command::Access),
                );
                if p.chat().agent.offers_web_search() {
                    let on = p.chat().agent.web_search();
                    add(
                        "Search the web in this chat…",
                        if on { "On" } else { "Off" },
                        Command::Turns(turns::Command::WebSearch),
                    );
                }
            }
            if !work::scripted() && !p.chat().agent.running() {
                model_settings(&p.chat().agent.choice, &mut add);
            }
        }
        #[cfg(feature = "voice-local")]
        if cfg!(feature = "voice-integrated") {
            add(
                "Local voice controls",
                if self.voice_controls { "On" } else { "Off" },
                Command::Voice(voice::Command::Toggle),
            );
        }
        self.add_dictation_key(&mut add);
        add(
            "Dictation style",
            if self.writing.style == writing::Style::Symbols {
                "Commands and code"
            } else {
                "Sentences"
            },
            Command::Voice(voice::Command::ToggleStyle),
        );
        add(
            "Dictation spelling",
            writing::spelling_name(self.writing.spelling),
            Command::Voice(voice::Command::NextSpelling),
        );
        add(
            "Dictation words…",
            &self.words_hint(),
            Command::Voice(voice::Command::Words),
        );
        add(
            "Speech model…",
            &self.model_hint(),
            Command::Voice(voice::Command::Model),
        );
        add(
            "ChatGPT sign-in…",
            if self.signing_in.is_some() {
                "Waiting for your browser"
            } else {
                ""
            },
            Command::Settings(settings::Command::SignIn),
        );
        for provider in crate::api_key::PROVIDERS {
            add(
                &format!("{} key…", provider.name),
                "",
                Command::Settings(settings::Command::ApiKey(provider)),
            );
        }
        #[cfg(feature = "voice-local")]
        add(
            "Voice setup…",
            if speech::microphone() {
                "Mic"
            } else {
                "Sample"
            },
            Command::Voice(voice::Command::Setup),
        );
        #[cfg(feature = "voice-local")]
        add(
            "Spoken replies",
            if self.replies.muted { "Muted" } else { "On" },
            Command::Voice(voice::Command::ToggleReplies),
        );
        #[cfg(feature = "voice-local")]
        {
            add(
                "Spoken reply length",
                if self.replies.short {
                    "Short"
                } else {
                    "Standard"
                },
                Command::Voice(voice::Command::ToggleShortReplies),
            );
            if speech::interruption_available() {
                add(
                    "Speak to interrupt replies",
                    if self.voice.wait_for_playback {
                        "Off"
                    } else {
                        "On"
                    },
                    Command::Voice(voice::Command::ToggleInterruption),
                );
            }
        }
        add(
            if self.layout.sidebar {
                "Hide sidebar"
            } else {
                "Show sidebar"
            },
            keys::hint("⌘B", "Ctrl+B"),
            Command::Sidebar,
        );
        add("Widen sidebar", "", Command::Wider);
        add("Narrow sidebar", "", Command::Narrower);
        if self.work().panel {
            add(
                "Increase terminal height",
                "",
                Command::Terminal(terminal::Command::Taller),
            );
            add(
                "Decrease terminal height",
                "",
                Command::Terminal(terminal::Command::Shorter),
            );
        }
        let mut zoom = |name: &str, shortcut, command| {
            add(
                &format!("{name} · {}%", self.text_size.percent()),
                shortcut,
                command,
            )
        };
        if self.text_size.percent() < 150 {
            zoom(
                "Larger text",
                keys::hint("⌘+", "Ctrl++"),
                Command::LargerText,
            );
        }
        if self.text_size.percent() > 85 {
            zoom(
                "Smaller text",
                keys::hint("⌘−", "Ctrl+−"),
                Command::SmallerText,
            );
        }
        add(
            "Actual size (100%)",
            keys::hint("⌘0", "Ctrl+0"),
            Command::DefaultText,
        );
        add("Reset window layout", "", Command::ResetLayout);
        for entry in &self.recent {
            let path = entry.path.display();
            add(
                &format!("Resume {path}"),
                if entry.chat.is_some() {
                    "With chat"
                } else {
                    "Project"
                },
                Command::Chats(chats::Command::Resume(entry.clone())),
            );
            add(
                &format!("Forget {path}"),
                "Recent projects",
                Command::Chats(chats::Command::ForgetRecent(entry.clone())),
            );
        }
        rows
    }

    pub fn refresh_settings(&mut self) {
        if !self.settings_open() {
            return;
        }
        let entries = self.setting_rows();
        let typed = self.field.text();
        let Some(picker) = &mut self.picker else {
            return;
        };
        // A row of Files that had the keyboard isn't kept past a change.
        picker.row = None;
        let old = std::mem::take(&mut picker.rows);
        picker.entries = entries;
        picker.search(&typed);
        if let Some(entry) = old.matches.get(old.selected)
            && let Some(row) = picker
                .matches
                .iter()
                .position(|i| picker.entries[*i].label == old.entries[*entry].label)
        {
            picker.selected = row;
            picker.scroll.scroll_to_item(row);
        }
    }

    pub fn settings_open(&self) -> bool {
        let picker = self.picker.as_ref();
        picker.is_some_and(|p| p.shown::<Settings>().is_some())
    }
}

fn model_settings(choice: &choice::Choice, add: &mut impl FnMut(&str, &str, Command)) {
    let agent = choice.agent.as_ref().filter(|_| agents::offered());
    let model = agent
        .map(|a| a.name.as_str())
        .or(choice.model.as_deref())
        .unwrap_or("Default");
    add(
        &format!("Chat model: {model}…"),
        "",
        Command::Models(crate::models::Command::Open),
    );
    if agent.is_some() {
        return;
    }
    add(
        "Chat reasoning…",
        choice.reasoning.unwrap_or("Default"),
        Command::Models(crate::models::Command::Choose(choice::Pick::Levels)),
    );
}

#[test]
fn settings_name_the_selected_agent_without_offering_axios_reasoning() {
    agents::tests::OFFERED.set(true);
    let rows = |choice: &choice::Choice| {
        let mut labels = Vec::new();
        model_settings(choice, &mut |label, _, _| labels.push(label.to_owned()));
        labels
    };
    let mut choice = choice::Choice {
        model: Some("openai:reef".into()),
        ..Default::default()
    };
    assert_eq!(
        rows(&choice),
        ["Chat model: openai:reef…", "Chat reasoning…"]
    );
    choice.agent = Some(agents::Other {
        id: "claude".into(),
        name: "Claude Code".into(),
    });
    assert_eq!(rows(&choice), ["Chat model: Claude Code…"]);
}
