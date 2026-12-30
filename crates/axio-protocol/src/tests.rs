use super::{review_text, token};

#[test]
fn review_text_and_limits_match_the_original_format() {
    assert_eq!(review_text::PREVIEW_LIMIT, 1_048_576);
    assert_eq!(review_text::NOTE_LIMIT, 1024);
    assert_eq!(
        review_text::TOO_LONG,
        "This change is too long to review in full in Desktop"
    );
    assert_eq!(
        review_text::INVISIBLE,
        "This change has characters that do not show, so nobody can review it in Desktop"
    );
    assert_eq!(review_text::DECLINED, "Declined in Desktop");
    assert_eq!(
        review_text::NOTED,
        "Declined in Desktop. The user gave this instruction with the decline, which approves no action: "
    );
    assert!(review_text::note(&"é".repeat(512)));
    assert!(!review_text::note(&"é".repeat(513)));
    assert!(review_text::visible("a\n\tb", true));
    assert!(!review_text::visible("a\n\tb", false));
    assert!(!review_text::visible("a\u{2060}b", true));
}

#[test]
fn a_short_word_passes_and_an_unfinished_private_block_stays_hidden() {
    let word = format!("npm_{}1", "a".repeat(14));
    assert!(!token::secret(&word));
    assert!(token::secret(&format!("{word}a")));
    assert_eq!(
        token::private_keys("before -----BEGIN PRIVATE KEY-----\nexample"),
        "before [redacted private key]"
    );
}

#[test]
fn the_provider_names_and_key_limits_are_stable() {
    use super::provider::*;
    assert_eq!(KEY_PROVIDERS, ["openai", "anthropic", "opencode-go"]);
    assert_eq!(PROVIDERS.map(|p| p.id), KEY_PROVIDERS);
    assert_eq!(CHATGPT, "chatgpt");
    assert_eq!(
        [OPENAI_NAME, ANTHROPIC_NAME, GO_NAME],
        ["OpenAI", "Anthropic", "OpenCode Go"]
    );
    assert_eq!(
        [OPENAI_KEY, ANTHROPIC_KEY, GO_KEY],
        ["OPENAI_API_KEY", "ANTHROPIC_API_KEY", "OPENCODE_GO_API_KEY"]
    );
    assert_eq!(KEY_LIMIT, 4096);
}

#[test]
fn every_key_in_the_provider_table_is_withheld() {
    use super::provider::{CLOUD_KEYS, PROVIDERS};
    assert_eq!(
        CLOUD_KEYS,
        ["OPENAI_API_KEY", "ANTHROPIC_API_KEY", "OPENCODE_GO_API_KEY"]
    );
    assert_eq!(PROVIDERS.map(|p| p.variable), CLOUD_KEYS);
}

#[test]
fn picture_limits_are_stable() {
    use super::picture::*;
    assert_eq!((EACH_PROMPT, SIDE, BYTES), (5, 1568, 1_500_000));
}

#[test]
fn the_reasoning_scale_and_credential_states_are_stable() {
    use super::model::*;
    assert_eq!(
        LEVELS,
        ["off", "minimal", "low", "medium", "high", "xhigh", "max"]
    );
    assert_eq!((SET, MISSING, NONE), ("set", "missing", "none"));
    assert_eq!(SEARCHES, 5);
}

#[test]
fn the_format_numbers_and_start_interval_are_stable() {
    use super::folder::*;
    assert_eq!((FORMAT, AGENT_FORMAT), (1, 2));
    assert_eq!(ABOUT_LIMIT, 1_048_576);
    assert_eq!(START, std::time::Duration::from_secs(60));
}

#[test]
fn the_reply_limits_are_stable() {
    use super::answer::*;
    assert_eq!(NATIVE_LIMIT, 2176);
    assert_eq!((WORDS, AGENT_LIMIT), (4096, 33_792));
}

#[test]
fn a_reply_that_says_something_twice_is_not_exact() {
    use super::answer::exact;
    for (bytes, again, expected) in [
        ("{\"a\":1}\n", "{\"a\":1}", true),
        (" { \"a\" : 1 }\r\n", "{\"a\":1}", true),
        ("{\"a b\":1}\n", "{\"a b\":1}", true),
        ("{\"a\":1}", "{\"a\":1}", false),
        ("{\"a\":2,\"a\":1}\n", "{\"a\":1}", false),
        ("{\"\\u0061\":1}\n", "{\"a\":1}", false),
        ("", "null", false),
    ] {
        assert_eq!(exact(bytes.as_bytes(), again), expected, "{bytes}");
    }
}

