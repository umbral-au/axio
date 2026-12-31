//! What a turn reported, why it ended and what can be shown of a failure.
use super::*;
use axio_protocol::cause;

impl Answer {
    pub fn complete(&self) -> bool {
        self.status == "Complete"
    }

    /// Whether the saved chat has this turn, and this window all of it.
    pub fn recorded(&self) -> bool {
        self.session.is_some() && !matches!(self.status, UNREADABLE | UNCHECKED)
    }

    /// Whether nothing of the turn is missing here, so that its copy in the
    /// saved chat can be left out. Only the result, the last line of a record,
    /// proves that all of it was read: the chat's log can have more than the
    /// record of a turn that was cut off. It also says how many items there
    /// were, which count from 1, so a line of any of them that is lost shows.
    /// The same goes for what the user said to another agent meanwhile. The
    /// question is not in the record, and a window keeps only so many steps
    /// and so much text.
    pub fn whole(&self) -> bool {
        let short = |other: &Other| {
            let unread = |word: &other::Word| word.text.is_empty();
            let said = other.words.iter().filter(|word| word.answers.is_none());
            let said: BTreeSet<_> = said.map(|word| word.number).collect();
            let all = |last| said.into_iter().eq(1..=last);
            other.cut || other.words.iter().any(unread) || !self.steered.is_some_and(all)
        };
        let items = |last| self.items.keys().copied().eq(1..=last);
        self.recorded()
            && self.outcome.is_some()
            && !self.prompt.trim().is_empty()
            && self.unlisted.is_empty()
            && self.items.values().all(|whole| *whole)
            && self.numbered.is_some_and(items)
            && !self.other.as_ref().is_some_and(short)
    }

    /// Whether the agent got to the end with nothing left for the user to
    /// settle. A tool that failed on the way is the agent's own business.
    pub fn finished(&self) -> bool {
        matches!(self.status, "Complete" | "Finished with errors")
            && !self.refused
            && !self.stopped
            && !self.unstopped
            && self.notice.is_empty()
    }

    /// The state in the conversation, which names a refusal as a chat's row does.
    pub fn state(&self) -> &'static str {
        match self.status {
            "Tool refused" => self.label(),
            status => status,
        }
    }

    /// Whether nothing but being Read only kept this turn from its actions.
    pub fn only_read(&self) -> bool {
        self.why == Some(READ_ONLY)
    }

    /// How the turn ended, in the word a chat's row has room for. One of `LABELS`.
    pub fn label(&self) -> &'static str {
        match self.status {
            "Complete" => "Done",
            "Finished with errors" => "Errors",
            "Stopped" => "Stopped",
            "Tool refused" if matches!(self.why, Some(USER_DECLINED | DECLINED_LATE)) => "Declined",
            "Tool refused" => "Blocked",
            UNREADABLE | UNSURE | UNCHECKED => "Unknown",
            _ => "Failed",
        }
    }
}

/// The name of the other agent that a saved chat belongs to, if it does.
pub fn named(agent: &Value) -> Option<String> {
    let name = agent["name"].as_str().unwrap_or_default();
    let name = Some(one_line(name, run::NAME)).filter(|name| !name.is_empty());
    agent
        .is_object()
        .then(|| name.unwrap_or_else(|| "Another agent".into()))
}

// Whether the user turned the action down, with or without a note. Any other
// reason is a rule's or the engine's own, even one that quotes these words.
pub(super) fn declined(reason: &Value) -> bool {
    reason.as_str().is_some_and(|reason| {
        reason == DECLINED
            || reason
                .strip_prefix(NOTED)
                .and_then(|note| serde_json::from_str::<String>(note).ok())
                .is_some_and(|note| valid_decline_note(&note))
    })
}

// What a refusal of a change that nobody could review means for the user. The
// engine's own words tell the model what to do.
pub(super) fn unreviewable(reason: &Value) -> Option<&'static str> {
    match reason.as_str()? {
        TOO_LONG => Some(
            "Axio blocked a change that is too long to review in full. Ask for it in smaller parts, or choose Work without asking for this chat.",
        ),
        INVISIBLE => Some(
            "Axio blocked a change with characters that do not show on screen, such as zero-width spaces. Check the original text before you make this change by hand.",
        ),
        _ => None,
    }
}

// Whether the app's own rules for a Read only turn refused the call.
pub(super) fn only_reads(refusal: &Value) -> bool {
    let tool = refusal["tool"].as_str().unwrap_or_default();
    matches!(tool, tool::SHELL | tool::WRITE_FILE | tool::EDIT_FILE)
        && refusal["reason"].as_str() == Some(&format!("the rule deny {tool} forbids it"))
}

