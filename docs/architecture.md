# Axio architecture

This page records what is built. The [target architecture](target-architecture.md)
describes the proposed direction.

The `axio` package in `apps/cli` owns arguments, bounded stdin, output, signals
and exit codes. [axio-core](../crates/axio-core/src/lib.rs) owns the
turn, provider invocation, cancellation and outcome, and plans
compaction. The separate
[axio-openai](../crates/axio-openai/src/lib.rs) and
[axio-anthropic](../crates/axio-anthropic/src/lib.rs) packages own
offline wire encoding and decoding: OpenAI Responses and Chat
Completions, and Anthropic Messages.
[axio-runtime](../crates/axio-runtime/src/lib.rs) owns the I/O thread,
the HTTPS transport, the Responses, Messages and Chat Completions
providers, the built-in
file tools, the session store, the instruction file loader, the
settings files and trust record, the process door and the shell tool.

The [interactive CLI](../apps/cli/src/interactive.rs) uses
[axio-term](../crates/axio-term/src/lib.rs) for inline rendering and
terminal input. The CLI depends on Core and the runtime, and reaches
the codecs through the runtime's providers. Core depends only on
`serde_json` to check tool arguments. All seven packages share one
lockfile and set `publish = false`.

## Packages in this checkout

The [root workspace](../Cargo.toml) uses [Rust 1.98.1](../rust-toolchain.toml).
It builds one `axio` program in `apps/cli` for the command line and the
interactive terminal. Desktop in `apps/desktop` has its own workspace,
lockfile and [Rust 1.100.0 toolchain](../apps/desktop/rust-toolchain.toml).
The last column lists direct Cargo dependencies on other Axio packages.

| Package | Responsibility | Depends on |
| --- | --- | --- |
| [`axio`](../apps/cli/Cargo.toml) | Arguments, sign-in, interactive sessions, headless tasks and output | `axio-core`, `axio-runtime`, `axio-term`, `axio-agents` |
| [`axio-core`](../crates/axio-core/Cargo.toml) | Turns, cancellation, tool steps and compaction plans | None |
| [`axio-runtime`](../crates/axio-runtime/Cargo.toml) | Providers, transport, tools, settings and sessions | `axio-core`, `axio-openai`, `axio-anthropic` |
| [`axio-openai`](../crates/axio-openai/Cargo.toml) | Responses and Chat Completions formats | `axio-core` |
| [`axio-anthropic`](../crates/axio-anthropic/Cargo.toml) | Messages format | `axio-core` |
| [`axio-agents`](../crates/axio-agents/Cargo.toml) | Protocols for other agents | None |
| [`axio-term`](../crates/axio-term/Cargo.toml) | Terminal input and inline rendering | None |
| [`axio-desktop`](../apps/desktop/Cargo.toml) | Window layout, keyboard input, sound, drafts and queues | `dictation` |
| [`dictation`](../apps/desktop/dictation/Cargo.toml) | Recording and local speech recognition | None |

Libraries in `crates/` must not depend on either application. The applications
must not link each other, and Desktop must not link `axio-runtime`. It starts
the bundled `axio` for each [agent turn](architecture/desktop/agent-turns.md)
so a turn can outlive the window.

## Inside Axio

| Part | Topics |
| --- | --- |
| [Engine](architecture/engine.md) | Data flow, tool steps, instructions, compaction, settings and interruption |
| [Providers](architecture/providers.md) | Codecs, transport, web search, models, reasoning, usage and credentials |
| [Tools](architecture/tools.md) | Files, pictures, search, shell commands and saved output |
| [Sessions](architecture/sessions.md) | Log format, writing, resuming, branching, deletion and export |
| [CLI](architecture/cli.md) | Inline rendering, interactive sessions, headless tasks and the event stream |
| [Other agents](architecture/other-agents.md) | Drivers, processes and the record of a turn |
| [Desktop](#desktop) | The window, projects and agent turns |
| [Operations](architecture/operations.md) | Live checks, verification and public documentation |

## Desktop

See [agent turns](architecture/desktop/agent-turns.md) for the turn folder,
the review protocol and what happens when the window closes.

| Part | Topics |
| --- | --- |
| Window | [Views, pages and focus](architecture/desktop/window.md), [notifications](architecture/desktop/notifications.md) |
| Conversations | [Chats and prompts](architecture/desktop/chats.md), [queues](architecture/desktop/queues.md), [model settings](architecture/desktop/settings.md) |
| Files | [Editor](architecture/desktop/editor.md), [project search](architecture/desktop/search.md), [storage and recovery](architecture/desktop/storage.md) |
| Git | [Changes](architecture/desktop/changes.md), [worktrees](architecture/desktop/worktrees.md) |
| Input and output | [Terminal](architecture/desktop/terminal.md), [voice](architecture/desktop/voice.md) |

## Listing and export

See [listing and export in the session log](architecture/sessions.md#listing-and-export).

## Settings and trust

See [how the engine reads settings and checks trust](architecture/engine.md#settings-and-trust).

## Live checks

See [how live checks run and how spending is bounded](architecture/operations.md#live-checks).