#[test]
fn the_data_locations_are_stable() {
    use super::folder::*;
    assert_eq!(
        (DIR_VARIABLE, NAME, LOCAL_SHARE),
        ("AXIO_DIR", "axio", ".local/share")
    );
    assert_eq!(
        (XDG_DATA_HOME, LOCAL_APP_DATA),
        ("XDG_DATA_HOME", "LOCALAPPDATA")
    );
    assert_eq!(SESSIONS, "sessions");
}

#[test]
fn the_turn_file_names_and_modes_are_stable() {
    use super::folder::*;
    assert_eq!(
        [RUNS, ABOUT, LOCK, PRESENCE, KEEP, RECORD, STOP],
        ["runs", "about", "lock", "desktop", "keep", "record", "stop"]
    );
    assert_eq!(
        [ANSWER_PREFIX, PICTURE_PREFIX, STEER_PREFIX],
        ["answer-", "picture-", "steer-"]
    );
    assert_eq!([READ, REVIEW, ALONE], ["read", "review", "alone"]);
}

#[test]
fn stream_version_line_length_and_exit_codes_are_stable() {
    use super::{LINE_LIMIT, VERSION, exit::*};
    assert_eq!((VERSION, LINE_LIMIT), (1, 4_194_304));
    assert_eq!([SUCCESS, FAILURE, USAGE, INTERRUPTED], [0, 1, 2, 130]);
}

#[test]
fn the_engine_messages_are_stable() {
    use super::words::*;
    assert_eq!(
        LOGIN,
        "Sign in with axio auth login chatgpt before using a chatgpt: model."
    );
    assert_eq!(
        GRANT,
        "ChatGPT plan access was not granted. Check your account and workspace permissions."
    );
    assert_eq!(
        CHANGED,
        "The ChatGPT account changed. Select the model again before sending."
    );
    assert_eq!(
        MISSING,
        "That ChatGPT account is unavailable. Check axio auth list."
    );
    assert_eq!(
        UNLISTED,
        "Choose a model from axio models --provider chatgpt or sign in again to refresh the list."
    );
    assert_eq!(
        REFUSED,
        "ChatGPT authentication failed. Run axio auth login chatgpt."
    );
    assert_eq!(
        SEARCHED,
        " It had searched the web, so Axio did not send the request again."
    );
    assert_eq!(SEARCH_LIMIT, "The model began another web search");
    assert_eq!(
        SEARCH_UNAVAILABLE,
        " This account or model may not offer web search: switch it off for this chat, or choose another model."
    );
    assert_eq!(
        BUSY,
        "Another turn is working in this folder. Wait until it is done or stop it, then try again."
    );
}

#[test]
fn the_speech_model_address_is_stable() {
    assert_eq!(
        super::speech::ADDRESS,
        "https://huggingface.co/handy-computer/parakeet-tdt-0.6b-v2-gguf/resolve/58239cf6d0ecb0af921e7936c1e5e0a8dba91dbb/parakeet-tdt-0.6b-v2-Q4_K_M.gguf"
    );
}

#[test]
fn event_names_round_trip_including_words_from_a_newer_sender() {
    use super::event::EventName;
    use super::event::EventName::*;
    for (word, expected) in [
        ("turn.started", TurnStarted),
        ("step.started", StepStarted),
        ("item.started", ItemStarted),
        ("item.updated", ItemUpdated),
        ("item.delta", ItemDelta),
        ("item.completed", ItemCompleted),
        ("step.usage", StepUsage),
        ("step.retrying", StepRetrying),
        ("turn.ended", TurnEnded),
        ("result", Result),
        ("settings", Settings),
        ("instructions", Instructions),
        ("resume.files", ResumeFiles),
        ("compaction.started", CompactionStarted),
        ("compaction.completed", CompactionCompleted),
        ("tool.refused", ToolRefused),
        ("desktop.review", DesktopReview),
        ("desktop.question", DesktopQuestion),
        ("request.withdrawn", RequestWithdrawn),
        ("agent.starting", AgentStarting),
        ("agent.ready", AgentReady),
        ("agent.can", AgentCan),
        ("agent.plan", AgentPlan),
        ("agent.waiting", AgentWaiting),
        ("agent.usage", AgentUsage),
        ("agent.limit", AgentLimit),
        ("agent.notice", AgentNotice),
        ("agent.delivery", AgentDelivery),
        ("future.event", Unknown("future.event")),
        ("", Unknown("")),
    ] {
        assert_eq!(EventName::parse(word), expected);
        assert_eq!(expected.name(), word);
    }
}

