//! Built-in provider identifiers and the names used for their API keys.

pub const CHATGPT: &str = "chatgpt";
pub const OPENAI: &str = "openai";
pub const OPENAI_NAME: &str = "OpenAI";
pub const OPENAI_KEY: &str = "OPENAI_API_KEY";
pub const ANTHROPIC: &str = "anthropic";
pub const ANTHROPIC_NAME: &str = "Anthropic";
pub const ANTHROPIC_KEY: &str = "ANTHROPIC_API_KEY";
pub const GO: &str = "opencode-go";
pub const GO_NAME: &str = "OpenCode Go";
pub const GO_KEY: &str = "OPENCODE_GO_API_KEY";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Provider {
    pub id: &'static str,
    pub name: &'static str,
    pub variable: &'static str,
}

/// The providers whose key the command line tool can save.
pub const PROVIDERS: [Provider; 3] = [
    Provider {
        id: OPENAI,
        name: OPENAI_NAME,
        variable: OPENAI_KEY,
    },
    Provider {
        id: ANTHROPIC,
        name: ANTHROPIC_NAME,
        variable: ANTHROPIC_KEY,
    },
    Provider {
        id: GO,
        name: GO_NAME,
        variable: GO_KEY,
    },
];

pub const KEY_PROVIDERS: [&str; PROVIDERS.len()] = [OPENAI, ANTHROPIC, GO];
/// Longer than any provider's key, short enough to refuse a stray file.
pub const KEY_LIMIT: usize = 4096;

/// Key variables withheld from commands and from local servers.
pub const CLOUD_KEYS: [&str; PROVIDERS.len()] = [OPENAI_KEY, ANTHROPIC_KEY, GO_KEY];
