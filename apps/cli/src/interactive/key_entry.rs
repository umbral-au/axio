//! Key entry inside a session, for the provider picker.
//!
//! The picker passes key presses and pastes to an [`Entry`], which never
//! echoes them. Editing follows `axio auth set`. Nothing is written until
//! Enter saves a valid key, and no message holds the key.
//! [`Entry`] has no `Debug`, so the key cannot be formatted by accident.

use std::time::{Duration, Instant};

use axio_protocol::provider::{KEY_LIMIT as MAX_KEY, PROVIDERS, Provider};
use axio_runtime::credentials;
use axio_runtime::places::Places;
use axio_term::{Event, KeyCode, Modifiers};

use crate::saved::Store;

/// How long the terminal prompt waits for the key.
pub(crate) const TIMEOUT: Duration = Duration::from_secs(300);

pub(crate) type Failure = (u8, &'static str);

pub(crate) const UNKNOWN: &str = "Unknown provider. Choose openai, anthropic or opencode-go.";

pub(crate) const NO_DATA: &str =
    "Could not find the data folder. Set HOME, or AXIO_DIR to an absolute path.";

pub(crate) const NOT_SAVED: &str = "Could not save the key.";

pub(crate) const TIMED_OUT: &str = "No key was entered in time. Nothing was saved.";

/// The built-in provider named `id`. Custom endpoints have no saved key.
pub(crate) fn find(id: &str) -> Option<&'static Provider> {
    PROVIDERS.iter().find(|provider| provider.id == id)
}

pub(crate) fn too_long() -> Failure {
    (2, "The key exceeds 4096 bytes.")
}

/// The key in `bytes`, without surrounding whitespace, if it is one line
/// of visible ASCII text.
pub(crate) fn checked(bytes: Vec<u8>) -> Result<String, Failure> {
    let key = String::from_utf8(bytes).map_err(|_| (2, "Expected a UTF-8 key."))?;
    let key = key.trim();
    if key.len() > MAX_KEY {
        return Err(too_long());
    }
    if key.is_empty() {
        return Err((2, "Expected a key."));
    }
    if key.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err((2, "A key is one line without spaces or control characters."));
    }
    if !key.is_ascii() {
        return Err((2, "Expected a visible ASCII key."));
    }
    Ok(key.to_owned())
}

/// Development builds can shorten the wait, so tests can reach it.
pub(crate) fn timeout() -> Duration {
    #[cfg(debug_assertions)]
    if let Some(millis) = std::env::var("AXIO_DEV_AUTH_TIMEOUT_MS")
        .ok()
        .and_then(|value| value.parse().ok())
    {
        return Duration::from_millis(millis);
    }
    TIMEOUT
}

/// What one event did to a key being entered.
pub(crate) enum Edited {
    Pending,
    Cancelled,
    /// Enter was pressed or the key grew too long. The key is taken.
    Entered(Result<String, Failure>),
}

/// Applies a key press or paste to `key`. Enter checks the key; Esc,
/// Ctrl+C and Ctrl+D on an empty key cancel; Ctrl+U clears it.
pub(crate) fn edit(key: &mut String, event: Event) -> Edited {
    match event {
        // Whitespace around a pasted key is trimmed later, so allow for
        // a line ending before refusing.
        Event::Paste(text) if key.len() + text.len() > MAX_KEY + 2 => {
            key.clear();
            return Edited::Entered(Err(too_long()));
        }
        Event::Paste(text) => key.push_str(&text),
        Event::Key(pressed) => {
            let ctrl = pressed.mods.contains(Modifiers::CTRL);
            match pressed.code {
                KeyCode::Escape => return Edited::Cancelled,
                KeyCode::Char('c') if ctrl => return Edited::Cancelled,
                KeyCode::Char('d') if ctrl && key.is_empty() => return Edited::Cancelled,
                KeyCode::Char('u') if ctrl => key.clear(),
                KeyCode::Enter => {
                    return Edited::Entered(checked(std::mem::take(key).into_bytes()));
                }
                KeyCode::Backspace => {
                    key.pop();
                }
                KeyCode::Char(c) if pressed.mods.without(Modifiers::SHIFT).is_empty() => {
                    key.push(c);
                }
                _ => {}
            }
        }
        Event::Focus(_)
        | Event::Resize(_)
        | Event::Reply(_)
        | Event::WheelUp
        | Event::WheelDown => {}
    }
    if key.len() > MAX_KEY + 2 {
        key.clear();
        return Edited::Entered(Err(too_long()));
    }
    Edited::Pending
}