#[test]
fn the_tool_names_are_stable() {
    use super::tool;
    assert_eq!(
        [
            tool::READ_FILE,
            tool::EDIT_FILE,
            tool::WRITE_FILE,
            tool::FIND_FILES,
            tool::SEARCH_FILES,
            tool::SHELL,
            tool::PROCESS,
            tool::READ_OUTPUT,
            tool::UPDATE_TASKS,
            tool::AGENT
        ],
        [
            "read_file",
            "edit_file",
            "write_file",
            "find_files",
            "search_files",
            "shell",
            "process",
            "read_output",
            "update_tasks",
            "agent"
        ]
    );
}

#[test]
fn the_item_names_are_stable() {
    use super::item;
    assert_eq!(
        [
            item::STEER,
            item::MESSAGE,
            item::REASONING,
            item::WEB_SEARCH,
            item::TOOL_CALL,
            item::TOOL_RESULT,
            item::UNKNOWN,
            item::AGENT_STEP,
            item::READ,
            item::SEARCH,
            item::EDIT,
            item::RUN,
            item::WEB,
            item::OTHER
        ],
        [
            "steer",
            "message",
            "reasoning",
            "web_search",
            "tool_call",
            "tool_result",
            "unknown",
            "agent_step",
            "read",
            "search",
            "edit",
            "run",
            "web",
            "other"
        ]
    );
}

#[test]
fn the_status_names_are_stable() {
    use super::status;
    assert_eq!(
        [
            status::RUNNING,
            status::DONE,
            status::FAILED,
            status::INTERRUPTED,
            status::NOT_RUN,
            status::LATER,
            status::DECLINED,
            status::COMPLETED,
            status::COMPLETE,
            status::INCOMPLETE,
            status::LINGERING,
            status::UNKNOWN,
            status::ACTIVE,
            status::PENDING,
            status::COMPACTED,
            status::UNCHANGED,
            status::ARRIVED,
            status::NOT_ARRIVED
        ],
        [
            "running",
            "done",
            "failed",
            "interrupted",
            "not_run",
            "later",
            "declined",
            "completed",
            "complete",
            "incomplete",
            "lingering",
            "unknown",
            "active",
            "pending",
            "compacted",
            "unchanged",
            "arrived",
            "not_arrived"
        ]
    );
}

#[test]
fn the_cause_names_are_stable() {
    use super::cause;
    assert_eq!(
        [
            cause::CANCELLED,
            cause::INPUT,
            cause::PROVIDER,
            cause::OUTPUT,
            cause::STEP_LIMIT,
            cause::TOOL,
            cause::TRUNCATED,
            cause::UNKNOWN,
            cause::INVALID,
            cause::REFUSED,
            cause::STOPPED,
            cause::OTHER,
            cause::RATE_LIMIT,
            cause::OVERLOADED,
            cause::SERVER_ERROR,
            cause::NETWORK,
            cause::ENDED_EARLY,
            cause::CONTEXT_LENGTH,
            cause::NOT_INSTALLED,
            cause::TOO_OLD,
            cause::NOT_SIGNED_IN,
            cause::START_TIMEOUT,
            cause::SILENT,
            cause::CRASHED,
            cause::PROTOCOL,
            cause::LIMIT,
            cause::CONVERSATION_LOST,
            cause::CANNOT_READ_ONLY,
            cause::FOLDER_BUSY,
            cause::TOO_LARGE,
            cause::PROGRAM_CHANGED,
            cause::AGENT_ERROR,
            cause::UNATTENDED,
            cause::NOTHING,
            cause::LARGER
        ],
        [
            "cancelled",
            "input",
            "provider",
            "output",
            "step_limit",
            "tool",
            "truncated",
            "unknown",
            "invalid",
            "refused",
            "stopped",
            "other",
            "rate_limit",
            "overloaded",
            "server_error",
            "network",
            "ended_early",
            "context_length",
            "not_installed",
            "too_old",
            "not_signed_in",
            "start_timeout",
            "silent",
            "crashed",
            "protocol",
            "limit",
            "conversation_lost",
            "cannot_read_only",
            "folder_busy",
            "too_large",
            "program_changed",
            "agent_error",
            "unattended",
            "nothing",
            "larger"
        ]
    );
}