// Why Axio blocked a call, for the user. The call's output tells the model.
pub(super) fn blocked(refusal: &Value, read_only: bool) -> String {
    if let Some(why) = unreviewable(&refusal["reason"]) {
        return why.into();
    }
    if read_only && only_reads(refusal) {
        return if refusal["tool"] == tool::SHELL {
            "This turn was Read only, so the command did not run."
        } else {
            "This turn was Read only, so the file was not changed."
        }
        .into();
    }
    let reason = refusal["reason"].as_str().unwrap_or_default();
    let more = if refusal["decision"] == "deny" {
        ""
    } else {
        ", and this turn could not ask you"
    };
    redact::output(
        &format!("Axio blocked this: {reason}{more}."),
        std::env::home_dir().as_deref(),
    )
}

// The engine's error output repeats each refusal's reason. The user's note is
// for the model, so it must not be classified or shown as a diagnostic.
pub(super) fn without_notes(text: &str) -> String {
    text.lines()
        .map(|line| match line.find(NOTED) {
            Some(at) => format!("{}{DECLINED}.\n", &line[..at]),
            None => format!("{line}\n"),
        })
        .collect()
}

// The conversation redraws when the status changes, so each attempt has its
// own. The engine makes at most four.
pub(super) fn retrying(attempt: Option<u64>) -> &'static str {
    match attempt {
        Some(2) => "Retrying, attempt 2",
        Some(3) => "Retrying, attempt 3",
        Some(4) => "Retrying, attempt 4",
        _ => "Retrying",
    }
}

// Why a request is sent again, how long that waits and which attempt it is.
pub(super) fn wait(v: &Value, discarded: bool) -> String {
    let mut out = String::new();
    if v["purpose"] == "compaction" {
        out.push_str("Summarizing earlier messages. ");
    }
    out.push_str(match v["reason"].as_str() {
        Some(cause::RATE_LIMIT) => "The provider limited the request rate",
        Some(cause::OVERLOADED) => "The provider is overloaded",
        Some(cause::SERVER_ERROR) => "The provider had a server error",
        Some(cause::NETWORK) => "The connection to the provider failed",
        Some(cause::ENDED_EARLY) => "The reply ended early",
        Some(cause::CONTEXT_LENGTH) => "The request was too long for the model",
        _ => "The request failed",
    });
    // A failure inside a reply comes with status 200, which explains nothing.
    if let Some(status) = v["status"].as_u64().filter(|s| (400..600).contains(s)) {
        out.push_str(&format!(" (status {status})"));
    }
    out.push('.');
    if discarded {
        out.push_str(" The partial reply was discarded.");
    }
    let next = match (v["attempt"].as_u64(), v["attempts"].as_u64()) {
        (Some(attempt), Some(attempts)) => format!("attempt {attempt} of {attempts}"),
        _ => {
            out.push_str(" Trying again.");
            return out;
        }
    };
    out.push_str(&match v["delay_ms"].as_u64().map(|ms| ms.div_ceil(1000)) {
        Some(0) => format!(" Sending {next} now."),
        Some(seconds) => format!(" Waiting {seconds} s before {next}."),
        None => format!(" Waiting before {next}."),
    });
    out
}

// The turn's tokens and estimated cost in the CLI's words. What the engine
// did not report is left out, never added up here or shown as zero.
pub(super) fn spent(usage: &Value, cost: &Value) -> String {
    let count = |key: &str| usage[key].as_u64();
    let mut parts = Vec::new();
    if let Some(input) = count("input_tokens") {
        let cached = count("cached_tokens")
            .filter(|&n| n > 0)
            .map_or(String::new(), |n| format!(" ({} cached)", grouped(n)));
        parts.push(format!("{} tokens in{cached}", grouped(input)));
    }
    if let Some(output) = count("output_tokens") {
        let unit = if parts.is_empty() { " tokens" } else { "" };
        parts.push(format!("{}{unit} out", grouped(output)));
    }
    match count("web_searches").unwrap_or_default() {
        0 => {}
        1 => parts.push("1 web search".into()),
        n => parts.push(format!("{} web searches", grouped(n))),
    }
    if cost["source"] == "estimate" {
        parts.extend(money(&cost["usd"]));
    }
    parts.join(" · ")
}

pub(super) fn money(usd: &Value) -> Option<String> {
    let usd = usd.as_f64().filter(|n| (0. ..1e9).contains(n))?;
    let fine = (usd * 1e4).round() as u64;
    let cents = (usd * 100.).round() as u64;
    Some(match fine {
        _ if usd == 0. => "$0".into(),
        0 => "<$0.0001".into(),
        1..10_000 => format!("~$0.{fine:04}"),
        _ => format!("~${}.{:02}", grouped(cents / 100), cents % 100),
    })
}