const DEVELOPMENT: &str =
    "A development endpoint is set for this provider, so it does not use a saved key.";
const FROM_ENVIRONMENT: &str = "This provider's key already comes from its environment variable.";
const EXISTING: &str =
    "This provider already has a saved key. Remove it with axio auth remove first.";
const UNREADABLE: &str = "Could not read the saved keys.";

/// Where an [`Entry`] stands after an event.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Progress {
    Pending,
    Cancelled,
    Saved,
    Failed(&'static str),
}

/// A key being entered for one built-in provider.
pub(crate) struct Entry {
    provider: &'static Provider,
    store: credentials::Store,
    deadline: Instant,
    key: String,
    /// Set once the entry has ended; later input changes nothing.
    ended: Option<Progress>,
}

impl Entry {
    /// An entry for the built-in provider `provider`. It is refused for
    /// another name, which is not repeated, for a provider whose key comes
    /// from a development endpoint or an environment variable, without a
    /// data folder, and when a key is already saved. Nothing is written.
    pub(crate) fn new(provider: &str) -> Result<Entry, &'static str> {
        let provider = find(provider).ok_or(UNKNOWN)?;
        usable(
            provider,
            crate::provider::key_variable(provider.id),
            crate::provider::is_set(provider.variable),
        )?;
        let data = Places::from_env()
            .ok()
            .and_then(|places| places.data)
            .ok_or(NO_DATA)?;
        let store = Store::new(&data);
        Entry::open(
            provider,
            credentials::Store::clone(&store),
            Instant::now() + timeout(),
        )
    }

    fn open(
        provider: &'static Provider,
        store: credentials::Store,
        deadline: Instant,
    ) -> Result<Entry, &'static str> {
        match store.get(provider.id) {
            Ok(None) => Ok(Entry {
                provider,
                store,
                deadline,
                key: String::new(),
                ended: None,
            }),
            Ok(Some(_)) => Err(EXISTING),
            Err(_) => Err(UNREADABLE),
        }
    }

    /// Applies a key press or paste. Enter saves a valid key; Esc and
    /// Ctrl+C cancel. Once the entry ends, the key is dropped and every
    /// later event returns the same outcome without effect.
    pub(crate) fn input(&mut self, event: Event) -> Progress {
        if let Some(ended) = self.ended {
            return ended;
        }
        let progress = if self.expired() {
            Progress::Failed(TIMED_OUT)
        } else {
            match edit(&mut self.key, event) {
                Edited::Pending => return Progress::Pending,
                Edited::Cancelled => Progress::Cancelled,
                Edited::Entered(Err((_, message))) => Progress::Failed(message),
                Edited::Entered(Ok(key)) => match self.store.set(self.provider.id, &key) {
                    Ok(()) => Progress::Saved,
                    Err(_) => Progress::Failed(NOT_SAVED),
                },
            }
        };
        self.key = String::new();
        self.ended = Some(progress);
        progress
    }

    /// Whether the time `axio auth set` allows for typing a key has passed.
    pub(crate) fn expired(&self) -> bool {
        Instant::now() >= self.deadline
    }
}

/// Refuses a provider whose saved key would go unused: one with a
/// development endpoint, whose key `variable` is then the development
/// key, or one whose own variable supplies the key.
fn usable(
    provider: &Provider,
    variable: Option<&str>,
    from_environment: bool,
) -> Result<(), &'static str> {
    if variable != Some(provider.variable) {
        return Err(DEVELOPMENT);
    }
    if from_environment {
        return Err(FROM_ENVIRONMENT);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
