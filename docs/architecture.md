# Axio architecture

This page records what is built. The [target architecture](target-architecture.md)
describes the proposed direction.

The `axio` package in `apps/cli` owns arguments, bounded stdin, output, signals
and exit codes. [axio-tui](../apps/tui/src/lib.rs) runs interactive sessions
and uses [axio-term](../crates/axio-term/src/lib.rs) for inline rendering
and terminal input.

[axio-key-entry](../crates/axio-key-entry/src/lib.rs) holds the rules for
a key that is typed without being shown. It decides what each key press
does and what counts as a key. `axio auth set` and the provider picker
both follow these rules. The package neither reads the terminal nor saves
anything.

[axio-engine](../crates/axio-engine/src/lib.rs) selects a provider, opens
the session and prepares the context for both `axio ask` and the interactive
session. [axio-core](../crates/axio-core/src/lib.rs) owns the turn, provider
invocation, cancellation and outcome, and plans compaction. It uses
`serde_json` to check tool arguments.

[axio-settings](../crates/axio-settings/src/lib.rs) reads settings and
instructions and checks whether the user trusts the project folder.
[axio-runtime](../crates/axio-runtime/src/lib.rs) owns the built-in file
and shell tools and the session store.
[axio-io](../crates/axio-io/src/lib.rs) owns the I/O thread, HTTPS transport,
the process door, folder locks, data folders and helpers for private files.
[axio-models](../crates/axio-models/src/lib.rs) owns the model catalogue,
reasoning levels and usage. The runtime re-exports all three modules.

[axio-providers](../crates/axio-providers/src/lib.rs) sends requests to
models and manages ChatGPT sign-in and saved keys.
[axio-openai](../crates/axio-openai/src/lib.rs) encodes and decodes OpenAI
Responses and Chat Completions offline. [axio-anthropic](../crates/axio-anthropic/src/lib.rs)
does the same for Anthropic Messages. Both use
[axio-wire](../crates/axio-wire/src/lib.rs) to read server-sent events,
check fields and identifiers, and bound request and response sizes.

[axio-protocol](../crates/axio-protocol/src/lib.rs) holds the event vocabulary,
shared provider and folder names, limits, review text and secret shapes used by
the engine and Desktop. Each reader owns its decisions about unknown events,
answers, formats and locks. The package opens no files and starts no processes.

## Packages in this checkout

The [root workspace](../Cargo.toml) uses [Rust 1.98.1](../rust-toolchain.toml).
Its 18 packages share one lockfile and set `publish = false`. It builds one
`axio` program for the command line and the interactive terminal.
[Desktop](../apps/desktop/Cargo.toml) has its own workspace, lockfile and
[Rust 1.100.0 toolchain](../apps/desktop/rust-toolchain.toml).

The last column lists direct Cargo dependencies on other Axio packages.
A dependency used only in tests is marked as such.

