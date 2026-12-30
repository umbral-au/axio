//! Preferences, keys of providers and the ChatGPT sign-in.
use super::*;
pub mod api_key;
pub mod sign_in;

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
