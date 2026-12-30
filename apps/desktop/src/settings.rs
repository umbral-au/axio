//! Preferences, keys of providers and the ChatGPT sign-in.
use super::*;
pub mod api_key;
mod list;
pub mod sign_in;

use rules::{OnList, OnPage, Rules};

#[derive(Clone)]
pub enum Command {
    SavePreferences,
    ClearPreferences,
    KeepPlace,
    ReturnKey,
    Open,
    ApiKey(api_key::Provider),
    MissingKey,
    SignIn,
    StopSignIn,
}

impl areas::Act for Command {
    fn rules(&self, open: &rules::Open) -> Rules {
        Rules {
            list: match self {
                Command::Open => OnList::Stays,
                Command::ReturnKey if open.settings => OnList::Refreshes,
                _ => OnList::Closes,
            },
            page: match self {
                Command::Open | Command::SavePreferences | Command::ClearPreferences => {
                    OnPage::Stays
                }
                Command::ReturnKey if open.settings => OnPage::Stays,
                _ => OnPage::Closes,
            },
            ..Rules::default()
        }
    }

    fn icon(&self) -> ui::Icon {
        match self {
            Command::Open => ui::Icon::Settings,
            _ => ui::Icon::Search,
        }
    }
}

pub struct Here;

impl areas::Area for Here {}

impl Axio {
    pub fn run_settings(&mut self, cmd: Command, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            Command::Open => self.open_settings(window, cx),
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