| Package | Responsibility | Depends on |
| --- | --- | --- |
| [`axio`](../apps/cli/Cargo.toml) | Arguments, sign-in, headless tasks and output | `axio-agents`, `axio-core`, `axio-engine`, `axio-key-entry`, `axio-protocol`, `axio-providers`, `axio-runtime`, `axio-settings`, `axio-term`, `axio-tui` |
| [`axio-tui`](../apps/tui/Cargo.toml) | Interactive sessions, the prompt editor and the transcript | `axio-core`, `axio-engine`, `axio-key-entry`, `axio-protocol`, `axio-providers`, `axio-runtime`, `axio-settings`, `axio-term` |
| [`axio-key-entry`](../crates/axio-key-entry/Cargo.toml) | Editing and checking a hidden key | `axio-protocol`, `axio-term` |
| [`axio-engine`](../crates/axio-engine/Cargo.toml) | Provider selection, opening sessions, context and compaction | `axio-core`, `axio-protocol`, `axio-providers`, `axio-runtime`, `axio-settings` |
| [`axio-core`](../crates/axio-core/Cargo.toml) | Turns, cancellation, tool steps and compaction plans | `axio-protocol` (tests only) |
| [`axio-providers`](../crates/axio-providers/Cargo.toml) | Asking a model, sign-in for a ChatGPT plan and key stores | `axio-anthropic`, `axio-core`, `axio-io`, `axio-models`, `axio-openai`, `axio-protocol`, `axio-runtime` (tests only) |
| [`axio-settings`](../crates/axio-settings/Cargo.toml) | Settings files, trusted folders and instructions | `axio-core`, `axio-io`, `axio-protocol`, `axio-providers`, `axio-runtime` |
| [`axio-runtime`](../crates/axio-runtime/Cargo.toml) | Tools, files and sessions | `axio-core`, `axio-io`, `axio-models`, `axio-protocol` |
| [`axio-io`](../crates/axio-io/Cargo.toml) | Transport, processes, folder locks and private files | `axio-protocol` |
| [`axio-models`](../crates/axio-models/Cargo.toml) | Model catalogue, reasoning levels and usage | `axio-anthropic`, `axio-openai`, `axio-protocol` |
| [`axio-openai`](../crates/axio-openai/Cargo.toml) | Responses and Chat Completions formats | `axio-core`, `axio-wire` |
| [`axio-anthropic`](../crates/axio-anthropic/Cargo.toml) | Messages format | `axio-core`, `axio-wire` |
| [`axio-wire`](../crates/axio-wire/Cargo.toml) | Stream framing, field checks and request and response limits | `axio-core` |
| [`axio-protocol`](../crates/axio-protocol/Cargo.toml) | Shared names, events, limits and review text | None |
| [`axio-agents`](../crates/axio-agents/Cargo.toml) | Protocols for other agents | `axio-protocol` (tests only) |
| [`axio-term`](../crates/axio-term/Cargo.toml) | Terminal input and inline rendering | None |
| [`axio-files`](../crates/axio-files/Cargo.toml) | File access, identity, text and credential screening | None |
| [`axio-git`](../crates/axio-git/Cargo.toml) | Repository inspection, line comparisons, confirmed Git writes and pull requests | `axio-files`, `axio-protocol` |
| [`axio-worktrees`](../crates/axio-worktrees/Cargo.toml) | Listing, making, removing and getting back worktrees | `axio-files`, `axio-git`, `axio-protocol` |
| [`axio-desktop`](../apps/desktop/Cargo.toml) | Window layout, keyboard input, sound, drafts and queues | `axio-files`, `axio-git`, `axio-protocol`, `axio-term`, `axio-worktrees`, `dictation` |
| [`dictation`](../apps/desktop/dictation/Cargo.toml) | Recording and local speech recognition | None |

Libraries in `crates/` must not depend on packages in `apps/`. Only the CLI
links `axio-tui`. The CLI and Desktop must not link each other. Desktop
must not link `axio-engine` or `axio-runtime`. It starts
the bundled `axio` for each [agent turn](architecture/desktop/agent-turns.md)
so a turn can outlive the window. [A test](../.github/ci/test_layers.py) checks
these rules, also by way of other packages.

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

