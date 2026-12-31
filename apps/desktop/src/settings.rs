//! Preferences, keys of providers and the ChatGPT sign-in.
use super::*;
pub mod api_key;
mod list;
mod page;
mod view;
pub(crate) use list::Section;
#[cfg(feature = "window-trial")]
pub(crate) use page::SEARCH;
pub(crate) use page::SettingsPage;

actions!(axio, [FocusSettingsResults, EnterSettingsResults]);
pub mod sign_in;

use rules::{OnList, OnPage, Rules};

#[derive(Clone)]
pub enum Command {
    SavePreferences,
    ClearPreferences,
    KeepPlace,
    ReturnKey,
    Open,
    Visit(String),
    Section(&'static str),
    ApiKey(api_key::Provider),
    MissingKey,
    SignIn,
    StopSignIn,
}

impl areas::Act for Command {
    fn rules(&self, open: &rules::Open) -> Rules {
        Rules {
            list: match self {
                Command::Open | Command::Visit(_) => OnList::Stays,
                Command::ReturnKey if open.settings => OnList::Refreshes,
                _ => OnList::Closes,
            },
            page: match self {
                Command::Open
                | Command::Visit(_)
                | Command::Section(_)
                | Command::SavePreferences
                | Command::ClearPreferences => OnPage::Stays,
                Command::ReturnKey if open.settings => OnPage::Stays,
                _ => OnPage::Closes,
            },
            ..Rules::default()
        }
    }

    fn icon(&self) -> ui::Icon {
        match self {
            Command::Open | Command::Visit(_) | Command::Section(_) => ui::Icon::Settings,
            _ => ui::Icon::Search,
        }
    }
}

pub struct Here;

impl areas::Area for Here {
    fn turn(&self, cmd: crate::Command, app: &Axio, _: &Window, _: &App) -> crate::Command {
        if matches!(cmd, crate::Command::Find(find::Command::Show)) && app.settings_open() {
            return crate::Command::Settings(Command::Open);
        }
        cmd
    }

    fn keys(&self) -> Vec<KeyBinding> {
        let search = Some("SettingsSearch");
        vec![
            keys::bind("down", FocusSettingsResults, search),
            keys::bind("enter", EnterSettingsResults, search),
        ]
    }

    fn title(&self, name: &str) -> Option<&'static str> {
        match name {
            "SettingsSearch" => Some("Search settings"),
            "FocusSettingsResults" | "EnterSettingsResults" => Some("Go to matching settings"),
            _ => None,
        }
    }

    fn hear(&self, root: gpui::Div, cx: &mut Context<Axio>) -> gpui::Div {
        root.on_action(cx.listener(|app, _: &FocusSettingsResults, window, cx| {
            app.focus_settings_results(false, window, cx);
        }))
        .on_action(cx.listener(|app, _: &EnterSettingsResults, window, cx| {
            app.once(prompt::send_key::Once::Settings, window, cx);
        }))
    }

    #[cfg(axio_appkit)]
    fn texts<'a>(&self, app: &'a Axio) -> Vec<&'a Editor> {
        app.settings_page()
            .map(|state| &state.search)
            .into_iter()
            .collect()
    }
}

impl Axio {
    pub fn run_settings(&mut self, cmd: Command, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            Command::Open => self.open_settings(window, cx),
            Command::Visit(name) => self.visit_setting(&name, window, cx),
            Command::Section(title) => self.choose_section(title, window, cx),
            Command::SavePreferences | Command::ClearPreferences => {
                self.save_preferences(matches!(cmd, Command::ClearPreferences))
            }
            Command::KeepPlace => self.keep_place(window, cx),
            Command::ReturnKey => self.toggle_return_key(),
            Command::ApiKey(provider) => self.api_key(provider, None, window, cx),
            Command::MissingKey => self.missing_key(window, cx),
            Command::SignIn => self.sign_in(None, window, cx),
            Command::StopSignIn => self.stop_sign_in(),
        }
    }
}
