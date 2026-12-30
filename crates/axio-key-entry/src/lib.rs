//! Rules for a key that is typed or pasted without being shown: what each key
//! press does to it, what counts as a key, and how long to wait. `axio auth set`
//! and the provider picker of a session both follow them.
//!
//! Nothing in here reads a key press, draws, saves a key or puts one in a
//! message.

use std::time::Duration;

use axio_protocol::provider::{KEY_LIMIT as MAX_KEY, PROVIDERS, Provider};
use axio_term::{Event, KeyCode, Modifiers};

/// How long the terminal prompt waits for the key.
const TIMEOUT: Duration = Duration::from_secs(300);

pub type Failure = (u8, &'static str);

pub const UNKNOWN: &str = "Unknown provider. Choose openai, anthropic or opencode-go.";

pub const NO_DATA: &str =
    "Could not find the data folder. Set HOME, or AXIO_DIR to an absolute path.";

pub const NOT_SAVED: &str = "Could not save the key.";

pub const TIMED_OUT: &str = "No key was entered in time. Nothing was saved.";

/// The built-in provider named `id`. Custom endpoints have no saved key.
pub fn find(id: &str) -> Option<&'static Provider> {
    PROVIDERS.iter().find(|provider| provider.id == id)
}

pub fn too_long() -> Failure {
    (2, "The key exceeds 4096 bytes.")
}

/// The key in `bytes`, without surrounding whitespace, if it is one line
/// of visible ASCII text.
pub fn checked(bytes: Vec<u8>) -> Result<String, Failure> {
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
pub fn timeout() -> Duration {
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
pub enum Edited {
    Pending,
    Cancelled,
    /// Enter was pressed or the key grew too long. The key is taken.
    Entered(Result<String, Failure>),
}

/// Applies a key press or paste to `key`. Enter checks the key; Esc,
/// Ctrl+C and Ctrl+D on an empty key cancel; Ctrl+U clears it.
pub fn edit(key: &mut String, event: Event) -> Edited {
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

#[cfg(test)]
mod tests;
