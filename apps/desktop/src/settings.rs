//! Preferences, keys of providers and the ChatGPT sign-in.
use super::*;

#[derive(Clone)]
pub enum Command {
    SavePreferences,
    ClearPreferences,
    KeepPlace,
    Open,
    ApiKey(api_key::Provider),
    MissingKey,
    SignIn,
    StopSignIn,
}