The code is in `apps/desktop/src/`. An area owns its commands, keys, lists and
what it draws. [areas.rs](../apps/desktop/src/areas.rs) lists the areas. See
[how a command runs](architecture/desktop/window.md#how-a-command-runs) and
[how to add a list](architecture/desktop/window.md#add-a-list).

A folder in this table includes the file of the same name beside it.

| Where | What it owns |
| --- | --- |
| [`activity/`](../apps/desktop/src/activity.rs) | What the agents are doing, the Activity page, its list and notifications |
| [`agent/`](../apps/desktop/src/agent.rs) | Starting the bundled `axio` for a turn, reading the turn's record and hiding secrets in it |
| [`changes/`](../apps/desktop/src/changes.rs) | Comparisons, the questions before Git writes something, and pull requests |
| [`chats/`](../apps/desktop/src/chats.rs) | The sidebar, saved chats in the window, names of projects and chats, recent projects and moving a prompt to another chat |
| [`drafts/`](../apps/desktop/src/drafts.rs) | Recovery copies, remembering recent projects, closing projects and opening the last window again |
| [`files/`](../apps/desktop/src/files.rs) | Creating, moving and deleting files, file tabs, refreshing the open file, Quick Open, going to a line or symbol, and file names in a prompt |
| [`find/`](../apps/desktop/src/find.rs) | Find and Replace in what is on screen |
| [`local/`](../apps/desktop/src/local/mod.rs) | Conversations by voice without Apple's speech services, in voice builds only |
| [`models/`](../apps/desktop/src/models.rs) | The model and reasoning level of a chat |
| [`picker/`](../apps/desktop/src/picker.rs) | The frame around the list that is open, and the lists of commands and shortcuts |
| [`pictures/`](../apps/desktop/src/pictures.rs) | Pictures that wait above a prompt |
| [`portable/`](../apps/desktop/src/portable/mod.rs) | The text views on Linux and Windows |
| [`project/`](../apps/desktop/src/project.rs) | An open project: its folder, chats, open files, edits and places in the editor |
| [`saved/`](../apps/desktop/src/saved.rs) | Reading, searching and deleting saved chats through the bundled `axio` |
| [`search/`](../apps/desktop/src/search.rs) | Find and replace across the files of a project |
| [`settings/`](../apps/desktop/src/settings.rs) | Preferences, provider keys and ChatGPT sign-in |
| [`shell/`](../apps/desktop/src/shell.rs) | Finding the user's shell and its `PATH` |
| [`storage/`](../apps/desktop/src/storage.rs) | What Desktop saves in Axio's data folder, except the folders of turns |
| [`terminal/`](../apps/desktop/src/terminal.rs) | Shells, their tabs and panes, and what a person takes from their output |
| [`transcript/`](../apps/desktop/src/transcript.rs) | The view of a conversation and the place in it |
| [`turn_files/`](../apps/desktop/src/turn_files.rs) | Reviewing and undoing the file edits of the latest turn |
| [`turns/`](../apps/desktop/src/turns.rs) | The commands of a turn, declining with a note, the list of queued follow-ups and the plan of another agent |
| [`ui/`](../apps/desktop/src/ui.rs) | The layout of the window, icons, buttons and views that are not with their area |
| [`voice/`](../apps/desktop/src/voice.rs) | Dictation, its key, the speech model, the user's words and the controls of voice builds |
| [`work/`](../apps/desktop/src/work.rs) | Starting and stopping turns, answering their questions and sending queued follow-ups |
| [`worktrees/`](../apps/desktop/src/worktrees.rs) | Switching to worktrees, and making, setting up and removing them |
| `main.rs`, `areas.rs`, `rules.rs`, `keys.rs` | The state of the window, its commands, what each of them closes, and keyboard shortcuts with where the keyboard goes |
| `prompt.rs`, `commits.rs` | The message box with its commands and what goes into its text, and the list of commits |
| `workspace.rs`, `page.rs`, `layout.rs` | The chat on screen, pages that take its place, and how the window is divided |
| `ask.rs`, `decision.rs`, `question.rs` | Questions from the system, from Axio and from an agent, and which press of a key counts |
| `editor.rs`, `markdown.rs`, `symbols.rs`, `syntax.rs`, `theme.rs` | The native text view, Markdown, the outline of a file, and colours |
| `closing.rs`, `meanwhile.rs`, `recovery.rs` | Closing the window, turns that went on without it, and edits whose file changed or is gone |
| `places.rs`, `process.rs`, `first_window.rs`, `platform_test.rs` | The data folder, how child processes take an interrupt, the launch check of a package and a test of the build script |

The Objective-C and Swift files beside them are the native text views, Find,
notifications, Trash and speech on macOS.

One list is open at a time. `picker/` does what is the same for all of them,
such as moving through the rows and remembering where the keyboard was. It
asks the open list for the rest through
[`List`](../apps/desktop/src/picker/list.rs). Each list is with its area, such
as [follow-ups](../apps/desktop/src/turns/queue.rs) in `turns/` and
[Quick Open](../apps/desktop/src/files/open.rs) in `files/`.

Desktop uses AppKit text views on macOS and Rust text views on Linux and
Windows. Each caller passes the text field's spoken name with its numeric
mode. Both views use that name, and the mode continues to decide editing,
layout and role.

[axio-files](../crates/axio-files/src/lib.rs) opens files without following a
link, and reads them within a limit. It knows which names and texts may
hold a credential, and names a text by its exact bytes. It never starts a
program and doesn't know where Axio keeps its data. Desktop uses it, and
its tests run with the Rust versions of both workspaces.

[axio-git](../crates/axio-git/src/lib.rs) reads what changed in a repository:
files on disk, the index, branches and history. It compares two texts line
by line and writes the patch that [Changes](#desktop) shows. The limits count
steps and not time, so the same texts always give the same patch.
[One file](../crates/axio-git/src/run.rs) starts Git to read, with an
environment of its own and within a time and a size. The package also stages,
commits, pushes and opens pull requests. Each of these first returns a plan.
Once a person has agreed in Desktop, the package checks the plan again and
carries it out. Desktop keeps every such question. It tells the package where
Axio keeps its data, so that no list shows it. The engine reads Git for a
model in its own way, and the two don't know each other.

[axio-worktrees](../crates/axio-worktrees/src/lib.rs) lists, makes, removes and
gets back [worktrees](architecture/desktop/worktrees.md). It checks a plan again
before it carries it out. Desktop asks the person, runs the set-up command and
hands in where Axio keeps its data and what moves a folder to the Trash.

## Listing and export

See [listing and export in the session log](architecture/sessions.md#listing-and-export).

## Settings and trust

See [how the engine reads settings and checks trust](architecture/engine.md#settings-and-trust).

## Live checks

See [how live checks run and how spending is bounded](architecture/operations.md#live-checks).