pub(super) fn grouped(count: u64) -> String {
    let digits = count.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

// Untrusted text as one line of at most `limit` characters, with nothing
// that could hide, reorder or restyle it.
pub(crate) fn one_line(text: &str, limit: usize) -> String {
    let shows = |c: &char| c.is_whitespace() || !review_text::hidden(*c);
    let flat = markdown::clean(text)
        .chars()
        .filter(shows)
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    match flat.char_indices().nth(limit) {
        Some((end, _)) => format!("{}…", &flat[..end]),
        None => flat,
    }
}

/// Why a turn that did not complete ended, in plain language.
pub(super) fn cause(status: &str, stop: Option<&str>, hint: Option<&'static str>) -> &'static str {
    if matches!(status, "Complete" | "Stopped") {
        return "";
    }
    if let Some(hint) = hint {
        return hint;
    }
    match (status, stop) {
        ("Tool refused", _) => {
            "The current permissions or a safety check blocked an action, so it did not run."
        }
        ("Finished with errors", _) => {
            "The agent finished, but at least one tool failed. Check each result, including any retry."
        }
        (INVALID, _) => "The engine sent output that this app could not read.",
        (OVERLONG, _) => {
            "The engine sent an event that is too long for this app to read, so Axio ended the turn. Check the project before you try again."
        }
        (UNREADABLE, _) => {
            "A different version of Axio ran this turn, so this one cannot show its steps."
        }
        (UNCHECKED, _) => {
            "Axio could not check whether this turn has ended, so it may still be at work. Check the project before you send another message."
        }
        (_, Some(cause::PROVIDER)) => {
            "The model provider returned an error or could not be reached."
        }
        (_, Some(cause::STEP_LIMIT)) => {
            "The turn reached its step limit while the model was still using tools."
        }
        (_, Some(cause::TOOL)) => "A tool stopped before it answered.",
        (_, Some(cause::OUTPUT)) => "The engine could not write its reply.",
        (_, Some(cause::INPUT)) => "The engine could not read the answer to its question.",
        ("Could not start", _) => "The engine stopped before the turn began.",
        ("Engine failed", _) => "The engine reported a result but exited with an error.",
        _ => "The engine ended without a complete reply.",
    }
}

// Problems the engine names in its result, or on stderr before the turn
// begins, said plainly with what to do. The first match wins: a missing model
// also mentions signing in, and a used-up quota is not a missing key.
pub(super) fn hint(text: &str) -> Option<&'static str> {
    const HINTS: [(&str, &str); 23] = [
        (
            "It had searched the web",
            "The reply broke off after it searched the web. Axio did not send your message again, because searches cost money or use up your plan. Send it again if you want to.",
        ),
        (
            axio_protocol::words::SEARCH_LIMIT,
            "The model began more than the 5 web searches that one message may use, so Axio stopped the reply. Ask again with a narrower question, or switch web search off for this chat.",
        ),
        (
            "may not offer web search",
            "The provider refused the request. This account or model may not offer web search. Switch it off for this chat, or choose another model.",
        ),
        (
            "open for writing in another process",
            "Another Axio process has this chat open. Finish or close it there, then try again.",
        ),
        (
            "No model is configured",
            "No model is configured. Choose a model for this chat or set a default for Axio.",
        ),
        ("Choose a model from", UNLISTED),
        (
            "unsupported by the ChatGPT plan",
            "The ChatGPT plan does not support the chosen model or a feature it needs. Choose another model.",
        ),
        (
            "plan access",
            "This ChatGPT account or workspace does not allow plan access. Check its permissions.",
        ),
        (
            "usage limit reached",
            "The ChatGPT usage limit was reached. Review it at chatgpt.com/settings/usage.",
        ),
        (
            "app limits",
            "The ChatGPT usage limit may have been reached. Review it at chatgpt.com/settings/usage.",
        ),
        ("ChatGPT authentication failed", REFUSED),
        ("auth login", SIGNED_OUT),
        ("sign in", SIGNED_OUT),
        (
            "no quota left",
            "The provider account has no quota left. Check its billing or choose another model.",
        ),
        (
            "spending limit of your Anthropic account",
            "The spending limit of your Anthropic account is reached. Axio will not try again by itself. Ask for a higher limit in the Claude Console, wait for the next month, or choose another model.",
        ),
        (
            "rate limit was reached",
            "The provider limited the request rate. Try again later.",
        ),
        (
            "provider is overloaded",
            "The provider is overloaded. Try again later.",
        ),
        (
            "too long for the model",
            "The conversation is too long for the model. Start a new chat.",
        ),
        (
            "Check that the model id is right",
            "The provider rejected the request. Check that the model id is right.",
        ),
        (
            UNRECORDED,
            "Axio could not save this chat. Check the free disk space and folder permissions.",
        ),
        ("API key", NO_KEY),
        ("auth set", NO_KEY),
        // Whole and last, as a warning can quote any words of a settings file.
        (
            axio_protocol::words::BUSY,
            "Another turn is working in this folder. Wait until it is done or stop it, then send your message again.",
        ),
    ];
    HINTS
        .iter()
        .find(|(said, _)| text.contains(said))
        .map(|(_, hint)| *hint)
}

// The result's error, then what else the engine printed. Both are redacted
// already, and the second pass keeps them within one bound together.
pub(super) fn evidence(error: &str, printed: String) -> String {
    if error.is_empty() {
        return printed;
    }
    let mut out = error.to_owned();
    for line in printed.lines().filter(|l| !error.lines().any(|e| e == *l)) {
        out.push('\n');
        out.push_str(line);
    }
    redact(&out, None)
}
