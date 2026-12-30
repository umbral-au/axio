//! Credential redaction for text Axio writes out of a session, such as an
//! export. Known credentials are removed by value, and a matcher removes
//! private-key blocks and common key and token shapes.

use axio_protocol::token::{private_keys, secret};

#[cfg(test)]
mod tests;

const MARK: &str = "[redacted]";
/// Shorter values are too likely to occur by chance to remove by value.
const SHORTEST_KNOWN: usize = 8;

pub(crate) struct Redactor {
    /// Longest first, so a value that contains another goes whole.
    known: Vec<String>,
}

impl Redactor {
    pub(crate) fn new(known: impl IntoIterator<Item = String>) -> Redactor {
        let mut known: Vec<String> = known
            .into_iter()
            .filter(|value| value.trim().len() >= SHORTEST_KNOWN)
            .collect();
        known.sort_by_key(|value| std::cmp::Reverse(value.len()));
        known.dedup();
        Redactor { known }
    }

    /// Knows the value of every environment variable whose name marks a
    /// credential, such as `OPENAI_API_KEY` or `GITHUB_TOKEN`.
    pub(crate) fn from_environment(extra: Vec<String>) -> Redactor {
        let credential = |name: &str| {
            let name = name.to_ascii_uppercase();
            ["KEY", "TOKEN", "SECRET", "PASSWORD"]
                .iter()
                .any(|end| name == *end || name.ends_with(&format!("_{end}")))
        };
        Redactor::new(
            std::env::vars_os()
                .filter(|(name, _)| name.to_str().is_some_and(credential))
                .filter_map(|(_, value)| value.into_string().ok())
                .chain(extra),
        )
    }

    pub(crate) fn redact(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for value in &self.known {
            if text.contains(value.as_str()) {
                text = text.replace(value.as_str(), MARK);
            }
        }
        tokens(&private_keys(&text))
    }
}

/// Replaces each word, a run of letters, digits, `-` and `_`, that has
/// the shape of a key or token.
fn tokens(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        if secret(word) {
            out.push_str(MARK);
        } else {
            out.push_str(word);
        }
        word.clear();
    };
    for c in text.chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}
