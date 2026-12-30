//! Messages recognised across process versions. A search explanation
//! continues an earlier sentence, including the leading space.

pub const LOGIN: &str = "Sign in with axio auth login chatgpt before using a chatgpt: model.";
pub const GRANT: &str =
    "ChatGPT plan access was not granted. Check your account and workspace permissions.";
pub const CHANGED: &str = "The ChatGPT account changed. Select the model again before sending.";
pub const MISSING: &str = "That ChatGPT account is unavailable. Check axio auth list.";
pub const UNLISTED: &str =
    "Choose a model from axio models --provider chatgpt or sign in again to refresh the list.";
pub const REFUSED: &str = "ChatGPT authentication failed. Run axio auth login chatgpt.";
pub const SEARCHED: &str = " It had searched the web, so Axio did not send the request again.";
pub const SEARCH_LIMIT: &str = "The model began another web search";
pub const SEARCH_UNAVAILABLE: &str = " This account or model may not offer web search: switch it off for this chat, or choose another model.";
pub const BUSY: &str =
    "Another turn is working in this folder. Wait until it is done or stop it, then try again.";
